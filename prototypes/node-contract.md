# What every connection prototype implements

The connection prototypes (`connect`, and the library comparisons `connect-iroh`, `connect-libp2p`, `connect-zenoh`) each build one binary, `node`, with the same commands and the same files. Then one test harness, `lan-check`, can run the same checks on all of them.

## Commands

    node --home DIR id
    node --home DIR approve DEVICE_ID
    node --home DIR publish < item.json
    node --home DIR run

- `id` creates the device identity if `DIR` has none, and prints the device id on one line.
- `approve` adds a device id to `DIR/approved`, one id per line. A node exchanges items only with a device that is in its own `approved`, and that has it in theirs.
- `publish` reads one JSON object from stdin and appends it to `DIR/log.jsonl` as `{"from": <own id>, "seq": <next number>, "item": <the object>}`. `seq` starts at 1 and has no gaps. It takes a file lock, so it can run while `run` is running.
- `run` stays in the foreground until it is killed. It finds other nodes on the LAN with no address configured, connects to approved ones, sends them its own log entries and stores theirs. It notices new lines in its own `log.jsonl` within 100 ms.

## Files

- `DIR/log.jsonl`: this node's own entries.
- `DIR/peers/<device id>.jsonl`: the copy of one peer's log, in `seq` order, with no gaps and no duplicates. A node asks a peer for everything after the last `seq` it has, so a peer that was away catches up.
- `DIR/approved`: approved device ids.

## Events

`run` prints one JSON object per line on stdout, with a `ms` field holding Unix time in milliseconds:

    {"ms": 0, "event": "listening", "addr": "10.0.0.1:4100"}
    {"ms": 0, "event": "discovered", "peer": "ID", "addr": "10.0.0.2:4100"}
    {"ms": 0, "event": "connected", "peer": "ID"}
    {"ms": 0, "event": "refused", "peer": "ID", "reason": "not approved"}
    {"ms": 0, "event": "disconnected", "peer": "ID"}
    {"ms": 0, "event": "received", "from": "ID", "seq": 3}

A node prints `received` only after the entry is written to `DIR/peers/<id>.jsonl`.

## The item

The node treats `item` as opaque JSON: it never reads or changes it. The prototypes use this shape, with invented content:

    {
      "stated_at": "2026-01-05T10:00:00Z",
      "by": "agent on laptop",
      "topic": "model-server",
      "kind": "fact",
      "key": "laptop/client/sampling",
      "replaces": [],
      "text": "laptop now sends temperature 0.2 to the model server"
    }

`kind` is `fact`, `request` or `reply`. A reply has `in_reply_to`, set to the `from` and `seq` of the entry it answers. A retraction is a fact with `"text": null` that replaces what it retracts. [datamodel](datamodel) tests how `key` and `replaces` work out the current facts.
