use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::Agent;

/// The entry goes in on stdin only. The command and its arguments come from the config.
pub fn command(agent: &Agent, entry: &[u8]) -> Result<(), String> {
    let mut child = Command::new(&agent.command[0])
        .args(&agent.command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", agent.command[0]))?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let bytes = entry.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes));
    let deadline = Instant::now() + Duration::from_secs(agent.timeout_secs);
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("no exit after {} s", agent.timeout_secs));
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    let _ = writer.join();
    if status.success() { Ok(()) } else { Err(status.to_string()) }
}
