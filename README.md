# heads-up

Share context between AI agents on different machines, in real time and peer to peer.

If you use more than one model or agent, on more than one machine, each of them only knows what you told it there. Change something in one place and the others don't find out until something breaks, or until you copy the news across yourself. heads-up is meant to carry it for you.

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
