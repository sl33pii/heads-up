use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::home::{self, Home};

const FORGOTTEN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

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
