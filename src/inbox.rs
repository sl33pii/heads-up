use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::config::{self, Config};
use crate::facts::Facts;
use crate::home::Home;
use crate::item::{self, Entry};
use crate::log;
use crate::peers;

const CATCH_UP_LIMIT: Duration = Duration::from_secs(30);
const PEER_GRACE: Duration = Duration::from_secs(2);

pub struct Pending {
    pub entry: Entry,
    pub line: String,
}

struct Source {
    id: String,
    name: String,
    log: PathBuf,
}

pub fn pending(home: &Home, config: &Config, own_id: &str, agent_name: &str, reader: &str) -> io::Result<Vec<Pending>> {
    let agent = config::agent(config, agent_name)?;
    let own_voice = format!("{agent_name} on {}", config.name);
    if held(home) {
        return Ok(Vec::new());
    }
    let facts = Facts::load(home, own_id);
    let mut found = Vec::new();
    for source in sources(home, config, own_id) {
        if !agent.wants_machine(&source.name) {
            continue;
        }
        let after = bookmark(&home.bookmark(agent_name, reader, &source.id));
        for line in log::lines(&source.log) {
            let Ok(entry) = item::parse_entry(&line) else { continue };
            let said_by_this_agent = source.id == own_id && entry.item.by == own_voice;
            let wanted = entry.seq > after && entry.from == source.id && agent.wants_topic(&entry.item.topic) && !said_by_this_agent;
            if wanted && !facts.is_replaced(&entry) {
                found.push(Pending { entry, line });
            }
        }
    }
    Ok(found)
}

pub fn take_turn(home: &Home, agent: &str) -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(home.delivering(agent))?;
    file.lock()?;
    Ok(file)
}

pub fn mark_delivered(home: &Home, agent_name: &str, reader: &str, entries: &[Entry], method: &str) -> io::Result<()> {
    let mut newest: BTreeMap<&str, u64> = BTreeMap::new();
    for entry in entries {
        let seq = newest.entry(&entry.from).or_insert(0);
        *seq = (*seq).max(entry.seq);
    }
    for (source, seq) in newest {
        if !reader.is_empty() {
            save_bookmark(&home.bookmark(agent_name, reader, source), seq)?;
        }
        let agent_bookmark = home.bookmark(agent_name, "", source);
        save_bookmark(&agent_bookmark, seq.max(bookmark(&agent_bookmark)))?;
    }
    let mut record = OpenOptions::new().create(true).append(true).open(home.deliveries())?;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    for entry in entries {
        let mut line = json!({"ms": ms, "agent": agent_name, "method": method, "from": entry.from, "seq": entry.seq});
        if !reader.is_empty() {
            line["session"] = json!(reader);
        }
        writeln!(record, "{line}")?;
    }
    Ok(())
}

fn save_bookmark(path: &Path, seq: u64) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let unfinished = path.with_extension("new");
    fs::write(&unfinished, seq.to_string())?;
    fs::rename(unfinished, path)
}

pub fn name_of_source(home: &Home, config: &Config, own_id: &str, id: &str) -> String {
    if id == own_id { config.name.clone() } else { peers::name_of(home, id) }
}

fn sources(home: &Home, config: &Config, own_id: &str) -> Vec<Source> {
    let own = Source { id: own_id.to_string(), name: config.name.clone(), log: home.own_log() };
    let paired = peers::approved(home).into_iter().map(|peer| Source { log: home.copy_of(&peer.id), id: peer.id, name: peer.name });
    std::iter::once(own).chain(paired).collect()
}

pub fn held(home: &Home) -> bool {
    if younger_than(&home.peers_awaited(), PEER_GRACE) {
        return true;
    }
    let Ok(markers) = fs::read_dir(home.catching_up_folder()) else { return false };
    markers.flatten().any(|marker| younger_than(&marker.path(), CATCH_UP_LIMIT))
}

pub fn still_receiving(home: &Home) -> bool {
    held(home) || fs::read_dir(home.catching_up_folder()).is_ok_and(|markers| markers.count() > 0)
}

fn younger_than(marker: &Path, limit: Duration) -> bool {
    let age = fs::metadata(marker).and_then(|meta| meta.modified()).ok().and_then(|modified| modified.elapsed().ok());
    age.is_some_and(|age| age < limit)
}

fn bookmark(path: &Path) -> u64 {
    fs::read_to_string(path).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}
