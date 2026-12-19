use std::io;

use crate::clock;
use crate::config::{self, Config};
use crate::facts::Facts;
use crate::home::Home;
use crate::item::{Item, Kind, Ref};
use crate::log;
use crate::peers;
use crate::secrets;

pub struct Request {
    pub agent: String,
    pub topic: String,
    pub kind: Kind,
    pub key: Option<String>,
    pub replaces: Vec<String>,
    pub in_reply_to: Option<String>,
    pub text: Option<String>,
}

pub fn item_from(request: Request, home: &Home, config: &Config, own_id: &str) -> io::Result<Item> {
    let resolve = |text: &String| resolve_ref(home, own_id, text);
    let mut replaces: Vec<Ref> = request.replaces.iter().map(resolve).collect::<io::Result<_>>()?;
    let in_reply_to = request.in_reply_to.as_ref().map(resolve).transpose()?;
    if let (Kind::Reply, Some(answered)) = (request.kind, &in_reply_to)
        && Facts::load(home, own_id).find(answered).is_some_and(|entry| entry.item.kind == Kind::Reply)
    {
        return Err(io::Error::other(format!(
            "not published: {answered} is itself a reply, and a reply cannot answer a reply. To ask for more, publish a request with --kind request."
        )));
    }
    if let (Kind::Fact, Some(key), true) = (request.kind, &request.key, replaces.is_empty()) {
        replaces = Facts::load(home, own_id).replaces_for_new_fact(own_id, key);
    }
    Ok(Item {
        stated_at: clock::now_utc(),
        by: format!("{} on {}", request.agent, config.name),
        topic: request.topic,
        kind: request.kind,
        key: request.key,
        replaces,
        in_reply_to,
        decision: false,
        text: request.text,
    })
}

pub fn publish(home: &Home, own_id: &str, item: Item) -> io::Result<u64> {
    if !config::load(home)?.shares(&item.topic) {
        let plain = item.topic.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        let shown = if plain { item.topic.as_str() } else { "TOPIC" };
        return Err(io::Error::other(format!(
            "not published: this machine does not share the topic {:?}. Only the owner can share it, with `heads-up share {shown}`.",
            item.topic
        )));
    }
    let checked = [Some(&item.by), Some(&item.topic), item.key.as_ref(), item.text.as_ref()];
    if let Some(found) = checked.into_iter().flatten().find_map(|text| secrets::looks_like_a_secret(text)) {
        return Err(io::Error::other(format!("not published: the item seems to contain {found}")));
    }
    log::publish(&home.own_log(), own_id, item)
}

pub fn resolve_ref(home: &Home, own_id: &str, text: &str) -> io::Result<Ref> {
    let invalid = || io::Error::other(format!("not a reference to an item: {text:?} (expected DEVICE:SEQ)"));
    let (device, seq) = text.split_once(':').ok_or_else(invalid)?;
    let seq: u64 = seq.parse().map_err(|_| invalid())?;
    let known = std::iter::once(own_id.to_string()).chain(peers::approved(home).into_iter().map(|peer| peer.id));
    let matching: Vec<String> = known.filter(|id| !device.is_empty() && id.starts_with(device)).collect();
    match matching.as_slice() {
        [id] => Ok(Ref { from: id.clone(), seq }),
        [] => Err(io::Error::other(format!("no paired device has an id starting with {device:?}"))),
        _ => Err(io::Error::other(format!("more than one device id starts with {device:?}"))),
    }
}
