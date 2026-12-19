use std::collections::BTreeMap;
use std::fs;

use serde_json::{Value, json};

use crate::home::Home;
use crate::peers;

pub struct Status {
    home: Home,
    node: Value,
    devices: BTreeMap<String, Value>,
}

impl Status {
    pub fn new(home: Home) -> Status {
        Status { home, node: json!({"pid": std::process::id()}), devices: BTreeMap::new() }
    }

    pub fn record(&mut self, event: &Value) {
        let kind = event["event"].as_str().unwrap_or_default();
        if kind == "listening" {
            self.node["listening"] = event["addr"].clone();
            self.node["since_ms"] = event["ms"].clone();
            self.save();
            return;
        }
        let Some(peer) = event["peer"].as_str() else { return };
        if !self.devices.contains_key(peer) && !peers::may_remember(&self.home, peer, self.devices.keys()) {
            return;
        }
        let device = self.devices.entry(peer.to_string()).or_insert_with(|| json!({"state": "discovered"}));
        match kind {
            "discovered" => device["addr"] = event["addr"].clone(),
            "connected" | "disconnected" | "unreachable" | "refused" => {
                device["state"] = json!(kind);
                device["since_ms"] = event["ms"].clone();
                device["detail"] = event.get("error").or(event.get("reason")).cloned().unwrap_or(Value::Null);
            }
            "equivocation" => {
                device["state"] = json!("blocked");
                device["since_ms"] = event["ms"].clone();
            }
            _ => return,
        }
        self.save();
    }

    fn save(&self) {
        let text = json!({"node": self.node, "devices": self.devices}).to_string();
        let path = self.home.status();
        let unfinished = path.with_extension("json.new");
        if fs::write(&unfinished, text).is_ok() {
            let _ = fs::rename(&unfinished, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_that_connect_fill_at_most_their_share_and_an_approved_device_still_counts() {
        let root = std::env::temp_dir().join(format!("heads-up-status-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = Home::open(&root).unwrap();
        let approved = "a".repeat(64);
        fs::write(home.approved(), format!("{approved} server\n")).unwrap();
        let mut status = Status::new(home.clone());
        for stranger in 0..100 {
            status.record(&json!({"event": "refused", "peer": format!("{stranger:064x}"), "reason": "not approved", "ms": 1}));
        }
        status.record(&json!({"event": "connected", "peer": approved, "ms": 2}));
        let saved: Value = serde_json::from_str(&fs::read_to_string(home.status()).unwrap()).unwrap();
        let devices = saved["devices"].as_object().unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(devices.keys().filter(|id| **id != approved).count(), 64);
        assert_eq!(devices[&approved]["state"], "connected");
    }
}
