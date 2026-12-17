use crate::item::Item;
use crate::log_model::{LogNode, Rule, Standing};
use crate::model::{agree, check, pair, pull_between, show, sync_all, view, Model};
use crate::rng::Rng;
use crate::state_model::{Mode, StateNode};
use std::collections::BTreeMap;

const LAPTOP: usize = 0;
const SERVER: usize = 1;
const DESK: usize = 2;
const SAMPLING: &str = "model-server/sampling";

fn machines<M: Model>(make: fn(&str) -> M) -> Vec<M> {
    vec![make("laptop"), make("server"), make("desk")]
}

fn by(machine: usize) -> &'static str {
    ["laptop", "server", "desk"][machine]
}

pub fn run_all(which: &str) {
    println!("\n=== A: a log per machine ===");
    scenarios::<LogNode>(which, LogNode::new);
    println!("\n=== B: a state record per machine, with version information ===");
    scenarios::<StateNode>(which, |name| StateNode::new(name, Mode::Versions));
    println!("\n=== B2: a state record per machine, last write wins ===");
    scenarios::<StateNode>(which, |name| StateNode::new(name, Mode::LastWriteWins));
}

fn scenarios<M: Model>(which: &str, make: fn(&str) -> M) {
    if which == "offline" || which == "all" {
        offline(make);
    }
    if which == "conflict" || which == "all" {
        conflict(make);
        chain(make);
    }
    if which == "duplicates" || which == "all" {
        duplicates(make);
    }
    if which == "reply" || which == "all" {
        reply(make);
    }
}

fn offline<M: Model>(make: fn(&str) -> M) {
    println!("\n-- 1. desk offline while laptop and server make 50 changes");
    let mut nodes = machines(make);
    let keys = ["host", "model", "sampling", "timeout", "stage"].map(|k| format!("model-server/{k}"));
    let mut rng = Rng::new(7);
    let mut expected: BTreeMap<String, Option<(String, String)>> = BTreeMap::new();
    let (mut sets, mut retractions) = (0, 0);
    for i in 0..50u32 {
        let who = if i % 2 == 0 { LAPTOP } else { SERVER };
        let key = &keys[rng.below(keys.len() as u64) as usize];
        let live = matches!(expected.get(key), Some(Some(_)));
        let minute = 600 + i;
        if live && rng.below(3) == 0 {
            nodes[who].publish(Item::retract(by(who), minute, key));
            expected.insert(key.clone(), None);
            retractions += 1;
        } else {
            let text = format!("value {i}");
            nodes[who].publish(Item::set(by(who), minute, key, &text));
            expected.insert(key.clone(), Some((text, format!("agent on {}", by(who)))));
            sets += 1;
        }
        pair(&mut nodes, LAPTOP, SERVER);
    }
    println!("  {sets} changes and {retractions} retractions, across {} keys", keys.len());
    let live = expected.values().filter(|v| v.is_some()).count();
    let before = nodes[DESK].stored_bytes();
    let moved = pull_between(&mut nodes, LAPTOP, DESK);
    let summary = nodes[DESK].summary_len();
    let rest = sync_all(&mut nodes);
    println!(
        "  desk returns: {} packets, {} bytes from laptop; stored {} -> {} bytes; comparing needs {} numbers; {} more packets to settle",
        moved.packets,
        moved.bytes,
        before,
        nodes[DESK].stored_bytes(),
        summary,
        rest.packets
    );
    println!("  stored bytes on desk: {}, on laptop: {}", nodes[DESK].stored_bytes(), nodes[LAPTOP].stored_bytes());
    show(&nodes[DESK]);
    let desk_facts = nodes[DESK].facts();
    let matches_history = desk_facts.len() == live
        && desk_facts.iter().all(|f| expected.get(&f.key) == Some(&Some((f.text.clone(), f.by.clone()))));
    check("all three machines show the same current facts", agree(&nodes));
    check("they match the last change to each key", matches_history);
}

