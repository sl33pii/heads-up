use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use crate::home::Home;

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
    if id.len() != 64 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::Error::other(format!("not a device id: {id}")));
    }
    if let Some(name) = name.filter(|name| name.is_empty() || name.contains(char::is_whitespace)) {
        return Err(io::Error::other(format!("a machine name is one word: {name:?}")));
    }
    if is_approved(home, &id) {
        return Ok(());
    }
    let mut file = OpenOptions::new().create(true).append(true).open(home.approved())?;
    writeln!(file, "{id} {}", name.unwrap_or(&short(&id)))
}

fn short(id: &str) -> String {
    id[..id.len().min(8)].to_string()
}
