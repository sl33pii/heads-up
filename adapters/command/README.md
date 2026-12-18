# Command method

This folder is for connecting a program that heads-up has no adapter for. You write a script, and the node (`heads-up run`) runs it for each new item (message) from your other machines, with the item on its standard input. It takes a line of config and no change to heads-up. Two example scripts are here.

## Config

In `config.json` in the heads-up home, give an agent a `command`:

    {
      "name": "laptop",
      "agents": {
        "assistant": {
          "topics": ["model-server"],
          "machines": ["*"],
          "max_chars": 8000,
          "timeout_secs": 600,
          "command": ["adapters/command/ask-model", "http://127.0.0.1:9000", "small-model", "/etc/server-facts.txt", "assistant", "heads-up", "/srv/heads-up"]
        }
      }
    }

| key | meaning |
|---|---|
| `command` | The program and its arguments, started without a shell. Only you write it; no item can change it. |
| `topics`, `machines` | What the agent wants; `"*"` means all. |
| `max_chars` | Longest entry the command is given, default 4000. A longer entry is skipped, marked as delivered, and named on stderr. The command never gets a cut-short entry. |
| `timeout_secs` | Default 600. After this long the command is killed and counts as failed. |
| `when` | Leave it out, or `"now"`. The command runs as items arrive, so for any other value `heads-up run` does not run it and says so on stderr. |

## What the command gets

- The entry as one JSON line, the same line as in the log, followed by a newline, on stdin. Nothing about it goes into the arguments, the environment or a file name.
- Exit 0 means the agent has it, and the bookmark moves. Any other exit, or a timeout, makes `heads-up run` try the same entry again a second later and hold back the later ones. A command can see an item twice and never misses one.
- One line on stderr per run. The command's own stdout is discarded.
- Items the agent published itself are not given back to it.

`heads-up run` reads the config again on each pass, so a changed `command`, filter or limit applies without a restart. An agent added to the config is picked up within a second.

## Add an agent

1. Write a script that reads one entry from stdin and hands it to your agent. Parse it with `jq` or a JSON library, and never put its text in a shell command line. Exit 0 only when the agent has it.
2. To answer, publish with `heads-up --home DIR publish --agent NAME --topic TOPIC --reply-to DEVICE:SEQ -`, with the answer on stdin.
3. Add the agent to `config.json` with its topics, machines, limits and the script as `command`.

## Examples

- `ask-model URL MODEL FACTS AGENT HEADS_UP HOME` sends the item and the contents of a facts file to an OpenAI-compatible endpoint (`URL/v1/chat/completions`, needs `curl` and `jq`) and publishes the answer as a reply to the item. It skips items that are replies themselves, because a reply cannot answer a reply.
- `append-to-file FILE [KEEP]` keeps a section of `FILE`, such as `AGENTS.md`, between the lines `<!-- heads-up:begin -->` and `<!-- heads-up:end -->`, with one line per item and the newest `KEEP` (default 20). It adds the section at the end if the file has none. This is the file method as a command.

`tests/commands_check.py` runs the examples and the rules above.
