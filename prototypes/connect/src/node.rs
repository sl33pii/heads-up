use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::channel::{self, Reader, Result, Writer};
use crate::discovery;
use crate::events::emit;
use crate::identity::{self, Identity};
use crate::log;

const TCP_PORT: u16 = 21501;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(3);
const PING_INTERVAL: Duration = Duration::from_secs(1);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

struct Node {
    home: PathBuf,
    identity: Identity,
    heard: Mutex<HashMap<String, (SocketAddr, u64)>>,
    dialing: Mutex<HashSet<String>>,
    links: Mutex<HashMap<String, Link>>,
    have: Mutex<HashMap<String, u64>>,
    next_link: AtomicU64,
}

struct Link {
    number: u64,
    address: SocketAddr,
    stream: TcpStream,
}

pub fn approve(home: &Path, device: &str) {
    let device = device.trim().to_lowercase();
    if device.len() != 64 || !device.chars().all(|c| c.is_ascii_hexdigit()) {
        eprintln!("not a device id: {device}");
        std::process::exit(1);
    }
    if !is_approved(home, &device) {
        let mut file = OpenOptions::new().create(true).append(true).open(home.join("approved")).unwrap();
        writeln!(file, "{device}").unwrap();
    }
}

fn is_approved(home: &Path, device: &str) -> bool {
    fs::read_to_string(home.join("approved")).unwrap_or_default().lines().any(|line| line.trim() == device)
}

pub fn run(home: &Path) {
    let node = Arc::new(Node {
        home: home.to_path_buf(),
        identity: identity::load_or_create(home),
        heard: Mutex::new(HashMap::new()),
        dialing: Mutex::new(HashSet::new()),
        links: Mutex::new(HashMap::new()),
        have: Mutex::new(HashMap::new()),
        next_link: AtomicU64::new(0),
    });

    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, TCP_PORT)).expect("cannot listen");
    emit(json!({"event": "listening", "addr": listener.local_addr().unwrap().to_string()}));

    let listening = node.clone();
    discovery::start(&node.identity.id, TCP_PORT, move |peer, address, started| listening.heard(peer, address, started));

    for stream in listener.incoming().flatten() {
        let node = node.clone();
        thread::spawn(move || node.serve(stream, None));
    }
}

impl Node {
    fn heard(self: &Arc<Self>, peer: String, address: SocketAddr, started: u64) -> bool {
        let before = self.heard.lock().unwrap().insert(peer.clone(), (address, started));
        let is_news = before != Some((address, started));
        if is_news {
            emit(json!({"event": "discovered", "peer": peer, "addr": address.to_string()}));
        }
        let changed = before.is_some() && is_news;
        if changed {
            if let Some(stale) = self.links.lock().unwrap().get(&peer) {
                let _ = stale.stream.shutdown(Shutdown::Both);
            }
        }
        self.dial_if_needed(peer, (address, started), changed);
        is_news
    }

    fn dial_if_needed(self: &Arc<Self>, peer: String, announced: (SocketAddr, u64), changed: bool) {
        if self.links.lock().unwrap().get(&peer).is_some_and(|link| link.address.ip() == announced.0.ip()) {
            return;
        }

        let we_dial = self.identity.id < peer || changed;
        if !we_dial || !is_approved(&self.home, &peer) || !self.dialing.lock().unwrap().insert(peer.clone()) {
            return;
        }

        let node = self.clone();
        thread::spawn(move || {
            let mut announced = announced;
            loop {
                if let Ok(stream) = TcpStream::connect_timeout(&announced.0, CONNECT_TIMEOUT) {
                    node.serve(stream, Some(&peer));
                }
                match node.heard.lock().unwrap().get(&peer) {
                    Some(latest) if *latest != announced => announced = *latest,
                    _ => break,
                }
            }
            node.dialing.lock().unwrap().remove(&peer);
        });
    }

    fn serve(self: &Arc<Self>, stream: TcpStream, expected: Option<&str>) {
        if let Err(error) = self.connect(stream, expected) {
            eprintln!("connection ended: {error}");
        }
    }

