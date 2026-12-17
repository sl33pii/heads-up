use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::item::{self, Entry, Item};

pub fn publish(path: &Path, from: &str, item: Item) -> io::Result<u64> {
    let mut file = OpenOptions::new().create(true).read(true).append(true).open(path)?;
    file.lock()?;
    cut_unfinished_line(path)?;
    let seq = last_seq(path) + 1;
    let line = serde_json::to_string(&Entry { from: from.to_string(), seq, item })?;
    if line.len() > item::MAX_ENTRY_BYTES {
        return Err(io::Error::other(format!("the item is too large: {} bytes, the limit is {}", line.len(), item::MAX_ENTRY_BYTES)));
    }
    file.write_all(format!("{line}\n").as_bytes())?;
    file.sync_data()?;
    Ok(seq)
}

pub fn append_line(path: &Path, line: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(format!("{line}\n").as_bytes())?;
    file.sync_data()
}

pub fn lines(path: &Path) -> Vec<String> {
    let text = fs::read(path).unwrap_or_default();
    split_lines(&text[..complete_length(&text)])
}

pub fn entries(path: &Path) -> Vec<Entry> {
    lines(path).iter().filter_map(|line| item::parse_entry(line).ok()).collect()
}

pub fn last_seq(path: &Path) -> u64 {
    entries(path).last().map_or(0, |entry| entry.seq)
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

    pub fn next_lines(&mut self) -> Vec<String> {
        let Ok(mut file) = File::open(&self.path) else { return Vec::new() };
        let mut text = Vec::new();
        if file.seek(SeekFrom::Start(self.offset)).and_then(|_| file.read_to_end(&mut text)).is_err() {
            return Vec::new();
        }
        let end = complete_length(&text);
        self.offset += end as u64;
        split_lines(&text[..end])
    }
}

fn complete_length(text: &[u8]) -> usize {
    text.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1)
}

fn split_lines(text: &[u8]) -> Vec<String> {
    text.split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .collect()
}
