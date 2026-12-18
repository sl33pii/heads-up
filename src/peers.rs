use std::fs::{self, OpenOptions};
use std::io::{self, Write};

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
    if is_approved(home, &id) {
        return Ok(());
    }
    forget(home, &id)?;
    let mut file = OpenOptions::new().create(true).append(true).open(home.approved())?;
    writeln!(file, "{id} {}", name.unwrap_or(&short(&id)))
}

pub fn revoke(home: &Home, id_or_name: &str) -> io::Result<Peer> {
    let wanted = id_or_name.trim();
    let mut matching = approved(home).into_iter().filter(|peer| peer.id == wanted.to_lowercase() || peer.name == wanted);
    let peer = match (matching.next(), matching.next()) {
        (Some(peer), None) => peer,
        (None, _) => return Err(io::Error::other(format!("no paired machine called {wanted:?}"))),
        (Some(_), Some(_)) => return Err(io::Error::other(format!("{wanted:?} names more than one paired machine: give the whole device id"))),
    };
    let text = fs::read_to_string(home.approved())?;
    let kept: String = text.lines().filter(|line| line.split_whitespace().next() != Some(&peer.id)).map(|line| format!("{line}\n")).collect();
    let unfinished = home.approved().with_extension("new");
    fs::write(&unfinished, kept)?;
    fs::rename(unfinished, home.approved())?;
    forget(home, &peer.id)?;
    Ok(peer)
}

fn forget(home: &Home, id: &str) -> io::Result<()> {
    if !identity::is_id(id) {
        return Ok(());
    }
    let mut files = vec![home.copy_of(id), home.catching_up(id), home.blocked(id)];
    let agents = fs::read_dir(home.bookmarks_folder()).into_iter().flatten().flatten();
    files.extend(agents.flat_map(|agent| [agent.path().join(id), agent.path().join(format!("{id}.new"))]));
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