fn conflict<M: Model>(make: fn(&str) -> M) {
    println!("\n-- 2. two machines change the same fact while apart");
    for retracts in [false, true] {
        let mut nodes = machines(make);
        nodes[LAPTOP].publish(Item::set("laptop", 600, SAMPLING, "temperature 0.2"));
        sync_all(&mut nodes);
        if retracts {
            println!("  case b: laptop retracts the fact at 10:05, server changes it at 10:07");
            nodes[LAPTOP].publish(Item::retract("laptop", 605, SAMPLING));
        } else {
            println!("  case a: laptop sets temperature 0.5 at 10:05, server sets 0.7 at 10:07");
            nodes[LAPTOP].publish(Item::set("laptop", 605, SAMPLING, "temperature 0.5"));
        }
        nodes[SERVER].publish(Item::set("server", 607, SAMPLING, "temperature 0.7"));
        sync_all(&mut nodes);
        show(&nodes[DESK]);
        let lines = view(&nodes[DESK]).len();
        check("all machines agree", agree(&nodes));
        let both_visible = nodes[DESK].facts().iter().any(|f| f.by == "agent on server");
        let laptop_visible = nodes[DESK].facts().iter().any(|f| f.by == "agent on laptop");
        println!(
            "  desk sees {lines} line(s); server's change visible: {both_visible}; laptop's change visible: {laptop_visible}"
        );
    }
}

fn chain<M: Model>(make: fn(&str) -> M) {
    println!("\n-- 2c. desk holds an old value, then gets only the newest of two later changes");
    let mut nodes = machines(make);
    nodes[SERVER].publish(Item::set("server", 600, SAMPLING, "temperature 0.5"));
    sync_all(&mut nodes);
    nodes[LAPTOP].publish(Item::set("laptop", 605, SAMPLING, "temperature 0.2"));
    pair(&mut nodes, LAPTOP, SERVER);
    nodes[LAPTOP].publish(Item::set("laptop", 610, SAMPLING, "temperature 0.3"));
    pull_between(&mut nodes, LAPTOP, DESK);
    show(&nodes[DESK]);
    let facts = nodes[DESK].facts();
    check(
        "desk shows only the newest value, the old one does not come back",
        facts.len() == 1 && facts[0].text == "temperature 0.3",
    );
}

fn duplicates<M: Model>(make: fn(&str) -> M) {
    println!("\n-- 3. the same entry twice, and entries out of order");
    let mut source = machines(make);
    let mut rng = Rng::new(11);
    for i in 0..12u32 {
        let who = if i % 2 == 0 { LAPTOP } else { SERVER };
        let key = format!("model-server/key{}", rng.below(3));
        if i % 5 == 4 {
            source[who].publish(Item::retract(by(who), 600 + i, &key));
        } else {
            source[who].publish(Item::set(by(who), 600 + i, &key, &format!("value {i}")));
        }
        pair(&mut source, LAPTOP, SERVER);
    }
    let mut clean = make("desk");
    for from in [LAPTOP, SERVER] {
        for packet in source[from].packets_for(&clean) {
            clean.receive(packet);
        }
    }
    let mut messy = make("desk");
    let mut packets = source[LAPTOP].packets_for(&messy);
    packets.extend(source[SERVER].packets_for(&messy));
    let delivered = packets.len();
    let mut doubled: Vec<M::Packet> = packets.iter().chain(packets.iter()).cloned().collect();
    rng.shuffle(&mut doubled);
    for packet in doubled {
        messy.receive(packet);
    }
    println!(
        "  {delivered} packets delivered twice in random order; still waiting for a gap to fill: {}",
        messy.waiting()
    );
    check("same current facts as a clean delivery", view(&messy) == view(&clean));
    let bytes = messy.stored_bytes();
    let mut again: Vec<M::Packet> = packets.clone();
    rng.shuffle(&mut again);
    for packet in again {
        messy.receive(packet);
    }
    check("a third delivery changes nothing", view(&messy) == view(&clean) && messy.stored_bytes() == bytes);
    check(
        "nothing left for a peer to send afterwards",
        source[LAPTOP].packets_for(&messy).is_empty() && source[SERVER].packets_for(&messy).is_empty(),
    );
}

