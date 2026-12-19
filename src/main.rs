mod changes;
mod channel;
mod clock;
mod command_method;
mod config;
mod decide;
mod discovery;
mod envelope;
mod events;
mod facts;
mod guard;
mod hermes_hook;
mod home;
mod hook;
mod identity;
mod inbox;
mod item;
mod log;
mod mcp;
mod moment;
mod node;
mod overview;
mod peers;
mod publish;
mod secrets;
mod sessions;
mod status;
mod topics;
mod tui;
mod wait;

use std::io::{self, Read};
use std::path::PathBuf;
use std::process::exit;

use facts::Facts;
use home::Home;
use item::{Item, Kind};

const USAGE: &str = "usage: heads-up [--home DIR] COMMAND

Set up and pair:
  init NAME                 create this machine's identity and config, and print its device id
  id                        print this machine's device id
  approve DEVICE_ID [NAME]  exchange items with that device, once it approves this one too
  revoke DEVICE_ID|NAME     stop exchanging items with a paired machine, and delete what it sent
  share TOPIC               let items on TOPIC leave this machine (\"*\" shares every topic)
  unshare TOPIC             stop sharing TOPIC
  run                       run the node: find paired machines, sync, run command adapters

Publish:
  publish --agent NAME --topic TOPIC [--kind fact|request|reply] [--key KEY]
          [--reply-to DEVICE:SEQ] [--replaces DEVICE:SEQ]... (TEXT | -)
  publish < item.json

Conflicts (two machines changed one key without seeing each other):
  conflicts                 list every key in conflict, with each side's text
  pick KEY (DEVICE:SEQ | --text TEXT | --retract)
                            decide: replace every side with one side's text, a new text, or nothing

Deliver to an agent:
  pending AGENT             print the items waiting for AGENT, without delivering them
  show DEVICE:SEQ           print one item whole
  wait AGENT                wait for items, print them to stderr and exit 2 (Claude Code asyncRewake)
  hook AGENT EVENT          print items as a Claude Code hook's output
  hermes-hook AGENT [MOMENT]
                            print items as a Hermes Agent hook's output; MOMENT is
                            mid-turn (the default), turn-start or session-start
  mcp AGENT                 serve an MCP server with check_messages and publish tools
  allowed AGENT             exit 0 if the command on stdin may run in a turn that carries items
  readable AGENT            exit 0 if the path on stdin may be read in a turn that carries items

View and decide:
  status                    print the node, the machines, the shared topics and what waits for each agent
  tui                       open a terminal view of machines, items, conflicts and shared topics";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let root = take_home(&mut args);
    if let Err(error) = run(&root, &args) {
        eprintln!("heads-up: {error}");
        exit(1);
    }
}

fn run(root: &PathBuf, args: &[String]) -> io::Result<()> {
    let home = Home::open(root)?;
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["init", name] => {
            config::create(&home, name)?;
            println!("{}", own_id(&home));
        }
        ["id"] => println!("{}", own_id(&home)),
        ["approve", device] => peers::approve(&home, device, None)?,
        ["approve", device, name] => peers::approve(&home, device, Some(name))?,
        ["revoke", who] => {
            let revoked = peers::revoke(&home, who)?;
            println!("revoked {} {}", revoked.peer.name, revoked.peer.id);
            for (key, value) in revoked.still_current {
                println!("still current here, taken from {}: {} = {}", revoked.peer.name, envelope::one_line(&key), envelope::one_line(&value));
            }
        }
        ["share", topic] => topics::share(&home, topic)?,
        ["unshare", topic] => topics::unshare(&home, topic)?,
        ["run"] => {
            let _running = node::lock(&home)?;
            command_method::start(&home)?;
            decide::start(&home, &own_id(&home));
            node::run(home);
        }
        ["publish"] => {
            let item: Item = serde_json::from_str(&read_stdin()?).map_err(|error| io::Error::other(format!("not an item: {error}")))?;
            println!("{}", publish::publish(&home, &own_id(&home), item)?);
        }
        ["publish", rest @ ..] => {
            let config = config::load(&home)?;
            let id = own_id(&home);
            let item = publish::item_from(publish_request(rest)?, &home, &config, &id)?;
            println!("{}", publish::publish(&home, &id, item)?);
        }
        ["conflicts"] => decide::print_conflicts(&home, &own_id(&home))?,
        ["pick", key, "--text", text] => println!("{}", decide::pick(&home, &own_id(&home), key, decide::Choice::Text(text.to_string()))?),
        ["pick", key, "--retract"] => println!("{}", decide::pick(&home, &own_id(&home), key, decide::Choice::Retract)?),
        ["pick", key, side] => println!("{}", decide::pick(&home, &own_id(&home), key, decide::Choice::Side(side.to_string()))?),
        ["allowed", agent] => guard::may_run(&home, agent)?,
        ["readable", agent] => guard::may_read(&home, agent)?,
        ["pending", agent] => print_pending(&home, agent)?,
        ["show", reference] => show(&home, reference)?,
        ["wait", agent] => wait::run(&home, agent)?,
        ["hook", agent, event] => hook::run(&home, agent, event)?,
        ["hermes-hook", agent] => hermes_hook::run(&home, agent, moment::Moment::MidTurn)?,
        ["hermes-hook", agent, moment] => hermes_hook::run(&home, agent, moment::moment_named(moment)?)?,
        ["mcp", agent] => mcp::serve(&home, agent)?,
        ["status"] => overview::print(&home)?,
        ["tui"] => tui::run(&home)?,
        _ => {
            eprintln!("{USAGE}");
            exit(2);
        }
    }
    Ok(())
}

