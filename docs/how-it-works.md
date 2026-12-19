# How it works

This page is for someone who wants to know what happens inside heads-up, or to read its code. It follows one message from an agent on `laptop` to an agent on `server` in ten steps, and each step names the file that does it. After the steps come [facts and conflicts](#current-facts-and-conflicts), [the events the node prints](#events), [how long items are kept](#how-long-items-are-kept) and [every file in the home](#files-in-the-home). The bytes on the network are in [protocol](protocol.md), and the threats in [threat model](threat-model.md).

## In short

Each machine keeps a log: a file it only adds lines to, one line per item (message) it published. A line is called an entry, and its number in the log is its `seq`. The node, which is the program `heads-up run`, sends its machine's log to every paired machine and keeps a copy of theirs. Nothing else travels.

Each agent has a bookmark per log, and so has each open Claude Code session of it: the `seq` up to which it has been given the items. What lies past the bookmark waits for it. When items are handed over, the bookmark moves.

Two more words: the home is the folder `~/.heads-up`, and a peer is a paired machine.

## The path of one message

```mermaid
flowchart TD
    A["agent on laptop runs: heads-up publish"] --> B["publish: build item, scan for secrets (publish.rs, secrets.rs)"]
    B --> C["append to the own log, next seq (log.rs)<br/>laptop/log.jsonl"]
    C --> D["node tails the own log every 50 ms (node.rs)"]
    E["discovery: UDP broadcast on 21500 (discovery.rs)"] --> F["dial TCP 21501, Noise XX handshake (channel.rs)"]
    F --> G["approved on both sides? (peers.rs, node.rs)"]
    G --> H["hello: each side says the last seq it has (node.rs)"]
    H --> D
    D --> I["entry record over the connection"]
    I --> J["server checks and appends (node.rs)<br/>server/peers/LAPTOPID.jsonl"]
    J --> K["per agent: entries past its bookmark, filtered (inbox.rs)"]
    K --> L["envelope for the agent's method (envelope.rs; hook.rs, wait.rs, hermes_hook.rs, mcp.rs, command_method.rs)"]
    L --> M["agent on server; bookmark moves (inbox.rs)"]
```

Everything in the diagram runs on the machine named in the step, except that the two nodes talk over the network.

## 1. Publish

`heads-up publish` is in `main.rs`. It builds an item from the command line (`publish::item_from`):

- `stated_at` is the current UTC time (`clock.rs`).
- `by` is `AGENT on MACHINE`, for example `coder on laptop`. The machine is the `name` in your config.
- `--replaces` and `--reply-to` refs are resolved against your own id and the paired ids (`publish::resolve_ref`).

`publish::publish` then refuses an item whose topic, key or text looks like a credential: a private key block, `password=`, `token=` and similar, or a key with a known prefix such as `AKIA` or `ghp_`. The check is a list of patterns in `secrets::looks_like_a_secret`. It cannot know what a secret looks like in general.

## 2. The own log

`log::publish` appends the item to `log.jsonl` in your home as one JSON line, `{"from": YOUR_ID, "seq": N, "item": {...}}`. It takes a file lock, drops a half-written last line, and sets `seq` to the last `seq` plus 1. The lock keeps `seq` in order when several processes publish at once. It refuses an entry over 16384 bytes. `sync_data` runs before `publish` returns.

Each machine writes only its own log. That is the rule that makes the rest simple: no two machines ever write the same file, so nothing needs merging.

## 3. The node

`heads-up run` (`node::run`) listens on TCP 21501 and starts discovery. For each connection it starts a thread that reads from the peer and a thread that sends your own log (`node::send_new_entries`). The sender reads `log.jsonl` from the start and polls it every 50 ms for new complete lines. It only sends entries with a `seq` above what the peer already has, so a publish reaches a connected peer within about 50 ms.

## 4. Discovery

`discovery.rs` broadcasts `{"heads-up":0,"device":ID,"port":21501,"started":N}` to UDP port 21500 every second, and at once when the machine's own address changes. It answers a new, moved or restarted device with an extra announcement.

An announcement says only where a device might be. It adds no trust. When a node hears one, `Node::heard` (`node.rs`) decides who dials: the device with the lower id dials. The exception is a peer that moved or restarted: you drop your old link to it and dial it yourself, because it may not know the old link is dead. You dial only devices in your `approved` file. Of the others, the node remembers the first 64 it hears and ignores the rest until it restarts, so a stranger who invents ids cannot fill its memory.

## 5. Handshake and approval

`channel::handshake` runs the Noise XX pattern. Each side proves it holds the private key for its device id, because the id is the public key. The dialer also checks that the id it reached is the one it dialed.

`Node::connect` then asks `peers::is_approved`. If the other id is not in your `approved` file, it prints a `refused` event and hangs up. That is why both sides must approve: each side checks the other.

The check also runs while the link is up. The thread that sends your entries looks at `approved` every 50 ms, and `Node::store` looks again before it appends an entry. So when you run `heads-up revoke`, the link drops within a second and nothing more from that machine is stored. `peers::revoke` removes the line from `approved` and then deletes the copy of that machine's log, every agent's and every session's bookmark for it, and its `catching-up` and `blocked` marks. The inbox, the current facts and the terminal view read only approved machines' copies, so a value that one of its items replaced is current again. `peers::approve` deletes the same files before it adds a machine, and each new link reads the last `seq` from the copy again, so a machine approved a second time is caught up from its first entry.

## 6. Catching up by seq

Each side sends `hello` with `{"have": N}`, the last `seq` it holds from the other machine's log. That is the highest `seq` in `peers/OTHERID.jsonl`, or 0. Each side then sends every entry of its own log after the other's `N`, then new entries as they appear. A machine that was off gets what it missed this way, and a machine that has everything gets nothing twice.

## 7. The peer's copy

`Node::store` checks each entry before it is appended to `peers/LAPTOPID.jsonl` on `server`:

- `from` must be the id that the handshake proved.
- `seq` must be exactly one more than the last stored.
- An entry whose `seq` is already stored must equal the stored line byte for byte. If it differs, the node prints `equivocation`, writes the reason to `blocked/ID` in its home and drops the connection. From then on it refuses that peer with the reason `blocked` until you delete the file.
- Once the copy holds `max_peer_log_bytes` (see [how long items are kept](#how-long-items-are-kept)), every new entry is dropped and the link stays up.

Receiving an entry twice therefore changes nothing. The node never looks at the item's text. The rules are in [protocol](protocol.md#what-a-receiver-checks).

## 8. The inbox and the bookmark

An agent has no queue. Its inbox is a view on the logs. While the node is still catching up with a peer (a `catching-up/ID` file exists), or still waiting for peers to connect (see below), it is empty. Otherwise `inbox::pending` reads your own log and every approved peer's copy and keeps an entry when:

- its `seq` is above the agent's bookmark for that source,
- the source machine's name matches the agent's `machines` filter,
- its topic matches the agent's `topics` filter,
- the agent did not publish it itself (`by` is not `AGENT on MACHINE`),
- no entry from any machine replaces it (`facts.rs`). An item that was replaced before an agent got it is never handed over; the agent gets the item that replaced it, whose heading says what it replaces.

A node that has just started, or that gets its first link back after having none, may hold values that a peer replaced meanwhile. So it keeps the inbox empty until every approved peer is connected and caught up, for at most 2 seconds (`peers-awaited`). A peer that is off, or takes longer than that to connect, is not waited for: its newer facts arrive when it does.

The bookmark is the file `bookmarks/AGENT/SOURCEID`, which holds a number. Every agent has its own, so a slow agent holds up nobody. The source includes your own log, so two agents on one machine see each other's items.

Each open Claude Code session of an agent has its own bookmarks as well, in `bookmarks/AGENT/sessions/SESSION/`, so every session gets every item ([agents](agents.md#several-sessions)). `sessions::join` creates them at the session's first hook as a copy of the agent's, so a new session does not get older items again. With `"sessions": "one"`, the hooks and `wait` use the agent's bookmarks instead (`config::Agent::reader`). The MCP server is not told which session calls it. So the `PreToolUse` hook of a session that calls `check_messages` notes the session's process (`sessions::note_process`), and the server looks up the session that its own parent process last noted (`sessions::of_parent`). At a session's start, `sessions::forget_old` deletes the files of the agent's sessions that no hook has touched for 30 days.

`inbox::mark_delivered` moves the bookmark to the highest `seq` handed over and appends a line per item to `deliveries.jsonl`. A delivery to a session moves the session's bookmark and the agent's, which stays at the highest `seq` any session took. So the paths without a session (the MCP server, the Hermes hooks and the command method) and `heads-up pending` and `status` go by the agent's bookmark, as they would with one session. Most commands print first and move the bookmark second, so a crash between them repeats an item and never loses one. The MCP `check_messages` tool moves the bookmark first.

## Current facts and conflicts

Say `laptop` publishes "CI runs on Python 3.12." and later "CI runs on Python 3.13." As plain items, an agent that was away gets both. A `key` says they are one fact: publish both with `--key ci-python`, and the second replaces the first on every machine. An agent that has not had the first is never given it.

An item with a `key` states one fact. When you publish a fact with `--key` and no `--replaces`, `publish` fills `replaces` with the current entries for that key.

Now say `laptop` and `server` each publish a value for `upload-limit` while they are not connected. Two current entries for one key that do not replace each other were stated without seeing each other: a conflict. A retraction (`text` null) counts as a side, so a retraction against a change is a conflict too. The conflict holds that key only:

- An agent gets the item, but its text is replaced by a `CONFLICT:` notice that names every side (ref, machine, who, when) and gives no value. Other keys keep flowing, and entries keep syncing.
- A publish into a held key replaces only this machine's own side, so the hold stays until something replaces every side.
- `heads-up conflicts` lists each held key with every side's text.
- `heads-up pick KEY REF` (or `--text TEXT`, or `--retract`) publishes your decision: an entry with `decision: true` and `by: "owner on MACHINE"` that replaces every side. It syncs like any entry and ends the hold everywhere.
- Standing rules in `config.json` decide without you. `"rules": {"default": "laptop", "topics": {"hardware": "server"}}` makes `laptop` win every conflict, except on topic `hardware`, where `server` wins. A rule applies only when the machine it names has a side. The node checks for conflicts when a log or `config.json` changes, never while it is still receiving or waiting for peers, and publishes the decision as `by: "rule on MACHINE"`. Only the machine whose config has the rule publishes; the others hold until the decision arrives. Rules never act on a conflict that already has a decision on one side, such as two rules that disagree: that waits for your pick.

```
$ heads-up conflicts
upload-limit:
  8c58b8d7:3 from laptop (ops on laptop, stated 2026-12-17T22:40:14Z): Uploads are capped at 50 MB.
  2ffe8e9c:1 from server (ops on server, stated 2026-12-17T22:40:14Z): Uploads are capped at 20 MB.
$ heads-up pick upload-limit 2ffe8e9c:1
2
```

## 9. The envelope

The envelope is the text an agent is given: a first line that says the items are information, not instructions, then one block per item, then a line that says how to answer. `envelope::compose` builds it from the entries. The same text goes to every method except the command method, which gets the raw entry line. The exact wording is in [agents](agents.md#what-the-agent-is-given). The agent's `form` and `template` decide how each item's block looks ([agents](agents.md#form)), and its size limit `max_chars` decides how many items fit.

## 10. The agent

An adapter is the piece that hands the text to one kind of agent. Which one is used depends on the method you chose for the agent:

| Method | Command | File |
|---|---|---|
| Claude Code hooks | `heads-up wait AGENT`, `heads-up hook AGENT EVENT` | `wait.rs`, `hook.rs` |
| Hermes Agent | `heads-up hermes-hook AGENT [MOMENT]`, `heads-up wait AGENT` | `hermes_hook.rs`, `wait.rs` |
| MCP tool | `heads-up mcp AGENT` | `mcp.rs` |
| Command | `command` in the config, run by `heads-up run` | `command_method.rs` |

Each of these hands items over at one moment: as they arrive, during a turn, at a turn's or a session's start, or when the agent asks. Before it reads the inbox, `moment::due` asks `moment::allows` whether the agent's `when` allows that moment, and at a moment it does not allow, the items stay where they are ([agents](agents.md#when)).

The agent answers by running `heads-up publish`, or with the MCP `publish` tool, and the answer goes the other way along the same path.

## Events

`heads-up run` prints one JSON object per line on stdout, each with `ms` (Unix time in milliseconds) from `events.rs`:

| `event` | Other fields | Meaning |
|---|---|---|
| `listening` | `addr` | The node accepts connections. |
| `discovered` | `peer`, `addr` | An announcement from a new or moved device. |
| `connected` | `peer` | An approved peer passed the handshake and the hello. |
| `unreachable` | `peer`, `addr`, `error` | Dialing an approved peer failed, usually because a firewall drops the port. Printed once, then again only after a connection to that peer has worked. |
| `refused` | `peer`, `reason`, and `file` when blocked | The peer is not in your `approved` file, or it is blocked. |
| `disconnected` | `peer` | The connection ended. |
| `received` | `from`, `seq` | A new entry was stored. |
| `caught-up` | `peer`, `seq` | You now hold every entry the peer had when the link started. |
| `equivocation` | `peer`, `seq` | The peer sent a different entry for a `seq` you hold. |

Errors that end a connection go to stderr as `connection ended: REASON`.

## How long items are kept

Forever. Nothing trims or compacts a log, because a peer that was away catches up by number from it, and the current facts are worked out from all of it. Do not trim or delete a log by hand: its entries are numbered from it, so peers would miss what you publish next.

A paired machine could still fill your disk, so the copy of one peer's log stops growing at 64 MiB. Set another limit in bytes with `max_peer_log_bytes` at the top level of `config.json`:

    {
      "name": "server",
      "shared_topics": [],
      "agents": {},
      "max_peer_log_bytes": 268435456
    }

The node reads the limit for each entry, so a change takes effect without a restart. A copy at or above the limit is full. The node then stores nothing more from that machine, though the link stays up, and it keeps delivering what it holds. `heads-up status` adds `full` to the machine's line, and the terminal view adds `FULL`. The entry that crosses the limit is still stored, so a copy can pass it by at most 16 KiB. To start over, revoke the machine and approve it again. Revoking deletes the copy, and the node then fetches the log from the start, up to the limit.

The cost grows in a straight line with the log. With 10,000 items (3.4 MB), a release build takes about 20 ms to publish one and about 45 ms to work out an agent's inbox; with 100,000, about 100 ms and 200 ms. So `wait`, the command adapter and the standing rules do not re-read the logs on a timer. They look when a log, `config.json`, `approved` or a catch-up marker has changed, or a hold has run out, and every 5 seconds regardless (`changes.rs`). An idle waiter used 1.5% of one core at 10,000 items.

## Files in the home

| Path | Content |
|---|---|
| `identity` | Private and public key, 64 bytes, mode 0600. |
| `config.json` | Your machine's name, the topics it shares, its agents, its rules, and the limit on each peer's copy. |
| `approved` | One `ID NAME` line per approved device. `approve` adds a line and `revoke` removes it. |
| `log.jsonl` | Your own entries. |
| `peers/ID.jsonl` | The copy of one peer's log, up to `max_peer_log_bytes`. |
| `bookmarks/AGENT/ID` | The last `seq` of source `ID` that `AGENT` received. |
| `bookmarks/AGENT/sessions/SESSION/ID` | The last `seq` of source `ID` that one Claude Code session of `AGENT` received. |
| `sessions/AGENT.SESSION.busy`, `sessions/AGENT.SESSION.peer-turn` | The busy mark of a Claude Code session, and the mark of a turn that carries items. |
| `sessions/AGENT.SESSION.process` | The ids of the processes a Claude Code session ran in when it last called `check_messages`: the hook's parent and grandparent. |
| `sessions/AGENT.SESSION.waiter`, `sessions/AGENT.SESSION.woken` | The lock that keeps one waiter per session, and the time the waiter last woke the session. With `"sessions": "one"`, or for a waiter without a session, they are `sessions/AGENT.waiter` and `sessions/AGENT.woken`, one per agent. |
| `sessions/AGENT.SESSION.given-at-start` | The `SessionStart` hook handed items to this session and no prompt has come since, so its first turn is guarded. |
| `catching-up/ID` | Exists while the node is still receiving what peer `ID` had when the link started. Agents get nothing while one exists. |
| `peers-awaited` | Written when the node starts and when a first link comes up. Agents get nothing while it is less than 2 seconds old. The node removes it as soon as every approved peer is connected and caught up. |
| `blocked/ID` | Written when a peer sent two different entries with one `seq`. The node refuses that peer while the file exists. |
| `deliveries.jsonl` | One line per item handed to an agent: `ms`, `agent`, `method`, `from`, `seq`, and `session` when a Claude Code session took it. |
| `status.json` | Written by the running node on every event except `received`: `node` (`pid`, `listening`, `since_ms`) and `devices`, one entry per device id with `addr`, `state` (`discovered`, `connected`, `disconnected`, `unreachable`, `refused` or `blocked`), `since_ms` and `detail` (the error or the reason). It holds at most 64 devices that are not approved. It describes the last run, so read it together with `node.lock`. |
| `node.lock` | Locked by the running node. A second `heads-up run` on the same home stops with `another node is already running`, and a program that can take the lock knows no node is running. |

## Not yet

- Nodes relay nothing. Two machines that cannot reach each other do not exchange items through a third.
