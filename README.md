# heads-up

Share context between AI agents on different machines, in real time and peer to peer.

If you use more than one model or agent, on more than one machine, each of them only knows what you told it there. Change something in one place and the others don't find out until something breaks, or until you copy the news across yourself. heads-up is meant to carry it for you.

## The plan

- Each machine runs a small node. Nodes find each other on the local network and connect directly over an encrypted connection. There is no central server.
- Two machines share nothing until you have approved the link on both.
- It is meant for any agent, model or chat. You choose what each one gets, when, and in what form.
- Machines send each other facts and requests, never commands. Each machine decides for itself what to do with them.

## Status

Early: there is nothing to install yet. The code so far is throwaway prototypes, each answering one design question:

- [delivery](prototypes/delivery): ways to get a message into an agent session that is already open.
- [connect](prototypes/connect): finding other machines on the LAN, approving them, and keeping a copy of their logs over an encrypted connection. [connect-iroh](prototypes/connect-iroh), [connect-libp2p](prototypes/connect-libp2p) and [connect-zenoh](prototypes/connect-zenoh) do the same on libraries, for comparison, and [lan-check](prototypes/lan-check) runs the same checks on all four. They share [one contract](prototypes/node-contract.md).
- [datamodel](prototypes/datamodel): a log per machine against a current-state record, conflicts between machines, and how to store the log.
- [adapters](prototypes/adapters): one item, unchanged, handed to different agents by commands the owner configures.

[docs/threat-model.md](docs/threat-model.md) lists who could attack and what stops them.
