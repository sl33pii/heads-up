use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

use crate::config::{self, When};
use crate::envelope::Answer;
use crate::home::Home;
use crate::inbox;
use crate::item::{Kind, Ref};
use crate::moment::{self, Moment};
use crate::own_id;
use crate::publish::{self, Request};
use crate::sessions;

pub fn serve(home: &Home, agent: &str) -> io::Result<()> {
    if let Ok(config) = config::load(home)
        && let Some(settings) = config.agents.get(agent)
        && settings.when != When::OnRequest
    {
        eprintln!("heads-up: {agent}: \"when\" is {}, but this server hands items over only when the agent calls check_messages", serde_json::to_string(&settings.when)?);
    }
    let mut out = io::stdout();
    for line in io::stdin().lock().lines() {
        let Ok(request) = serde_json::from_str::<Value>(&line?) else { continue };
        let Some(id) = request.get("id") else { continue };
        let response = match handle(home, agent, &request) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}

fn handle(home: &Home, agent: &str, request: &Value) -> Result<Value, Value> {
    match request.get("method").and_then(Value::as_str).unwrap_or("") {
        "initialize" => Ok(initialize_result(request)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(home, agent, request),
        _ => Err(json!({ "code": -32601, "message": "Method not found" })),
    }
}

fn initialize_result(request: &Value) -> Value {
    let version = std::env::var("HEADS_UP_PROTOCOL_VERSION")
        .ok()
        .map(Value::from)
        .or_else(|| request.pointer("/params/protocolVersion").cloned())
        .unwrap_or(Value::Null);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "heads-up", "version": env!("CARGO_PKG_VERSION") },
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "check_messages",
            "description": "Get new items from the agents on your paired machines. Call it at the start of each task and whenever you finish a step.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "publish",
            "description": "Share an item with the agents on your paired machines.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": { "type": "string" },
                    "text": { "type": "string" },
                    "kind": { "type": "string", "enum": ["fact", "request", "reply"] },
                    "key": { "type": "string" },
                    "reply_to": { "type": "string", "description": "the ref of the item you answer, like 3fa9c2d1:7" },
                },
                "required": ["topic", "text"],
            },
        },
    ])
}

fn call_tool(home: &Home, agent: &str, request: &Value) -> Result<Value, Value> {
    let name = request.pointer("/params/name").and_then(Value::as_str);
    let arguments = request.pointer("/params/arguments").cloned().unwrap_or(json!({}));
    let outcome = match name {
        Some("check_messages") => check_messages(home, agent),
        Some("publish") => publish_item(home, agent, &arguments),
        _ => return Err(json!({ "code": -32602, "message": "Unknown tool" })),
    };
    Ok(match outcome {
        Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
        Err(error) => json!({ "content": [{ "type": "text", "text": error.to_string() }], "isError": true }),
    })
}

fn check_messages(home: &Home, agent: &str) -> io::Result<String> {
    let reader = sessions::reader_of(home, agent, &sessions::of_parent(home, agent))?.unwrap_or_default();
    let _turn = inbox::take_turn(home, agent)?;
    sessions::join(home, agent, &reader)?;
    let Some(batch) = moment::due(home, agent, &reader, Answer::Tool, Moment::Asked)? else {
        return Ok("No new messages.".to_string());
    };
    inbox::mark_delivered(home, agent, &reader, &batch.entries, "mcp")?;
    Ok(batch.text)
}

fn publish_item(home: &Home, agent: &str, arguments: &Value) -> io::Result<String> {
    let text_of = |field: &str| arguments.get(field).and_then(Value::as_str).map(str::to_string);
    let required = |field: &str| text_of(field).ok_or_else(|| io::Error::other(format!("{field} is required")));
    let in_reply_to = text_of("reply_to");
    let kind = match text_of("kind") {
        Some(word) => serde_json::from_value(Value::String(word)).map_err(|_| io::Error::other("kind is fact, request or reply"))?,
        None if in_reply_to.is_some() => Kind::Reply,
        None => Kind::Fact,
    };
    let request = Request {
        agent: agent.to_string(),
        topic: required("topic")?,
        kind,
        key: text_of("key"),
        replaces: Vec::new(),
        in_reply_to,
        text: Some(required("text")?),
    };
    let config = config::load(home)?;
    let id = own_id(home);
    let item = publish::item_from(request, home, &config, &id)?;
    let seq = publish::publish(home, &id, item)?;
    Ok(format!("Published as item {}.", Ref { from: id, seq }))
}
