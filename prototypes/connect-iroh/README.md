# connect-iroh

A throwaway `node` built on iroh 1.7.0, for comparison with our own connection code. It follows [`../node-contract.md`](../node-contract.md): same commands, files and events.

    cargo build --release
    python3 ../lan-check/check.py target/release/node RESULTS_DIR

## What it uses

| Job | Where it comes from |
|---|---|
| Device id and encryption | iroh `Endpoint`. The device id is the `EndpointId`, the ed25519 public key (lowercase hex). The secret key is 32 random bytes in `DIR/key`. QUIC with TLS, so both sides are authenticated by key. |
| Discovery with no addresses | `iroh-mdns-address-lookup` (swarm-discovery, a variant of mDNS). Added to the endpoint, which then resolves a bare `EndpointId` through it. |
| Connections, streams, keep-alive, path changes | iroh and QUIC. |
| Approval, catch-up, files, events, redialing | Our code. |

Relays and the n0 DNS lookup are off: the endpoint is built with the `Minimal` preset and `RelayMode::Disabled`, so nothing leaves the LAN.

## Approval

`DIR/approved` is read again on every decision, so `approve` works while `run` is running.

- **Both directions, one place.** `Approval` is an iroh `EndpointHooks` implementation. Its `after_handshake` runs for every connection, incoming and outgoing, once the remote's key is known. If the key is not in `approved`, it prints `refused` and closes the connection with code 403. Nothing reaches the sync code, which never sees an unapproved peer.
- **Our side.** The dial loop starts a `follow` task only for approved peers. A discovered peer that is not approved is dialed by nobody.
- **Their side.** A node refuses an unapproved dialer in the hook. The dialer sees the close code 403 and prints `refused` itself, once, then retries every 2 s so a later `approve` takes effect without a restart.
- `connected` is printed after the other side answers `ok` on the sync stream, so it means both sides approve.

Known gap: iroh's own documentation says NAT traversal starts before the hook runs, so a refused peer may learn our direct addresses. On this LAN they came from mDNS anyway.

## Catch-up

One protocol, `headsup/sync/1`. The node that wants entries opens a stream and sends one line, `{"after": N}`, where `N` is the last seq in `peers/<id>.jsonl` (read from the file, so a restart, a kill and a reconnect take the same path). The other node answers `ok`, then sends every entry after `N` in order, and keeps the stream open: it looks at `log.jsonl` every 50 ms and sends new lines. Each node does this to every approved peer it finds, so two connected nodes have two connections, one per direction.

The receiver stores an entry only if `from` is the sender and `seq` is exactly the last one plus one, and prints `received` after `fsync`. A half line left by a kill is cut off when the file is read. There is no `Have` message and no pull timer: the open stream is the notification, and QUIC flow control paces a long catch-up.

If a connection fails, `follow` waits 1 s and dials again. A QUIC idle timeout of 4 s with a 1 s keep-alive makes a vanished peer show up as `disconnected` within a few seconds.

## What iroh gave and what we wrote

Free: key and device id, mutual authentication, encryption, multiplexed streams, flow control, multicast discovery, resolving a bare id to an address, connection migration (the IP-change check passed without any code of ours for it), idle detection.

Ours:

- Approval, as one hook plus the file. This was easier than in libp2p: the hook sees the remote key on both sides before any application bytes.
- The dial loop. The discovery stream says "found" and "expired"; it does not say "connect and keep connected", so a loop over known peers, a `running` set and a retry sleep is ours.
- The sync stream: its line protocol, ordering check, files and events.

Hard parts: the `refused` event on a dialer. The accepting side closes the connection after the handshake succeeded, so the dialer learns of the refusal from the close code, not from the dial. Also, mDNS is a separate crate (`iroh-mdns-address-lookup`, 0.6) with its own version line, so two version numbers have to fit together.

## Numbers

Measured on one development machine, with a clean target directory.

- Packages in `Cargo.lock`: 381, our crate included (380 dependencies).
- Release build, wall clock: 32.7 s (238 s CPU).
- Binary: 22.8 MB (22 759 144 bytes), not stripped.
- Our code: 359 lines of Rust (`main.rs` 34, `files.rs` 138, `node.rs` 187).

## Test output

`../lan-check/check.py`, run three times; all passed 7 of 7. The checks run in a network namespace with no route to the internet. Last run:

```
1 delivery           PASS  connected 741 ms (both 745 ms); received median 28 ms max 52 ms; file median 30 ms max 52 ms  (10.8s)
2 ip-change          PASS  B moved to 10.9.0.100; received after 332 ms  (1.3s)
3 stranger           PASS  no leaks (C: 0 peers files, D: 0, A-D one-sided)  (4.9s)
4a catch-up SIGTERM  PASS  last received 794 ms after start; copy equals A's log  (2.7s)
4b catch-up SIGKILL  PASS  last received 806 ms after start; copy equals A's log  (2.7s)
5 kill mid-transfer  PASS  killed with 2 of 2000 stored; final copy equals A's log (2000 entries, A has 2000)  (10.2s)
6 peers files        PASS  7 peers files verified after the checks  (0s)
7 of 7 passed
```

The other two runs differed only in numbers: connected 776 and 754 ms, IP-change 254 and 253 ms, catch-up 776 to 841 ms. Delivery of a new entry takes about 25 ms median and 50 ms at most, which is the 50 ms poll of `log.jsonl`.
