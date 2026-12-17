use crate::item::{at, Entry, Item, Kind, Ref};
use crate::model::{FactLine, Model};
use std::collections::{BTreeMap, BTreeSet};

pub struct LogNode {
    name: String,
    logs: BTreeMap<String, Vec<Entry>>,
    waiting: BTreeMap<(String, u64), Entry>,
    standing: Standing,
}

#[derive(Clone, Default)]
pub struct Standing {
    default_winner: Option<String>,
    topic_winners: BTreeMap<String, String>,
}

impl Standing {
    pub fn outranks_all(machine: &str) -> Standing {
        Standing { default_winner: Some(machine.to_string()), topic_winners: BTreeMap::new() }
    }

    pub fn for_topic(mut self, topic: &str, machine: &str) -> Standing {
        self.topic_winners.insert(topic.to_string(), machine.to_string());
        self
    }
}

#[derive(Clone, Copy)]
pub enum Rule {
    Replaces,
    Key,
}

impl LogNode {
    pub fn new(name: &str) -> LogNode {
        LogNode {
            name: name.to_string(),
            logs: BTreeMap::new(),
            waiting: BTreeMap::new(),
            standing: Standing::default(),
        }
    }

    pub fn with_standing(mut self, standing: Standing) -> LogNode {
        self.standing = standing;
        self
    }

    pub fn own_entries(&self) -> usize {
        self.have(&self.name) as usize
    }

    pub fn pick(&mut self, minute: u32, key: &str, text: Option<&str>) -> Ref {
        let sides = self.heads_of(key);
        let template = self.entries().find(|entry| entry.id() == sides[0]).unwrap().item.clone();
        let item = Item {
            stated_at: at(minute),
            by: "owner".to_string(),
            replaces: sides,
            text: text.map(str::to_string),
            decision: true,
            ..template
        };
        self.publish(item)
    }

    fn have(&self, machine: &str) -> u64 {
        self.logs.get(machine).map_or(0, |log| log.len() as u64)
    }

    fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.logs.values().flatten()
    }

    pub fn live(&self, rule: Rule) -> Vec<&Entry> {
        let mut live = match rule {
            Rule::Replaces => self.live_by_replaces(),
            Rule::Key => self.live_by_key(),
        };
        live.sort_by_key(|entry| (entry.item.key.clone(), entry.item.stated_at.clone(), entry.from.clone()));
        live
    }

    fn heads(&self) -> Vec<&Entry> {
        let replaced: BTreeSet<&Ref> = self.entries().flat_map(|entry| &entry.item.replaces).collect();
        let mut heads: Vec<&Entry> = self
            .entries()
            .filter(|entry| entry.item.kind == Kind::Fact)
            .filter(|entry| !replaced.contains(&entry.id()))
            .collect();
        heads.sort_by_key(|entry| (entry.item.key.clone(), entry.item.stated_at.clone(), entry.from.clone()));
        heads
    }

    fn live_by_replaces(&self) -> Vec<&Entry> {
        self.heads().into_iter().filter(|entry| entry.item.text.is_some()).collect()
    }

    fn conflicts(&self) -> Vec<Vec<&Entry>> {
        let mut by_key: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for entry in self.heads() {
            if let Some(key) = entry.item.key.as_deref() {
                by_key.entry(key).or_default().push(entry);
            }
        }
        by_key.into_values().filter(|sides| sides.len() > 1).collect()
    }

    fn standing_decision(&self) -> Option<Item> {
        for sides in self.conflicts() {
            if sides.iter().any(|side| side.item.decision) {
                continue;
            }
            let topic = &sides[0].item.topic;
            let winners = [self.standing.topic_winners.get(topic), self.standing.default_winner.as_ref()];
            for machine in winners.into_iter().flatten() {
                if let Some(winner) = sides.iter().find(|side| &side.from == machine) {
                    return Some(Item {
                        stated_at: sides.iter().map(|side| side.item.stated_at.clone()).max().unwrap(),
                        by: format!("rule on {}", self.name),
                        replaces: sides.iter().map(|side| side.id()).collect(),
                        decision: true,
                        ..winner.item.clone()
                    });
                }
            }
        }
        None
    }

    fn live_by_key(&self) -> Vec<&Entry> {
        let mut newest: BTreeMap<&str, &Entry> = BTreeMap::new();
        for entry in self.entries().filter(|entry| entry.item.kind == Kind::Fact) {
            let key = entry.item.key.as_deref().unwrap_or("");
            let rank = |e: &Entry| (e.item.stated_at.clone(), e.from.clone());
            if newest.get(key).is_none_or(|best| rank(entry) > rank(best)) {
                newest.insert(key, entry);
            }
        }
        newest.into_values().filter(|entry| entry.item.text.is_some()).collect()
    }

    fn heads_of(&self, key: &str) -> Vec<Ref> {
        self.heads()
            .into_iter()
            .filter(|entry| entry.item.key.as_deref() == Some(key))
            .map(|entry| entry.id())
            .collect()
    }

    fn append(&mut self, entry: Entry) {
        self.logs.entry(entry.from.clone()).or_default().push(entry);
    }
}

