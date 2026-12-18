use std::fs::{self, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::os::unix::process::parent_id;
use std::process::exit;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::changes::Changes;
use crate::clock;
use crate::config;
use crate::envelope::Answer;
use crate::home::Home;
use crate::inbox;
use crate::moment::{self, Moment};
use crate::sessions;

const WAIT_POLL: Duration = Duration::from_millis(100);
const HOOK_INPUT_WAIT: Duration = Duration::from_millis(500);

pub fn run(home: &Home, agent: &str) -> io::Result<()> {
    let session = session_on_stdin();
    let Some(reader) = sessions::reader_of(home, agent, &session)? else { return Ok(()) };
    let waiter = OpenOptions::new().create(true).truncate(false).write(true).open(home.waiter(agent, &reader))?;
    match waiter.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    let turn = inbox::take_turn(home, agent)?;
    sessions::join(home, agent, &reader)?;
    drop(turn);
    let parent = parent_id();
    let mut changes = Changes::new(home);
    while parent_id() == parent {
        // Claude Code starts a waiter beside the hook that marks the session busy, so look only after a pause.
        thread::sleep(WAIT_POLL);
        let config = config::load(home)?;
        let Some(settings) = config.agents.get(agent) else { return Ok(()) };
        if !home.busy(agent, &session).exists()
            && !sessions::marked_within(&home.woken(agent, &reader), Duration::from_secs(settings.min_wake_gap_secs))
            && changes.worth_a_look()
            && let _turn = inbox::take_turn(home, agent)?
            && let Some(batch) = moment::due(home, agent, &reader, Answer::Command, Moment::Arrival)?
        {
            fs::write(home.woken(agent, &reader), clock::now_utc())?;
            sessions::set_mark(&home.peer_turn(agent, &session), true)?;
            eprintln!("{}", batch.text);
            inbox::mark_delivered(home, agent, &reader, &batch.entries, "wait")?;
            // Claude Code wakes the session only when an asyncRewake hook exits with 2.
            exit(2)
        }
    }
    Ok(())
}

fn session_on_stdin() -> String {
    let (sender, input) = mpsc::channel();
    thread::spawn(move || {
        let mut text = String::new();
        let _ = io::stdin().read_to_string(&mut text);
        let _ = sender.send(sessions::id_of(&serde_json::from_str(&text).unwrap_or_default()));
    });
    input.recv_timeout(HOOK_INPUT_WAIT).unwrap_or_default()
}
