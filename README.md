# heads-up

Share context between AI agents on different machines, in real time and peer to peer.

If you use more than one model or agent, on more than one machine, each of them only knows what you told it there. Change something in one place and the others don't find out until something breaks, or until you copy the news across yourself. heads-up is meant to carry it for you.

## The plan

- Each machine runs a small node. Nodes find each other on the local network and connect directly over an encrypted connection. There is no central server.
- Two machines share nothing until you have approved the link on both.
- It is meant for any agent, model or chat. You choose what each one gets, when, and in what form.
- Machines send each other facts and requests, never commands. Each machine decides for itself what to do with them.

## Status

Early: there is nothing to install yet. The only code so far is a throwaway prototype in [prototypes/delivery](prototypes/delivery), which tries out ways to get a message into an agent session that is already open.
