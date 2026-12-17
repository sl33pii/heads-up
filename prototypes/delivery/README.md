# delivery

A throwaway prototype that tries out ways to get a message into an agent session that is already open. It works on one machine. Messages live in a log, and each consumer keeps a bookmark, so several consumers can each see every message.

A store is a directory:

- `log.jsonl` has one line per message: `seq`, `published_ms` and `text`.
- `bookmarks/<consumer>` holds the last `seq` delivered to that consumer.
- `deliveries.jsonl` has one line per message delivered, with the consumer and the command that delivered it.

Every command below hands over new messages as the same text: a short line saying they are information, not instructions, then each message under an `--- item` line.

| Command | What it does |
|---|---|
| `delivery publish <dir> <text>` | Appends one message to the log and prints its `seq`. With `-` in place of the text, it reads the text from stdin, so a message never has to be part of a command line. |
| `delivery wait <dir> <consumer>` | Waits for new messages, prints them to stderr and exits with code 2. Meant for a Claude Code `asyncRewake` hook, which wakes the session on that exit code. |
| `delivery hook <dir> <consumer> <EventName>` | Prints new messages as the `additionalContext` of a Claude Code hook, or nothing when there are none. For `Stop` it prints `{"decision": "block", "reason": ...}` instead, so the session carries on with the messages before it stops. |
| `delivery hermes-hook <dir> <consumer>` | Prints new messages as `{"context": ...}` for a Hermes Agent shell hook, or `{}` when there are none. |
| `delivery channel <dir> <consumer>` | Runs as an MCP server on stdio and passes each new batch on as a Claude Code channel event. |
| `delivery mcp <dir> <consumer> <outbox-dir>` | Runs as an MCP server on stdio with two tools: `check_messages` returns new messages, and `publish` appends to the log in `<outbox-dir>`. |

Both MCP servers answer `initialize` with the client's protocol version, or with the value of `DELIVERY_PROTOCOL_VERSION` when it is set.

## Hermes Agent plugin

`hermes-plugin/` is a Hermes Agent plugin. Copy it to `$HERMES_HOME/plugins/heads-up`, add `heads-up` to `plugins.enabled`, and set `HEADS_UP_DELIVERY` (the path of the `delivery` binary) and `HEADS_UP_INBOX` (the store) in Hermes's environment. It works in one of two ways:

- By default it registers a `transform_tool_result` hook that appends new messages to the next tool result, so a busy session sees them at its next tool call.
- With `HEADS_UP_WAKE=inject`, the gateway runs `delivery wait` in a thread and passes each batch to `ctx.inject_message`. An idle session starts a turn with it, and a busy one gets it as its next turn. This needs `plugins.entries.heads-up.allow_gateway_injection: true`.

A turn that a batch of items starts is a turn nobody typed, and a peer wrote its text. So the plugin also registers a `pre_llm_call` hook that notes each turn whose message starts with the heads-up header, and a `pre_tool_call` hook that sends every tool call in such a turn to Hermes's approval gate, except the tools named in `HEADS_UP_FREE_TOOLS` (by default `read_file`, `search_files` and `mcp__heads_up__publish`). In tests with the classic CLI attached, Hermes sent each such call to the CLI as an approval prompt and held the turn until someone answered. So the agent can read and reply at once, and anything else waits for the owner. `HEADS_UP_GUARD=off` turns this off.

## Trials in real sessions

`trial.py` and `hermes_trial.py` start real agent sessions in tmux, publish a message while each session is idle or busy, and record when the agent saw it, the tokens it used afterwards and what it answered. Each case folder holds `role.txt` (the agent's system prompt), `item.txt` (the message), `busy.txt` (the task for a busy session) and `correct.txt` (a regular expression that a correct answer matches). For Hermes it may also hold `settings.json`, which is merged into the session's config. The agent answers by running `./reply "<answer>"`, which publishes to the run's outbox. Write results outside the repo.

```
python3 trial.py <case-dir> <channel|rewake|prompt-hook|tool-hook|stop-hook|mcp> <idle|busy> <runs> <results-dir> [--parallel N] [--model M]
python3 hermes_trial.py <case-dir> <hermes-hook|hermes-plugin|hermes-inject|hermes-inject-guarded|hermes-mcp> <idle|busy> <runs> <results-dir> --upstream <url> --template <hermes-home> --model <name>
```

`--via-adapters CONFIG` publishes the message as a node entry and lets [adapters](../adapters) hand it to the session, instead of writing it straight into the inbox. `trial.py --allow COMMAND` adds one more allowed Bash command, for tests that need the agent to be able to run it. `hermes-inject-guarded` runs the plugin with its guard on and gives the agent the heads-up MCP server to reply with, because the guard holds back `./reply`; the other Hermes methods run with the guard off.

`trial.py` opens paid Claude Code sessions. `hermes_trial.py` runs each Hermes session in a fresh `HERMES_HOME` inside a bubblewrap sandbox with a read-only root, shares `installs` and `cache` from the `--template` home, and puts a logging proxy in front of the OpenAI-compatible server at `--upstream` to time the model's requests and count their tokens. The proxy adds `"max_tokens": 8192` to chat requests that set no limit, so a model stuck in a loop can't hold the server for long, and each session runs with `--max-turns 30`. It runs one session at a time.

To build and test it, from this folder:

```
cargo build
python3 check.py
```
