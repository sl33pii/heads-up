mod config;
mod peers;
mod run;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use config::Agent;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (home, config, once) = match args[..] {
        ["--home", home, "--config", config] => (home, config, false),
        ["--home", home, "--config", config, "--once"] => (home, config, true),
        _ => {
            eprintln!("usage: adapters --home DIR --config FILE [--once]");
            std::process::exit(1);
        }
    };
    let agents = config::load(config).unwrap_or_else(|error| {
        eprintln!("adapters: {error}");
        std::process::exit(1);
    });
    let home = PathBuf::from(home);
    let workers: Vec<_> = agents
        .into_iter()
        .map(|agent| {
            let home = home.clone();
            thread::spawn(move || serve(&agent, &home, once))
        })
        .collect();
    for worker in workers {
        worker.join().expect("an agent thread panicked");
    }
}

fn serve(agent: &Agent, home: &Path, once: bool) {
    loop {
        let mut failed = false;
        for (peer, path) in peers::files(home) {
            failed |= !deliver_new(agent, home, &peer, &path);
        }
        if once {
            return;
        }
        thread::sleep(Duration::from_millis(if failed { 1000 } else { 50 }));
    }
}

fn deliver_new(agent: &Agent, home: &Path, peer: &str, path: &Path) -> bool {
    let bookmark_path = home.join("adapters").join(&agent.name).join(peer);
    let mut bookmark = fs::read_to_string(&bookmark_path).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    for entry in peers::after(path, bookmark) {
        if !agent.wants(peer, &entry.topic) {
            event("not wanted", agent, peer, entry.seq, "");
        } else if entry.line.len() > agent.max_bytes {
            event("too large", agent, peer, entry.seq, &entry.line.len().to_string());
        } else if let Err(reason) = run::command(agent, &entry.line) {
            event("failed", agent, peer, entry.seq, &reason);
            return false;
        } else {
            event("delivered", agent, peer, entry.seq, &entry.line.len().to_string());
        }
        bookmark = entry.seq;
        save(&bookmark_path, bookmark);
    }
    true
}

fn save(path: &Path, seq: u64) {
    fs::create_dir_all(path.parent().expect("bookmark path has a folder")).expect("cannot create the bookmark folder");
    let temp = path.with_extension("tmp");
    fs::write(&temp, seq.to_string()).expect("cannot write the bookmark");
    fs::rename(&temp, path).expect("cannot move the bookmark");
}

fn event(what: &str, agent: &Agent, peer: &str, seq: u64, detail: &str) {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    println!("{}", json!({"ms": ms, "event": what, "agent": agent.name, "peer": peer, "seq": seq, "detail": detail}));
}
