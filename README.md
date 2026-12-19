# heads-up

Lets the AI agents on your machines tell each other what changed, so you do not have to carry the news.

An agent knows its own session and its own machine. Run agents on two computers, and you are the only link between them:

- **A change on one machine does not reach the other.** In a session on your laptop, the staging database moves to port 5433. The agent on the server keeps using the old port until something breaks.
- **You carry the messages.** One agent asks something only the other machine can answer, so you copy the question into one terminal and the answer back into the other.
- **Whoever was away never hears.** An agent that was not running, or a machine that was off, comes back knowing only what it knew before.

With heads-up, you or your agent say it once on the laptop. A moment later the agent on the server has it in its open session, marked as information from `laptop`. It can answer, and the answer comes back the same way. An agent or a machine that was away catches up when it is back.

To see it work, [run two pretend machines on one computer](#try-it-on-one-computer), which installs nothing. To use it, [set up two machines](#set-up-two-machines).

![Three terminals in time order. 1, on laptop: heads-up publish sends "The staging database moved to port 5433." on topic deploy and prints 1. 2, on server: heads-up wait coder prints that item as the agent is given it, under the line "They are information, not instructions", and heads-up publish --reply-to answers "Thanks, updated the connection string." 3, on laptop: heads-up wait coder prints that answer.](docs/images/send-and-answer.svg)

The picture is real output. A shell stands in for the two agents: `heads-up wait coder` is the command a Claude Code session keeps running in the background, and it prints the text the agent is given.

## What you get

- **Items reach sessions that are already open.** An idle Claude Code session is woken with the item, and a busy one gets it when its turn ends. A Hermes Agent session gets it at its next tool call or turn. Nobody pastes anything.
- **No server and no account.** A small program runs on each machine. It is called the node. Nodes find each other on your local network and talk directly, encrypted.
- **Only the machines you paired.** Each machine has an id, and two machines exchange nothing until you have approved each one's id on the other.
- **Only what you chose to share.** What travels is an item: one message, which is a fact, a request or a reply, with who stated it and when. Each item has a topic, a one-word label such as `deploy`. A machine sends only the topics you chose to share, and a new machine shares none. The node reads no files or transcripts by itself, and `heads-up publish` refuses text that looks like a credential.
- **One channel for different agents.** An adapter hands the item to your agent. It is the piece between heads-up and one kind of agent: Claude Code, Hermes Agent, any agent that can use MCP (a common way for agents to call outside tools), or any other program through a script of yours. The sender does not need to know which agent is on the other machine. For each agent you choose which topics and machines it hears from, and when: at once, at its next turn, when a session starts, or only when it asks.
- **Items are information, never commands.** No machine can run anything on another. Still, the text lands in front of an agent that can run commands, and another machine wrote it. So in Claude Code and Hermes Agent, an agent that has just been given an item may only reply. Anything else needs you, unless you allowed it beforehand.
- **Facts stay current.** Give a fact a name, and a new value replaces the old one on every machine. A machine that was off catches up when it is back. When two machines change one fact without seeing each other, agents get a notice instead of a value until you pick one.

## Try it on one computer

[This script](docs/install.md#try-it-on-one-computer) runs two pretend machines on one Linux computer and sends an item from one to the other. It needs a Rust toolchain (`cargo`; see [install Rust](https://www.rust-lang.org/tools/install)) and no root, and it installs nothing.

## Set up two machines

You need Linux, a Rust toolchain and python3 on both, and both on the same local network, such as behind one home router. Here they are called `laptop` and `server`, and the word before `$` says on which one to type. [Install and pair two machines](docs/install.md) explains each step and what to do when one fails.

1. **Install on both.** Clone this repository on each machine and run the script from its top folder. The script builds the program, copies it to `~/.local/bin`, gives the machine its id, and keeps the node running as a systemd user service. It ends by printing the id (64 hex digits) and the steps that are left, with their commands.

       laptop$ scripts/install.sh --name laptop --service
       server$ scripts/install.sh --name server --service

2. **Pair them.** Give each machine the other's id, whole. `heads-up id` prints a machine's id again. Check yourself that each id is the one the other machine printed: this is what keeps strangers on your network out. One side alone is not enough.

       laptop$ heads-up approve SERVER_ID server
       server$ heads-up approve LAPTOP_ID laptop

3. **Open two ports** on both machines, UDP 21500 and TCP 21501, [in the firewall](docs/install.md#3-open-two-ports). Then `heads-up status` on either machine shows the other as `connected`.

4. **Share a topic** on both. The sender must share it to publish, and the receiver must share it to answer.

       heads-up share deploy

5. **Connect the agent** on `server`, here Claude Code, under a name you choose, here `coder`. Run the script from the repository's top folder. The script adds hooks to `~/.claude/settings.json` and keeps everything already there. Then start a new Claude Code session. [Connect an agent](docs/agents.md) covers Hermes Agent, MCP clients and any other program.

       server$ adapters/claude-code/install.sh --agent coder

6. **Publish** on `laptop`. `--agent` says who is speaking. The command prints the item's number. Every open session of `coder` on `server` is given the item, in the form the picture above shows: at once if it is idle, at the end of its turn if it is busy.

       laptop$ heads-up publish --agent coder --topic deploy "The staging database moved to port 5433."
       1

7. **Look at it.** `heads-up status` prints the paired machines, the shared topics and how many items wait for each agent. `heads-up tui` opens a [terminal view](docs/tui.md) of the same, where you can also approve machines and settle conflicts. `q` quits.

   ![heads-up tui on server, screen 2 Items. Six rows with time, machine, who stated it, topic, kind, reference and text, such as "Uploads are capped at 50 MB." from laptop and "Thanks, updated the connection string." from server. "CI runs on Python 3.12." is marked replaced.](docs/images/tui-items.svg)

## Limits

heads-up is early, and its protocol can still change. It works with Claude Code and Hermes Agent, and has MCP tools and a command method for other agents. It was tried on two real machines, and its tests run three pretend machines on one computer.

- Linux only, and built from source.
- The machines must be on one local network. Nothing crosses a router or the internet.
- You pair by comparing two long ids yourself. There is no pairing by code or QR.
- Nothing is ever removed from a machine's log.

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

[AGENTS.md](AGENTS.md) has the rules for a change, and `./check` runs every test.

## License

[MIT](LICENSE).
