# adapters

A throwaway prototype of the adapter boundary. A node stores the items its peers publish, and knows nothing about the agents on its own machine. `adapters` sits next to the node: it reads the node's copies of the peers' logs and, for each new entry an agent wants, runs that agent's command with the entry on its input. All that is specific to an agent is a line of config and a small script.

    cargo build
    python3 check.py

## What it does

`adapters --home DIR --config FILE` watches `DIR/peers/<id>.jsonl`, the files a node writes (see [the node contract](../node-contract.md)). Each agent in the config gets its own thread and its own bookmark for each peer, in `DIR/adapters/<agent>/<peer id>`.

For each entry past the bookmark, in order:

1. If the peer or the topic is not on the agent's lists, the bookmark moves past the entry and nothing runs.
2. If the entry is longer than the agent's `max_bytes`, the bookmark moves past it and nothing runs. The entry is never cut short, because the command must get exactly what the peer sent.
3. Otherwise the command runs with the entry's bytes, the line of the peers file with its newline, on stdin. The entry is never part of the arguments, the environment or a file name.
4. The bookmark moves only when the command exits 0. If it fails or runs past `timeout_secs`, the same entry is tried again a second later, so a command can see an entry twice but never misses one.

It prints one JSON line per decision on stdout (`delivered`, `not wanted`, `too large`, `failed`). An unfinished last line in a peers file is ignored until its newline arrives. With `--once` it makes one pass and exits, which is how the test uses it.

## Config

    {
      "agents": [
        {
          "name": "coder",
          "topics": ["model-server"],
          "peers": ["*"],
          "command": ["examples/to-delivery", "delivery", "/tmp/coder-inbox"],
          "max_bytes": 4000
        }
      ]
    }

| key | meaning |
|---|---|
| `name` | Names the bookmark folder. Unique. |
| `topics`, `peers` | What the agent wants. `"*"` means all. An empty list means none. Peers are the ids in the file names. |
| `command` | The program and its arguments, run without a shell. Only you write this; no entry can change it. |
| `max_bytes` | Largest entry, in bytes, that the command is given. |
| `timeout_secs` | Optional, default 120. The command is killed after this long and counts as failed. |

Paths in `command` are relative to where `adapters` runs, so the example above runs from this folder.

## The example adapters

Samples in `examples/`, all with invented names and addresses:

- `to-delivery DELIVERY INBOX` renders the entry as a few lines of text (who stated it, when, the topic and kind, the text) and runs `delivery publish INBOX TEXT`. The [delivery](../delivery) program then puts the text into a running Claude Code or Hermes session. Use it for both with a different INBOX each. The text is an argument of that one command, so it can be seen in `ps`; the shell never parses it.
- `ask-model URL MODEL FACTS NODE NODE_HOME` sends the entry and the contents of a facts file to `URL/v1/chat/completions` with `max_tokens` 4096, and publishes the answer as an item with `kind: reply` and `in_reply_to` through `NODE --home NODE_HOME publish`. Any node that follows the contract works.
- `record-stdin LOG COMMAND...` appends the sha256 of its input to `LOG` and then runs `COMMAND` with the same input. Put it in front of an adapter in the config to see exactly what the adapter was given.

## Add an agent

1. Write a script that reads one entry from stdin and hands the content to your agent in whatever way it takes input. Parse the entry with `jq` or a JSON library, and never put its text in a shell command line. Exit 0 only when the agent has it.
2. Add an agent to the config with its topics, peers, the script as `command`, and a size limit that suits the agent. A small local model may get a smaller limit than a large hosted one.
3. Start `adapters`. Nothing else changes: not the entry, the node, or the `adapters` binary.

A try without any agent:

    mkdir -p /tmp/adapters-demo/peers
    echo '{"from":"abc","seq":1,"item":{"stated_at":"2026-01-05T10:00:00Z","by":"laptop","topic":"model-server","kind":"fact","replaces":[],"text":"laptop now sends temperature 0.2"}}' > /tmp/adapters-demo/peers/abc.jsonl
    echo '{"agents":[{"name":"show","topics":["*"],"peers":["*"],"command":["cat"],"max_bytes":4000}]}' > /tmp/adapters-demo/config.json
    ./target/debug/adapters --home /tmp/adapters-demo --config /tmp/adapters-demo/config.json --once

`cat` prints the entry on stdout, which `adapters` discards, so only the decision line shows. A second run prints nothing, because the bookmark is past the entry.

## Test

`check.py` runs `adapters` on made-up peers files. It checks that the command's input hashes to the entry's line, that each topic and peer filter works, that a failing command or a timeout leaves the bookmark where it was, that an oversized entry is skipped, that an unfinished line is not delivered, and that an entry whose text holds shell syntax does not reach the command's arguments, environment or any file name and creates no file. It also runs `to-delivery` against the `delivery` program and `ask-model` against a stand-in model server and node. It needs `target/debug/delivery` from `../delivery`; `./check` at the repo root builds both.

## Trying it in real sessions

`trial.py` and `hermes_trial.py` in `../delivery` take `--via-adapters CONFIG`. The trial then writes its message as an entry in `peers/` and lets `adapters` deliver it, instead of calling `delivery publish` itself. In CONFIG, `{inbox}` is the run's inbox and `{run}` its folder. `trial.py --allow COMMAND` also lets Claude Code run `COMMAND`, for attack tests. `model_trial.py` does the same for `ask-model`:

    python3 model_trial.py <case-dir> <runs> <results-dir> --node <node> --url <server> --model <name> --facts <file>

`<case-dir>` holds `item.txt` and `correct.txt`, as for the delivery trials.
