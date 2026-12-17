# connect

A throwaway node that finds other nodes on the LAN, connects to the ones its owner approved, and keeps a copy of their logs. It implements [the node contract](../node-contract.md), so [lan-check](../lan-check) can test it next to the library versions.

    cargo build --release
    ./target/release/node --home /tmp/laptop id

## How it works

- **Identity.** `DIR/identity` holds a Curve25519 key pair, created on first use. The device id is the public key in hex.
- **Discovery.** Every second the node broadcasts `{"heads-up": 0, "device": ID, "port": 21501, "started": N}` to UDP port 21500. It also announces at once when its own address changes, which it checks every 100 ms, and answers at once when it hears a device that is new, has moved, or has restarted (a new `started`). An announcement only says where a device might be; trust comes from the handshake.
- **Connection.** The node with the lower device id dials, so two nodes don't open two connections to each other. The one exception: a node that hears a known peer announce a new address or a restart drops its link to that peer and dials it, because the peer may not know yet that its old link is dead. The two nodes run a Noise XX handshake (`Noise_XX_25519_ChaChaPoly_BLAKE2s`, through the `snow` crate), which proves each side holds the private key for its id. Then each side checks that the other's id is in its own `approved` file. If it isn't, that side prints `refused` and hangs up, so both sides have to approve.
- **Catching up.** Each side sends `{"have": N}`, the last seq it holds of the other's log, and gets every entry after N, then new entries as they are published. A receiver stores an entry only if it comes from the connected device and its seq is the next one. A seq it already holds is ignored if the entry is identical; if the entry differs, the node prints `equivocation` and drops the connection.
- **Keeping the link.** A side that has nothing to send pings every second, and a side that hears nothing for 3 s drops the link.

## Dependencies

- `snow`: the Noise protocol. We don't write cryptography.
- `serde_json`: entries, events and wire messages are JSON, so they can be read with any tool.

## Results

`python3 ../lan-check/check.py target/release/node RESULTS_DIR`, four runs in a row of the final build, all 7 of 7. One of them:

    1 delivery           PASS  connected 1 ms (both 1 ms); received median 12 ms max 49 ms; file median 13 ms max 51 ms  (10.1s)
    2 ip-change          PASS  B moved to 10.9.0.100; received after 43 ms  (0.2s)
    3 stranger           PASS  no leaks (C: 0 peers files, D: 0, A-D one-sided)  (4.2s)
    4a catch-up SIGTERM  PASS  last received 46 ms after start; copy equals A's log  (1.2s)
    4b catch-up SIGKILL  PASS  last received 4 ms after start; copy equals A's log  (1.1s)
    5 kill mid-transfer  PASS  killed with 3 of 2000 stored; final copy equals A's log (2000 entries, A has 2000)  (13.9s)
    6 peers files        PASS  7 peers files verified after the checks  (0s)
    7 of 7 passed

- Delivery is bounded by the 50 ms poll of `log.jsonl`.
- 592 lines of Rust, 45 crates compiled, a 1.1 MB binary.
