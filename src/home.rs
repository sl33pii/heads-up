use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    pub fn open(root: &Path) -> io::Result<Home> {
        for folder in ["peers", "bookmarks", "sessions", "catching-up"] {
            fs::create_dir_all(root.join(folder))?;
        }
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        Ok(Home { root: root.to_path_buf() })
    }

    pub fn identity(&self) -> PathBuf {
        self.root.join("identity")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn approved(&self) -> PathBuf {
        self.root.join("approved")
    }

    pub fn own_log(&self) -> PathBuf {
        self.root.join("log.jsonl")
    }

    pub fn peers_folder(&self) -> PathBuf {
        self.root.join("peers")
    }

    pub fn copy_of(&self, peer: &str) -> PathBuf {
        self.peers_folder().join(format!("{peer}.jsonl"))
    }

    pub fn bookmarks_folder(&self) -> PathBuf {
        self.root.join("bookmarks")
    }

    pub fn bookmark(&self, agent: &str, source: &str) -> PathBuf {
        self.bookmarks_folder().join(agent).join(source)
    }

    pub fn blocked(&self, peer: &str) -> PathBuf {
        self.root.join("blocked").join(peer)
    }

    pub fn catching_up(&self, peer: &str) -> PathBuf {
        self.root.join("catching-up").join(peer)
    }

    pub fn catching_up_folder(&self) -> PathBuf {
        self.root.join("catching-up")
    }

    pub fn peers_awaited(&self) -> PathBuf {
        self.root.join("peers-awaited")
    }

    pub fn busy(&self, agent: &str, session: &str) -> PathBuf {
        self.session_mark(agent, session, "busy")
    }

    pub fn peer_turn(&self, agent: &str, session: &str) -> PathBuf {
        self.session_mark(agent, session, "peer-turn")
    }

    pub fn given_at_start(&self, agent: &str, session: &str) -> PathBuf {
        self.session_mark(agent, session, "given-at-start")
    }

    pub fn woken(&self, agent: &str) -> PathBuf {
        self.root.join("sessions").join(format!("{agent}.woken"))
    }

    pub fn delivering(&self, agent: &str) -> PathBuf {
        self.root.join("sessions").join(format!("{agent}.delivering"))
    }

    fn session_mark(&self, agent: &str, session: &str, mark: &str) -> PathBuf {
        let name = if session.is_empty() { format!("{agent}.{mark}") } else { format!("{agent}.{session}.{mark}") };
        self.root.join("sessions").join(name)
    }

    pub fn waiter(&self, agent: &str) -> PathBuf {
        self.root.join("sessions").join(format!("{agent}.waiter"))
    }

    pub fn status(&self) -> PathBuf {
        self.root.join("status.json")
    }

    pub fn node_lock(&self) -> PathBuf {
        self.root.join("node.lock")
    }

    pub fn deliveries(&self) -> PathBuf {
        self.root.join("deliveries.jsonl")
    }
}