fn fact_line(entry: &Entry) -> FactLine {
    FactLine {
        key: entry.item.key.clone().unwrap_or_else(|| format!("{}#{}", entry.from, entry.seq)),
        text: entry.item.text.clone().unwrap_or_else(|| "(retracted)".to_string()),
        by: entry.item.by.clone(),
        stated_at: entry.item.stated_at.clone(),
    }
}

impl Model for LogNode {
    type Packet = Entry;

    fn name(&self) -> &str {
        &self.name
    }

    fn publish(&mut self, mut item: Item) -> Ref {
        if item.kind == Kind::Fact && item.replaces.is_empty() {
            if let Some(key) = item.key.clone() {
                let heads = self.heads_of(&key);
                let own: Vec<Ref> = heads.iter().filter(|head| head.from == self.name).cloned().collect();
                item.replaces = if heads.len() > 1 { own } else { heads };
            }
        }
        let from = self.name.clone();
        let seq = self.have(&from) + 1;
        self.append(Entry { from: from.clone(), seq, item });
        Ref { from, seq }
    }

    fn packets_for(&self, peer: &LogNode) -> Vec<Entry> {
        let mut packets = Vec::new();
        for (machine, log) in &self.logs {
            packets.extend(log.iter().skip(peer.have(machine) as usize).cloned());
        }
        packets
    }

    fn receive(&mut self, entry: Entry) {
        let have = self.have(&entry.from);
        if entry.seq <= have {
            return;
        }
        if entry.seq > have + 1 {
            self.waiting.insert((entry.from.clone(), entry.seq), entry);
            return;
        }
        let from = entry.from.clone();
        self.append(entry);
        while let Some(next) = self.waiting.remove(&(from.clone(), self.have(&from) + 1)) {
            self.append(next);
        }
        while let Some(decision) = self.standing_decision() {
            self.publish(decision);
        }
    }

    fn origin(entry: &Entry) -> &str {
        &entry.from
    }

    fn facts(&self) -> Vec<FactLine> {
        let held: BTreeSet<&str> = self
            .conflicts()
            .iter()
            .filter_map(|sides| sides[0].item.key.as_deref())
            .collect();
        self.heads()
            .into_iter()
            .filter(|entry| entry.item.text.is_some() || entry.item.key.as_deref().is_some_and(|key| held.contains(key)))
            .map(fact_line)
            .collect()
    }

    fn threads(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for entry in self.entries() {
            let this = Ref { from: entry.from.clone(), seq: entry.seq };
            match (entry.item.kind, &entry.item.in_reply_to) {
                (Kind::Request, _) => {
                    let answered = self.entries().any(|e| e.item.in_reply_to.as_ref() == Some(&this));
                    lines.push(format!("request {this} {}", if answered { "answered" } else { "open" }));
                }
                (Kind::Reply, Some(to)) => {
                    let known = self
                        .logs
                        .get(&to.from)
                        .is_some_and(|log| log.get(to.seq as usize - 1).is_some_and(|e| e.item.kind == Kind::Request));
                    lines.push(format!(
                        "reply {this} -> {to} ({})",
                        if known { "request seen" } else { "request not seen yet" }
                    ));
                }
                _ => {}
            }
        }
        lines.sort();
        lines
    }

    fn waiting(&self) -> usize {
        self.waiting.len()
    }

    fn stored_bytes(&self) -> usize {
        serde_json::to_string(&self.logs).unwrap().len()
    }

    fn summary_len(&self) -> usize {
        self.logs.len()
    }
}
