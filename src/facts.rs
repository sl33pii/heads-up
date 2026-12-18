use std::collections::{BTreeMap, BTreeSet};

use crate::home::Home;
use crate::item::{Entry, Kind, Ref};
use crate::log;
use crate::peers;

pub struct Facts {
    entries: Vec<Entry>,
    replaced: BTreeSet<Ref>,
}

impl Facts {
    pub fn load(home: &Home, own_id: &str) -> Facts {
        let mut entries: Vec<Entry> = log::entries(&home.own_log()).into_iter().filter(|entry| entry.from == own_id).collect();
        for peer in peers::approved(home) {
            entries.extend(log::entries(&home.copy_of(&peer.id)).into_iter().filter(|entry| entry.from == peer.id));
        }
        let replaced = entries.iter().flat_map(|entry| entry.item.replaces.iter().cloned()).collect();
        Facts { entries, replaced }
    }

    pub fn find(&self, reference: &Ref) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.reference() == *reference)
    }

    pub fn is_replaced(&self, entry: &Entry) -> bool {
        self.replaced.contains(&entry.reference())
    }

    pub fn sides_of(&self, key: &str) -> Vec<&Entry> {
        let mut sides: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.item.kind == Kind::Fact && entry.item.key.as_deref() == Some(key) && !self.is_replaced(entry))
            .collect();
        sides.sort_by(|a, b| (&a.item.stated_at, &a.from).cmp(&(&b.item.stated_at, &b.from)));
        sides
    }

    pub fn conflict_sides(&self, entry: &Entry) -> Option<Vec<&Entry>> {
        let key = entry.item.key.as_deref()?;
        if entry.item.kind != Kind::Fact || self.is_replaced(entry) {
            return None;
        }
        let sides = self.sides_of(key);
        (sides.len() > 1).then_some(sides)
    }

    pub fn conflicts(&self) -> BTreeMap<String, Vec<&Entry>> {
        let keys: BTreeSet<&str> = self.entries.iter().filter_map(|entry| entry.item.key.as_deref()).collect();
        keys.into_iter()
            .map(|key| (key.to_string(), self.sides_of(key)))
            .filter(|(_, sides)| sides.len() > 1)
            .collect()
    }

    pub fn taken_from(&self, own_id: &str, peer: &str) -> Vec<(String, String)> {
        let decided = self.entries.iter().filter(|entry| entry.from == own_id && entry.item.decision && !self.is_replaced(entry));
        decided
            .filter(|entry| {
                let sides = entry.item.replaces.iter().filter(|side| side.from == peer);
                sides.filter_map(|side| self.find(side)).any(|side| side.item.text == entry.item.text)
            })
            .filter_map(|entry| Some((entry.item.key.clone()?, entry.item.text.clone()?)))
            .collect()
    }

    pub fn replaces_for_new_fact(&self, own_id: &str, key: &str) -> Vec<Ref> {
        let sides = self.sides_of(key);
        let held = sides.len() > 1;
        sides.into_iter().filter(|side| !held || side.from == own_id).map(Entry::reference).collect()
    }
}
