use crate::item::{Entry, Item};
use crate::store::{LogStore, Result, OWNER};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub struct JsonlStore {
    file: File,
    starts: Vec<u64>,
    end: u64,
    repaired_bytes: u64,
}

impl LogStore for JsonlStore {
    fn open(path: &Path) -> Result<JsonlStore> {
        let is_new = !path.exists();
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path)?;
        if is_new {
            File::open(path.parent().unwrap())?.sync_all()?;
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let mut starts = Vec::new();
        let mut end = 0usize;
        while let Some(newline) = bytes[end..].iter().position(|b| *b == b'\n') {
            let line = &bytes[end..end + newline];
            let entry: Entry = serde_json::from_slice(line)
                .map_err(|e| format!("line {} is damaged in the middle of the file: {e}", starts.len() + 1))?;
            if entry.seq != starts.len() as u64 + 1 {
                return Err(format!("line {} has seq {}", starts.len() + 1, entry.seq).into());
            }
            starts.push(end as u64);
            end += newline + 1;
        }
        let repaired_bytes = (bytes.len() - end) as u64;
        if repaired_bytes > 0 {
            file.set_len(end as u64)?;
            file.sync_all()?;
        }
        Ok(JsonlStore { file, starts, end: end as u64, repaired_bytes })
    }

    fn append(&mut self, item: &Item) -> Result<u64> {
        let seq = self.last_seq() + 1;
        let mut line = serde_json::to_vec(&Entry { from: OWNER.to_string(), seq, item: item.clone() })?;
        line.push(b'\n');
        self.file.write_all(&line)?;
        self.file.sync_data()?;
        self.starts.push(self.end);
        self.end += line.len() as u64;
        Ok(seq)
    }

    fn read_after(&mut self, seq: u64) -> Result<Vec<Entry>> {
        let Some(start) = self.starts.get(seq as usize) else {
            return Ok(Vec::new());
        };
        self.file.seek(SeekFrom::Start(*start))?;
        let mut bytes = vec![0; (self.end - start) as usize];
        self.file.read_exact(&mut bytes)?;
        bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| Ok(serde_json::from_slice(line)?))
            .collect()
    }

    fn last_seq(&self) -> u64 {
        self.starts.len() as u64
    }

    fn check(&mut self) -> Result<()> {
        Ok(())
    }

    fn repaired_bytes(&self) -> u64 {
        self.repaired_bytes
    }
}
