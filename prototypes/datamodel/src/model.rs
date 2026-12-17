use crate::item::Item;
use crate::item::Ref;
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};

pub static FAILURES: AtomicUsize = AtomicUsize::new(0);

pub fn check(label: &str, ok: bool) {
    if !ok {
        FAILURES.fetch_add(1, Ordering::SeqCst);
    }
    println!("  [{}] {label}", if ok { "ok" } else { "FAIL" });
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FactLine {
    pub key: String,
    pub text: String,
    pub by: String,
    pub stated_at: String,
}

pub trait Model {
    type Packet: Clone + Serialize;

    fn name(&self) -> &str;
    fn publish(&mut self, item: Item) -> Ref;
    fn packets_for(&self, peer: &Self) -> Vec<Self::Packet>;
    fn receive(&mut self, packet: Self::Packet);
    fn origin(packet: &Self::Packet) -> &str;
    fn facts(&self) -> Vec<FactLine>;
    fn threads(&self) -> Vec<String>;
    fn waiting(&self) -> usize;
    fn stored_bytes(&self) -> usize;
    fn summary_len(&self) -> usize;
}

#[derive(Clone, Copy, Default)]
pub struct Moved {
    pub packets: usize,
    pub bytes: usize,
}

pub fn pull_between<M: Model>(nodes: &mut [M], from: usize, to: usize) -> Moved {
    let packets = nodes[from].packets_for(&nodes[to]);
    let moved = Moved {
        packets: packets.len(),
        bytes: serde_json::to_string(&packets).unwrap().len(),
    };
    for packet in packets {
        nodes[to].receive(packet);
    }
    moved
}

pub fn pair<M: Model>(nodes: &mut [M], a: usize, b: usize) -> Moved {
    let one = pull_between(nodes, a, b);
    let two = pull_between(nodes, b, a);
    Moved {
        packets: one.packets + two.packets,
        bytes: one.bytes + two.bytes,
    }
}

pub fn sync_all<M: Model>(nodes: &mut [M]) -> Moved {
    let mut total = Moved::default();
    loop {
        let mut round = 0;
        for a in 0..nodes.len() {
            for b in a + 1..nodes.len() {
                let moved = pair(nodes, a, b);
                round += moved.packets;
                total.packets += moved.packets;
                total.bytes += moved.bytes;
            }
        }
        if round == 0 {
            return total;
        }
    }
}

pub fn view<M: Model>(node: &M) -> Vec<String> {
    let facts = node.facts();
    let mut lines = Vec::new();
    for fact in &facts {
        let same_key = facts.iter().filter(|other| other.key == fact.key).count();
        let tag = if same_key > 1 { "CONFLICT " } else { "" };
        lines.push(format!(
            "{tag}{} = {} (by {}, {})",
            fact.key, fact.text, fact.by, fact.stated_at
        ));
    }
    lines.extend(node.threads());
    lines
}

pub fn show<M: Model>(node: &M) {
    println!("  {} sees:", node.name());
    let lines = view(node);
    if lines.is_empty() {
        println!("    (nothing)");
    }
    for line in lines {
        println!("    {line}");
    }
}

pub fn agree<M: Model>(nodes: &[M]) -> bool {
    let first = view(&nodes[0]);
    nodes.iter().all(|node| view(node) == first)
}