fn reply<M: Model>(make: fn(&str) -> M) {
    println!("\n-- 4. a reply reaches desk before the request it answers");
    let mut nodes = machines(make);
    let request = nodes[SERVER].publish(Item::request("server", 600, "which sampling values do you send?"));
    pull_between(&mut nodes, SERVER, LAPTOP);
    nodes[LAPTOP].publish(Item::reply("laptop", 601, request, "temperature 0.2 and top_p 0.9"));
    let only_laptop: Vec<M::Packet> = nodes[LAPTOP]
        .packets_for(&nodes[DESK])
        .into_iter()
        .filter(|p| M::origin(p) == "laptop")
        .collect();
    for packet in only_laptop {
        nodes[DESK].receive(packet);
    }
    println!("  desk has only laptop's entries:");
    show(&nodes[DESK]);
    check(
        "the reply is kept and marked as waiting for its request",
        view(&nodes[DESK]).iter().any(|l| l.contains("request not seen yet")),
    );
    sync_all(&mut nodes);
    println!("  after desk meets server:");
    show(&nodes[DESK]);
    check("the thread resolves and all machines agree", agree(&nodes));
    check(
        "the request shows as answered",
        view(&nodes[DESK]).iter().any(|l| l.contains("answered")),
    );
}

pub fn replaces() {
    println!("\n=== Settling `replaces`: explicit list, key, or both (model A) ===");
    println!("\n-- case 1: the replacing change comes from a machine whose clock is 3 minutes behind");
    let mut nodes: Vec<LogNode> = machines(LogNode::new);
    nodes[SERVER].publish(Item::set("server", 610, SAMPLING, "temperature 0.5"));
    sync_all(&mut nodes);
    nodes[LAPTOP].publish(Item::set("laptop", 607, SAMPLING, "temperature 0.2"));
    sync_all(&mut nodes);
    print_rules(&nodes[DESK]);
    let by_list = nodes[DESK].live(Rule::Replaces);
    let by_key = nodes[DESK].live(Rule::Key);
    check("explicit list picks the newer change (0.2)", by_list.len() == 1 && by_list[0].item.text.as_deref() == Some("temperature 0.2"));
    check("key and timestamp alone bring back the older value (0.5)", by_key.len() == 1 && by_key[0].item.text.as_deref() == Some("temperature 0.5"));

    println!("\n-- case 2: the fact is renamed, so the new key replaces an old one");
    let mut nodes: Vec<LogNode> = machines(LogNode::new);
    let old = nodes[LAPTOP].publish(Item::set("laptop", 600, "client/temp", "0.2"));
    let mut renamed = Item::set("laptop", 601, "client/sampling", "temperature 0.2");
    renamed.replaces = vec![old];
    nodes[LAPTOP].publish(renamed);
    sync_all(&mut nodes);
    print_rules(&nodes[DESK]);
    check("explicit list leaves one fact", nodes[DESK].live(Rule::Replaces).len() == 1);
    check("key alone leaves both the old and the renamed fact", nodes[DESK].live(Rule::Key).len() == 2);

    println!("\n-- case 3: two machines state the same key without seeing each other");
    let mut nodes: Vec<LogNode> = machines(LogNode::new);
    nodes[LAPTOP].publish(Item::set("laptop", 600, SAMPLING, "temperature 0.5"));
    nodes[SERVER].publish(Item::set("server", 601, SAMPLING, "temperature 0.7"));
    sync_all(&mut nodes);
    print_rules(&nodes[DESK]);
    show(&nodes[DESK]);
    check("explicit list keeps both, and the key shows they are the same fact (CONFLICT)", view(&nodes[DESK]).iter().filter(|l| l.starts_with("CONFLICT")).count() == 2);
    check("key and timestamp alone keep one and drop the other silently", nodes[DESK].live(Rule::Key).len() == 1);
}

