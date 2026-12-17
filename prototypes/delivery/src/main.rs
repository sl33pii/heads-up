mod adapter;
mod mcp;
mod store;

use std::io::Read;
use std::thread;
use std::time::Duration;

use serde_json::{json};

use store::Store;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[1..] {
        ["publish", dir, "-"] => publish(dir, &read_stdin()),
        ["publish", dir, text] => publish(dir, text),
        ["wait", dir, consumer] => wait(dir, consumer),
        ["hook", dir, consumer, event] => hook(dir, consumer, event),
        ["hermes-hook", dir, consumer] => hermes_hook(dir, consumer),
        ["channel", dir, consumer] => {
            mcp::channel(Store::new(dir), consumer.to_string());
            Ok(())
        }
        ["mcp", dir, consumer, outbox] => {
            mcp::tools(Store::new(dir), consumer.to_string(), Store::new(outbox));
            Ok(())
        }
        _ => {
            eprintln!(
                "usage: delivery publish <dir> (<text> | -)\n       delivery wait <dir> <consumer>\n       delivery hook <dir> <consumer> <EventName>\n       delivery hermes-hook <dir> <consumer>\n       delivery channel <dir> <consumer>\n       delivery mcp <dir> <consumer> <outbox-dir>"
            );
            std::process::exit(1);
        }
    };
    if let Err(error) = result {
        eprintln!("delivery: {error}");
        std::process::exit(1);
    }
}

fn publish(dir: &str, text: &str) -> std::io::Result<()> {
    println!("{}", Store::new(dir).publish(text)?);
    Ok(())
}

fn wait(dir: &str, consumer: &str) -> std::io::Result<()> {
    let store = Store::new(dir);
    loop {
        let items = store.pending(consumer)?;
        if !items.is_empty() {
            eprintln!("{}", adapter::text(&items));
            store.deliver(consumer, &items, "wait")?;
            // Claude Code wakes the session only when an asyncRewake hook exits with 2.
            std::process::exit(2);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn hook(dir: &str, consumer: &str, event: &str) -> std::io::Result<()> {
    drain_stdin()?;
    let store = Store::new(dir);
    let items = store.pending(consumer)?;
    if !items.is_empty() {
        let output = if event == "Stop" {
            json!({ "decision": "block", "reason": adapter::text(&items) })
        } else {
            json!({
                "hookSpecificOutput": {
                    "hookEventName": event,
                    "additionalContext": adapter::text(&items),
                }
            })
        };
        println!("{output}");
        store.deliver(consumer, &items, "hook")?;
    }
    Ok(())
}

fn hermes_hook(dir: &str, consumer: &str) -> std::io::Result<()> {
    drain_stdin()?;
    let store = Store::new(dir);
    let items = store.pending(consumer)?;
    let output = if items.is_empty() {
        json!({})
    } else {
        json!({ "context": adapter::text(&items) })
    };
    println!("{output}");
    store.deliver(consumer, &items, "hermes-hook")
}

fn read_stdin() -> String {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).expect("cannot read stdin");
    text.trim_end_matches('\n').to_string()
}

fn drain_stdin() -> std::io::Result<()> {
    std::io::stdin().read_to_end(&mut Vec::new()).map(|_| ())
}

