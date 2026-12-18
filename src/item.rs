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
    if lower.contains("authorization: bearer") || assigned_names(text).any(names_a_credential) {
        return Some("a credential assignment");
    }
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || "_-+/=".contains(c))) {
        let looks_like_key = [("AKIA", 16), ("ghp_", 30), ("github_pat_", 30), ("xoxb-", 20), ("xoxp-", 20), ("sk-", 20)]
            .iter()
            .any(|(prefix, rest)| word.starts_with(prefix) && word.len() >= prefix.len() + rest);
        if looks_like_key {
            return Some("an access key");
        }
        if looks_random(word) {
            return Some("a random-looking string, which may be a key or an encoded file");
        }
    }
    None
}

fn assigned_names(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices(['=', ':']).filter_map(|(at, _)| {
        if text[at..].starts_with("://") || text[at + 1..].starts_with('=') {
            return None;
        }
        let before = text[..at].trim_end_matches([' ', '"', '\'']);
        let start = before.rfind(|c: char| !(c.is_ascii_alphanumeric() || "_-.".contains(c))).map_or(0, |i| i + 1);
        Some(&before[start..])
    })
}

fn names_a_credential(name: &str) -> bool {
    let joined: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    ["secret", "password", "passwd", "token", "apikey", "accesskey", "privatekey", "credential", "credentials"]
        .iter()
        .any(|ending| joined.ends_with(ending))
}

fn looks_random(word: &str) -> bool {
    let word = word.trim_end_matches('=');
    word.len() >= 32
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
        && word.chars().any(|c| c.is_ascii_digit())
}