fn print_rules(node: &LogNode) {
    for (label, rule) in [("explicit list", Rule::Replaces), ("key + timestamp", Rule::Key)] {
        let lines: Vec<String> = node
            .live(rule)
            .iter()
            .map(|e| format!("{} = {} (by {}, {})", e.item.key.as_deref().unwrap_or("-"), e.item.text.as_deref().unwrap_or(""), e.item.by, e.item.stated_at))
            .collect();
        println!("  {label}: {}", if lines.is_empty() { "(nothing)".to_string() } else { lines.join(" | ") });
    }
}

fn log_machines(laptop: Standing, server: Standing, desk: Standing) -> Vec<LogNode> {
    vec![
        LogNode::new("laptop").with_standing(laptop),
        LogNode::new("server").with_standing(server),
        LogNode::new("desk").with_standing(desk),
    ]
}

fn no_rules() -> Vec<LogNode> {
    log_machines(Standing::default(), Standing::default(), Standing::default())
}

fn sides_of(node: &LogNode, key: &str) -> Vec<String> {
    view(node).into_iter().filter(|line| line.contains(key)).collect()
}

fn held(node: &LogNode, key: &str, sides: usize) -> bool {
    let lines = sides_of(node, key);
    lines.len() == sides && lines.iter().all(|line| line.starts_with("CONFLICT "))
}

fn value(node: &LogNode, key: &str, text: &str) -> bool {
    let lines = sides_of(node, key);
    lines.len() == 1 && !lines[0].starts_with("CONFLICT ") && lines[0].contains(&format!("= {text} "))
}

fn all_value(nodes: &[LogNode], key: &str, text: &str) -> bool {
    nodes.iter().all(|node| value(node, key, text))
}

fn all_held(nodes: &[LogNode], key: &str, sides: usize) -> bool {
    nodes.iter().all(|node| held(node, key, sides))
}

fn apart(nodes: &mut [LogNode], key: &str) {
    nodes[LAPTOP].publish(Item::set("laptop", 605, key, "temperature 0.5"));
    nodes[SERVER].publish(Item::set("server", 607, key, "temperature 0.7"));
}

pub fn decisions() {
    println!("\n=== Conflicts: hold that fact, then decide (model A) ===");
    retraction_against_change();
    manual_pick();
    default_winner();
    topic_rule();
    disagreeing_rules();
    other_keys_flow();
    partial_replacement();
    rule_meets_pick();
}

fn retraction_against_change() {
    println!("\n-- 2b. laptop retracts the fact at 10:05, server changes it at 10:07");
    let mut nodes = no_rules();
    nodes[LAPTOP].publish(Item::set("laptop", 600, SAMPLING, "temperature 0.2"));
    sync_all(&mut nodes);
    nodes[LAPTOP].publish(Item::retract("laptop", 605, SAMPLING));
    nodes[SERVER].publish(Item::set("server", 607, SAMPLING, "temperature 0.7"));
    sync_all(&mut nodes);
    show(&nodes[DESK]);
    check("all machines agree", agree(&nodes));
    check("every machine holds the key with both sides and no current value", all_held(&nodes, SAMPLING, 2));
    check(
        "the retraction is one side, with who and when",
        view(&nodes[DESK]).iter().any(|l| l.contains("(retracted) (by agent on laptop, 2026-01-05T10:05:00Z)")),
    );
}

