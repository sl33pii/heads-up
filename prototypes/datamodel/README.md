# Data model prototype

Throwaway Rust crate that picks the storage model by measurement. It simulates three machines (`laptop`, `server`, `desk`) in one process, with no networking, and runs the same scenarios against two models. Then it compares two ways to store the log of model A on disk.

- **A, a log per machine.** Each machine appends only to its own numbered log. Peers keep copies and catch up by taking everything after the last seq they hold. The current facts are worked out from the logs by what each item says it replaces.
- **B, a state record per machine.** Each machine owns a record of `key -> cell`. A cell holds the item, a sequence number, and a version vector (`saw`) that names the cells it replaced. Nodes compare records and take, from each owner, the cell with the higher sequence number. B2 is B with the version vector ignored: the newest `stated_at` wins.

## Run it

    cargo run --release -- all

`all` takes about three minutes, almost all of it fsyncs. The parts run alone:

    cargo run --release -- offline
    cargo run --release -- conflict
    cargo run --release -- duplicates
    cargo run --release -- reply
    cargo run --release -- replaces
    cargo run --release -- decisions
    cargo run --release -- models
    cargo run --release -- crash
    cargo run --release -- torn
    cargo run --release -- latency

The first four are scenarios 1 to 4 on every model. `decisions` runs the conflict scenarios 2b and 5 to 11 on model A only. `models` runs every scenario but the storage tests, and `storage` runs the last three together. Each `[ok]` line is an assertion. The exit code is 1 if a `[FAIL]` appears. Scratch files go to `target/scratch`, which git ignores.

Dependencies:

- `serde`, `serde_json`: the item and the log lines are JSON, as in `prototypes/node-contract.md`.
- `rusqlite` with `bundled`: the SQLite store. `bundled` builds SQLite into the binary, so the result does not depend on the system's version. It adds about 30 s to a clean build.
- No `libc` and no `rand`: `Child::kill` sends SIGKILL on Unix, and a 10-line generator is enough for shuffles and kill times.

## Items

The item is the one in the node contract. One addition: a retraction is an item with `text: null` that replaces the entries it retracts. `replaces` and `in_reply_to` hold `{from, seq}` pairs.

## Scenarios

Run on one development machine. The scenario part is deterministic.

### 1. One machine offline during 50 changes

`laptop` and `server` make 50 changes to 5 keys (39 sets, 11 retractions) while `desk` is away. Then `desk` returns. Both models end with the same five facts on all three machines, and they match the last change to each key.

| | A, log | B, state |
|---|---|---|
| packets `desk` fetched from `laptop` | 50 | 10 |
| bytes in those packets | 10615 | 2596 |
| bytes stored per machine | 10637 | 2308 |
| numbers compared to find what is missing | 2, one seq per machine | 10, one per cell |

B is smaller because it keeps one cell per key. A keeps every change, so it grows with the number of changes. No compaction was tried. A grew by about 3% since the conflict rules, because a change that follows a retraction now lists the retraction in `replaces`.

### 2. Two machines change the same fact while apart

