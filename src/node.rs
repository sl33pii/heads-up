use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::channel::{self, Reader, Result, Writer};
use crate::discovery;
use crate::events;
use crate::home::Home;
use crate::identity::{self, Identity};
use crate::item;
use crate::log;
use crate::peers;
use crate::status::Status;

const TCP_PORT: u16 = 21501;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(3);
const PING_INTERVAL: Duration = Duration::from_secs(1);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

const HELLO: u8 = b'H';
const ENTRY: u8 = b'E';
const PING: u8 = b'P';

struct Node {
    home: Home,
    identity: Identity,
    heard: Mutex<HashMap<String, (SocketAddr, u64)>>,
    dialing: Mutex<HashSet<String>>,
    unreachable: Mutex<HashSet<String>>,
    links: Mutex<HashMap<String, Link>>,
    have: Mutex<HashMap<String, u64>>,
    catching_up_to: Mutex<HashMap<String, u64>>,
    next_link: AtomicU64,
    status: Mutex<Status>,
}

struct Link {
    number: u64,
    address: SocketAddr,
    stream: TcpStream,
}

pub fn lock(home: &Home) -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(home.node_lock())?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::other(format!("another node is already running on {}", home.node_lock().display()))),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

pub fn run(home: Home) {
    let identity = identity::load_or_create(&home.identity());
    if let Ok(markers) = fs::read_dir(home.catching_up_folder()) {
        for marker in markers.flatten() {
            let _ = fs::remove_file(marker.path());
        }
    }
    let node = Arc::new(Node {
        home: home.clone(),
        identity,
        heard: Mutex::new(HashMap::new()),
        dialing: Mutex::new(HashSet::new()),
        unreachable: Mutex::new(HashSet::new()),
        links: Mutex::new(HashMap::new()),
        have: Mutex::new(HashMap::new()),
        catching_up_to: Mutex::new(HashMap::new()),
        next_link: AtomicU64::new(0),
        status: Mutex::new(Status::new(home.clone())),
    });

    if !peers::approved(&node.home).is_empty() {
        node.await_peers();
    }

    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, TCP_PORT)).expect("cannot listen");
    node.emit(json!({"event": "listening", "addr": listener.local_addr().unwrap().to_string()}));

    let listening = node.clone();
    discovery::start(&node.identity.id, TCP_PORT, move |peer, address, started| listening.heard(peer, address, started));

    for stream in listener.incoming().flatten() {
        let node = node.clone();
        thread::spawn(move || node.serve(stream, None));
    }
}

impl Node {
    fn emit(&self, event: Value) {
        let event = events::emit(event);
        if event["event"] != "received" {
            self.status.lock().unwrap().record(&event);
        }
    }

    fn heard(self: &Arc<Self>, peer: String, address: SocketAddr, started: u64) -> bool {
        let mut heard = self.heard.lock().unwrap();
        if !heard.contains_key(&peer) && !peers::may_remember(&self.home, &peer, heard.keys()) {
            return false;
        }
        let before = heard.insert(peer.clone(), (address, started));
        drop(heard);
        let is_news = before != Some((address, started));
        if is_news {
            self.emit(json!({"event": "discovered", "peer": peer, "addr": address.to_string()}));
        }
        let changed = before.is_some() && is_news;
        self.dial_if_needed(peer, (address, started), changed);
        is_news
    }

