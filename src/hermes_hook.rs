use std::io::{self, Read};

use serde_json::json;

use crate::config;
use crate::envelope::Answer;
use crate::home::Home;
use crate::inbox;
use crate::moment::{self, Moment};

pub fn run(home: &Home, agent: &str, moment: Moment) -> io::Result<()> {
    io::stdin().read_to_end(&mut Vec::new())?;
    let _turn = inbox::take_turn(home, agent)?;
    let configured = config::load(home)?.agents.contains_key(agent);
    let due = if configured { moment::due(home, agent, "", Answer::Command, moment)? } else { None };
    let Some(batch) = due else {
        println!("{}", json!({}));
        return Ok(());
    };
    println!("{}", json!({ "context": batch.text }));
    inbox::mark_delivered(home, agent, "", &batch.entries, "hermes-hook")
}
