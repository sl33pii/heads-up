# heads-up

Share context between AI agents on different machines, in real time and peer to peer.

If you use more than one model or agent, on more than one machine, each of them only knows what you told it there. Change something in one place and the others don't find out until something breaks, or until you copy the news across yourself. heads-up is meant to carry it for you.

![Three terminals. On laptop, heads-up publish sends "The staging database moved to port 5433." on topic deploy and prints 1. On server, the node log shows laptop discovered, connected, and its item received. Below, heads-up wait coder on server prints the item as the agent is given it, and heads-up publish --reply-to answers "Thanks, updated the connection string." Back on laptop, heads-up wait coder prints that answer.](docs/images/send-and-answer.svg)

One item goes from `laptop` to the agent on `server`, and the answer comes back. Here a shell stands in for the agents: `heads-up wait coder` is the command the Claude Code hooks run, and it prints the text the agent is given.

## Use it

You need Linux, a Rust toolchain, python3, and two machines on the same IPv4 network segment. Here they are called `laptop` and `server`. To try it on one computer, use [this recipe](docs/install.md#try-it-on-one-computer). [Install and pair two machines](docs/install.md) explains each step.

1. Install on both machines, from the repository root. The script builds the binary, copies it to `~/.local/bin`, creates the machine's identity, and runs the node as a systemd user service. It ends with the device id (64 hex digits) and the steps left to you, with their commands. `~/.local/bin` must be on your `PATH`; the script warns you if it is not.

       laptop$ scripts/install.sh --name laptop --service
       server$ scripts/install.sh --name server --service

2. Approve each other. Compare the ids over a channel you trust, then give each machine the other's id. One side alone is not enough.

       laptop$ heads-up approve SERVER_ID server
       server$ heads-up approve LAPTOP_ID laptop

3. Share a topic on both machines. A new machine shares nothing.

       heads-up share deploy

4. Open UDP port 21500 and TCP port 21501 [in the firewall](docs/install.md#open-the-ports) on both machines. The service runs the node; without `--service`, run it yourself and leave it running. It prints one JSON line per event.

       heads-up run

   From another terminal, `heads-up status` prints the paired machines and their state, the shared topics, and how many items wait for each agent.

5. Publish an item on `laptop`. It prints the `seq` of the item, and the node sends it at once.

       laptop$ heads-up publish --agent coder --topic deploy "The staging database moved to port 5433."
       1

6. Connect the agent on `server`. For Claude Code, this adds an agent to `config.json` and the hooks to `~/.claude/settings.json`, keeping everything already there; `--uninstall` takes the hooks out again. For Hermes Agent, run `adapters/hermes/install.sh`. [Connect an agent](docs/agents.md) also covers MCP clients and any other program.

       server$ adapters/claude-code/install.sh --agent coder

   For each agent you choose which topics and machines it gets, when (at once, at the next turn, at the next session start, or only when it asks) and in what form, in [its entry in `config.json`](docs/agents.md#the-config).

   To see what waits for the agent without delivering it:

       server$ heads-up pending coder

7. Open the terminal view on either machine. `q` quits.

       heads-up tui

   Screen 1 shows the paired machines and their state, and the devices seen on the network that you have not approved. `a` approves one, and `x` revokes a paired machine, as `heads-up revoke NAME` does.

   ![heads-up tui on server, screen 1 Machines. Paired machines: laptop, connected, at 10.9.0.10. Unpaired devices seen on the network: one device id, discovered at 10.9.0.12, selected.](docs/images/tui-machines.svg)

   Screen 2 lists the items, newest first. `[replaced]` marks a fact that a newer item replaced.

   ![heads-up tui on server, screen 2 Items. Six rows with time, machine, who stated it, topic, kind, reference and text, such as "Uploads are capped at 50 MB." from laptop and "Thanks, updated the connection string." from server. "CI runs on Python 3.12." is marked replaced.](docs/images/tui-items.svg)

   Screen 3 lists the facts that two machines changed without seeing each other. Until you decide, agents get a notice instead of a value. Here `laptop` and `server` disagree on `upload-limit`. `Enter` picks a side, `t` types a new value.

   ![heads-up tui on server, screen 3 Conflicts, showing the sides of upload-limit on topic deploy: laptop says "Uploads are capped at 50 MB.", server says "Uploads are capped at 20 MB."](docs/images/tui-conflict.svg)

   Screen 4 shows the topics this machine shares, and what each agent may read and run in a turn that carries items.

   ![heads-up tui on server, screen 4 Sharing. Shared topics: deploy and ci. Agent coder: allowed paths /srv/app/config, allowed commands curl -s http://127.0.0.1:9000/*.](docs/images/tui-sharing.svg)

   [The terminal view](docs/tui.md) lists every key.

The pictures come from the real program: [docs/images/make.py](docs/images/make.py) runs `laptop`, `server` and `desk` in network namespaces and draws them again.

## The plan

- Each machine runs a small node. Nodes find each other on the local network and connect directly over an encrypted connection. There is no central server.
- Two machines share nothing until you have approved the link on both.
- It is meant for any agent, model or chat. You choose what each one gets, when, and in what form.
- Machines send each other facts and requests, never commands. Each machine decides for itself what to do with them.

## Status

Early. The `heads-up` program in this folder works between machines on one network (tried on two real ones, and tested with three in network namespaces), with Claude Code, Hermes Agent, any MCP client, and any other agent through a command you configure. Each fact carries what it replaces, so agents get the current value, and when two machines change one fact without seeing each other, that fact is held until you pick or a rule you set decides.

- [Install and pair two machines](docs/install.md)
- [How it works](docs/how-it-works.md): the path of one message
- [The terminal view](docs/tui.md): `heads-up tui`
- [Protocol](docs/protocol.md)
- [Connect an agent](docs/agents.md), or write an adapter for a new one
- [Threat model](docs/threat-model.md)

The prototypes that settled the design are in [prototypes](prototypes):

- [delivery](prototypes/delivery): ways to get a message into an agent session that is already open.
- [connect](prototypes/connect): finding other machines on the LAN, approving them, and keeping a copy of their logs over an encrypted connection. The program now uses this code. [connect-iroh](prototypes/connect-iroh), [connect-libp2p](prototypes/connect-libp2p) and [connect-zenoh](prototypes/connect-zenoh) do the same on libraries, for comparison, and [lan-check](prototypes/lan-check) runs the same checks on all of them. They share [one contract](prototypes/node-contract.md).
- [datamodel](prototypes/datamodel): a log per machine against a current-state record, conflicts between machines, and how to store the log.
- [adapters](prototypes/adapters): one item, unchanged, handed to different agents by commands the owner configures.

## License

[Apache 2.0](LICENSE).
