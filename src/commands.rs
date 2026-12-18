use std::collections::{BTreeMap, HashSet};
use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::changes::Changes;
use crate::config::{self, Agent, When};
use crate::deliver::{self, Moment};
use crate::home::Home;
use crate::inbox::{self, Pending};

const IDLE_POLL: Duration = Duration::from_millis(100);
const RETRY_AFTER: Duration = Duration::from_secs(1);
const RETRY_AT_LEAST_EVERY: Duration = Duration::from_secs(60);
const FINISH_POLL: Duration = Duration::from_millis(10);

pub fn start(home: &Home) -> io::Result<()> {
    if home.config().exists() {
        config::load(home)?;
    }
    let home = Arc::new(home.clone());
    thread::spawn(move || watch(home));
    Ok(())
}

fn watch(home: Arc<Home>) {
    let mut running = HashSet::new();
    let mut told = BTreeMap::new();
    loop {
        if let Ok(config) = config::load(&home) {
            let held_back: BTreeMap<String, When> = config
                .agents
                .iter()
                .filter(|(_, agent)| agent.command.is_some() && !may_run(agent))
                .map(|(name, agent)| (name.clone(), agent.when))
                .collect();
            for (name, when) in &held_back {
                if told.get(name) != Some(when) {
                    let when = serde_json::to_string(when).unwrap_or_default();
                    eprintln!("heads-up: {name}: \"when\" is {when}, but the command method hands items over only as they arrive, so its command does not run");
                }
            }
            told = held_back;
            for (name, agent) in &config.agents {
                if agent.command.is_some() && running.insert(name.clone()) {
                    let (home, name) = (home.clone(), name.clone());
                    thread::spawn(move || serve(&home, &name));
                }
            }
        }
        thread::sleep(RETRY_AFTER);
    }
}

fn serve(home: &Home, name: &str) {
    let id = crate::own_id(home);
    let mut changes = Changes::new(home);
    let mut retry_in = RETRY_AFTER;
    loop {
        let Ok(config) = config::load(home) else {
            thread::sleep(RETRY_AFTER);
            continue;
        };
        let Some(agent) = config.agents.get(name).filter(|agent| agent.command.is_some() && may_run(agent)) else {
            thread::sleep(IDLE_POLL);
            continue;
        };
        if changes.worth_a_look() {
            for item in inbox::pending(home, &config, &id, name, "").unwrap_or_default() {
                if !deliver(home, name, agent, &item) {
                    thread::sleep(retry_in);
                    retry_in = (retry_in * 2).min(RETRY_AT_LEAST_EVERY);
                    changes.look_again();
                    break;
                }
                retry_in = RETRY_AFTER;
                if changes.worth_a_look() {
                    changes.look_again();
                    break;
                }
            }
        }
        thread::sleep(IDLE_POLL);
    }
}

fn may_run(agent: &Agent) -> bool {
    deliver::allows(agent.when, Moment::Arrival)
}

fn deliver(home: &Home, name: &str, agent: &Agent, item: &Pending) -> bool {
    let reference = item.entry.reference();
    if item.line.chars().count() > agent.max_chars {
        eprintln!("heads-up: {name}: skipped {reference}: {} characters, more than max_chars {}", item.line.chars().count(), agent.max_chars);
        return mark(home, name, item);
    }
    match run(agent, &item.line) {
        Ok(()) => {
            eprintln!("heads-up: {name}: delivered {reference}");
            mark(home, name, item)
        }
        Err(reason) => {
            eprintln!("heads-up: {name}: {reference} failed, trying again: {reason}");
            false
        }
    }
}

fn mark(home: &Home, name: &str, item: &Pending) -> bool {
    let Ok(_turn) = inbox::take_turn(home, name) else { return false };
    inbox::mark_delivered(home, name, "", std::slice::from_ref(&item.entry), "command").is_ok()
}

fn run(agent: &Agent, line: &str) -> Result<(), String> {
    let command = agent.command.as_deref().unwrap_or_default();
    let program = command.first().ok_or("command is empty")?;
    let mut child = Command::new(program)
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let bytes = format!("{line}\n").into_bytes();
    let writer = thread::spawn(move || stdin.write_all(&bytes));
    let deadline = Instant::now() + Duration::from_secs(agent.timeout_secs);
    let status = loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) => break status,
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("no exit after {} s", agent.timeout_secs));
            }
            None => thread::sleep(FINISH_POLL),
        }
    };
    let _ = writer.join();
    if status.success() { Ok(()) } else { Err(status.to_string()) }
}
