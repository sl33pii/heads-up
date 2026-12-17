use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub struct Entry {
    pub seq: u64,
    pub topic: String,
    pub line: Vec<u8>,
}

pub fn files(home: &Path) -> Vec<(String, PathBuf)> {
    let Ok(dir) = fs::read_dir(home.join("peers")) else { return vec![] };
    let mut found: Vec<(String, PathBuf)> = dir
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            Some((name.strip_suffix(".jsonl")?.to_string(), e.path()))
        })
        .collect();
    found.sort();
    found
}

pub fn after(path: &Path, bookmark: u64) -> Vec<Entry> {
    let Ok(bytes) = fs::read(path) else { return vec![] };
    let finished = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    bytes[..finished]
        .split_inclusive(|&b| b == b'\n')
        .filter_map(|line| {
            let entry: Value = serde_json::from_slice(line).ok()?;
            let seq = entry["seq"].as_u64().filter(|&seq| seq > bookmark)?;
            let topic = entry["item"]["topic"].as_str().unwrap_or("").to_string();
            Some(Entry { seq, topic, line: line.to_vec() })
        })
        .collect()
}
