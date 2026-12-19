use std::collections::BTreeMap;
use std::fs;
use std::io;

use serde::{Deserialize, Serialize};

use crate::home::Home;

#[derive(Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    #[serde(default)]
    pub shared_topics: Vec<String>,
    #[serde(default)]
    pub agents: BTreeMap<String, Agent>,
    #[serde(default, skip_serializing_if = "Rules::is_empty")]
    pub rules: Rules,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_peer_log_bytes: Option<u64>,
}

pub const DEFAULT_MAX_PEER_LOG_BYTES: u64 = 64 * 1024 * 1024;

impl Config {
    pub fn shares(&self, topic: &str) -> bool {
        self.shared_topics.iter().any(|shared| shared == "*" || shared == topic)
    }

    pub fn peer_log_limit(&self) -> u64 {
        self.max_peer_log_bytes.unwrap_or(DEFAULT_MAX_PEER_LOG_BYTES)
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Rules {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub topics: BTreeMap<String, String>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.default.is_none() && self.topics.is_empty()
    }

    pub fn winner_for(&self, topic: &str) -> Vec<&String> {
        self.topics.get(topic).into_iter().chain(self.default.as_ref()).collect()
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Agent {
    #[serde(default = "everything")]
    pub topics: Vec<String>,
    #[serde(default = "everything")]
    pub machines: Vec<String>,
    #[serde(default = "default_max_chars")]
    pub max_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_min_wake_gap_secs")]
    pub min_wake_gap_secs: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_commands: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_paths: Vec<String>,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub form: Form,
    #[serde(default)]
    pub sessions: Sessions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    #[default]
    Now,
    NextTurn,
    SessionStart,
    OnRequest,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Form {
    #[default]
    Full,
    Short,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Sessions {
    #[default]
    Each,
    One,
}

fn everything() -> Vec<String> {
    vec!["*".to_string()]
}

fn default_max_chars() -> usize {
    4000
}

fn default_timeout_secs() -> u64 {
    600
}

fn default_min_wake_gap_secs() -> u64 {
    10
}

impl Agent {
    pub fn wants_topic(&self, topic: &str) -> bool {
        self.topics.iter().any(|wanted| wanted == "*" || wanted == topic)
    }

    pub fn wants_machine(&self, name: &str) -> bool {
        self.machines.iter().any(|wanted| wanted == "*" || wanted == name)
    }

    pub fn reader<'a>(&self, session: &'a str) -> &'a str {
        match self.sessions {
            Sessions::Each => session,
            Sessions::One => "",
        }
    }
}

pub fn load(home: &Home) -> io::Result<Config> {
    let text = fs::read_to_string(home.config())
        .map_err(|error| io::Error::other(format!("cannot read {}: {error}; run `heads-up init` first", home.config().display())))?;
    serde_json::from_str(&text).map_err(|error| io::Error::other(format!("{} is not valid: {error}", home.config().display())))
}

pub fn create(home: &Home, name: &str) -> io::Result<()> {
    if home.config().exists() {
        return Ok(());
    }
    let config = Config { name: name.to_string(), shared_topics: Vec::new(), agents: BTreeMap::new(), rules: Rules::default(), max_peer_log_bytes: None };
    fs::write(home.config(), serde_json::to_string_pretty(&config)? + "\n")
}

pub fn agent<'a>(config: &'a Config, name: &str) -> io::Result<&'a Agent> {
    config.agents.get(name).ok_or_else(|| io::Error::other(format!("no agent called {name:?} in the config")))
}
