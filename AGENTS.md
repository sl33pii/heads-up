# heads-up

Peer-to-peer context sharing between AI agents on different machines. `README.md` says what it does and where it stands, and `docs/` explains each part.

## Finish a change

1. Run `./check` from the repo root. A change is done when it prints `check: ok`.
2. Update the docs that describe the behaviour in the same change, and run every command you put in them.
3. Report what you observed. The tests run the program with stand-ins for the agents, so "the agent received it" needs a run in a real agent session, with its output.

Real agent sessions can cost money. Ask before starting a batch, and write their results outside the repo.

Each script in `tests/` is one run of asserts that goes top to bottom and stops at the first failure, so there is no single test to select. They run the built binary in `target/`: rebuild before you run one on its own. No linter or formatter is enforced; keep `cargo fmt` rewrites out of unrelated changes.

When you add a component, add its build and test to `check`.

Several sessions may share this checkout. Run `git status` first, and leave changes you didn't make as they are.

## This repo is public

Everything tracked, commit messages included, must read as if written by someone with no particular machines. Use invented examples: machines called `laptop` and `server`, made-up facts. Anything taken from a real transcript, config, machine or network goes in `notes/`, which git ignores.

Once per clone, install [gitleaks](https://github.com/gitleaks/gitleaks#installing) and run `git config core.hooksPath .githooks`. The hooks scan each commit's added lines and message, and `./check` scans uncommitted work, for two things:

- **Secrets:** gitleaks with its default rules; `./check` also scans the history. A real secret that reached a commit is compromised, so tell the maintainer to revoke it. For an invented one in a test or example, put `gitleaks:allow` in a comment on its line.
- **Private terms:** `notes/private-terms.txt`, one extended regex per line; `./check` also scans every tracked file, so a term added to the list catches what is already there. Reword the text that matched. The list only knows the terms someone thought of, so read the staged diff too.

## How it fits together

The product is the `heads-up` binary at the root (`src/`), with agent adapters in `adapters/` and tests in `tests/`. `scripts/install.sh` installs the node and `adapters/*/install.sh` connect an agent; `tests/install_check.py` runs them with a temporary `HOME` and stand-in `hermes` and `systemctl`, so never run them by hand against your own `HOME` while testing, and unset `XDG_CONFIG_HOME`, which points the systemd unit elsewhere. `check` builds it, runs `tests/*.py`, and runs `tests/lan-check` on it; `lan-check`, `tests/commands_check.py`, `tests/node_check.py` and `tests/facts_check.py` need unprivileged user namespaces.

`docs/how-it-works.md` follows one message through the code, file by file. Whichever command hands an item to an agent, it goes through the same three steps:

1. `log::publish` appends it to the machine's own log under a file lock, which is what keeps `seq` in order when several processes publish at once.
2. `inbox::pending` returns what lies past one agent's bookmark.
3. The command prints the text that `envelope::compose` built, in the form its agent expects, then `inbox::mark_delivered` moves the bookmark and logs the delivery. Printing comes first in most commands, so a crash in between repeats an item instead of losing it; the `check_messages` tool moves the bookmark first.

A new delivery method is one more command around the same three steps. The wording agents see is in `src/envelope.rs`, and `tests/deliver_check.py` asserts it word for word, so change both together.

## Design rules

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

Explanations go in the docs. Write a comment only for something the code can't show, such as an outside rule it has to follow: `run` in `src/wait.rs` has the model example. Tests and scripts follow the same rule, and `./check` fails on a comment alone at the top level of a Python file, which is how a section divider looks.
