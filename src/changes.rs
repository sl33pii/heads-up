use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use crate::home::Home;
use crate::inbox;

const LOOK_ANYWAY_AFTER: Duration = Duration::from_secs(5);

type Stamp = (PathBuf, u64, Option<SystemTime>);

pub struct Changes {
    home: Home,
    seen: Option<(bool, Vec<Stamp>)>,
    looked: Option<Instant>,
}

impl Changes {
    pub fn new(home: &Home) -> Changes {
        Changes { home: home.clone(), seen: None, looked: None }
    }

    pub fn worth_a_look(&mut self) -> bool {
        let now = Some((inbox::held(&self.home), self.stamps()));
        if now == self.seen && self.looked.is_some_and(|looked| looked.elapsed() < LOOK_ANYWAY_AFTER) {
            return false;
        }
        self.seen = now;
        self.looked = Some(Instant::now());
        true
    }

    pub fn look_again(&mut self) {
        self.looked = None;
    }

    fn stamps(&self) -> Vec<Stamp> {
        let mut files = vec![self.home.config(), self.home.approved(), self.home.own_log()];
        for folder in [self.home.peers_folder(), self.home.catching_up_folder()] {
            files.extend(fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path()));
        }
        files.sort();
        files
            .into_iter()
            .filter_map(|file| {
                let meta = fs::metadata(&file).ok()?;
                Some((file, meta.len(), meta.modified().ok()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log;

    #[test]
    fn only_a_changed_input_is_worth_a_look() {
        let root = std::env::temp_dir().join(format!("heads-up-changes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = Home::open(&root).unwrap();
        let mut changes = Changes::new(&home);
        assert!(changes.worth_a_look(), "the first look");
        assert!(!changes.worth_a_look());
        log::append_line(&home.own_log(), "mine").unwrap();
        assert!(changes.worth_a_look(), "own log");
        log::append_line(&home.copy_of("peer"), "theirs").unwrap();
        assert!(changes.worth_a_look(), "a peer's log");
        fs::write(home.catching_up("peer"), "").unwrap();
        assert!(changes.worth_a_look(), "a catch-up began");
        fs::remove_file(home.catching_up("peer")).unwrap();
        assert!(changes.worth_a_look(), "a catch-up ended");
        assert!(!changes.worth_a_look());
        changes.look_again();
        assert!(changes.worth_a_look(), "asked to");
        fs::remove_dir_all(&root).unwrap();
    }
}
