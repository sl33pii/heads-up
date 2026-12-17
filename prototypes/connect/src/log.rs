use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::channel::MAX_MESSAGE;

const ENVELOPE_ROOM: usize = 64;

pub fn own_log(home: &Path) -> PathBuf {
    home.join("log.jsonl")
}

pub fn copy_of(home: &Path, peer: &str) -> PathBuf {
    home.join("peers").join(format!("{peer}.jsonl"))
}

pub fn publish(home: &Path, id: &str, item: Value) -> io::Result<u64> {
    let path = own_log(home);
    let mut file = OpenOptions::new().create(true).read(true).append(true).open(&path)?;
    file.lock()?;
    cut_unfinished_line(&path)?;
    let seq = last_seq(&path) + 1;
    let line = json!({"from": id, "seq": seq, "item": item}).to_string();
    if line.len() + ENVELOPE_ROOM > MAX_MESSAGE {
        return Err(io::Error::other("the item is too large"));
    }
    file.write_all(format!("{line}\n").as_bytes())?;
    file.sync_data()?;
    Ok(seq)
}

pub fn append(path: &Path, entry: &Value) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(format!("{entry}\n").as_bytes())?;
    file.sync_data()
}

pub fn entries(path: &Path) -> Vec<Value> {
    let text = fs::read(path).unwrap_or_default();
    parse(&text[..complete_length(&text)])
}

pub fn last_seq(path: &Path) -> u64 {
    entries(path).last().map_or(0, |entry| entry["seq"].as_u64().unwrap_or(0))
}

pub fn cut_unfinished_line(path: &Path) -> io::Result<()> {
    let Ok(text) = fs::read(path) else { return Ok(()) };
    OpenOptions::new().write(true).open(path)?.set_len(complete_length(&text) as u64)
}

pub struct Tail {
    path: PathBuf,
    offset: u64,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Tail { path, offset: 0 }
    }

    pub fn next(&mut self) -> Vec<Value> {
        let Ok(mut file) = File::open(&self.path) else { return Vec::new() };
        let mut text = Vec::new();
        if file.seek(SeekFrom::Start(self.offset)).and_then(|_| file.read_to_end(&mut text)).is_err() {
            return Vec::new();
        }
        let end = complete_length(&text);
        self.offset += end as u64;
        parse(&text[..end])
    }
}

fn complete_length(text: &[u8]) -> usize {
    text.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1)
}

fn parse(text: &[u8]) -> Vec<Value> {
    text.split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).expect("a log line is not JSON"))
        .collect()
}
