use std::fs;
use std::io;

use serde_json::{Value, json};

use crate::config;
use crate::home::Home;

pub fn share(home: &Home, topic: &str) -> io::Result<()> {
    edit(home, topic, |topics| {
        if !topics.iter().any(|shared| shared == topic) {
            topics.push(json!(topic));
        }
    })
}

pub fn unshare(home: &Home, topic: &str) -> io::Result<()> {
    if topic != "*" && config::load(home)?.shared_topics.iter().any(|shared| shared == "*") {
        return Err(io::Error::other(format!("this machine still shares every topic, {topic} included: unshare \"*\" first, then share the topics you want")));
    }
    edit(home, topic, |topics| topics.retain(|shared| shared != topic))
}

fn edit(home: &Home, topic: &str, change: impl FnOnce(&mut Vec<Value>)) -> io::Result<()> {
    if topic.is_empty() || topic.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(io::Error::other(format!("a topic is one word: {topic:?}")));
    }
    let path = home.config();
    let text = fs::read_to_string(&path).map_err(|error| io::Error::other(format!("cannot read {}: {error}; run `heads-up init` first", path.display())))?;
    let not_valid = |why: &str| io::Error::other(format!("{} is not valid: {why}", path.display()));
    let mut config: Value = serde_json::from_str(&text).map_err(|error| not_valid(&error.to_string()))?;
    let fields = config.as_object_mut().ok_or_else(|| not_valid("not a JSON object"))?;
    let topics = fields.entry("shared_topics").or_insert_with(|| json!([]));
    change(topics.as_array_mut().ok_or_else(|| not_valid("shared_topics is not a list"))?);
    let unfinished = path.with_extension("json.new");
    fs::write(&unfinished, serde_json::to_string_pretty(&config)? + "\n")?;
    fs::rename(unfinished, path)
}
