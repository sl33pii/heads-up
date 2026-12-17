# connect-zenoh

A throwaway `node` built on Zenoh 1.10, for comparison with our own connection code. It follows [`../node-contract.md`](../node-contract.md): same commands, files and events.

    cargo build --release
    python3 ../lan-check/check.py target/release/node RESULTS_DIR
    python3 forge_check.py target/release/node target/release/forge RESULTS_DIR

## What it uses

| Job | Where it comes from |
|---|---|
| Discovery with no addresses | Zenoh multicast scouting (UDP, `224.0.0.224:7446`), peer mode. Peers answer a scout at once, so two nodes connect within about 10 ms of starting. |
| Encryption | Zenoh `tls` links, mutual TLS (`enable_mtls`). |
| Device id | 64 hex characters: the raw ed25519 public key. The node's self-signed certificate has the id as its common name. |
| Approval | Our code builds the TLS trust anchors and the access control (ACL) rules from `DIR/approved`. |
| Request and reply, framing, reconnecting to a scouted peer | Zenoh queryable and `get`, publisher and subscriber. |
| Catch-up, files, events | Our code. |
| Following an address change | Our code (`supervisor.rs`). |

## Approval

Zenoh has four things that could carry it:

- **`usrpwd` and `pubkey` authentication.** Not used. They authenticate with a shared user list or RSA keys, and neither fits a device id that is a public key.
- **TLS and QUIC with certificates.** Used. It authenticates both ends and encrypts.
- **ACL rules.** Used, for what TLS cannot say (below).
- **Zenoh's own peer id (`zid`).** Not authenticated; Zenoh says so itself. We never trust it.

Real authentication, from TLS:

- Every node trusts exactly the ed25519 keys in its own `approved` and no certificate authority. Zenoh wants certificates as trust anchors, so `Home::trust_anchors` builds one per approved id from the id alone: subject `CN=<id>`, the key from the id, signed by a throwaway key. Certificate validation takes the key and subject of an anchor and does not check its signature, so a device's own self-signed certificate verifies against it.
- Both sides check the other, so a connection exists only if each has the other in `approved`. An unapproved node fails the TLS handshake and Zenoh drops the link. It receives no Zenoh message, not even a subscription.
- The id a node reports as `connected` is the common name of the certificate that TLS verified (`Link::auth_identifier`), never something the peer sent.

Real authorisation, from ACL (generated from `approved`, matched on the verified common name):

- Zenoh's key space is shared by every node on the mesh. Nothing stops an approved node C from publishing on `headsup/<A's id>/live`, or from answering queries on `headsup/<A's id>/log/**`, and so writing entries into B's copy of A's log. For every owner id (each approved device and ourselves) one rule denies `put`, `delete`, `reply` and `declare_queryable` on `headsup/<owner>/**` coming in from every other approved device. A device can therefore only speak for its own id.
- This is the control run in `forge_check.py`. C is approved by A and B and runs `target/release/forge`, which publishes a forged entry as A and answers A's queries with it. With ACL B's copy of A equals A's log. Without the ACL block (built by replacing `if !approved.is_empty() {` with `if false && !approved.is_empty() {` in `open`), the forged entry is in B's file:

```
PASS B's copy of A: 302 bytes; forged text present: False; equals A's log: True []
FAIL B's copy of A: 109 bytes; forged text present: True; equals A's log: False ["B copy of A: entries differ from the publisher's log"]
```

Only filtering, in our code:

- The subscriber ignores samples from ids that are not approved and entries whose `from` differs from the id in the key. With TLS and ACL in place these should never fire.
- The `refused` event is printed if a verified link carries an id that is not in `approved`. TLS rejects such a peer before Zenoh reports anything, so this does not happen, and **this node never prints `refused` for a stranger**. Zenoh does not tell the application about a failed handshake, and the certificate's id is not available before the handshake succeeds.

Trust anchors and ACL are read once when a Zenoh session opens. `supervisor.rs` watches `DIR/approved` and restarts the session process when it changes, so `approve` works while `run` is running (tried: B approves A 4 s after both started, and they connect at once).

## Catch-up

- Each node runs a queryable on `headsup/<own id>/log/**`. A query carries `after=N`; the answer is one reply per entry, key `headsup/<own id>/log/<seq>`, in order. Distinct keys keep Zenoh from merging replies.
- A node pulls from a peer when the peer connects, every 2 s from every connected peer, and whenever a live sample does not continue its copy. `N` is the last `seq` in `peers/<id>.jsonl`, read from the file, so a restart, a kill and a reconnect take the same path.
- Live delivery: a node polls its `log.jsonl` every 25 ms and publishes each new entry on `headsup/<own id>/live`. A subscriber on `headsup/*/live` stores an entry if its `seq` is the last plus one; otherwise it pulls.
- An entry is stored only if `from` is the sender and `seq` is exactly the last plus one, under one lock, so the pull and the live path cannot both store it. `received` is printed after `fsync`.
- A pull has no page size: the peer answers the whole range. 2000 entries of 1 KB went through in one query in the kill check.

