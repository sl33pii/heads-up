use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use crate::config;
use crate::facts::Facts;
use crate::home::Home;
use crate::identity;

pub struct Peer {
    pub id: String,
    pub name: String,
}

pub fn approved(home: &Home) -> Vec<Peer> {
    fs::read_to_string(home.approved())
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let id = words.next()?.to_string();
            let name = words.next().map_or_else(|| short(&id), str::to_string);
            Some(Peer { id, name })
        })
        .collect()
}

pub fn is_approved(home: &Home, id: &str) -> bool {
    approved(home).iter().any(|peer| peer.id == id)
}

pub fn is_blocked(home: &Home, id: &str) -> bool {
    home.blocked(id).exists()
}

pub const MAX_UNAPPROVED: usize = 64;

pub fn may_remember<'a>(home: &Home, id: &str, remembered: impl Iterator<Item = &'a String>) -> bool {
    let approved = approved(home);
    let is_approved = |id: &str| approved.iter().any(|peer| peer.id == id);
    is_approved(id) || remembered.filter(|known| !is_approved(known)).count() < MAX_UNAPPROVED
}

pub fn is_full(home: &Home, id: &str) -> bool {
    let limit = config::load(home).map_or(config::DEFAULT_MAX_PEER_LOG_BYTES, |config| config.peer_log_limit());
    fs::metadata(home.copy_of(id)).is_ok_and(|copy| copy.len() >= limit)
}

pub fn block(home: &Home, id: &str, reason: &str) -> io::Result<()> {
    let path = home.blocked(id);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, format!("{reason}\n"))
}

pub fn name_of(home: &Home, id: &str) -> String {
    approved(home).into_iter().find(|peer| peer.id == id).map_or_else(|| short(id), |peer| peer.name)
}

pub fn approve(home: &Home, id: &str, name: Option<&str>) -> io::Result<()> {
    let id = id.trim().to_lowercase();
    if !identity::is_id(&id) {
        return Err(io::Error::other(format!("not a device id: {id}")));
    }
    if let Some(name) = name.filter(|name| name.is_empty() || name.contains(char::is_whitespace)) {
        return Err(io::Error::other(format!("a machine name is one word: {name:?}")));
    }
    if id == identity::load_or_create(&home.identity()).id {
        return Err(io::Error::other("that is this machine's own id: give the other machine's"));
    }
    if is_approved(home, &id) {
        return Ok(());
    }
    forget(home, &id)?;
    let mut file = OpenOptions::new().create(true).append(true).open(home.approved())?;
    writeln!(file, "{id} {}", name.unwrap_or(&short(&id)))
}

pub fn find(home: &Home, id_or_name: &str) -> io::Result<Peer> {
    let wanted = id_or_name.trim();
    let mut matching = approved(home).into_iter().filter(|peer| peer.id == wanted.to_lowercase() || peer.name == wanted);
    match (matching.next(), matching.next()) {
        (Some(peer), None) => Ok(peer),
        (None, _) => Err(io::Error::other(format!("no paired machine called {wanted:?}"))),
        (Some(_), Some(_)) => Err(io::Error::other(format!("{wanted:?} names more than one paired machine: give the whole device id"))),
    }
}

pub struct Revoked {
    pub peer: Peer,
    pub still_current: Vec<(String, String)>,
}

pub fn revoke(home: &Home, id_or_name: &str) -> io::Result<Revoked> {
    let peer = find(home, id_or_name)?;
    let own_id = identity::load_or_create(&home.identity()).id;
    let still_current = Facts::load(home, &own_id).taken_from(&own_id, &peer.id);
    let text = fs::read_to_string(home.approved())?;
    let kept: String = text.lines().filter(|line| line.split_whitespace().next() != Some(&peer.id)).map(|line| format!("{line}\n")).collect();
    let unfinished = home.approved().with_extension("new");
    fs::write(&unfinished, kept)?;
    fs::rename(unfinished, home.approved())?;
    forget(home, &peer.id)?;
    Ok(Revoked { peer, still_current })
}

fn forget(home: &Home, id: &str) -> io::Result<()> {
    if !identity::is_id(id) {
        return Ok(());
    }
    let mut files = vec![home.copy_of(id), home.catching_up(id), home.blocked(id)];
    for agent in fs::read_dir(home.bookmarks_folder()).into_iter().flatten().flatten() {
        let agent_name = agent.file_name().to_string_lossy().into_owned();
        let sessions = fs::read_dir(home.session_bookmarks_folder(&agent_name)).into_iter().flatten().flatten();
        for bookmarks in std::iter::once(agent.path()).chain(sessions.map(|session| session.path())) {
            files.extend([bookmarks.join(id), bookmarks.join(format!("{id}.new"))]);
        }
    }
    for file in files {
        match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn short(id: &str) -> String {
    id[..id.len().min(8)].to_string()
}
