use crate::item::{Entry, Item};
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub trait LogStore: Sized {
    fn open(path: &Path) -> Result<Self>;
    fn append(&mut self, item: &Item) -> Result<u64>;
    fn read_after(&mut self, seq: u64) -> Result<Vec<Entry>>;
    fn last_seq(&self) -> u64;
    fn check(&mut self) -> Result<()>;
    fn repaired_bytes(&self) -> u64;
}

pub const OWNER: &str = "laptop";

pub fn payload(seq: u64) -> Item {
    Item::set(
        OWNER,
        600 + (seq % 600) as u32,
        &format!("model-server/key{}", seq % 20),
        &format!("laptop now sends temperature 0.{} to the model server (change {seq})", seq % 10),
    )
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/scratch").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn verify_log(entries: &[Entry]) -> std::result::Result<(), String> {
    for (i, entry) in entries.iter().enumerate() {
        let seq = i as u64 + 1;
        if entry.seq != seq {
            return Err(format!("gap or reorder: expected seq {seq}, got {}", entry.seq));
        }
        if entry.item != payload(seq) {
            return Err(format!("seq {seq} has the wrong content"));
        }
    }
    Ok(())
}