Model A:

    -- 2. two machines change the same fact while apart
      case a: laptop sets temperature 0.5 at 10:05, server sets 0.7 at 10:07
      desk sees:
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all machines agree
      desk sees 2 line(s); server's change visible: true; laptop's change visible: true
      case b: laptop retracts the fact at 10:05, server changes it at 10:07
      desk sees:
        CONFLICT model-server/sampling = (retracted) (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all machines agree
      desk sees 2 line(s); server's change visible: true; laptop's change visible: true

Model B prints the same for case a. For case b, B prints what B2 prints below: the change wins and the retraction is dropped. B was not changed to hold a retraction against a change.

Model B2, last write wins:

    -- 2. two machines change the same fact while apart
      case a: laptop sets temperature 0.5 at 10:05, server sets 0.7 at 10:07
      desk sees:
        model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all machines agree
      desk sees 1 line(s); server's change visible: true; laptop's change visible: false
      case b: laptop retracts the fact at 10:05, server changes it at 10:07
      desk sees:
        model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all machines agree
      desk sees 1 line(s); server's change visible: true; laptop's change visible: false

- A and B keep both changes with who stated each and when, and every machine shows the same two lines. The agent sees a conflict and can ask.
- B2 silently drops the laptop's change. It agrees across machines, but the loss is invisible.
- A retraction against a change is a conflict in A, because the retraction does not replace the change. B and B2 still let the change win silently. That was the old behaviour of every model; the maintainer ruled it out, and only A implements the ruling.
- B needs one detail to be right. A new cell must carry forward the `saw` of the cells it replaces. Without that, a machine that holds an old value can see it return after the new owner overwrites its own cell. Case 2c checks this and passes:

    -- 2c. desk holds an old value, then gets only the newest of two later changes
      desk sees:
        model-server/sampling = temperature 0.3 (by agent on laptop, 2026-01-05T10:10:00Z)
      [ok] desk shows only the newest value, the old one does not come back

### 3. Delivered twice, out of order

A, 24 entries delivered twice in random order, then once more:

    -- 3. the same entry twice, and entries out of order
      24 packets delivered twice in random order; still waiting for a gap to fill: 0
      [ok] same current facts as a clean delivery
      [ok] a third delivery changes nothing
      [ok] nothing left for a peer to send afterwards

In A an entry that arrives before its predecessor waits in a buffer until the gap fills (`waiting` is 0 at the end). B needs no buffer: it keeps the cell with the higher sequence number, so order does not matter. B and B2 pass the same checks.

### 4. A reply before its request

    -- 4. a reply reaches desk before the request it answers
      desk has only laptop's entries:
      desk sees:
        reply laptop#1 -> server#1 (request not seen yet)
      [ok] the reply is kept and marked as waiting for its request
      after desk meets server:
      desk sees:
        reply laptop#1 -> server#1 (request seen)
        request server#1 answered
      [ok] the thread resolves and all machines agree
      [ok] the request shows as answered

The reply is stored and shown as waiting for its request. When the request arrives the thread resolves. Both models behave the same. In B a reply points at a cell by `{from, seq}`, and a cell that its owner later overwrites no longer has that seq. Requests are normally never overwritten, but nothing in B prevents it (inferred, not run).

## Conflicts: hold that fact, then decide

Rules, as implemented in model A (`log_model.rs`):

1. **What a conflict is.** Two or more live entries for one key where neither replaces the other. They were stated without seeing each other. A retraction (`text: null`) is an entry like any other, so a retraction against a change is a conflict.
2. **The hold covers that key only.** The view of a held key lists every side with who stated it and when, as `CONFLICT` lines, and has no plain line, so there is no current value. A retracted side reads `(retracted)`. Every other key shows normally. Entries keep syncing, because a decision made on one machine has to travel.
3. **A later entry does not end the hold unless it replaces every side.** When a key is held, `publish` fills `replaces` with the machine's own live entries for that key and nothing else. A machine with no side that states a value adds a third side.
4. **Pick, each time.** `pick` on a machine replaces every side it can see with one new entry (`by: "owner"`, `decision: true`). The text is one side's text or a new value. It syncs like any entry.
5. **Standing rules, in each machine's own config.** `Standing` holds a default machine that outranks all others, and per-topic winners. A topic rule beats the default. After each `receive`, a machine whose config has a rule that covers a conflict publishes the decision, automatically (`by: "rule on <machine>"`, `decision: true`). The decision copies the winner's text and replaces every side. A machine with no rule publishes nothing and holds until the decision arrives. A rule covers a conflict when the winner it names has a side in it.
6. **Rules never overturn a decision.** Rules do not act on a conflict that has a decision on any side: two rules that disagree, or a pick that met a change made without seeing it. Such a conflict waits for a pick.

`decision` is one boolean added to the item. It is left out of the JSON when false, so stored sizes do not change. Rules need it to tell a decision from an agent's statement.

Output of `cargo run --release -- decisions`:

    === Conflicts: hold that fact, then decide (model A) ===

    -- 2b. laptop retracts the fact at 10:05, server changes it at 10:07
      desk sees:
        CONFLICT model-server/sampling = (retracted) (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all machines agree
      [ok] every machine holds the key with both sides and no current value
      [ok] the retraction is one side, with who and when

    -- 5. desk picks a side while server is offline, then server returns
      server sees:
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] all three machines hold before the pick
      after the pick, server has not heard from anyone:
      server sees:
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] desk and laptop show the picked value
      [ok] server, offline during the pick, still holds
      server returns:
      server sees:
        model-server/sampling = temperature 0.7 (by owner, 2026-01-05T10:10:00Z)
      [ok] all machines agree on the pick, stated by the owner

    -- 6. laptop alone is configured to outrank every machine
      desk and server have seen both sides, laptop has seen only its own:
      desk sees:
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
      [ok] desk and server hold
      [ok] nobody has published a decision yet
      after sync:
      desk sees:
        model-server/sampling = temperature 0.5 (by rule on laptop, 2026-01-05T10:07:00Z)
      [ok] laptop published one decision, by its rule, and server and desk none
      [ok] all three machines show laptop's value

    -- 7. laptop outranks everyone, except that server wins on topic model-server
      desk sees:
        client/retries = 3 (by rule on laptop, 2026-01-05T10:08:00Z)
        model-server/sampling = temperature 0.7 (by rule on laptop, 2026-01-05T10:07:00Z)
      [ok] the topic rule beats the default: server's value for model-server
      [ok] the default applies to the other topic: laptop's value for client
      [ok] all machines agree

    -- 8. laptop and server each outrank the other
      desk sees:
        CONFLICT model-server/sampling = temperature 0.5 (by rule on laptop, 2026-01-05T10:07:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by rule on server, 2026-01-05T10:07:00Z)
      [ok] both decisions exist and form a new conflict, held everywhere
      [ok] the two sides are the two rule decisions
      [ok] the rules do not decide again
      after desk picks a new value:
      laptop sees:
        model-server/sampling = temperature 0.6 (by owner, 2026-01-05T10:20:00Z)
      [ok] the pick ends the hold on every machine

    -- 9. one key is held while other keys change
      laptop sees:
        model-server/host = server-2 (by agent on laptop, 2026-01-05T10:10:00Z)
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:05:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
        model-server/stage = canary (by agent on server, 2026-01-05T10:11:00Z)
        model-server/timeout = 30s (by agent on desk, 2026-01-05T10:13:00Z)
      [ok] the held key stays held on every machine
      [ok] the new keys reach every machine as normal values
      [ok] a retraction and a change of other keys reach every machine

    -- 10. a later change that does not replace every side
      laptop changes its own side:
      desk sees:
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
        CONFLICT model-server/sampling = temperature 0.6 (by agent on laptop, 2026-01-05T10:20:00Z)
      [ok] still held, with laptop's newer side and server's side
      desk, which has no side, states a value:
      desk sees:
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:07:00Z)
        CONFLICT model-server/sampling = temperature 0.6 (by agent on laptop, 2026-01-05T10:20:00Z)
        CONFLICT model-server/sampling = temperature 0.9 (by agent on desk, 2026-01-05T10:25:00Z)
      [ok] still held, now with three sides
      [ok] a pick that replaces all three ends the hold

    -- 11. server outranks everyone; desk picks while server, offline, changes the same fact
      desk sees:
        CONFLICT model-server/sampling = temperature 0.4 (by owner, 2026-01-05T10:10:00Z)
        CONFLICT model-server/sampling = temperature 0.9 (by agent on server, 2026-01-05T10:12:00Z)
      [ok] the pick and server's change form a conflict, held everywhere
      [ok] server's rule does not overturn the owner's pick

    failed checks: 0

