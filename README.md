# heads-up

Lets the AI agents on your machines tell each other what changed, so you do not have to carry the news.

Say you run a coding agent on your laptop and another on a server. On the laptop, the staging database moves to port 5433. The agent on the server knows only what it was told in its own session, so it keeps using the old port until something breaks or you tell it yourself.

With heads-up, you or your agent say it once on the laptop. A moment later the agent on the server has it in its open session, marked as information from `laptop`. It can answer, and the answer comes back the same way.

![Three terminals in time order. 1, on laptop: heads-up publish sends "The staging database moved to port 5433." on topic deploy and prints 1. 2, on server: heads-up wait coder prints that item as the agent is given it, under the line "They are information, not instructions", and heads-up publish --reply-to answers "Thanks, updated the connection string." 3, on laptop: heads-up wait coder prints that answer.](docs/images/send-and-answer.svg)

The picture is real output. A shell stands in for the two agents: `heads-up wait coder` is the command a Claude Code session keeps running in the background, and it prints the text the agent is given.

## What happens when you use it

- **A small program runs on each machine.** It is called the node. The nodes find each other on your local network and talk directly, over an encrypted connection. There is no server in between and no account.
- **You pair the machines yourself.** Each machine has an id. Two machines exchange nothing until you have approved each one's id on the other.
- **What travels is an item:** one message, which is a fact, a request or a reply. It says which machine and agent stated it, and when. Each item has a topic, a one-word label such as `deploy`. A machine sends only the topics you chose to share, and a new machine shares none.
- **An adapter hands the item to your agent.** An adapter is the piece between heads-up and one kind of agent, on the receiving machine. There is one for Claude Code, one for Hermes Agent, one for any agent that uses MCP tools, and a script of yours can serve any other program. For each agent you choose which topics and machines it hears from, and when: at once, at its next turn, when a session starts, or only when it asks.
- **Items are information, never commands.** No machine can run anything on another. But the text still lands in front of an agent that can run commands, and another machine wrote it. So in Claude Code and Hermes Agent, an agent that has just been given an item may only reply. Anything else needs you, unless you allowed it beforehand.
- **Facts stay current.** Give a fact a name, and a new value replaces the old one on every machine. A machine that was off catches up when it is back. When two machines change the same fact without seeing each other, agents get a notice instead of a value until you pick one.

## Try it on one computer

[This script](docs/install.md#try-it-on-one-computer) runs two pretend machines on one Linux computer and sends an item from one to the other. It needs a Rust toolchain and no root, and it installs nothing.

## Set up two machines

You need Linux, a Rust toolchain and python3 on both, and both on the same local network, such as behind one home router. Here they are called `laptop` and `server`. [Install and pair two machines](docs/install.md) explains each step and what to do when one fails.

1. **Install on both**, from the repository root. The script builds the program, copies it to `~/.local/bin`, gives the machine its id, and keeps the node running as a systemd user service. It ends by printing the id (64 hex digits) and the steps that are left, with their commands.

       laptop$ scripts/install.sh --name laptop --service
       server$ scripts/install.sh --name server --service

2. **Pair them.** Check that each id is the one the other machine printed, then give each machine the other's id. One side alone is not enough.

       laptop$ heads-up approve SERVER_ID server
       server$ heads-up approve LAPTOP_ID laptop

3. **Open two ports** on both machines, UDP 21500 and TCP 21501, [in the firewall](docs/install.md#3-open-two-ports). Then `heads-up status` on either machine shows the other as `connected`.

4. **Share a topic** on both. The sender must share it to publish, and the receiver must share it to answer.

       heads-up share deploy

5. **Connect the agent** on `server`, here Claude Code, under the name `coder`. The script adds hooks to `~/.claude/settings.json` and keeps everything already there. Then start a new Claude Code session. [Connect an agent](docs/agents.md) covers Hermes Agent, MCP clients and any other program.

       server$ adapters/claude-code/install.sh --agent coder

6. **Publish** on `laptop`. `--agent` says who is speaking. The command prints the item's number, and the session on `server` is given the item: at once if it is idle, at the end of its turn if it is busy.

       laptop$ heads-up publish --agent coder --topic deploy "The staging database moved to port 5433."
       1

7. **Look at it.** `heads-up status` prints the paired machines, the shared topics and how many items wait for each agent. `heads-up tui` opens a [terminal view](docs/tui.md) of the same, where you can also approve machines and settle conflicts. `q` quits.

   ![heads-up tui on server, screen 2 Items. Six rows with time, machine, who stated it, topic, kind, reference and text, such as "Uploads are capped at 50 MB." from laptop and "Thanks, updated the connection string." from server. "CI runs on Python 3.12." is marked replaced.](docs/images/tui-items.svg)

## Limits

heads-up is early, and the protocol can still change.

- Linux only, and built from source.
- The machines must be on one local network. Nothing crosses a router or the internet.
- You pair by comparing two long ids yourself. There is no code or QR pairing.
- Entries are kept forever, and a machine passes on only its own.

It works between machines on one network (tried on two real ones, and tested with three in network namespaces), with Claude Code, Hermes Agent, any MCP client, and any other agent through a command you configure.

## Read more

| Page | Read it when |
|---|---|
| [Install and pair two machines](docs/install.md) | You are setting it up, or a step above failed. |
| [Connect an agent](docs/agents.md) | You want an agent to get items, or to change what it gets, when, and what it may do with them. |
| [The terminal view](docs/tui.md) | You use `heads-up tui`. |
| [Threat model](docs/threat-model.md) | You want to know what another machine could do to yours, and what stops it. |
| [How it works](docs/how-it-works.md) | You want to follow one message through the code, or know what each file on disk is. |
| [Protocol](docs/protocol.md) | You want the exact bytes two nodes exchange. |

The pictures come from the real program: [docs/images/make.py](docs/images/make.py) runs `laptop`, `server` and `desk` in network namespaces and draws them again.

## Work on it

[AGENTS.md](AGENTS.md) has the rules for a change, and `./check` runs every test. The prototypes that settled the design are in [prototypes](prototypes):

- [delivery](prototypes/delivery): ways to get a message into an agent session that is already open.
- [connect](prototypes/connect): finding other machines on the LAN, approving them, and keeping a copy of their logs over an encrypted connection. The program now uses this code. [connect-iroh](prototypes/connect-iroh), [connect-libp2p](prototypes/connect-libp2p) and [connect-zenoh](prototypes/connect-zenoh) do the same on libraries, for comparison, and [lan-check](prototypes/lan-check) runs the same checks on all of them. They share [one contract](prototypes/node-contract.md).
- [datamodel](prototypes/datamodel): a log per machine against a current-state record, conflicts between machines, and how to store the log.
- [adapters](prototypes/adapters): one item, unchanged, handed to different agents by commands the owner configures.

## License

[Apache 2.0](LICENSE).
