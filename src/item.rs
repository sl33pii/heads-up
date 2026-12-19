use std::fmt;

use serde::{Deserialize, Serialize};

pub const MAX_ENTRY_BYTES: usize = 16 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fact,
    Request,
    Reply,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Ref {
    pub from: String,
    pub seq: u64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decision: bool,
    pub text: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Entry {
    pub from: String,
    pub seq: u64,
    pub item: Item,
}

impl Entry {
    pub fn reference(&self) -> Ref {
        Ref { from: self.from.clone(), seq: self.seq }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let device: String = self.from.chars().take(8).collect();
        write!(f, "{device}:{}", self.seq)
    }
}

pub fn parse_entry(line: &str) -> Result<Entry, String> {
    if line.len() > MAX_ENTRY_BYTES {
        return Err(format!("an entry is {} bytes, more than the limit of {MAX_ENTRY_BYTES}", line.len()));
    }
    serde_json::from_str(line).map_err(|error| format!("not an entry: {error}"))
}