## How `replaces` works

Use both. `key` names the fact. `replaces` lists the exact entries that this one supersedes. `publish` fills `replaces` from the live entries of the key that the machine can see, so an agent that only says `key` and `text` still gets it right.

The case that decides it is the first one below. A key with `stated_at` alone lets a machine with a slow clock bring back an old value.

    === Settling `replaces`: explicit list, key, or both (model A) ===

    -- case 1: the replacing change comes from a machine whose clock is 3 minutes behind
      explicit list: model-server/sampling = temperature 0.2 (by agent on laptop, 2026-01-05T10:07:00Z)
      key + timestamp: model-server/sampling = temperature 0.5 (by agent on server, 2026-01-05T10:10:00Z)
      [ok] explicit list picks the newer change (0.2)
      [ok] key and timestamp alone bring back the older value (0.5)

    -- case 2: the fact is renamed, so the new key replaces an old one
      explicit list: client/sampling = temperature 0.2 (by agent on laptop, 2026-01-05T10:01:00Z)
      key + timestamp: client/sampling = temperature 0.2 (by agent on laptop, 2026-01-05T10:01:00Z) | client/temp = 0.2 (by agent on laptop, 2026-01-05T10:00:00Z)
      [ok] explicit list leaves one fact
      [ok] key alone leaves both the old and the renamed fact

    -- case 3: two machines state the same key without seeing each other
      explicit list: model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:00:00Z) | model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:01:00Z)
      key + timestamp: model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:01:00Z)
      desk sees:
        CONFLICT model-server/sampling = temperature 0.5 (by agent on laptop, 2026-01-05T10:00:00Z)
        CONFLICT model-server/sampling = temperature 0.7 (by agent on server, 2026-01-05T10:01:00Z)
      [ok] explicit list keeps both, and the key shows they are the same fact (CONFLICT)
      [ok] key and timestamp alone keep one and drop the other silently

