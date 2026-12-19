use std::io;

use crate::home::Home;
use crate::tui::data::{self, NodeState, Snapshot, now_ms, span};

pub fn print(home: &Home) -> io::Result<()> {
    print!("{}", status(&data::load(home)?, now_ms()));
    Ok(())
}

fn status(snapshot: &Snapshot, now: u64) -> String {
    let mut lines = vec![node_line(&snapshot.node), format!("machine: {} {}", clean(&snapshot.own_name), snapshot.own_id)];
    for machine in &snapshot.machines {
        let mut line = format!("paired: {} {} {}", clean(&machine.name), clean(&machine.id), state(&machine.state, machine.since_ms, &machine.addr, now));
        if machine.catching_up {
            line += ", catching up";
        }
        if machine.blocked {
            line += ", blocked";
        }
        if machine.full {
            line += ", full";
        }
        if !machine.detail.is_empty() {
            line += &format!(" ({})", clean(&machine.detail));
        }
        lines.push(line);
    }
    for device in &snapshot.unpaired {
        lines.push(format!("unpaired: {} {}", clean(&device.id), state(&device.state, device.since_ms, &device.addr, now)));
    }
    lines.push(snapshot.shared_topics.iter().fold("shared:".to_string(), |line, topic| format!("{line} {}", clean(topic))));
    for agent in &snapshot.agents {
        lines.push(format!("agent: {} {} waiting", clean(&agent.name), agent.waiting));
    }
    lines.join("\n") + "\n"
}

fn node_line(node: &NodeState) -> String {
    if !node.running {
        return "node: not running; machine states are from its last run".to_string();
    }
    let pid = node.pid.map_or(String::new(), |pid| format!(", pid {pid}"));
    let listening = node.listening.as_deref().map_or(String::new(), |addr| format!(", listening on {}", clean(addr)));
    format!("node: running{pid}{listening}")
}

fn state(state: &str, since_ms: Option<u64>, addr: &str, now: u64) -> String {
    let mut text = clean(state);
    if let Some(since) = since_ms {
        text += &format!(" for {}", span(since, now));
    }
    if !addr.is_empty() {
        text += &format!(" at {}", clean(addr));
    }
    text
}

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}
