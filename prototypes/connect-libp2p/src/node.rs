use crate::files::{Entry, Home};
use libp2p::futures::StreamExt;
use libp2p::multiaddr::Protocol;
use libp2p::request_response::{self, json, ProtocolSupport};
use libp2p::swarm::dial_opts::{DialOpts, PeerCondition};
use libp2p::swarm::{NetworkBehaviour, SwarmEvent};
use libp2p::{mdns, Multiaddr, PeerId, StreamProtocol, SwarmBuilder};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PAGE_BYTES: usize = 256 * 1024;
const RETRY: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize, Debug)]
enum Request {
    Sync { after: u64 },
    Have { seq: u64 },
}

#[derive(Serialize, Deserialize, Debug)]
enum Response {
    Entries { entries: Vec<Entry>, more: bool },
    Ack,
    Refused,
}

#[derive(NetworkBehaviour)]
struct Behaviour {
    mdns: mdns::tokio::Behaviour,
    sync: json::Behaviour<Request, Response>,
}

fn emit(value: serde_json::Value) {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    let mut value = value;
    value["ms"] = ms.into();
    println!("{value}");
}

fn host_port(addr: &Multiaddr) -> String {
    let mut host = String::new();
    let mut port = 0;
    for part in addr.iter() {
        match part {
            Protocol::Ip4(ip) => host = ip.to_string(),
            Protocol::Ip6(ip) => host = format!("[{ip}]"),
            Protocol::Tcp(p) => port = p,
            _ => {}
        }
    }
    format!("{host}:{port}")
}

fn ip_of(addr: &Multiaddr) -> String {
    addr.iter().find_map(|p| match p {
        Protocol::Ip4(ip) => Some(ip.to_string()),
        Protocol::Ip6(ip) => Some(ip.to_string()),
        _ => None,
    }).unwrap_or_default()
}

struct State {
    home: Home,
    connected: HashSet<PeerId>,
    refused_shown: HashSet<PeerId>,
    in_flight: HashSet<PeerId>,
    remote_ip: HashMap<PeerId, String>,
    known: HashMap<PeerId, Vec<Multiaddr>>,
    seen_addr: HashMap<PeerId, String>,
    retry_after: HashMap<PeerId, Instant>,
}

