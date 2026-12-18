use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const SESSION_MARKS: [&str; 6] = ["busy", "peer-turn", "given-at-start", "waiter", "woken", "process"];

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

    pub fn bookmarks(&self, agent: &str, reader: &str) -> PathBuf {
        if reader.is_empty() { self.bookmarks_folder().join(agent) } else { self.session_bookmarks_folder(agent).join(reader) }
    }

    pub fn session_bookmarks_folder(&self, agent: &str) -> PathBuf {
        self.bookmarks_folder().join(agent).join("sessions")
    }

    pub fn bookmark(&self, agent: &str, reader: &str, source: &str) -> PathBuf {
        self.bookmarks(agent, reader).join(source)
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

    pub fn woken(&self, agent: &str, reader: &str) -> PathBuf {
        self.session_mark(agent, reader, "woken")
    }

    pub fn delivering(&self, agent: &str) -> PathBuf {
        self.sessions_folder().join(format!("{agent}.delivering"))
    }

    pub fn waiter(&self, agent: &str, reader: &str) -> PathBuf {
        self.session_mark(agent, reader, "waiter")
    }

    pub fn process(&self, agent: &str, session: &str) -> PathBuf {
        self.session_mark(agent, session, "process")
    }

    fn session_mark(&self, agent: &str, session: &str, mark: &str) -> PathBuf {
        let name = if session.is_empty() { format!("{agent}.{mark}") } else { format!("{agent}.{session}.{mark}") };
        self.sessions_folder().join(name)
    }

    pub fn sessions_folder(&self) -> PathBuf {
        self.root.join("sessions")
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

pub fn session_of_mark<'a>(agent: &str, file_name: &'a str) -> Option<&'a str> {
    let (session, mark) = file_name.strip_prefix(agent)?.strip_prefix('.')?.split_once('.')?;
    (!session.is_empty() && SESSION_MARKS.contains(&mark)).then_some(session)
}
