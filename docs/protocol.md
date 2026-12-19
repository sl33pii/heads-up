# Protocol

This page is for someone who wants to check the protocol or write another program that speaks it. You do not need it to use heads-up. It describes what two nodes send each other and what each one checks. Every value comes from the code: `discovery.rs`, `channel.rs`, `node.rs`, `item.rs`. The protocol is version 0 and is not stable.

In short: each machine keeps a log, a file with one line per item (message) it published. A line is an entry, and its number in the log is its `seq`. A node is the program that runs on each machine. It announces itself on the local network, connects to the machines its owner approved (its peers), proves who it is, and then each side sends the other the entries of its own log that the other lacks. The protocol knows nothing about agents.

## Layers

1. **Discovery.** A UDP broadcast says where a device might be.
2. **Connection.** A TCP connection, then a Noise XX handshake that proves both device ids.
3. **Messages.** Encrypted records that carry `hello`, `entry` and `ping`.

## Announcement

Each node broadcasts one UDP packet to `255.255.255.255:21500`. The body is a JSON object:

    {"heads-up":0,"device":"3fb2b57f…","port":21501,"started":1797544165701234567}

| Field | Meaning |
|---|---|
| `heads-up` | The protocol version, 0. The receiver does not check it. |
| `device` | The sender's device id: 64 hex digits, its Noise public key. A node ignores an announcement with anything else here. |
| `port` | The TCP port the sender listens on, 21501. |
| `started` | Nanoseconds since the Unix epoch when the node started. |

When it sends:

- every 1 second,
- at once when the machine's own address changes (checked every 100 ms),
- at once, as an answer, when it hears a device that is new, has a new address, or has a new `started`.

A node without an IPv4 address, as during a change of address, sends nothing.

A receiver reads packets of up to 512 bytes, ignores a packet that is not JSON, lacks `device`, `port` or `started`, carries its own id, or comes from the unspecified address `0.0.0.0`, and takes the sender's IP address from the packet's source. Extra fields are ignored. The packet is not signed, so it only suggests an address. Trust comes from the handshake.

A node remembers at most 64 devices that are not in its `approved` file. Once it holds that many, it ignores announcements from any other unapproved device until it restarts: no `discovered` event and no answer. Devices in `approved` are always remembered.

## Who dials

The device with the lower id, comparing the hex strings, dials. The other side only listens. One exception: when a node hears a known peer announce a new address or a new `started`, it dials that address itself. Anyone on the LAN can send an announcement, so the old link stays until a handshake at the new address proves the peer's id, or until the link dies by itself.

A node dials only ids in its own `approved` file. When a connection ends, the next announcement, at most a second later, starts another dial. A dial gives up after 2 seconds if TCP does not connect.

If a connection to a peer already exists from the same IP address, a new announcement from that address does not start another one. A newly made connection replaces an older one for the same peer, and the older one is shut.

## Records

Everything on the TCP connection, in both phases, is a sequence of records:

    +----------+------------------+
    | length   | body             |
    | 2 bytes  | length bytes     |
    | big-end. |                  |
    +----------+------------------+

The body is at most 65535 bytes. A receiver reads the two length bytes, then exactly that many bytes. There is no other framing.

## Handshake

The pattern is `Noise_XX_25519_ChaChaPoly_BLAKE2s`, from the `snow` crate. The prologue is the ASCII bytes `heads-up/0`. Each side's static key is its long-term identity key. The payload of every handshake message is empty.

The dialer is the initiator. Three records pass, with these body sizes:

| Message | From | Noise tokens | Body bytes |
|---|---|---|---|
| 1 | dialer | `e` | 32 |
| 2 | listener | `e, ee, s, es` | 96 |
| 3 | dialer | `s, se` | 64 |

Each side then holds the other's static public key. The peer's device id is that key in lowercase hex. Both the dialer and the listener learn the id this way, so neither needs an id in the announcement to be right.