fn manual_pick() {
    println!("\n-- 5. desk picks a side while server is offline, then server returns");
    let mut nodes = no_rules();
    apart(&mut nodes, SAMPLING);
    sync_all(&mut nodes);
    show(&nodes[SERVER]);
    check("all three machines hold before the pick", all_held(&nodes, SAMPLING, 2));
    nodes[DESK].pick(610, SAMPLING, Some("temperature 0.7"));
    pair(&mut nodes, DESK, LAPTOP);
    println!("  after the pick, server has not heard from anyone:");
    show(&nodes[SERVER]);
    check("desk and laptop show the picked value", value(&nodes[DESK], SAMPLING, "temperature 0.7") && value(&nodes[LAPTOP], SAMPLING, "temperature 0.7"));
    check("server, offline during the pick, still holds", held(&nodes[SERVER], SAMPLING, 2));
    sync_all(&mut nodes);
    println!("  server returns:");
    show(&nodes[SERVER]);
    check("all machines agree on the pick, stated by the owner", agree(&nodes) && all_value(&nodes, SAMPLING, "temperature 0.7") && view(&nodes[SERVER])[0].contains("by owner"));
}

fn default_winner() {
    println!("\n-- 6. laptop alone is configured to outrank every machine");
    let mut nodes = log_machines(Standing::outranks_all("laptop"), Standing::default(), Standing::default());
    apart(&mut nodes, SAMPLING);
    pull_between(&mut nodes, LAPTOP, DESK);
    pull_between(&mut nodes, SERVER, DESK);
    pull_between(&mut nodes, LAPTOP, SERVER);
    println!("  desk and server have seen both sides, laptop has seen only its own:");
    show(&nodes[DESK]);
    check("desk and server hold", held(&nodes[DESK], SAMPLING, 2) && held(&nodes[SERVER], SAMPLING, 2));
    check("nobody has published a decision yet", nodes[LAPTOP].own_entries() == 1 && nodes[SERVER].own_entries() == 1);
    sync_all(&mut nodes);
    println!("  after sync:");
    show(&nodes[DESK]);
    check("laptop published one decision, by its rule, and server and desk none", nodes[LAPTOP].own_entries() == 2 && nodes[SERVER].own_entries() == 1 && nodes[DESK].own_entries() == 0);
    check("all three machines show laptop's value", agree(&nodes) && all_value(&nodes, SAMPLING, "temperature 0.5") && view(&nodes[SERVER])[0].contains("by rule on laptop"));
}

fn topic_rule() {
    println!("\n-- 7. laptop outranks everyone, except that server wins on topic model-server");
    let rules = Standing::outranks_all("laptop").for_topic("model-server", "server");
    let mut nodes = log_machines(rules, Standing::default(), Standing::default());
    apart(&mut nodes, SAMPLING);
    nodes[LAPTOP].publish(Item::set("laptop", 606, "client/retries", "3").in_topic("client"));
    nodes[SERVER].publish(Item::set("server", 608, "client/retries", "5").in_topic("client"));
    sync_all(&mut nodes);
    show(&nodes[DESK]);
    check("the topic rule beats the default: server's value for model-server", all_value(&nodes, SAMPLING, "temperature 0.7"));
    check("the default applies to the other topic: laptop's value for client", all_value(&nodes, "client/retries", "3"));
    check("all machines agree", agree(&nodes));
}

fn disagreeing_rules() {
    println!("\n-- 8. laptop and server each outrank the other");
    let mut nodes = log_machines(Standing::outranks_all("laptop"), Standing::outranks_all("server"), Standing::default());
    apart(&mut nodes, SAMPLING);
    sync_all(&mut nodes);
    show(&nodes[DESK]);
    check("both decisions exist and form a new conflict, held everywhere", all_held(&nodes, SAMPLING, 2) && agree(&nodes));
    check(
        "the two sides are the two rule decisions",
        view(&nodes[DESK]).iter().any(|l| l.contains("by rule on laptop")) && view(&nodes[DESK]).iter().any(|l| l.contains("by rule on server")),
    );
    check("the rules do not decide again", nodes[LAPTOP].own_entries() == 2 && nodes[SERVER].own_entries() == 2);
    nodes[DESK].pick(620, SAMPLING, Some("temperature 0.6"));
    sync_all(&mut nodes);
    println!("  after desk picks a new value:");
    show(&nodes[LAPTOP]);
    check("the pick ends the hold on every machine", all_value(&nodes, SAMPLING, "temperature 0.6") && agree(&nodes));
}