pub fn own_id(home: &Home) -> String {
    identity::load_or_create(&home.identity()).id
}

fn print_pending(home: &Home, agent: &str) -> io::Result<()> {
    let config = config::load(home)?;
    for found in inbox::pending(home, &config, &own_id(home), agent, "")? {
        println!("{}", found.line);
    }
    Ok(())
}

fn show(home: &Home, reference: &str) -> io::Result<()> {
    let own = own_id(home);
    let reference = publish::resolve_ref(home, &own, reference)?;
    let facts = Facts::load(home, &own);
    let entry = facts.find(&reference).ok_or_else(|| io::Error::other(format!("no item {reference} here")))?;
    println!("{}", serde_json::to_string(entry)?);
    Ok(())
}


fn take_home(args: &mut Vec<String>) -> PathBuf {
    if args.first().is_some_and(|flag| flag == "--home") && args.len() >= 2 {
        let root = PathBuf::from(&args[1]);
        args.drain(..2);
        return root;
    }
    if let Some(root) = std::env::var_os("HEADS_UP_HOME") {
        return PathBuf::from(root);
    }
    let user_home = std::env::var_os("HOME").expect("HOME is not set");
    PathBuf::from(user_home).join(".heads-up")
}

fn publish_request(args: &[&str]) -> io::Result<publish::Request> {
    let mut request = publish::Request {
        agent: String::new(),
        topic: String::new(),
        kind: Kind::Fact,
        key: None,
        replaces: Vec::new(),
        in_reply_to: None,
        text: None,
    };
    let mut kind_given = false;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = || words.next().map(|value| value.to_string()).ok_or_else(|| io::Error::other(format!("{word} needs a value")));
        match *word {
            "--agent" => request.agent = value()?,
            "--topic" => request.topic = value()?,
            "--kind" => {
                request.kind = serde_json::from_value(serde_json::Value::String(value()?))
                    .map_err(|_| io::Error::other("--kind is fact, request or reply"))?;
                kind_given = true;
            }
            "--key" => request.key = Some(value()?),
            "--replaces" => request.replaces.push(value()?),
            "--reply-to" => request.in_reply_to = Some(value()?),
            "-" => request.text = Some(read_stdin()?.trim_end_matches('\n').to_string()),
            text if !text.starts_with("--") && request.text.is_none() => request.text = Some(text.to_string()),
            other => return Err(io::Error::other(format!("unknown option {other}"))),
        }
    }
    if request.in_reply_to.is_some() && !kind_given {
        request.kind = Kind::Reply;
    }
    if request.agent.is_empty() || request.topic.is_empty() {
        return Err(io::Error::other("publish needs --agent and --topic"));
    }
    if request.text.is_none() && request.replaces.is_empty() {
        return Err(io::Error::other("publish needs a text, or --replaces to retract an item"));
    }
    Ok(request)
}

fn read_stdin() -> io::Result<String> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    Ok(text)
}
