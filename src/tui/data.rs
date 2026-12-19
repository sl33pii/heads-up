use std::fs::OpenOptions;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::config;
use crate::facts::Facts;
use crate::home::Home;
use crate::identity;
use crate::inbox;
use crate::item::Entry;
use crate::log;
use crate::peers;

const MAX_ITEMS: usize = 200;

pub struct Snapshot {
    pub own_id: String,
    pub own_name: String,
    pub node: NodeState,
    pub machines: Vec<Machine>,
    pub unpaired: Vec<Unpaired>,
    pub items: Vec<ItemRow>,
    pub conflicts: Vec<Conflict>,
    pub shared_topics: Vec<String>,
    pub agents: Vec<AgentRow>,
}

pub struct NodeState {
    pub running: bool,
    pub pid: Option<u64>,
    pub listening: Option<String>,
}

pub struct Machine {
    pub id: String,
    pub name: String,
    pub state: String,
    pub addr: String,
    pub since_ms: Option<u64>,
    pub detail: String,
    pub catching_up: bool,
    pub blocked: bool,
    pub full: bool,
}

pub struct Unpaired {
    pub id: String,
    pub addr: String,
    pub state: String,
    pub since_ms: Option<u64>,
}

pub struct ItemRow {
    pub entry: Entry,
    pub machine: String,
    pub replaced: bool,
}

pub struct Conflict {
    pub key: String,
    pub topic: String,
    pub sides: Vec<Side>,
}

pub struct Side {
    pub reference: String,
    pub machine: String,
    pub by: String,
    pub stated_at: String,
    pub text: Option<String>,
}

pub struct AgentRow {
    pub name: String,
    pub allowed_paths: Vec<String>,
    pub allowed_commands: Vec<String>,
    pub waiting: usize,
}

pub fn load(home: &Home) -> io::Result<Snapshot> {
    let own_id = identity::load_or_create(&home.identity()).id;
    let config = config::load(home)?;
    let facts = Facts::load(home, &own_id);
    let status: Value = std::fs::read_to_string(home.status()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
    let node = node_state(home, &status);
    let devices = status["devices"].as_object().cloned().unwrap_or_default();
    let device_field = |id: &str, field: &str| devices.get(id).map(|device| device[field].clone()).unwrap_or(Value::Null);
    let text_of = |value: Value| value.as_str().unwrap_or_default().to_string();

    let paired = peers::approved(home);
    let machines = paired
        .iter()
        .map(|peer| Machine {
            id: peer.id.clone(),
            name: peer.name.clone(),
            state: match device_field(&peer.id, "state") {
                Value::Null => "never seen".to_string(),
                state => text_of(state),
            },
            addr: text_of(device_field(&peer.id, "addr")),
            since_ms: device_field(&peer.id, "since_ms").as_u64(),
            detail: text_of(device_field(&peer.id, "detail")),
            catching_up: home.catching_up(&peer.id).exists(),
            blocked: peers::is_blocked(home, &peer.id),
            full: peers::is_full(home, &peer.id),
        })
        .collect();
    let unpaired = devices
        .keys()
        .filter(|id| **id != own_id && !paired.iter().any(|peer| &peer.id == *id))
        .map(|id| Unpaired {
            id: id.clone(),
            addr: text_of(device_field(id, "addr")),
            state: text_of(device_field(id, "state")),
            since_ms: device_field(id, "since_ms").as_u64(),
        })
        .collect();

    let mut all: Vec<Entry> = log::entries(&home.own_log()).into_iter().filter(|entry| entry.from == own_id).collect();
    for peer in &paired {
        all.extend(log::entries(&home.copy_of(&peer.id)).into_iter().filter(|entry| entry.from == peer.id));
    }
    all.sort_by(|a, b| (&b.item.stated_at, b.seq).cmp(&(&a.item.stated_at, a.seq)));
    all.truncate(MAX_ITEMS);
    let name_of = |id: &str| if id == own_id { config.name.clone() } else { peers::name_of(home, id) };
    let items = all
        .into_iter()
        .map(|entry| ItemRow { machine: name_of(&entry.from), replaced: facts.is_replaced(&entry), entry })
        .collect();

    let conflicts = facts
        .conflicts()
        .into_iter()
        .map(|(key, sides)| Conflict {
            topic: sides[0].item.topic.clone(),
            sides: sides
                .into_iter()
                .map(|side| Side {
                    reference: side.reference().to_string(),
                    machine: name_of(&side.from),
                    by: side.item.by.clone(),
                    stated_at: side.item.stated_at.clone(),
                    text: side.item.text.clone(),
                })
                .collect(),
            key,
        })
        .collect();

    let agents = config
        .agents
        .iter()
        .map(|(name, agent)| AgentRow {
            name: name.clone(),
            allowed_paths: agent.allowed_paths.clone(),
            allowed_commands: agent.allowed_commands.iter().map(|command| command.join(" ")).collect(),
            waiting: inbox::pending(home, &config, &own_id, name, "").map_or(0, |found| found.len()),
        })
        .collect();

    Ok(Snapshot { own_id, own_name: config.name, node, machines, unpaired, items, conflicts, shared_topics: config.shared_topics, agents })
}

fn node_state(home: &Home, status: &Value) -> NodeState {
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(home.node_lock());
    let running = match lock {
        Ok(file) => matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)),
        Err(_) => false,
    };
    NodeState {
        running,
        pid: status["node"]["pid"].as_u64(),
        listening: status["node"]["listening"].as_str().map(str::to_string),
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

pub fn span(since_ms: u64, now_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(since_ms) / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}
