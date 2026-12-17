use libp2p::identity::Keypair;
use libp2p::PeerId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub from: String,
    pub seq: u64,
    pub item: Value,
}

pub struct Home(pub PathBuf);

impl Home {
    pub fn keypair(&self) -> Keypair {
        let path = self.0.join("key");
        if let Ok(bytes) = fs::read(&path) {
            return Keypair::from_protobuf_encoding(&bytes).expect("key file is damaged");
        }
        fs::create_dir_all(&self.0).unwrap();
        let key = Keypair::generate_ed25519();
        fs::write(&path, key.to_protobuf_encoding().unwrap()).unwrap();
        key
    }

    pub fn approve(&self, id: &str) {
        id.parse::<PeerId>().expect("not a device id");
        fs::create_dir_all(&self.0).unwrap();
        if self.approved().contains(id) {
            return;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(self.0.join("approved")).unwrap();
        writeln!(file, "{id}").unwrap();
    }

    pub fn approved(&self) -> HashSet<String> {
        let text = fs::read_to_string(self.0.join("approved")).unwrap_or_default();
        text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    pub fn is_approved(&self, peer: &PeerId) -> bool {
        self.approved().contains(&peer.to_string())
    }

    pub fn publish(&self, own_id: &str, item: Value) -> u64 {
        fs::create_dir_all(&self.0).unwrap();
        let mut file = OpenOptions::new().create(true).read(true).append(true).open(self.0.join("log.jsonl")).unwrap();
        file.lock().unwrap();
        let seq = last_seq(&read_complete_lines(&mut file)) + 1;
        let entry = Entry { from: own_id.to_string(), seq, item };
        let mut line = serde_json::to_string(&entry).unwrap();
        line.push('\n');
        file.write_all(line.as_bytes()).unwrap();
        seq
    }

    pub fn own_entries_after(&self, after: u64, max_bytes: usize) -> (Vec<Entry>, bool) {
        entries_after(&self.0.join("log.jsonl"), after, max_bytes)
    }

    pub fn own_last_seq(&self) -> u64 {
        last_seq(&read_path(&self.0.join("log.jsonl")))
    }

    pub fn own_log_len(&self) -> u64 {
        fs::metadata(self.0.join("log.jsonl")).map(|m| m.len()).unwrap_or(0)
    }

    fn peer_path(&self, peer: &PeerId) -> PathBuf {
        self.0.join("peers").join(format!("{peer}.jsonl"))
    }

    // A kill during an append can leave half a line. Cut it off, so the next append starts on a line boundary.
    pub fn peer_last_seq(&self, peer: &PeerId) -> u64 {
        let path = self.peer_path(peer);
        let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) else {
            return 0;
        };
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        let whole = text.rfind('\n').map_or(0, |i| i + 1);
        if whole < text.len() {
            file.set_len(whole as u64).unwrap();
        }
        last_seq(&parse(&text[..whole]))
    }

    pub fn store_peer_entry(&self, peer: &PeerId, entry: &Entry) {
        let path = self.peer_path(peer);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
        let mut line = serde_json::to_string(entry).unwrap();
        line.push('\n');
        file.write_all(line.as_bytes()).unwrap();
        file.sync_data().unwrap();
    }
}

fn read_path(path: &Path) -> Vec<Entry> {
    let mut text = String::new();
    if let Ok(mut f) = File::open(path) {
        f.read_to_string(&mut text).unwrap();
    }
    let whole = text.rfind('\n').map_or(0, |i| i + 1);
    parse(&text[..whole])
}

fn read_complete_lines(file: &mut File) -> Vec<Entry> {
    use std::io::Seek;
    file.rewind().unwrap();
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    parse(&text)
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn last_seq(entries: &[Entry]) -> u64 {
    entries.last().map_or(0, |e| e.seq)
}

fn entries_after(path: &Path, after: u64, max_bytes: usize) -> (Vec<Entry>, bool) {
    let mut out = Vec::new();
    let mut bytes = 0;
    for entry in read_path(path).into_iter().filter(|e| e.seq > after) {
        let size = serde_json::to_string(&entry).unwrap().len();
        if !out.is_empty() && bytes + size > max_bytes {
            return (out, true);
        }
        bytes += size;
        out.push(entry);
    }
    (out, false)
}