    fn connect(self: &Arc<Self>, stream: TcpStream, expected: Option<&str>) -> Result<()> {
        let address = stream.peer_addr()?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;

        let (peer, mut reader, mut writer) = channel::handshake(&stream, &self.identity.private_key, expected.is_some())?;
        if expected.is_some_and(|expected| expected != peer) {
            return Err(format!("{address} answered as {peer}").into());
        }
        if !is_approved(&self.home, &peer) {
            emit(json!({"event": "refused", "peer": peer, "reason": "not approved"}));
            return Ok(());
        }

        let copy = log::copy_of(&self.home, &peer);
        writer.send(json!({"have": self.last_seq(&peer, &copy)}).to_string().as_bytes())?;
        let hello: Value = serde_json::from_slice(&reader.receive()?)?;
        let wanted_after = hello["have"].as_u64().ok_or("the peer sent no hello")?;

        stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
        let number = self.register(&peer, address, &stream)?;
        emit(json!({"event": "connected", "peer": peer}));

        let stop = Arc::new(AtomicBool::new(false));
        let sender = {
            let (stop, own_log, stream) = (stop.clone(), log::own_log(&self.home), stream.try_clone()?);
            thread::spawn(move || {
                let _ = send_new_entries(writer, own_log, wanted_after, &stop);
                let _ = stream.shutdown(Shutdown::Both);
            })
        };

        let outcome = self.receive_entries(&peer, &mut reader, &copy);
        stop.store(true, Ordering::Relaxed);
        let _ = stream.shutdown(Shutdown::Both);
        let _ = sender.join();
        if self.unregister(&peer, number) {
            emit(json!({"event": "disconnected", "peer": peer}));
        }
        outcome
    }

    fn register(&self, peer: &str, address: SocketAddr, stream: &TcpStream) -> Result<u64> {
        let number = self.next_link.fetch_add(1, Ordering::Relaxed);
        let link = Link { number, address, stream: stream.try_clone()? };
        if let Some(replaced) = self.links.lock().unwrap().insert(peer.to_string(), link) {
            let _ = replaced.stream.shutdown(Shutdown::Both);
        }
        Ok(number)
    }

    fn unregister(&self, peer: &str, number: u64) -> bool {
        let mut links = self.links.lock().unwrap();
        let current = links.get(peer).is_some_and(|link| link.number == number);
        if current {
            links.remove(peer);
        }
        current
    }

    fn last_seq(&self, peer: &str, copy: &Path) -> u64 {
        *self.have.lock().unwrap().entry(peer.to_string()).or_insert_with(|| load_copy(copy))
    }

    fn receive_entries(&self, peer: &str, reader: &mut Reader, copy: &Path) -> Result<()> {
        loop {
            let message: Value = serde_json::from_slice(&reader.receive()?)?;
            if let Some(entry) = message.get("entry") {
                self.store(peer, copy, entry)?;
            }
        }
    }

    fn store(&self, peer: &str, copy: &Path, entry: &Value) -> Result<()> {
        if entry["from"] != peer {
            return Err("the peer sent an entry from another device".into());
        }
        let seq = entry["seq"].as_u64().filter(|seq| *seq > 0).ok_or("an entry without a seq")?;

        let mut have = self.have.lock().unwrap();
        let last = *have.entry(peer.to_string()).or_insert_with(|| load_copy(copy));
        if seq <= last {
            let stored = log::entries(copy).into_iter().nth(seq as usize - 1);
            if stored.as_ref() != Some(entry) {
                emit(json!({"event": "equivocation", "peer": peer, "seq": seq}));
                return Err("the peer sent two different entries with the same seq".into());
            }
            return Ok(());
        }
        if seq != last + 1 {
            return Err(format!("expected seq {} and got {seq}", last + 1).into());
        }
        log::append(copy, entry)?;
        have.insert(peer.to_string(), seq);
        drop(have);

        emit(json!({"event": "received", "from": peer, "seq": seq}));
        Ok(())
    }
}

fn load_copy(copy: &Path) -> u64 {
    let _ = log::cut_unfinished_line(copy);
    log::last_seq(copy)
}

fn send_new_entries(mut writer: Writer, own_log: PathBuf, after: u64, stop: &AtomicBool) -> Result<()> {
    let mut tail = log::Tail::new(own_log);
    let mut last_sent = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let entries: Vec<Value> =
            tail.next().into_iter().filter(|entry| entry["seq"].as_u64().unwrap_or(0) > after).collect();
        for entry in &entries {
            writer.send(json!({"entry": entry}).to_string().as_bytes())?;
            last_sent = Instant::now();
        }
        if entries.is_empty() {
            if last_sent.elapsed() >= PING_INTERVAL {
                writer.send(b"{\"ping\":0}")?;
                last_sent = Instant::now();
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
    Ok(())
}