pub async fn run(home: Home) {
    let key = home.keypair();
    let mut swarm = SwarmBuilder::with_existing_identity(key)
        .with_tokio()
        .with_tcp(Default::default(), libp2p::noise::Config::new, libp2p::yamux::Config::default)
        .unwrap()
        .with_behaviour(|key| {
            let me = key.public().to_peer_id();
            let mdns_config = mdns::Config {
                query_interval: Duration::from_secs(1),
                enable_ipv6: false,
                ..Default::default()
            };
            Behaviour {
                mdns: mdns::tokio::Behaviour::new(mdns_config, me).unwrap(),
                sync: json::Behaviour::new(
                    [(StreamProtocol::new("/headsup/sync/1"), ProtocolSupport::Full)],
                    request_response::Config::default(),
                ),
            }
        })
        .unwrap()
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(3600)))
        .build();
    swarm.listen_on("/ip4/0.0.0.0/tcp/0".parse().unwrap()).unwrap();

    let mut state = State {
        home,
        connected: HashSet::new(),
        refused_shown: HashSet::new(),
        in_flight: HashSet::new(),
        remote_ip: HashMap::new(),
        known: HashMap::new(),
        seen_addr: HashMap::new(),
        retry_after: HashMap::new(),
    };
    let mut announced = state.home.own_last_seq();
    let mut log_len = state.home.own_log_len();
    let mut poll = tokio::time::interval(Duration::from_millis(50));
    let mut ticks = 0u64;

    loop {
        tokio::select! {
            event = swarm.select_next_some() => handle(&mut swarm, &mut state, event),
            _ = poll.tick() => {
                let len = state.home.own_log_len();
                if len != log_len {
                    log_len = len;
                    let last = state.home.own_last_seq();
                    if last > announced {
                        announced = last;
                        for peer in state.connected.clone() {
                            swarm.behaviour_mut().sync.send_request(&peer, Request::Have { seq: last });
                        }
                    }
                }
                ticks += 1;
                if ticks % 40 == 0 {
                    for peer in state.connected.clone() {
                        pull(&mut swarm, &mut state, peer);
                    }
                    for peer in state.known.keys().copied().collect::<Vec<_>>() {
                        dial_known(&mut swarm, &mut state, peer);
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => return,
        }
    }
}

fn pull(swarm: &mut libp2p::Swarm<Behaviour>, state: &mut State, peer: PeerId) {
    if !state.home.is_approved(&peer) || !state.in_flight.insert(peer) {
        return;
    }
    let after = state.home.peer_last_seq(&peer);
    swarm.behaviour_mut().sync.send_request(&peer, Request::Sync { after });
}

fn dial_known(swarm: &mut libp2p::Swarm<Behaviour>, state: &State, peer: PeerId) {
    let waiting = state.retry_after.get(&peer).is_some_and(|t| *t > Instant::now());
    if waiting || swarm.is_connected(&peer) || !state.home.is_approved(&peer) {
        return;
    }
    let addrs = state.known.get(&peer).cloned().unwrap_or_default();
    if !addrs.is_empty() {
        let _ = swarm.dial(DialOpts::peer_id(peer).condition(PeerCondition::NotDialing).addresses(addrs).build());
    }
}

fn refuse(state: &mut State, peer: PeerId) {
    if state.refused_shown.insert(peer) {
        emit(json!({"event": "refused", "peer": peer.to_string(), "reason": "not approved"}));
    }
}

fn handle(swarm: &mut libp2p::Swarm<Behaviour>, state: &mut State, event: SwarmEvent<BehaviourEvent>) {
    match event {
        SwarmEvent::NewListenAddr { address, .. } => {
            emit(json!({"event": "listening", "addr": host_port(&address)}));
        }
        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Discovered(found))) => {
            let mut by_peer: HashMap<PeerId, Vec<Multiaddr>> = HashMap::new();
            for (peer, addr) in found {
                by_peer.entry(peer).or_default().push(addr);
            }
            for (peer, addrs) in by_peer {
                let addr = addrs[0].clone();
                let shown = host_port(&addr);
                if state.seen_addr.insert(peer, shown.clone()).as_deref() != Some(&shown) {
                    emit(json!({"event": "discovered", "peer": peer.to_string(), "addr": shown}));
                }
                if !state.home.is_approved(&peer) {
                    refuse(state, peer);
                    continue;
                }
                // A connection to an address that is gone stays open until TCP gives up, so drop it.
                let stale = state.remote_ip.get(&peer).is_some_and(|ip| !addrs.iter().any(|a| ip_of(a) == *ip));
                if stale {
                    let _ = swarm.disconnect_peer_id(peer);
                    state.retry_after.remove(&peer);
                }
                let known = state.known.entry(peer).or_default();
                known.retain(|a| !addrs.contains(a));
                known.extend(addrs);
                dial_known(swarm, state, peer);
            }
        }
        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Expired(gone))) => {
            for (peer, addr) in gone {
                if let Some(known) = state.known.get_mut(&peer) {
                    known.retain(|a| *a != addr);
                }
            }
        }
        SwarmEvent::ExpiredListenAddr { .. } => {
            let peers: Vec<PeerId> = swarm.connected_peers().copied().collect();
            for peer in peers {
                let _ = swarm.disconnect_peer_id(peer);
            }
            state.retry_after.clear();
        }
        SwarmEvent::ConnectionEstablished { peer_id, num_established, endpoint, .. } => {
            state.remote_ip.insert(peer_id, ip_of(endpoint.get_remote_address()));
            if !state.home.is_approved(&peer_id) {
                refuse(state, peer_id);
            } else if num_established.get() == 1 {
                pull(swarm, state, peer_id);
            }
        }
        SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } => {
            state.in_flight.remove(&peer_id);
            state.remote_ip.remove(&peer_id);
            if state.connected.remove(&peer_id) {
                emit(json!({"event": "disconnected", "peer": peer_id.to_string()}));
            }
        }
        SwarmEvent::Behaviour(BehaviourEvent::Sync(request_response::Event::Message { peer, message, .. })) => match message {
            request_response::Message::Request { request, channel, .. } => {
                serve(swarm, state, peer, request, channel);
            }
            request_response::Message::Response { response, .. } => {
                state.in_flight.remove(&peer);
                receive(swarm, state, peer, response);
            }
        },
        SwarmEvent::Behaviour(BehaviourEvent::Sync(request_response::Event::OutboundFailure { peer, .. })) => {
            state.in_flight.remove(&peer);
        }
        _ => {}
    }
}

fn serve(
    swarm: &mut libp2p::Swarm<Behaviour>,
    state: &mut State,
    peer: PeerId,
    request: Request,
    channel: request_response::ResponseChannel<Response>,
) {
    let sync = &mut swarm.behaviour_mut().sync;
    if !state.home.is_approved(&peer) {
        refuse(state, peer);
        let _ = sync.send_response(channel, Response::Refused);
        return;
    }
    match request {
        Request::Sync { after } => {
            let (entries, more) = state.home.own_entries_after(after, PAGE_BYTES);
            let _ = sync.send_response(channel, Response::Entries { entries, more });
        }
        Request::Have { .. } => {
            let _ = sync.send_response(channel, Response::Ack);
            pull(swarm, state, peer);
        }
    }
}

fn receive(swarm: &mut libp2p::Swarm<Behaviour>, state: &mut State, peer: PeerId, response: Response) {
    match response {
        Response::Refused => {
            refuse(state, peer);
            state.retry_after.insert(peer, Instant::now() + RETRY);
            let _ = swarm.disconnect_peer_id(peer);
        }
        Response::Ack => {}
        Response::Entries { entries, more } => {
            if state.connected.insert(peer) {
                state.refused_shown.remove(&peer);
                emit(json!({"event": "connected", "peer": peer.to_string()}));
            }
            let mut last = state.home.peer_last_seq(&peer);
            for entry in entries {
                if entry.from != peer.to_string() || entry.seq != last + 1 {
                    break;
                }
                state.home.store_peer_entry(&peer, &entry);
                last = entry.seq;
                emit(json!({"event": "received", "from": peer.to_string(), "seq": entry.seq}));
            }
            if more {
                pull(swarm, state, peer);
            }
        }
    }
}
