# lan-check

One harness that runs the same checks on any implementation of the node commands in [node-contract.md](node-contract.md). `./check` runs it on `heads-up`. `fake_node.py` is the smallest node that follows the contract (UDP broadcast, TCP, no encryption). It exists to show the harness itself works.

## Run it

    python3 tests/lan-check/check.py NODE RESULTS_DIR [--item ITEM_JSON]

`NODE` is a command: a binary, a script with a shebang, or either followed by flags (quote it). `RESULTS_DIR` receives every node's home, stdout and stderr per check, and `results.json`. The default item is the example from the contract; `--item` publishes your own JSON object instead and adds a tag to its `text`.

The script re-runs itself inside `unshare -r -n -m`, so it needs no root. There it builds a bridge and one network namespace per node on `10.9.0.0/24` and starts each node with `ip netns exec`. Every check gets a new LAN and new homes, kills every process it started, and fails if it takes too long. A full run takes about 35 seconds with `fake_node.py`.

The exit code is 0 when every row passes.

    python3 tests/lan-check/check.py tests/lan-check/fake_node.py /tmp/lan-results

## What each check proves

1. **delivery.** Two nodes approve each other and have no addresses configured. A publishes 10 times, about a second apart. For each, the harness measures from just before the `publish` command to B's `received` event, and to the line appearing in B's peers file. Passes if every time is under 1000 ms. It also reports how long both nodes took to print their first `connected`.
2. **ip-change.** While both run, B gets a different address on the same subnet. A publishes; B must receive it. Proves rediscovery after an address change.
3. **stranger.** C has approved A and B, but neither approved C. A has approved D, but D has not approved A. All four publish. A and B must exchange items. Nobody else may hold a peers file or any copy of another node's item text anywhere under its home, in either direction.
4. **catch-up**, once with SIGTERM and once with SIGKILL. B is stopped, A publishes 3 items, B starts again. B's copy must end equal to A's log, and the row reports the time from B's start to the last `received`.
5. **kill mid-transfer.** With B stopped, A publishes 2000 items of about 1 KB. B starts and is sent SIGKILL as soon as its first `received` event arrives, then starts again and runs until its copy stops changing. The copy must equal A's `log.jsonl`: same entries, no gaps, no duplicates. The row reports how many entries B had stored when it was killed. The row fails if B already had all 2000, because the kill then proved nothing.
6. **peers files.** After every check, every peers file must have `seq` 1..n with no gaps or duplicates, and every entry must equal the publisher's own log line. This row sums up all the other checks.

## Prove the harness works

The fake node must pass every check. Each flag breaks it in one way.

    python3 tests/lan-check/check.py tests/lan-check/fake_node.py /tmp/lan-results/good
    python3 tests/lan-check/check.py "tests/lan-check/fake_node.py --ignore-approvals" /tmp/lan-results/ignore
    python3 tests/lan-check/check.py "tests/lan-check/fake_node.py --forget-on-restart" /tmp/lan-results/forget

`--ignore-approvals` must fail check 3. `--forget-on-restart` makes the node ignore its stored copies when it starts, so it must fail checks 4, 5 and 6.

## Limits

- The kill in check 5 comes from the harness as soon as it reads the first `received` line. On a fast node most entries may already be stored; the row reports how many.
- The harness cannot see inside a node. Checks 3 and 5 test the files and events the contract names, nothing else.
