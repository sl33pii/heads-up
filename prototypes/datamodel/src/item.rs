use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ref {
    pub from: String,
    pub seq: u64,
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}#{}", self.from, self.seq)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fact,
    Request,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub stated_at: String,
    pub by: String,
    pub topic: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub replaces: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_reply_to: Option<Ref>,
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub decision: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub from: String,
    pub seq: u64,
    pub item: Item,
}

pub fn at(minute: u32) -> String {
    format!("2026-01-05T{:02}:{:02}:00Z", minute / 60, minute % 60)
}

impl Entry {
    pub fn id(&self) -> Ref {
        Ref { from: self.from.clone(), seq: self.seq }
    }
}

impl Item {
    fn new(machine: &str, minute: u32, kind: Kind, text: Option<&str>) -> Item {
        Item {
            stated_at: at(minute),
            by: format!("agent on {machine}"),
            topic: "model-server".to_string(),
            kind,
            key: None,
            replaces: Vec::new(),
            in_reply_to: None,
            text: text.map(str::to_string),
            decision: false,
        }
    }

    pub fn in_topic(mut self, topic: &str) -> Item {
        self.topic = topic.to_string();
        self
    }

    pub fn set(machine: &str, minute: u32, key: &str, text: &str) -> Item {
        let mut item = Item::new(machine, minute, Kind::Fact, Some(text));
        item.key = Some(key.to_string());
        item
    }

    pub fn retract(machine: &str, minute: u32, key: &str) -> Item {
        let mut item = Item::new(machine, minute, Kind::Fact, None);
        item.key = Some(key.to_string());
        item
    }

    pub fn request(machine: &str, minute: u32, text: &str) -> Item {
        Item::new(machine, minute, Kind::Request, Some(text))
    }

    pub fn reply(machine: &str, minute: u32, to: Ref, text: &str) -> Item {
        let mut item = Item::new(machine, minute, Kind::Reply, Some(text));
        item.in_reply_to = Some(to);
        item
    }
}