- Case 1: `laptop` saw the server's value and replaced it, but its clock is 3 minutes behind. The explicit list gets 0.2. Key plus timestamp gets 0.5, the value that was already replaced.
- Case 2: a rename has no shared key, so only the list can say that the old key is gone.
- Case 3: with no list, two unrelated statements about one key look the same as a conflict. The list says they do not know each other, and the key says they are the same fact. Both are needed to print one `CONFLICT` for the pair.

## Log storage: SQLite against JSONL

Both stores hold model A's own log. Every append is acknowledged only after `fdatasync` (JSONL) or a commit with `journal_mode=WAL` and `synchronous=FULL` (SQLite).

- **Crash test.** A child appends as fast as it can and prints each acknowledged seq. The parent SIGKILLs it after 2 to 60 ms, reopens the log, and checks that every acknowledged entry is there, that every returned entry has exactly the expected content, and that seq has no gaps. 250 kills per store, on one log that keeps growing.
- **Torn write test.** A log of 200 entries is copied, one file is cut at a random offset, and the store is opened, read, checked and appended to. "Zeros after" restores the old file length with zero bytes, which some filesystems leave after a crash. The `db` rows cut the main SQLite file after a clean close. That is not something a crash does, so those rows do not count towards the check. JSONL repairs by cutting off a last line that has no newline. A damaged line before the end is an error.
- **Latency.** 10000 appends, each acknowledged. Reads come from the open store, 15 runs, median.

    -- crash test, jsonl: 250 SIGKILLs of a child that appends as fast as it can
      992 acknowledged entries in total, 1242 in the log at the end
      runs killed before the first acknowledgement: 29
      entries present but never acknowledged (written, killed before the ack): 250
      torn tails found and cut off at reopen: 0 (0 bytes)
      [ok] every acknowledged entry was there after every kill
      [ok] nothing half-written was returned
      [ok] seq never had a gap
      [ok] the log always reopened

    -- crash test, sqlite: 250 SIGKILLs of a child that appends as fast as it can
      547 acknowledged entries in total, 742 in the log at the end
      runs killed before the first acknowledgement: 88
      entries present but never acknowledged (written, killed before the ack): 195
      torn tails found and cut off at reopen: 0 (0 bytes)
      [ok] every acknowledged entry was there after every kill
      [ok] nothing half-written was returned
      [ok] seq never had a gap
      [ok] the log always reopened

    -- torn write test, jsonl: 200 entries, file cut at a random offset, 100 trials per row
      case                                            ok  no open corrupt no append   lost   entries lost (min / median / max)
      cut inside the last 4 KB                       100        0       0         0       100   1 / 9 / 17
      cut inside the last 4 KB, zeros after          100        0       0         0       100   1 / 8 / 17
      cut anywhere                                   100        0       0         0       100   1 / 110 / 194
      [ok] every trial of the rows that model a crash opened, held an intact prefix, and could append again

    -- torn write test, sqlite: 200 entries, file cut at a random offset, 100 trials per row
      case                                            ok  no open corrupt no append   lost   entries lost (min / median / max)
      -wal cut inside the last 4 KB                  100        0       0         0       100   1 / 1 / 1
      -wal cut inside the last 4 KB, zeros after     100        0       0         0       100   1 / 1 / 1
      -wal cut anywhere                              100        0       0         0       100   1 / 100 / 200
      db cut inside the last 4 KB (after close)        0        0     100         0         0   -
      db cut anywhere (after close)                    0       96       4         0         0   -
      first error, db cut inside the last 4 KB (after close): Invalid column type Null at index: 1, name: item
      first error, db cut anywhere (after close): database disk image is malformed
      [ok] every trial of the rows that model a crash opened, held an intact prefix, and could append again

    -- latency and reads, 10000 entries
      floor, 300 bytes appended to a bare file plus fdatasync, 2000 times: median 5982 us, p99 11116 us
      jsonl   append (acknowledged after fsync), 10000 entries: median 5969 us, p99 13047 us, max 46017 us, 165 appends/s
      jsonl   read after seq 9000 (1000 entries): median 2628 us; read everything (10000 entries): median 6232 us
      jsonl   reopen with 10000 entries: median 4424 us
      jsonl   bytes on disk: 2492788 (249 per entry)
      sqlite  append (acknowledged after fsync), 10000 entries: median 5982 us, p99 19219 us, max 102173 us, 155 appends/s
      sqlite  read after seq 9000 (1000 entries): median 1075 us; read everything (10000 entries): median 5663 us
      sqlite  reopen with 10000 entries: median 122 us
      sqlite  bytes on disk: 2293760 (229 per entry)

