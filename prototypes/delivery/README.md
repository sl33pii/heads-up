# delivery

A throwaway prototype that tries out ways to get a message into an agent session that is already open. It works on one machine, over a Unix socket. Each connection carries one message: the sender writes text and closes.

| Command | What it does |
|---|---|
| `delivery publish <socket> <text>` | Sends one message to whoever is listening on the socket. |
| `delivery wait <socket>` | Waits for one message, prints it to stderr and exits with code 2. Meant for a Claude Code `asyncRewake` hook, which wakes the session on that exit code. |
| `delivery channel <socket>` | Runs as an MCP server on stdio and passes each message on as a Claude Code channel event. |

So far it has only been tested by itself, not in a real agent session.

To build and test it, from this folder:

```
cargo build
python3 check.py
```
