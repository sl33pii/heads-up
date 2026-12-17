# connect-libp2p

A throwaway `node` built on rust-libp2p 0.57, for comparison with our own connection code. It follows [`../node-contract.md`](../node-contract.md): same commands, files and events.

    cargo build --release
    python3 ../lan-check/check.py target/release/node RESULTS_DIR

## What it uses

| Job | Where it comes from |
|---|---|
| Discovery with no addresses | libp2p `mdns` (multicast, IPv4 only). Query every second. |
| Encryption and device id | `noise` (XX) over `tcp` and `yamux`. Device id is the `PeerId`, from an ed25519 key in `DIR/key`. |
| Request and reply on one connection | `request_response` with the `json` codec. One protocol, `/headsup/sync/1`. |
| Approval, catch-up, files, events, redialing | Our code. |

## Approval

`DIR/approved` is read again on every decision, so `approve` works while `run` is running.

- **Our side.** We dial a peer only if it is in our `approved`, and we send a `Sync` request only to such a peer.
- **Their side.** Every incoming request is checked before it is read. If the sender is not in our `approved`, we answer `Refused`, print `refused`, and send no entries. A peer that has not been approved by both sides therefore sees one `Refused` and nothing else.
- Discovery of a peer we have not approved prints `discovered` and `refused` and does nothing more.
- `connected` is printed only after the first answer with entries, so it means both sides approve.
- A refused peer is redialed no sooner than 5 s later, so approving it later takes effect without a restart.

Not used: `libp2p::allow_block_list`. It decides when a connection is set up, from a list in memory that we would have to keep in step with the file. A refusal there is a connection error without a peer id on the receiving side, so we could not print the `refused` event the contract asks for. The check lives in our request handler instead, which also gives the same answer for a peer that connects before `approved` changes.

## Catch-up

Two request types:

- `Sync { after }` means "send me everything after seq `after`". The answer holds entries in order, up to 256 KiB, and `more: true` if there are more. The asker repeats with the new last seq until `more` is false.
- `Have { seq }` is sent to connected peers when our own log grows. The receiver answers `Ack` and sends a `Sync` of its own.

`after` is the last seq in `peers/<id>.jsonl`, read from the file, so a restart, a kill or a reconnect all take the same path. An entry is stored only if `from` is the sender and `seq` is exactly the last one plus one, so the copy has no gaps and no duplicates. The `received` event comes after the `fsync`. A half line left by a kill is cut off when the file is next read (only the harness's kill runs exercised this, and they did not leave a half line each time). Every 2 s a node also pulls from each connected peer and redials known addresses, so a lost `Have` or a dropped connection repairs itself.

## What libp2p gave and what we wrote

Free: Noise handshake, peer id from the key, multiplexing, framing and JSON encoding of requests, multicast discovery with interface watching, the `NetworkBehaviour` derive that joins them.

Ours: everything in the table's last row, and three things that looked like they would come with the library:

- mDNS reports a peer only when it first appears or its address changes. A connection that drops with the address unchanged is never reported again, so `node` keeps its own list of addresses and redials from it every 2 s.
- After an IP change, the old TCP connection stays open until it times out, and requests sent on it hang. We drop the connections to a peer when mDNS reports it at an IP we are not connected to, and all connections when one of our own listen addresses expires.
- A response that is refused or lost has to be handled by us: `request_response` only tells us a request failed.

## Numbers

Measured on one development machine, with a clean target directory.

- Packages in `Cargo.lock`: 335, our crate included (334 dependencies).
- Release build, wall clock: 9.8 s (85 s CPU).
- Binary: 6.7 MB (6 773 504 bytes), not stripped.
- Our code: 476 lines of Rust (`main.rs` 35, `files.rs` 141, `node.rs` 300).

## Test output

`../lan-check/check.py`, run twice; both runs passed 7 of 7. Second run:

```
1 delivery           PASS  connected 1956 ms (both 1956 ms); received median 46 ms max 48 ms; file median 48 ms max 49 ms  (12.0s)
2 ip-change          PASS  B moved to 10.9.0.100; received after 1949 ms  (4.0s)
3 stranger           PASS  no leaks (C: 0 peers files, D: 0, A-D one-sided)  (6.1s)
4a catch-up SIGTERM  PASS  last received 7 ms after start; copy equals A's log  (3.1s)
4b catch-up SIGKILL  PASS  last received 7 ms after start; copy equals A's log  (3.1s)
5 kill mid-transfer  PASS  killed with 2 of 2000 stored; final copy equals A's log (2000 entries, A has 2000)  (8.4s)
6 peers files        PASS  7 peers files verified after the checks  (0s)
7 of 7 passed
```

The first run differed in one number: `connected` came 4 ms after start instead of 1956 ms, and the IP-change and SIGKILL catch-up times were 1951 ms and 8 ms. The 2 s steps come from mDNS discovery and the 2 s redial timer. Delivery of a new entry to a connected peer takes about 50 ms, which is the 50 ms poll of `log.jsonl`.