The dialer checks that the id it reached is the one it meant to dial, and drops the connection if not. The listener has no expectation. After the handshake each side checks that the peer's id is in its own `approved` file. If it is not, the node prints a `refused` event and closes the connection without sending anything. The other side sees the connection end. A node checks again while the connection is open: once the id has left `approved`, it stores no more entries from that peer, and the thread that sends entries, which checks every 50 ms, closes the connection, with a `disconnected` event.

The handshake must finish within 5 seconds of each read and write. A client that connects and sends nothing is dropped after 5 seconds.

## Messages

After the handshake, each side turns the Noise state into transport mode. Each message is one record whose body is the ChaCha20-Poly1305 ciphertext of the message, 16 bytes longer than the message. The nonce is a counter, one per direction, that starts at 0 and goes up by 1 for each record. The associated data is empty. A record that fails to decrypt ends the connection.

The largest message is 65519 bytes. A sender refuses a larger one.

A message is one type byte, then a body:

| Type | Byte | Body |
|---|---|---|
| `hello` | `H` (0x48) | A JSON object `{"have": N, "last": M}`. |
| `entry` | `E` (0x45) | One entry as JSON, with no newline. |
| `ping` | `P` (0x50) | Nothing. |

A receiver ignores a message of any other type, and a `hello` after the first one.

### hello

Each side sends one `hello` first, before it reads one. `have` is the highest `seq` the sender holds from the log of the machine it is talking to, or 0. The peer then sends every entry of its own log with a `seq` above `have`, in order, followed by new entries as they are appended. `last` is the highest `seq` in the sender's own log. A `hello` that has no integer `have` ends the connection, and so does a first message of another type. `last` is optional, so a node that does not send it still syncs.

When the peer's `last` is above what the receiver holds, the receiver writes the marker `catching-up/ID` in its home. It deletes the marker and prints `caught-up` once it has stored `seq` `last`, or when the link ends. While any marker younger than 30 s exists, the inbox hands nothing to agents, so an agent never gets a fact from the middle of a catch-up that a later entry replaces. A node deletes all markers when it starts.

That holds for one peer at a time. With several, one may be caught up while another, which has a newer value, has not said `hello` yet. So a node also writes `peers-awaited` when it starts and when it gets a first link after having none, and removes it once every approved peer is linked and caught up. While that file is younger than 2 s, the inbox hands nothing to agents.

After the hello, the node registers the link, prints a `connected` event, and runs two threads, one that sends and one that receives.

### entry

The sender reads its own `log.jsonl` and sends each complete line as the body of an `entry`. It sends only lines that parse as an entry. It polls the file every 50 ms for new lines.

### ping

A side that has sent nothing for 1 second sends a `ping`. A side that receives nothing for 3 seconds ends the connection. A `ping` has no reply and no effect except to keep the connection alive.

## What a receiver checks

For each `entry` from the peer, in this order (`Node::store`):

1. **Size and shape.** The line must be at most 16384 bytes and must parse as an entry. Otherwise the connection ends.
2. **From.** `from` must equal the peer's authenticated id. An entry that claims another device ends the connection. For now, nobody relays another machine's entries.
3. **Seq.** `seq` must be 1 or more.
4. **Duplicate.** If `seq` is not above the highest `seq` stored for that peer, the line must equal byte for byte the line stored at that position. If it does, nothing changes. If it does not, the node prints `{"event":"equivocation","peer":ID,"seq":N}`, writes the reason to `blocked/ID`, and ends the connection. While that file exists, the node refuses the peer after the handshake with `{"event":"refused","peer":ID,"reason":"blocked","file":PATH}` and does not dial it.
5. **Full.** If the copy `peers/ID.jsonl` already holds `max_peer_log_bytes` or more (64 MiB by default), the node drops the entry and keeps the connection. It also deletes `catching-up/ID`, because it will never catch up. Dropping comes before the order check, so the entries that follow a dropped one do not end the connection.
6. **Order.** Otherwise `seq` must be exactly the highest stored plus 1. A gap ends the connection.
7. **Store.** The line is appended to `peers/ID.jsonl`, synced to disk, and a `received` event is printed.

