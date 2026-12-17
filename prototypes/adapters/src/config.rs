use serde_json::Value;

pub struct Agent {
    pub name: String,
    pub topics: Vec<String>,
    pub peers: Vec<String>,
    pub command: Vec<String>,
    pub max_bytes: usize,
    pub timeout_secs: u64,
}

impl Agent {
    pub fn wants(&self, peer: &str, topic: &str) -> bool {
        matches(&self.peers, peer) && matches(&self.topics, topic)
    }
}

fn matches(allowed: &[String], value: &str) -> bool {
    allowed.iter().any(|a| a == "*" || a == value)
}

pub fn load(path: &str) -> Result<Vec<Agent>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let config: Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let agents = config["agents"].as_array().ok_or("config has no \"agents\" list")?;
    let agents: Vec<Agent> = agents.iter().map(agent).collect::<Result<_, _>>()?;
    for (i, a) in agents.iter().enumerate() {
        if agents[..i].iter().any(|b| b.name == a.name) {
            return Err(format!("agent name {:?} appears twice", a.name));
        }
    }
    Ok(agents)
}

fn agent(value: &Value) -> Result<Agent, String> {
    let name = value["name"].as_str().ok_or("an agent has no \"name\"")?.to_string();
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("agent name {name:?} cannot be used as a folder name"));
    }
    let command = strings(value, "command", &name)?;
    if command.is_empty() {
        return Err(format!("agent {name}: \"command\" is empty"));
    }
    Ok(Agent {
        topics: strings(value, "topics", &name)?,
        peers: strings(value, "peers", &name)?,
        command,
        max_bytes: value["max_bytes"].as_u64().ok_or(format!("agent {name}: \"max_bytes\" is missing"))? as usize,
        timeout_secs: value["timeout_secs"].as_u64().unwrap_or(120),
        name,
    })
}

fn strings(value: &Value, key: &str, name: &str) -> Result<Vec<String>, String> {
    let list = value[key].as_array().ok_or(format!("agent {name}: \"{key}\" is missing"))?;
    list.iter()
        .map(|v| v.as_str().map(String::from).ok_or(format!("agent {name}: \"{key}\" holds a non-string")))
        .collect()
}
