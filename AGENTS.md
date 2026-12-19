# heads-up

Peer-to-peer context sharing between AI agents on different machines. `README.md` has the plan and the current status; each prototype has its own README.

## Finish a change

1. Run `./check` from the repo root. A change is done when it prints `check: ok`.
2. Update the docs that describe the behaviour in the same change, and run every command you put in them.
3. Report what you observed. `check.py` tests the `delivery` program by itself, so "the agent received it" needs a run in a real agent session, with its output.

`prototypes/delivery/trial.py` makes those real runs: it opens paid Claude Code sessions in tmux. Ask before starting a batch. Write its results outside the repo:

    python3 prototypes/delivery/trial.py <case-dir> <method> <idle|busy> <runs> <results-dir>

The case folder holds `role.txt` (system prompt), `item.txt` (the message), `busy.txt` (the task for a busy session) and `correct.txt` (a regular expression a correct answer matches).

`check.py` is one script of asserts that runs top to bottom and stops at the first failure, so there is no single test to select. It runs `target/debug/delivery`: rebuild before you run it on its own. No linter or formatter is enforced; keep `cargo fmt` rewrites out of unrelated changes.

When you add a component, add its build and test to `check`.

Several sessions may share this checkout. Run `git status` first, and leave changes you didn't make as they are.

## This repo is public

Everything tracked, commit messages included, must read as if written by someone with no particular machines. Use invented examples: machines called `laptop` and `server`, made-up facts. Anything taken from a real transcript, config, machine or network goes in `notes/`, which git ignores.

Once per clone, install [gitleaks](https://github.com/gitleaks/gitleaks#installing) and run `git config core.hooksPath .githooks`. The hooks scan each commit's added lines and message, and `./check` scans uncommitted work, for two things:

- **Secrets:** gitleaks with its default rules; `./check` also scans the history. A real secret that reached a commit is compromised, so tell the maintainer to revoke it. For an invented one in a test or example, put `gitleaks:allow` in a comment on its line.
- **Private terms:** `notes/private-terms.txt`, one extended regex per line; `./check` also scans every tracked file, so a term added to the list catches what is already there. Reword the text that matched. The list only knows the terms someone thought of, so read the staged diff too.

## How the delivery prototype fits together

The product is the `heads-up` binary at the root (`src/`), with agent adapters in `adapters/` and tests in `tests/`. `scripts/install.sh` installs the node and `adapters/*/install.sh` connect an agent; `tests/install_check.py` runs them with a temporary `HOME` and stand-in `hermes` and `systemctl`, so never run them by hand against your own `HOME` while testing, and unset `XDG_CONFIG_HOME`, which points the systemd unit elsewhere. `check` builds it, runs `tests/*.py`, and runs `prototypes/lan-check` on it; `lan-check`, `tests/commands_check.py`, `tests/node_check.py` and `tests/facts_check.py` need unprivileged user namespaces. The prototypes are listed in `README.md`; `check` still tests `delivery`, `adapters` and `datamodel`, and `connect` is superseded by the root crate. The library versions `connect-iroh`, `connect-libp2p` and `connect-zenoh` are one-off comparisons and stay out of `check`.

In `prototypes/delivery`, a message goes through three steps, whichever command carries it:

1. `Store::publish` appends it to the log under a file lock, which is what keeps `seq` in order when several processes publish at once.
2. `Store::pending` returns what lies past one consumer's bookmark. It skips an unfinished last line, so readers need no lock.
3. The command prints `adapter::text` in the envelope its agent expects, then `Store::deliver` moves the bookmark and logs the delivery. Printing comes first in most commands, so a crash in between repeats a message instead of losing it; the `check_messages` tool moves the bookmark first.

`main.rs` holds the commands that run once, and `mcp.rs` the two stdio servers. A new delivery method is one more envelope around the same three steps. The wording agents see is in `adapter.rs`, and `check.py` asserts it word for word, so change both together.

## Design rules

These are for the product. The prototype covers only part of them.

- **The node and the protocol are agent-neutral.** Whatever is specific to one agent or model lives in its adapter, on the receiving machine. Supporting a new agent leaves the node's diff empty.
- **Machines send facts and requests.** The receiving machine decides what to do with them; a peer can never run something on another peer, or choose or configure its adapters.
- **Incoming context is untrusted input.** It lands in front of an agent that has a shell. Pass it to programs as input data, never as part of a command line.
- **Sharing is opt-in per item.** Credentials, transcripts and memory folders stay on their machine.
- **Every item says who stated it, when, and what it replaces**, so a machine that was away ends up with the current facts.
- **Each machine writes only its own log.** Receiving an item twice changes nothing.
- **Write the networking here** (discovery, pairing, transport, catching up). Cryptography is the exception: use the Noise protocol through the `snow` crate.

Three questions are open and belong to the maintainer. Bring a recommendation and ask:

- How much a machine may do without approval. Until that is settled, it only proposes.
- Which kinds of facts may be shared.
- Whether a whole conversation can be handed over. Until that is settled, only separate items travel.

## Code

Rust, for a reader who knows Rust but not this project: they should be able to follow a message from one session to another by reading the files in order. Use plain names, small modules with one job each, and functions before generics or macros. Give a reason for each new dependency.

Explanations go in the docs. Write a comment only for something the code can't show, such as an outside rule it has to follow: `wait` in `prototypes/delivery/src/main.rs` has the model example. Tests and scripts follow the same rule, and `./check` fails on a comment alone at the top level of a Python file, which is how a section divider looks.