What the numbers say:

- Neither store lost an acknowledged entry, returned a half-written one, or left a gap in 250 kills each.
- SIGKILL never tore a write: no JSONL tail needed repair. The torn write rows are what exercise recovery. Most kills landed while the child waited in `fdatasync`, so almost every kill left one complete entry that was written but not acknowledged. Both stores keep such an entry. An agent that retries an unacknowledged publish would then duplicate it, so a publish needs an id the node can check (not built).
- A cut tail loses only entries after the cut, in both stores, and both can append again. JSONL loses up to the last 4 KB (1 to 17 entries of about 250 bytes). SQLite loses exactly the one frame cut off.
- A cut in the middle of JSONL gives a clean prefix. A cut in the middle of the SQLite main file left a database that failed to open or to read in all 100 trials. A cut near its end opened and then read rows as NULL. This is outside what SQLite promises, but it shows that JSONL degrades more gently.
- Append latency is the disk. A bare file with one `fdatasync` per write takes the same 6 ms median as both stores, so the storage engine adds nothing measurable. SQLite's p99 and max are higher (checkpoints).
- Reads: SQLite reads after seq 9000 about 2.4 times faster and reopens in about 0.1 ms. JSONL scans the file at open (4.4 ms for 10000 entries), so open time grows with the log: about 0.4 s for a million entries (extrapolated, not measured). An index file would fix that.

## Recommendation

Build model A, a log per machine, with `key` and an explicit `replaces` list, and store each log as a plain JSONL file.

- A keeps every state B keeps, plus the history. B shows the same conflicts only with a version vector in every cell, which is a log in disguise. B2, the simple form, silently drops a change, and heads-up must never lose one.
- A's cost is size and packets (4 to 5 times B's in scenario 1). Compaction is the open work. B's cost is that it cannot tell an agent what is new since its bookmark without more per-agent state (inferred, not built).
- JSONL and SQLite both pass the crash and torn-write tests, and write latency is the same. JSONL matches `node-contract.md`, needs no dependency, can be read by hand, and degrades to a clean prefix. Reopen time is the one number to watch.
- Choose SQLite instead only if the node needs queries over the log, such as the current facts by key, beyond a scan at start.

## Not tested

- Power loss. SIGKILL and cut files stand in for it. Whether `fdatasync` really reaches the disk on a given drive is not checked.
- One filesystem and one disk. Its fsync takes about 6 ms, so the ratios may differ on other disks.
- Networks. Peers here exchange packets by function call, so no connection drops mid-transfer.
- Three machines, one conflict at a time (except scenario 7, which has two keys), and clock skew in one scenario only.
- Compaction or snapshots of a log, and logs of millions of entries.
- A bookmark per agent for either model.
- Conflicts in B and B2. They keep their old behaviour, including the silent retraction case.
- Real agents. The conflict view is a text list here. Whether an agent asks the owner, and how the owner's pick reaches the node, is not built.
- A rule whose winner has no side in the conflict (for example "server wins" when laptop and desk conflict). The code skips it and tries the default. No scenario runs it.
- Three or more machines with rules, rules changed while a conflict is open, and a rule decision racing a manual pick. Any conflict with a decision on one side waits for a pick; scenario 8 runs two rule decisions and scenario 11 a pick against an ordinary change.
- A decision for a key whose sides have different topics. The topic of the first side is used.
- The `stated_at` of a rule decision. The prototype has no clock for rules, so it takes the latest `stated_at` among the sides.
- A decision whose winning side is a retraction. The decision copies it and retires the key, but no scenario runs it.
