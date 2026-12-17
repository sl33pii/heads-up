use crate::files::{Entry, Home};
use iroh::endpoint::{
    AfterHandshakeOutcome, Connection, ConnectionError, EndpointHooks, QuicTransportConfig, RelayMode, presets,
};
use iroh::{Endpoint, EndpointId};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};

const ALPN: &[u8] = b"headsup/sync/1";
const REFUSED: u32 = 403;
const CHUNK_BYTES: usize = 256 * 1024;

fn emit(event: Value) {
    let mut event = event;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    event["ms"] = json!(ms);
    println!("{event}");
}

fn refused(peer: &EndpointId) {
    emit(json!({"event": "refused", "peer": peer.to_string(), "reason": "not approved"}));
}

#[derive(Debug)]
struct Approval(Home);

impl EndpointHooks for Approval {
    async fn after_handshake<'a>(&'a self, conn: &'a Connection) -> AfterHandshakeOutcome {
        let peer = conn.remote_id();
        if self.0.is_approved(&peer) {
            return AfterHandshakeOutcome::Accept;
        }
        refused(&peer);
        AfterHandshakeOutcome::Reject { error_code: REFUSED.into(), reason: b"not approved".to_vec() }
    }
}

pub async fn run(home: Home) {
    let transport = QuicTransportConfig::builder()
        .keep_alive_interval(Duration::from_secs(1))
        .max_idle_timeout(Some(Duration::from_secs(4).try_into().unwrap()))
        .build();
    let endpoint = Endpoint::builder(presets::Minimal)
        .secret_key(home.secret_key())
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport)
        .hooks(Approval(home.clone()))
        .bind()
        .await
        .unwrap();
    let mdns = MdnsAddressLookup::builder().build(endpoint.id()).unwrap();
    endpoint.address_lookup().unwrap().add(mdns.clone());
    let listening = endpoint.bound_sockets();
    emit(json!({"event": "listening", "addr": listening.first().map(SocketAddr::to_string)}));

    tokio::spawn(accept_loop(endpoint.clone(), home.clone()));
    let mut events = mdns.subscribe().await;
    let mut known: HashMap<EndpointId, String> = HashMap::new();
    let mut running: HashSet<EndpointId> = HashSet::new();
    let (done_tx, mut done_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            Some(DiscoveryEvent::Discovered { endpoint_info, .. }) = events.next() => {
                let peer = endpoint_info.endpoint_id;
                let addr = endpoint_info.data.ip_addrs().next().map(SocketAddr::to_string).unwrap_or_default();
                emit(json!({"event": "discovered", "peer": peer.to_string(), "addr": addr}));
                known.insert(peer, addr);
            }
            Some(peer) = done_rx.recv() => { running.remove(&peer); }
            _ = tick.tick() => {}
        }
        let approved = home.approved();
        for peer in known.keys() {
            if approved.contains(&peer.to_string()) && running.insert(*peer) {
                let (endpoint, home, done) = (endpoint.clone(), home.clone(), done_tx.clone());
                let peer = *peer;
                tokio::spawn(async move {
                    follow(&endpoint, &home, peer).await;
                    done.send(peer).ok();
                });
            }
        }
    }
}

async fn accept_loop(endpoint: Endpoint, home: Home) {
    while let Some(incoming) = endpoint.accept().await {
        let home = home.clone();
        tokio::spawn(async move {
            if let Ok(conn) = incoming.await {
                serve(conn, home).await.ok();
            }
        });
    }
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

async fn serve(conn: Connection, home: Home) -> Result<(), Failure> {
    let (mut send, recv) = conn.accept_bi().await?;
    let request = BufReader::new(recv).lines().next_line().await?.ok_or("empty request")?;
    let mut sent: u64 = serde_json::from_str::<Value>(&request)?["after"].as_u64().ok_or("no after")?;
    send.write_all(b"ok\n").await?;
    let mut seen_len = u64::MAX;
    loop {
        let len = home.own_log_len();
        if len != seen_len {
            seen_len = len;
            loop {
                let (entries, more) = home.own_entries_after(sent, CHUNK_BYTES);
                let mut chunk = String::new();
                for entry in &entries {
                    chunk += &serde_json::to_string(entry)?;
                    chunk.push('\n');
                    sent = entry.seq;
                }
                send.write_all(chunk.as_bytes()).await?;
                if !more {
                    break;
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            _ = conn.closed() => return Ok(()),
        }
    }
}

async fn follow(endpoint: &Endpoint, home: &Home, peer: EndpointId) {
    let mut already_refused = false;
    while home.is_approved(&peer) {
        let conn = match endpoint.connect(peer, ALPN).await {
            Ok(conn) => conn,
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let mut was_connected = false;
        let result = pull(&conn, home, peer, &mut was_connected).await;
        if was_connected {
            emit(json!({"event": "disconnected", "peer": peer.to_string()}));
        }
        let denied = matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(c)) if c.error_code == REFUSED.into());
        if denied && !already_refused {
            refused(&peer);
        }
        already_refused = denied;
        conn.close(0u32.into(), b"");
        if result.is_err() {
            tokio::time::sleep(Duration::from_secs(if denied { 2 } else { 1 })).await;
        }
    }
}

async fn pull(conn: &Connection, home: &Home, peer: EndpointId, connected: &mut bool) -> Result<(), Failure> {
    let (mut send, recv) = conn.open_bi().await?;
    let after = home.peer_last_seq(&peer);
    send.write_all(format!("{{\"after\":{after}}}\n").as_bytes()).await?;
    send.finish()?;
    let mut lines = BufReader::new(recv).lines();
    if lines.next_line().await?.as_deref() != Some("ok") {
        return Err("no ok".into());
    }
    *connected = true;
    emit(json!({"event": "connected", "peer": peer.to_string()}));
    let mut last = after;
    while let Some(line) = lines.next_line().await? {
        let entry: Entry = serde_json::from_str(&line)?;
        if entry.from != peer.to_string() || entry.seq != last + 1 {
            return Err("entry out of order".into());
        }
        home.store_peer_entry(&peer, &entry);
        last = entry.seq;
        emit(json!({"event": "received", "from": peer.to_string(), "seq": entry.seq}));
    }
    Ok(())
}

