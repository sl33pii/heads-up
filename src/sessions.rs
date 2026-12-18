use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::process::parent_id;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::clock;
use crate::config;
use crate::home::{self, Home};

const FORGOTTEN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub fn id_of(hook_input: &Value) -> String {
    let id = hook_input["session_id"].as_str().unwrap_or_default();
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect()
}

pub fn set_mark(path: &Path, on: bool) -> io::Result<()> {
    match (on, path.exists()) {
        (true, _) => fs::write(path, clock::now_utc()),
        (false, true) => fs::remove_file(path),
        (false, false) => Ok(()),
    }
}

pub fn marked_within(path: &Path, window: Duration) -> bool {
    let age = fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|marked| marked.elapsed().ok());
    age.is_some_and(|age| age < window)
}


pub fn reader_of(home: &Home, agent: &str, session: &str) -> io::Result<Option<String>> {
    Ok(config::load(home)?.agents.get(agent).map(|settings| settings.reader(session).to_string()))
}

pub fn note_process(home: &Home, agent: &str, session: &str) -> io::Result<()> {
    if session.is_empty() {
        return Ok(());
    }
    let parent = parent_id();
    // Claude Code may run a hook through a shell, so the process that started the MCP server can be the hook's grandparent.
    let grandparent = parent_of(parent).map_or(String::new(), |pid| format!(" {pid}"));
    fs::write(home.process(agent, session), format!("{parent}{grandparent}"))
}

pub fn of_parent(home: &Home, agent: &str) -> String {
    let parent = parent_id().to_string();
    let mut newest: Option<(SystemTime, String)> = None;
    for file in fs::read_dir(home.sessions_folder()).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let Some(session) = home::session_of_mark(agent, &name).filter(|session| home.process(agent, session) == file.path()) else { continue };
        let Ok(pids) = fs::read_to_string(file.path()) else { continue };
        let Ok(noted) = file.metadata().and_then(|meta| meta.modified()) else { continue };
        if pids.split_whitespace().any(|pid| pid == parent) && newest.as_ref().is_none_or(|(time, _)| noted > *time) {
            newest = Some((noted, session.to_string()));
        }
    }
    newest.map(|(_, session)| session).unwrap_or_default()
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

pub fn join(home: &Home, agent: &str, reader: &str) -> io::Result<()> {
    if reader.is_empty() {
        return Ok(());
    }
    let bookmarks = home.bookmarks(agent, reader);
    if bookmarks.exists() {
        return File::open(&bookmarks)?.set_modified(SystemTime::now());
    }
    let unfinished = bookmarks.with_extension("new");
    remove(&unfinished)?;
    fs::create_dir_all(&unfinished)?;
    for file in fs::read_dir(home.bookmarks(agent, "")).into_iter().flatten().flatten() {
        if file.file_type()?.is_file() && file.path().extension().is_none() {
            fs::copy(file.path(), unfinished.join(file.file_name()))?;
        }
    }
    fs::rename(unfinished, bookmarks)
}

pub fn forget_old(home: &Home, agent: &str) -> io::Result<()> {
    let mut files: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for file in fs::read_dir(home.sessions_folder())?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if let Some(session) = home::session_of_mark(agent, &name) {
            files.entry(session.to_string()).or_default().push(file.path());
        }
    }
    for folder in fs::read_dir(home.session_bookmarks_folder(agent)).into_iter().flatten().flatten() {
        files.entry(folder.file_name().to_string_lossy().into_owned()).or_default().push(folder.path());
    }
    for paths in files.values().filter(|paths| paths.iter().all(|path| untouched(path))) {
        for path in paths {
            remove(path)?;
        }
    }
    Ok(())
}

fn untouched(path: &Path) -> bool {
    let age = fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|modified| modified.elapsed().ok());
    age.is_some_and(|age| age > FORGOTTEN_AFTER)
}

fn remove(path: &Path) -> io::Result<()> {
    let removed = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
