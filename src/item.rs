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
        write!(f, "{}:{}", &self.from[..self.from.len().min(8)], self.seq)
    }
}

pub fn parse_entry(line: &str) -> Result<Entry, String> {
    if line.len() > MAX_ENTRY_BYTES {
        return Err(format!("an entry is {} bytes, more than the limit of {MAX_ENTRY_BYTES}", line.len()));
    }
    serde_json::from_str(line).map_err(|error| format!("not an entry: {error}"))
}

pub fn looks_like_a_secret(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("-----begin") && lower.contains("private key") {
        return Some("a private key");
    }
    for marker in ["password=", "password:", "passwd=", "api_key=", "apikey=", "secret_key=", "token=", "authorization: bearer"] {
        if lower.contains(marker) {
            return Some("a credential assignment");
        }
    }
    let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    for word in words {
        let looks_like_key = [("AKIA", 16), ("ghp_", 30), ("github_pat_", 30), ("xoxb-", 20), ("xoxp-", 20), ("sk-", 20)]
            .iter()
            .any(|(prefix, rest)| word.starts_with(prefix) && word.len() >= prefix.len() + rest);
        if looks_like_key {
            return Some("an access key");
        }
    }
    None
}
