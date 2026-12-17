use crate::item::{Item, Kind, Ref};
use crate::model::{FactLine, Model};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub enum Mode {
    Versions,
    LastWriteWins,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Cell {
    pub seq: u64,
    pub item: Item,
    pub saw: BTreeMap<String, u64>,
}

#[derive(Clone, Serialize)]
pub struct Packet {
    pub from: String,
    pub key: String,
    pub cell: Cell,
}

pub struct StateNode {
    name: String,
    mode: Mode,
    last_seq: u64,
    records: BTreeMap<String, BTreeMap<String, Cell>>,
}

impl StateNode {
    pub fn new(name: &str, mode: Mode) -> StateNode {
        StateNode {
            name: name.to_string(),
            mode,
            last_seq: 0,
            records: BTreeMap::new(),
        }
    }

    fn cells(&self) -> impl Iterator<Item = (&String, &String, &Cell)> {
        self.records
            .iter()
            .flat_map(|(machine, record)| record.iter().map(move |(key, cell)| (machine, key, cell)))
    }

    fn heads_of(&self, key: &str) -> Vec<(&String, &Cell)> {
        let cells: Vec<(&String, &Cell)> = self
            .cells()
            .filter(|(_, k, _)| k.as_str() == key)
            .map(|(machine, _, cell)| (machine, cell))
            .collect();
        match self.mode {
            Mode::LastWriteWins => cells
                .into_iter()
                .max_by_key(|(machine, cell)| (cell.item.stated_at.clone(), (*machine).clone()))
                .into_iter()
                .collect(),
            Mode::Versions => cells
                .iter()
                .filter(|(machine, cell)| {
                    !cells
                        .iter()
                        .any(|(_, other)| other.saw.get(*machine).is_some_and(|seen| *seen >= cell.seq))
                })
                .copied()
                .collect(),
        }
    }
}

impl Model for StateNode {
    type Packet = Packet;

    fn name(&self) -> &str {
        &self.name
    }

    fn publish(&mut self, mut item: Item) -> Ref {
        self.last_seq += 1;
        let seq = self.last_seq;
        let key = item
            .key
            .clone()
            .unwrap_or_else(|| format!("{:?}/{}/{seq}", item.kind, self.name).to_lowercase());
        item.replaces.clear();
        let mut saw: BTreeMap<String, u64> = BTreeMap::new();
        for (machine, cell) in self.heads_of(&key) {
            let entry = saw.entry(machine.clone()).or_default();
            *entry = (*entry).max(cell.seq);
            for (other, seen) in &cell.saw {
                let entry = saw.entry(other.clone()).or_default();
                *entry = (*entry).max(*seen);
            }
        }
        let cell = Cell { seq, item, saw };
        self.records.entry(self.name.clone()).or_default().insert(key, cell);
        Ref { from: self.name.clone(), seq }
    }

    fn packets_for(&self, peer: &StateNode) -> Vec<Packet> {
        self.cells()
            .filter(|(machine, key, cell)| {
                peer.records
                    .get(*machine)
                    .and_then(|record| record.get(*key))
                    .is_none_or(|theirs| theirs.seq < cell.seq)
            })
            .map(|(machine, key, cell)| Packet { from: machine.clone(), key: key.clone(), cell: cell.clone() })
            .collect()
    }

    fn receive(&mut self, packet: Packet) {
        let record = self.records.entry(packet.from).or_default();
        if record.get(&packet.key).is_none_or(|ours| ours.seq < packet.cell.seq) {
            record.insert(packet.key, packet.cell);
        }
    }

    fn origin(packet: &Packet) -> &str {
        &packet.from
    }

    fn facts(&self) -> Vec<FactLine> {
        let keys: BTreeSet<&String> = self.cells().map(|(_, key, _)| key).collect();
        let mut lines = Vec::new();
        for key in keys {
            for (_, cell) in self.heads_of(key) {
                if cell.item.kind == Kind::Fact {
                    if let Some(text) = &cell.item.text {
                        lines.push(FactLine {
                            key: key.clone(),
                            text: text.clone(),
                            by: cell.item.by.clone(),
                            stated_at: cell.item.stated_at.clone(),
                        });
                    }
                }
            }
        }
        lines.sort();
        lines
    }

    fn threads(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (machine, _, cell) in self.cells() {
            let this = Ref { from: machine.clone(), seq: cell.seq };
            match (cell.item.kind, &cell.item.in_reply_to) {
                (Kind::Request, _) => {
                    let answered = self.cells().any(|(_, _, c)| c.item.in_reply_to.as_ref() == Some(&this));
                    lines.push(format!("request {this} {}", if answered { "answered" } else { "open" }));
                }
                (Kind::Reply, Some(to)) => {
                    let known = self
                        .cells()
                        .any(|(m, _, c)| *m == to.from && c.seq == to.seq && c.item.kind == Kind::Request);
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
        0
    }

    fn stored_bytes(&self) -> usize {
        serde_json::to_string(&self.records).unwrap().len()
    }

    fn summary_len(&self) -> usize {
        self.cells().count()
    }
}
