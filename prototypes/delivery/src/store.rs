use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub struct Item {
    pub seq: u64,
    pub published_ms: u64,
    pub text: String,
}

pub struct Store {
    dir: PathBuf,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

impl Store {
    pub fn new(dir: &str) -> Store {
        Store { dir: PathBuf::from(dir) }
    }

    pub fn publish(&self, text: &str) -> io::Result<u64> {
        fs::create_dir_all(&self.dir)?;
        let mut log = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(self.dir.join("log.jsonl"))?;
        log.lock()?;
        let mut content = String::new();
        log.read_to_string(&mut content)?;
        let seq = parse_items(&content).last().map_or(1, |item| item.seq + 1);
        let line = json!({ "seq": seq, "published_ms": now_ms(), "text": text });
        log.write_all(format!("{line}\n").as_bytes())?;
        Ok(seq)
    }

    pub fn pending(&self, consumer: &str) -> io::Result<Vec<Item>> {
        let after = self.bookmark(consumer);
        let content = match fs::read_to_string(self.dir.join("log.jsonl")) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        Ok(parse_items(&content).into_iter().filter(|item| item.seq > after).collect())
    }

    pub fn deliver(&self, consumer: &str, items: &[Item], via: &str) -> io::Result<()> {
        let Some(last) = items.last() else { return Ok(()) };
        let bookmarks = self.dir.join("bookmarks");
        fs::create_dir_all(&bookmarks)?;
        let temp = bookmarks.join(format!(".{consumer}.{}.tmp", std::process::id()));
        fs::write(&temp, last.seq.to_string())?;
        fs::rename(&temp, bookmarks.join(consumer))?;

        let delivered_ms = now_ms();
        let lines: String = items
            .iter()
            .map(|item| {
                let line = json!({
                    "consumer": consumer,
                    "seq": item.seq,
                    "via": via,
                    "delivered_ms": delivered_ms,
                });
                format!("{line}\n")
            })
            .collect();
        let mut deliveries = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.dir.join("deliveries.jsonl"))?;
        deliveries.write_all(lines.as_bytes())
    }

    fn bookmark(&self, consumer: &str) -> u64 {
        fs::read_to_string(self.dir.join("bookmarks").join(consumer))
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    }
}

fn parse_items(content: &str) -> Vec<Item> {
    let complete = content.rfind('\n').map_or("", |end| &content[..end]);
    complete
        .lines()
        .filter_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            Some(Item {
                seq: value["seq"].as_u64()?,
                published_ms: value["published_ms"].as_u64()?,
                text: value["text"].as_str()?.to_string(),
            })
        })
        .collect()
}

