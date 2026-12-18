use std::io;
use std::thread;
use std::time::Duration;

use crate::changes::Changes;
use crate::clock;
use crate::config::{self, Config};
use crate::facts::Facts;
use crate::home::Home;
use crate::inbox;
use crate::item::{Entry, Item, Kind};
use crate::publish;

const RULES_POLL: Duration = Duration::from_millis(200);

pub fn print_conflicts(home: &Home, own_id: &str) -> io::Result<()> {
    let config = config::load(home)?;
    let facts = Facts::load(home, own_id);
    for (key, sides) in facts.conflicts() {
        println!("{key}:");
        for side in sides {
            let machine = inbox::name_of_source(home, &config, own_id, &side.from);
            let text = side.item.text.as_deref().unwrap_or("(retracted)");
            println!("  {} from {machine} ({}, stated {}): {text}", side.reference(), side.item.by, side.item.stated_at);
        }
    }
    Ok(())
}

pub fn pick(home: &Home, own_id: &str, key: &str, chosen: Choice) -> io::Result<u64> {
    let config = config::load(home)?;
    let facts = Facts::load(home, own_id);
    let sides = facts.sides_of(key);
    if sides.len() < 2 {
        return Err(io::Error::other(format!("{key} is not in conflict")));
    }
    let text = match chosen {
        Choice::Side(reference) => {
            let side = sides.iter().find(|side| side.reference().to_string() == reference || side.reference().to_string().starts_with(&reference));
            side.ok_or_else(|| io::Error::other(format!("{reference} is not one of the sides of {key}")))?.item.text.clone()
        }
        Choice::Text(text) => Some(text),
        Choice::Retract => None,
    };
    let item = decision(sides.as_slice(), format!("owner on {}", config.name), text);
    publish::publish(home, own_id, item)
}

pub enum Choice {
    Side(String),
    Text(String),
    Retract,
}

pub fn start(home: &Home, own_id: &str) {
    let (home, own_id) = (home.clone(), own_id.to_string());
    thread::spawn(move || {
        let mut changes = Changes::new(&home);
        loop {
            if let Ok(config) = config::load(&home)
                && !config.rules.is_empty()
                && !inbox::still_receiving(&home)
                && changes.worth_a_look()
                && let Some(item) = rule_decision(&home, &config, &own_id)
                && let Err(error) = publish::publish(&home, &own_id, item)
            {
                eprintln!("heads-up: could not publish a rule's decision: {error}");
            }
            thread::sleep(RULES_POLL);
        }
    });
}

fn rule_decision(home: &Home, config: &Config, own_id: &str) -> Option<Item> {
    let facts = Facts::load(home, own_id);
    for sides in facts.conflicts().into_values() {
        if sides.iter().any(|side| side.item.decision) || !config.shares(&sides[0].item.topic) {
            continue;
        }
        for machine in config.rules.winner_for(&sides[0].item.topic) {
            let winner = sides.iter().find(|side| &inbox::name_of_source(home, config, own_id, &side.from) == machine);
            if let Some(winner) = winner {
                return Some(decision(&sides, format!("rule on {}", config.name), winner.item.text.clone()));
            }
        }
    }
    None
}

fn decision(sides: &[&Entry], by: String, text: Option<String>) -> Item {
    Item {
        stated_at: clock::now_utc(),
        by,
        topic: sides[0].item.topic.clone(),
        kind: Kind::Fact,
        key: sides[0].item.key.clone(),
        replaces: sides.iter().map(|side| side.reference()).collect(),
        in_reply_to: None,
        decision: true,
        text,
    }
}