fn other_keys_flow() {
    println!("\n-- 9. one key is held while other keys change");
    let mut nodes = no_rules();
    nodes[LAPTOP].publish(Item::set("laptop", 600, "model-server/host", "server-1"));
    nodes[LAPTOP].publish(Item::set("laptop", 601, "model-server/legacy", "on"));
    apart(&mut nodes, SAMPLING);
    sync_all(&mut nodes);
    nodes[LAPTOP].publish(Item::set("laptop", 610, "model-server/host", "server-2"));
    nodes[SERVER].publish(Item::set("server", 611, "model-server/stage", "canary"));
    nodes[DESK].publish(Item::retract("desk", 612, "model-server/legacy"));
    nodes[DESK].publish(Item::set("desk", 613, "model-server/timeout", "30s"));
    sync_all(&mut nodes);
    show(&nodes[LAPTOP]);
    check("the held key stays held on every machine", all_held(&nodes, SAMPLING, 2));
    check("the new keys reach every machine as normal values", all_value(&nodes, "model-server/stage", "canary") && all_value(&nodes, "model-server/timeout", "30s"));
    check("a retraction and a change of other keys reach every machine", all_value(&nodes, "model-server/host", "server-2") && sides_of(&nodes[DESK], "model-server/legacy").is_empty() && agree(&nodes));
}

fn partial_replacement() {
    println!("\n-- 10. a later change that does not replace every side");
    let mut nodes = no_rules();
    apart(&mut nodes, SAMPLING);
    sync_all(&mut nodes);
    nodes[LAPTOP].publish(Item::set("laptop", 620, SAMPLING, "temperature 0.6"));
    sync_all(&mut nodes);
    println!("  laptop changes its own side:");
    show(&nodes[DESK]);
    check("still held, with laptop's newer side and server's side", all_held(&nodes, SAMPLING, 2) && view(&nodes[DESK]).iter().any(|l| l.contains("0.6")) && !view(&nodes[DESK]).iter().any(|l| l.contains("0.5")));
    nodes[DESK].publish(Item::set("desk", 625, SAMPLING, "temperature 0.9"));
    sync_all(&mut nodes);
    println!("  desk, which has no side, states a value:");
    show(&nodes[DESK]);
    check("still held, now with three sides", all_held(&nodes, SAMPLING, 3) && agree(&nodes));
    nodes[SERVER].pick(630, SAMPLING, Some("temperature 0.6"));
    sync_all(&mut nodes);
    check("a pick that replaces all three ends the hold", all_value(&nodes, SAMPLING, "temperature 0.6") && agree(&nodes));
}

fn rule_meets_pick() {
    println!("\n-- 11. server outranks everyone; desk picks while server, offline, changes the same fact");
    let mut nodes = log_machines(Standing::default(), Standing::outranks_all("server"), Standing::default());
    nodes[LAPTOP].publish(Item::set("laptop", 600, SAMPLING, "temperature 0.2"));
    sync_all(&mut nodes);
    nodes[DESK].pick(610, SAMPLING, Some("temperature 0.4"));
    pair(&mut nodes, DESK, LAPTOP);
    nodes[SERVER].publish(Item::set("server", 612, SAMPLING, "temperature 0.9"));
    sync_all(&mut nodes);
    show(&nodes[DESK]);
    check("the pick and server's change form a conflict, held everywhere", all_held(&nodes, SAMPLING, 2) && agree(&nodes));
    check("server's rule does not overturn the owner's pick", nodes[SERVER].own_entries() == 1);
}
