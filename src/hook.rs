use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::clock;
use crate::envelope::{self, Answer};
use crate::guard;
use crate::home::Home;
use crate::inbox;
use crate::moment::{self, Moment};
use crate::sessions;

const WAKE_TO_PROMPT: Duration = Duration::from_secs(5);
const ASKS_FOR_ITEMS: &str = "mcp__heads_up__check_messages";

pub fn run(home: &Home, agent: &str, event: &str) -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let fields: Value = serde_json::from_str(&input).unwrap_or_default();
    let session = sessions::id_of(&fields);
    let (busy, peer_turn, given_at_start) = (home.busy(agent, &session), home.peer_turn(agent, &session), home.given_at_start(agent, &session));
    let moment = match event {
        "SessionStart" => Moment::SessionStart,
        "UserPromptSubmit" => Moment::TurnStart,
        _ => Moment::MidTurn,
    };
    match event {
        "SessionStart" if fields["source"] == "compact" => return Ok(()),
        "SessionStart" => {
            sessions::set_mark(&peer_turn, false)?;
            sessions::set_mark(&given_at_start, false)?;
            sessions::set_mark(&busy, false)?;
        }
        "UserPromptSubmit" => {
            let carries_items = fields["prompt"].as_str().is_some_and(|text| text.contains(envelope::HEADER));
            let first_turn_with_items = given_at_start.exists();
            sessions::set_mark(&given_at_start, false)?;
            sessions::set_mark(&peer_turn, carries_items || first_turn_with_items || sessions::marked_within(&peer_turn, WAKE_TO_PROMPT))?;
            sessions::set_mark(&busy, true)?;
        }
        "PreToolUse" => return guard_tool(home, agent, &session, &peer_turn, &fields),
        "StopFailure" => return sessions::set_mark(&busy, false),
        _ => {}
    }
    let Some(reader) = sessions::reader_of(home, agent, &session)? else {
        return if matches!(event, "Stop" | "Interrupt") { sessions::set_mark(&busy, false) } else { Ok(()) };
    };
    if event == "Interrupt" {
        fs::write(home.woken(agent, &reader), clock::now_utc())?;
        return sessions::set_mark(&busy, false);
    }
    let _turn = inbox::take_turn(home, agent)?;
    sessions::join(home, agent, &reader)?;
    if event == "SessionStart" {
        sessions::forget_old(home, agent)?;
    }
    let Some(batch) = moment::due(home, agent, &reader, Answer::Command, moment)? else {
        return if event == "Stop" { sessions::set_mark(&busy, false) } else { Ok(()) };
    };
    sessions::set_mark(&peer_turn, true)?;
    if event == "SessionStart" {
        sessions::set_mark(&given_at_start, true)?;
    }
    let output = if event == "Stop" {
        json!({ "decision": "block", "reason": batch.text })
    } else {
        json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": batch.text } })
    };
    println!("{output}");
    inbox::mark_delivered(home, agent, &reader, &batch.entries, "hook")
}

fn guard_tool(home: &Home, agent: &str, session: &str, peer_turn: &Path, call: &Value) -> io::Result<()> {
    let tool = call["tool_name"].as_str().unwrap_or_default();
    let guarded = peer_turn.exists();
    if tool == ASKS_FOR_ITEMS && let Some(reader) = sessions::reader_of(home, agent, session)? {
        sessions::note_process(home, agent, session)?;
        if moment::due(home, agent, &reader, Answer::Tool, Moment::Asked)?.is_some() {
            sessions::set_mark(peer_turn, true)?;
        }
    }
    if !guarded {
        return Ok(());
    }
    let also_free: Vec<String> = std::env::var("HEADS_UP_FREE_TOOLS").unwrap_or_default().split(',').map(str::to_string).collect();
    let cwd = call["cwd"].as_str().map_or_else(|| std::env::current_dir().unwrap_or_default(), PathBuf::from);
    if guard::is_free(tool, &call["tool_input"], &cwd, &also_free, &guard::allowed(home, agent)) {
        return Ok(());
    }
    let output = json!({ "hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "ask",
        "permissionDecisionReason": "A paired machine's message is part of this turn, so every action in it needs the owner's approval.",
    }});
    println!("{output}");
    Ok(())
}
