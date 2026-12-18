use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

pub struct Status {
    path: PathBuf,
    node: Value,
    devices: BTreeMap<String, Value>,
}

impl Status {
    pub fn new(path: PathBuf) -> Status {
        Status { path, node: json!({"pid": std::process::id()}), devices: BTreeMap::new() }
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
        let unfinished = self.path.with_extension("json.new");
        if fs::write(&unfinished, text).is_ok() {
            let _ = fs::rename(&unfinished, &self.path);
        }
    }
}