    fn dial_if_needed(self: &Arc<Self>, peer: String, announced: (SocketAddr, u64), changed: bool) {
        if self.links.lock().unwrap().get(&peer).is_some_and(|link| link.address.ip() == announced.0.ip()) {
            return;
        }

        let we_dial = self.identity.id < peer || changed;
        if !we_dial || !peers::is_approved(&self.home, &peer) || peers::is_blocked(&self.home, &peer) || !self.dialing.lock().unwrap().insert(peer.clone()) {
            return;
        }

        let node = self.clone();
        thread::spawn(move || {
            let mut announced = announced;
            loop {
                match TcpStream::connect_timeout(&announced.0, CONNECT_TIMEOUT) {
                    Ok(stream) => node.serve(stream, Some(&peer)),
                    Err(error) => {
                        let linked = node.links.lock().unwrap().contains_key(&peer);
                        if !linked && node.unreachable.lock().unwrap().insert(peer.clone()) {
                            node.emit(json!({"event": "unreachable", "peer": peer, "addr": announced.0.to_string(), "error": error.to_string()}));
                        }
                    }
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
        if !peers::is_approved(&self.home, &peer) {
            self.emit(json!({"event": "refused", "peer": peer, "reason": "not approved"}));
            return Ok(());
        }
        if peers::is_blocked(&self.home, &peer) {
            self.emit(json!({"event": "refused", "peer": peer, "reason": "blocked", "file": self.home.blocked(&peer)}));
            return Ok(());
        }

        let copy = self.home.copy_of(&peer);
        self.have.lock().unwrap().remove(&peer);
        let own_last = log::last_seq(&self.home.own_log());
        writer.send(&framed(HELLO, json!({"have": self.last_seq(&peer, &copy), "last": own_last}).to_string().as_bytes()))?;
        let hello: Value = match reader.receive()?.split_first() {
            Some((&HELLO, body)) => serde_json::from_slice(body)?,
            _ => return Err("the peer sent no hello".into()),
        };
        let wanted_after = hello["have"].as_u64().ok_or("a hello without `have`")?;
        if let Some(peer_last) = hello["last"].as_u64() {
            self.start_catching_up(&peer, &copy, peer_last)?;
        }

        stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
        let number = self.register(&peer, address, &stream)?;
        self.stop_awaiting_peers_if_all_are_current();
        self.emit(json!({"event": "connected", "peer": peer}));

        let stop = Arc::new(AtomicBool::new(false));
        let sender = {
            let (stop, home, peer, stream) = (stop.clone(), self.home.clone(), peer.clone(), stream.try_clone()?);
            thread::spawn(move || {
                let _ = send_new_entries(writer, home.own_log(), wanted_after, || !stop.load(Ordering::Relaxed) && peers::is_approved(&home, &peer));
                let _ = stream.shutdown(Shutdown::Both);
            })
        };

        let outcome = self.receive_entries(&peer, &mut reader, &copy);
        stop.store(true, Ordering::Relaxed);
        let _ = stream.shutdown(Shutdown::Both);
        let _ = sender.join();
        if self.unregister(&peer, number) {
            self.stop_catching_up(&peer);
            self.emit(json!({"event": "disconnected", "peer": peer}));
        }
        outcome
    }

    fn start_catching_up(&self, peer: &str, copy: &Path, peer_last: u64) -> Result<()> {
        if peer_last <= self.last_seq(peer, copy) {
            return Ok(());
        }
        self.catching_up_to.lock().unwrap().insert(peer.to_string(), peer_last);
        fs::write(self.home.catching_up(peer), peer_last.to_string())?;
        Ok(())
    }

    fn stop_catching_up(&self, peer: &str) {
        if self.catching_up_to.lock().unwrap().remove(peer).is_some() {
            let _ = fs::remove_file(self.home.catching_up(peer));
        }
    }

    fn register(&self, peer: &str, address: SocketAddr, stream: &TcpStream) -> Result<u64> {
        self.unreachable.lock().unwrap().remove(peer);
        let number = self.next_link.fetch_add(1, Ordering::Relaxed);
        let link = Link { number, address, stream: stream.try_clone()? };
        let mut links = self.links.lock().unwrap();
        if links.is_empty() {
            self.await_peers();
        }
        if let Some(replaced) = links.insert(peer.to_string(), link) {
            let _ = replaced.stream.shutdown(Shutdown::Both);
        }
        Ok(number)
    }

    fn await_peers(&self) {
        if let Err(error) = fs::write(self.home.peers_awaited(), "") {
            eprintln!("heads-up: cannot hold the inbox while peers connect: {error}");
        }
    }

    fn stop_awaiting_peers_if_all_are_current(&self) {
        let links = self.links.lock().unwrap();
        let all_linked = peers::approved(&self.home).iter().all(|peer| links.contains_key(&peer.id) || peers::is_blocked(&self.home, &peer.id));
        if all_linked && self.catching_up_to.lock().unwrap().is_empty() {
            let _ = fs::remove_file(self.home.peers_awaited());
        }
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
            let message = reader.receive()?;
            if let Some((&ENTRY, line)) = message.split_first() {
                self.store(peer, copy, std::str::from_utf8(line)?)?;
            }
        }
    }

    fn store(&self, peer: &str, copy: &Path, line: &str) -> Result<()> {
        let entry = item::parse_entry(line)?;
        if entry.from != peer {
            return Err("the peer sent an entry from another device".into());
        }
        if entry.seq == 0 {
            return Err("an entry with seq 0".into());
        }

        let mut have = self.have.lock().unwrap();
        if !peers::is_approved(&self.home, peer) {
            return Err("the peer is no longer approved".into());
        }
        let last = *have.entry(peer.to_string()).or_insert_with(|| load_copy(copy));
        if entry.seq <= last {
            let stored = log::lines(copy).into_iter().nth(entry.seq as usize - 1);
            if stored.as_deref() != Some(line) {
                peers::block(&self.home, peer, &format!("sent two different entries with seq {}", entry.seq))?;
                self.emit(json!({"event": "equivocation", "peer": peer, "seq": entry.seq}));
                return Err("the peer sent two different entries with the same seq".into());
            }
            return Ok(());
        }
        if peers::is_full(&self.home, peer) {
            drop(have);
            self.stop_catching_up(peer);
            self.stop_awaiting_peers_if_all_are_current();
            return Ok(());
        }
        if entry.seq != last + 1 {
            return Err(format!("expected seq {} and got {}", last + 1, entry.seq).into());
        }
        if let Err(error) = log::append_line(copy, line) {
            have.remove(peer);
            return Err(error.into());
        }
        have.insert(peer.to_string(), entry.seq);
        drop(have);

        self.emit(json!({"event": "received", "from": peer, "seq": entry.seq}));
        let target = self.catching_up_to.lock().unwrap().get(peer).copied();
        if target.is_some_and(|target| entry.seq >= target) {
            self.stop_catching_up(peer);
            self.stop_awaiting_peers_if_all_are_current();
            self.emit(json!({"event": "caught-up", "peer": peer, "seq": entry.seq}));
        }
        Ok(())
    }
}

fn load_copy(copy: &Path) -> u64 {
    let _ = log::cut_unfinished_line(copy);
    log::last_seq(copy)
}

fn send_new_entries(mut writer: Writer, own_log: PathBuf, after: u64, wanted: impl Fn() -> bool) -> Result<()> {
    let mut tail = log::Tail::new(own_log);
    let mut last_sent = Instant::now();
    while wanted() {
        let lines: Vec<String> = tail
            .next_lines()
            .into_iter()
            .filter(|line| item::parse_entry(line).is_ok_and(|entry| entry.seq > after))
            .collect();
        for line in &lines {
            writer.send(&framed(ENTRY, line.as_bytes()))?;
            last_sent = Instant::now();
        }
        if lines.is_empty() {
            if last_sent.elapsed() >= PING_INTERVAL {
                writer.send(&[PING])?;
                last_sent = Instant::now();
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
    Ok(())
}

fn framed(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut message = vec![kind];
    message.extend_from_slice(body);
    message
}
