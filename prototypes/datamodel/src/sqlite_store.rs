use crate::item::{Entry, Item};
use crate::store::{LogStore, Result, OWNER};
use rusqlite::Connection;
use std::path::Path;

pub struct SqliteStore {
    conn: Connection,
    last: u64,
}

impl LogStore for SqliteStore {
    fn open(path: &Path) -> Result<SqliteStore> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS log (seq INTEGER PRIMARY KEY, item TEXT NOT NULL)",
            [],
        )?;
        let last: u64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM log", [], |row| row.get(0))?;
        Ok(SqliteStore { conn, last })
    }

    fn append(&mut self, item: &Item) -> Result<u64> {
        let text = serde_json::to_string(item)?;
        self.conn
            .prepare_cached("INSERT INTO log (item) VALUES (?1)")?
            .execute([text])?;
        self.last = self.conn.last_insert_rowid() as u64;
        Ok(self.last)
    }

    fn read_after(&mut self, seq: u64) -> Result<Vec<Entry>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT seq, item FROM log WHERE seq > ?1 ORDER BY seq")?;
        let rows = statement.query_map([seq], |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?)))?;
        let mut entries = Vec::new();
        for row in rows {
            let (seq, text) = row?;
            entries.push(Entry { from: OWNER.to_string(), seq, item: serde_json::from_str(&text)? });
        }
        Ok(entries)
    }

    fn last_seq(&self) -> u64 {
        self.last
    }

    fn check(&mut self) -> Result<()> {
        let answer: String = self.conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if answer == "ok" { Ok(()) } else { Err(answer.into()) }
    }

    fn repaired_bytes(&self) -> u64 {
        0
    }
}