The node never reads the item's `text`. After equivocation the node keeps the first entry and blocks the peer until the owner deletes `blocked/ID`.

## Entry and item

An entry is a JSON object:

    {"from":"3fb2b57f…","seq":1,"item":{"stated_at":"2026-12-17T21:49:36Z","by":"coder on laptop","topic":"deploy","kind":"fact","replaces":[],"text":"The staging database moved to port 5433."}}

| Field | Type | Meaning |
|---|---|---|
| `from` | string | The device id of the log's owner. |
| `seq` | integer | 1, 2, 3 ... with no gaps in one log. Set by the owner when it appends. |
| `item` | object | What is stated, below. |

An item:

| Field | Type | Meaning |
|---|---|---|
| `stated_at` | string | UTC time of publishing, like `2026-12-17T21:49:36Z`. |
| `by` | string | Who stated it, as `AGENT on MACHINE`. The sender chooses it, so a receiver trusts it no more than the text. |
| `topic` | string | A label. Agents filter on it. |
| `kind` | string | `fact`, `request` or `reply`. |
| `key` | string, optional | A name for the fact the item states. Two current facts with one key that do not replace each other are a conflict; see [how it works](how-it-works.md#current-facts-and-conflicts). |
| `replaces` | array of refs | Entries this item supersedes. A replaced entry is never handed to an agent. `publish --key` fills it with that key's current entries when you give no `--replaces`. |
| `in_reply_to` | ref, optional | The entry this item answers. `publish` refuses a reply whose `in_reply_to` is itself a reply, so two agents cannot answer each other forever; a follow-up question is a `request` with `in_reply_to`. |
| `decision` | boolean, optional | Written only when true: the entry is an owner's pick or a standing rule's decision. Rules never act on a conflict that has a decision on one side. |
| `text` | string or null | The content. `null` with `replaces` retracts the replaced entries. |

A receiver ignores unknown fields when it parses an entry, and stores the line as it arrived.

### Refs

A ref names one entry: `{"from":"3fb2b57f…","seq":1}`, with the whole device id. On the command line and in the envelope a ref is written `DEVICE:SEQ`, and the envelope shortens the device to its first 8 digits. `publish --reply-to` and `--replaces` accept any unambiguous prefix of your id or an approved device's id, and store the whole id.

## Limits

| Limit | Value | Where |
|---|---|---|
| One entry line | 16384 bytes | `item::MAX_ENTRY_BYTES`, checked at publish and at receive |
| The copy of one peer's log | 64 MiB, and at most one entry more | `max_peer_log_bytes` in `config.json`, not part of the wire |
| One record body | 65535 bytes | `channel::MAX_RECORD` |
| One message | 65519 bytes | the record body less the 16-byte tag |
| Announcement read | 512 bytes | `discovery.rs` |
| Unapproved devices remembered | 64 | `peers.rs` |
| Text given to one agent | `max_chars` of the agent, default 4000 | `config.rs`, not part of the wire |

## Timeouts and timers

| Value | Duration |
|---|---|
| TCP connect | 2 s |
| Handshake and hello, each read and write | 5 s |
| Silence on an open connection | 3 s |
| Ping when idle | 1 s |
| Poll of the own log | 50 ms |
| Announcement | 1 s, and at once on a change |
| Address check | 100 ms |

## Not yet

- Entries are not signed. That is why a node cannot pass on another machine's entries, and why each connection only carries its two owners' logs.
- There is no version negotiation. The prologue and the announcement carry `0`; a node of another version fails at the handshake.
- There is no rate limit. A peer can send entries as fast as the link allows.
- Discovery is IPv4 broadcast on one segment.
- A node accepts a connection from any address and runs the handshake before it checks approval, so a stranger learns that a node exists and its id.
