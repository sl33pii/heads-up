use crate::files::{Entry, Home, Identity};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zenoh::query::{ConsolidationMode, QueryTarget};
use zenoh::{Config, Session, Wait};

const PULL_EVERY: Duration = Duration::from_secs(2);
const POLL_OWN_LOG: Duration = Duration::from_millis(25);

fn emit(mut value: serde_json::Value) {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    value["ms"] = ms.into();
    println!("{value}");
}

struct Node {
    home: Home,
    own_id: String,
    session: Session,
    last_seq: Mutex<HashMap<String, u64>>,
    pulling: Mutex<HashSet<String>>,
}

pub async fn run(home: Home, identity: Identity) {
    let approved = home.approved();
    let node = Arc::new(Node {
        session: open(&home, &identity, &approved).await,
        home: Home(home.0.clone()),
        own_id: identity.id.clone(),
        last_seq: Mutex::new(HashMap::new()),
        pulling: Mutex::new(HashSet::new()),
    });
    let parent = std::os::unix::process::parent_id();
    tokio::select! {
        _ = serve(node.clone(), &approved) => {}
        _ = parent_gone(parent) => {}
    }
}

async fn parent_gone(parent: u32) {
    while std::os::unix::process::parent_id() == parent {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn access_control(own_id: &str, approved: &HashSet<String>) -> serde_json::Value {
    let subjects: Vec<_> = approved.iter().map(|id| json!({"id": format!("s{id}"), "cert_common_names": [id]})).collect();
    let mut rules = Vec::new();
    let mut policies = Vec::new();
    for owner in approved.iter().map(String::as_str).chain([own_id]) {
        let others: Vec<_> = approved.iter().filter(|id| *id != owner).map(|id| format!("s{id}")).collect();
        if others.is_empty() {
            continue;
        }
        rules.push(json!({
            "id": format!("r{owner}"),
            "messages": ["put", "delete", "reply", "declare_queryable"],
            "flows": ["ingress"],
            "permission": "deny",
            "key_exprs": [format!("headsup/{owner}/**")],
        }));
        policies.push(json!({"rules": [format!("r{owner}")], "subjects": others}));
    }
    json!({"enabled": true, "default_permission": "allow", "rules": rules, "subjects": subjects, "policies": policies})
}

pub async fn open(home: &Home, identity: &Identity, approved: &HashSet<String>) -> Session {
    let dir = home.0.join("tls");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("anchors.pem"), home.trust_anchors(approved)).unwrap();
    std::fs::write(dir.join("key.pem"), &identity.key_pem).unwrap();
    std::fs::write(dir.join("cert.pem"), &identity.cert_pem).unwrap();
    let path = |name: &str| json!(dir.join(name).to_str().unwrap()).to_string();
    let mut config = Config::default();
    let settings = [
        ("mode", json!("peer").to_string()),
        ("listen/endpoints", json!(["tls/0.0.0.0:0"]).to_string()),
        ("scouting/multicast/enabled", "true".into()),
        ("transport/link/tls/enable_mtls", "true".into()),
        ("transport/link/tls/verify_name_on_connect", "false".into()),
        ("transport/link/tls/root_ca_certificate", path("anchors.pem")),
        ("transport/link/tls/listen_private_key", path("key.pem")),
        ("transport/link/tls/listen_certificate", path("cert.pem")),
        ("transport/link/tls/connect_private_key", path("key.pem")),
        ("transport/link/tls/connect_certificate", path("cert.pem")),
    ];
    if !approved.is_empty() {
        config.insert_json5("access_control", &access_control(&identity.id, approved).to_string()).unwrap();
    }
    for (key, value) in settings {
        config.insert_json5(key, &value).unwrap();
    }
    zenoh::open(config).await.unwrap()
}

async fn serve(node: Arc<Node>, approved: &HashSet<String>) {
    let session = &node.session;
    let own = &node.own_id;
    let locator = session.info().locators().await.first().map(|l| l.address().to_string()).unwrap_or_default();
    emit(json!({"event": "listening", "addr": locator}));

    let events = session.info().link_events_listener().history(true).await.unwrap();
    let live = session.declare_subscriber("headsup/*/live").await.unwrap();
    let queries = session.declare_queryable(format!("headsup/{own}/log/**")).await.unwrap();
    let mut connected: HashMap<String, String> = HashMap::new();
    let mut tasks = tokio::task::JoinSet::new();
    let mut last_pushed = node.home.own_last_seq();
    let mut last_len = node.home.own_log_len();
    let mut poll = tokio::time::interval(POLL_OWN_LOG);
    let mut pull = tokio::time::interval(PULL_EVERY);

    loop {
        tokio::select! {
            Ok(_) = events.recv_async() => {
                let mut now = HashMap::new();
                for link in session.info().links().await {
                    if let Some(peer) = link.auth_identifier() {
                        now.insert(peer.to_string(), link.dst().address().to_string());
                    }
                }
                for (peer, addr) in &now {
                    if connected.contains_key(peer) {
                        continue;
                    }
                    if !approved.contains(peer) {
                        emit(json!({"event": "refused", "peer": peer, "reason": "not approved"}));
                        continue;
                    }
                    emit(json!({"event": "discovered", "peer": peer, "addr": addr}));
                    emit(json!({"event": "connected", "peer": peer}));
                    tasks.spawn(pull_from(node.clone(), peer.clone()));
                }
                for peer in connected.keys().filter(|p| !now.contains_key(*p)) {
                    emit(json!({"event": "disconnected", "peer": peer}));
                }
                connected = now.into_iter().filter(|(p, _)| approved.contains(p)).collect();
            }
            Some(_) = tasks.join_next() => {}
            Ok(sample) = live.recv_async() => {
                let Some(peer) = sample.key_expr().as_str().split('/').nth(1).map(str::to_string) else { continue };
                if peer == *own || !approved.contains(&peer) {
                    continue;
                }
                let Ok(entry) = serde_json::from_slice::<Entry>(&sample.payload().to_bytes()) else { continue };
                if entry.from != peer || !node.store(&peer, &entry) {
                    tasks.spawn(pull_from(node.clone(), peer));
                }
            }
            Ok(query) = queries.recv_async() => {
                let node = node.clone();
                tokio::task::spawn_blocking(move || answer(&node, query));
            }
            _ = poll.tick() => {
                let len = node.home.own_log_len();
                if len == last_len {
                    continue;
                }
                last_len = len;
                for entry in node.home.own_entries_after(last_pushed) {
                    last_pushed = entry.seq;
                    session.put(format!("headsup/{own}/live"), serde_json::to_vec(&entry).unwrap()).await.unwrap();
                }
            }
            _ = pull.tick() => {
                for peer in connected.keys() {
                    tasks.spawn(pull_from(node.clone(), peer.clone()));
                }
            }
        }
    }
}

fn answer(node: &Node, query: zenoh::query::Query) {
    let after = query.parameters().get("after").and_then(|v| v.parse().ok()).unwrap_or(0);
    for entry in node.home.own_entries_after(after) {
        let key = format!("headsup/{}/log/{}", node.own_id, entry.seq);
        query.reply(key, serde_json::to_vec(&entry).unwrap()).wait().unwrap();
    }
}

async fn pull_from(node: Arc<Node>, peer: String) {
    if !node.pulling.lock().unwrap().insert(peer.clone()) {
        return;
    }
    let after = node.stored_seq(&peer);
    let replies = node
        .session
        .get(format!("headsup/{peer}/log/**?after={after}"))
        .target(QueryTarget::BestMatching)
        .consolidation(ConsolidationMode::None)
        .await;
    if let Ok(replies) = replies {
        while let Ok(reply) = replies.recv_async().await {
            let Ok(sample) = reply.result() else { continue };
            let Ok(entry) = serde_json::from_slice::<Entry>(&sample.payload().to_bytes()) else { continue };
            if entry.from == peer {
                node.store(&peer, &entry);
            }
        }
    }
    node.pulling.lock().unwrap().remove(&peer);
}

impl Node {
    fn stored_seq(&self, peer: &str) -> u64 {
        let mut seqs = self.last_seq.lock().unwrap();
        *seqs.entry(peer.to_string()).or_insert_with(|| self.home.peer_last_seq(peer))
    }

    fn store(&self, peer: &str, entry: &Entry) -> bool {
        let mut seqs = self.last_seq.lock().unwrap();
        let last = seqs.entry(peer.to_string()).or_insert_with(|| self.home.peer_last_seq(peer));
        if entry.seq != *last + 1 {
            return entry.seq <= *last;
        }
        self.home.store_peer_entry(peer, entry);
        *last = entry.seq;
        emit(json!({"event": "received", "from": peer, "seq": entry.seq}));
        true
    }
}