Not tried:

- **Advanced pub/sub (history and recovery).** Its history is a cache in the publisher's memory and its sequence numbers belong to the session, so they are not our `seq` and do not survive a restart. A catch-up from a file would still be ours.
- **Storages.** They need the storage-manager plugin to hold the log, and `log.jsonl` is already the log.

## Address change

Zenoh reads the machine's interface list once per process and binds its scouting sockets to it. After B's address changed, a session in the same process neither sent nor heard scouts. `Session::close`, dropping the session and `exec` of the same binary each blocked for about 10 s, the link lease, with a Zenoh `tx` thread spinning on the dead link. So `run` is a supervisor (`supervisor.rs`, 34 lines) that starts the same binary as `session`, and kills and replaces it when the address chosen by the route to the multicast group, or `approved`, changes. The session exits if its parent does.

Consequences: B prints no `disconnected` when it restarts, A prints it when the old link times out (10 s) or is closed. Interface changes that do not change the address of the default route are not noticed.

## What Zenoh gave and what we wrote

Free: scouting and connecting, TLS with client certificates, framing, the request and reply with streaming, the link events with the verified common name, rules matched on that name, reconnection of a scouted peer after a drop (not tried with both processes alive).

Ours: everything in the table's last three rows, the anchors from bare ids (`files.rs`), the ACL rules, the check that entries continue the copy, and the restart supervisor.

Where Zenoh made it harder than plain code:

- Trust has to be certificates, so an id-only device list becomes a synthesised anchor per id. A plain Noise XX handshake with the id as static key needs none.
- Anchors and ACL are fixed when the session opens, so `approve` needs a restart of the session.
- A node with an empty `approved` cannot start Zenoh (a TLS listener needs an anchor), so we give it one whose key nobody has.
- No `refused` event, no way to see a stranger.
- The shared key space needs the ACL block. Our own and the libp2p versions store whatever comes over a connection under the id of the peer at the other end, so they cannot be forged this way.
- The interface list is read once per process, so address changes need a restart of the process.
- Zenoh keeps its own peer ids and links, so `connected` and `disconnected` have to be rebuilt from `session.info().links()` after every link event: counting events was wrong when two nodes dialled each other at the same moment and two links existed.
- Link events are behind Zenoh's `unstable` feature.

Where it made it easier:

- Discovery: about 7 ms after start against about 2 s with libp2p's mDNS in `delivery` (`connected` row below).
- Catch-up is a queryable of 10 lines and a `get` of 25; no request types, no page limit, no framing.
- No address bookkeeping: no list of known addresses, no redial timer.
- The authenticated common name arrives with the link; no handshake code.

## Numbers

Measured on one development machine.

- Packages in `Cargo.lock`: 319, our crate included (318 dependencies).
- Release build, wall clock, after `rm -rf target`: 39.2 s (267 s CPU).
- Binary `target/release/node`: 16.6 MB (16 646 296 bytes), not stripped. `forge` is built too.
- Our code: 472 lines of Rust (`main.rs` 36, `files.rs` 179, `node.rs` 223, `supervisor.rs` 34). The test tools are not counted: `src/bin/forge.rs` 27 lines, `forge_check.py` 36.

## Test output

`../lan-check/check.py` three times; each run passed 7 of 7. Third run:

```
1 delivery           PASS  connected 8 ms (both 8 ms); received median 25 ms max 27 ms; file median 26 ms max 27 ms  (10.1s)
2 ip-change          PASS  B moved to 10.9.0.100; received after 744 ms  (0.8s)
3 stranger           PASS  no leaks (C: 0 peers files, D: 0, A-D one-sided)  (4.3s)
4a catch-up SIGTERM  PASS  last received 6 ms after start; copy equals A's log  (1.1s)
4b catch-up SIGKILL  PASS  last received 8 ms after start; copy equals A's log  (1.1s)
5 kill mid-transfer  PASS  killed with 179 of 2000 stored; final copy equals A's log (2000 entries, A has 2000)  (9.2s)
6 peers files        PASS  7 peers files verified after the checks  (0s)
7 of 7 passed
```

Across the three runs: `received` median 14 to 25 ms (the 25 ms poll of `log.jsonl` sets it), `ip-change` 717 to 746 ms (250 ms to see the new address, 500 ms of Zenoh's scouting delay), kill mid-transfer stopped with 1, 8 and 179 entries stored.

Earlier builds failed `ip-change` (Zenoh does not follow the address change in one process) and `delivery` twice (both nodes printed `disconnected` mid-check and did not reconnect for the rest of it; the cause was probably the per-link counting described above, which was replaced before the runs shown here, and I did not reproduce it with the old code). The supervisor and the link rebuild are the fixes for these two.
