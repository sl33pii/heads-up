# Install and pair two machines

This page is for someone setting up heads-up for the first time. At the end, something you say on one machine reaches the other, and an answer comes back. The machines are called `laptop` and `server` here.

The first part is six steps, in order. The second part is reference: [when it does not connect](#when-it-does-not-connect), [each step by hand](#each-step-by-hand), [revoking a machine](#revoke-a-machine), [the output of `heads-up status`](#heads-up-status), and [a script that tries it all on one computer](#try-it-on-one-computer).

Four words come up all the time:

- The **node** is the heads-up program that runs in the background on each machine. It finds the other machines and exchanges items with them.
- A **device id** is 64 hex digits that name one machine. This page shortens ids to 8 digits and `…`. Where a command here shows `3fb2b57f…`, type the whole id.
- An **item** is one message: a fact, a request or a reply.
- A **topic** is a one-word label on an item, such as `deploy`. You choose which topics a machine may send.

## Before you start

- Both machines run Linux and have python3, which the scripts use.
- Both are on the same local network, such as two computers behind one home router. The nodes find each other with a UDP broadcast, and a broadcast does not cross a router.
- Both machines have heads-up's files, in one of two ways. Either unpack a [release](https://github.com/sl33pii/heads-up/releases) for your processor (`uname -m` prints `x86_64` or `aarch64`), or clone this repository, which also needs a Rust toolchain (`cargo`; see [install Rust](https://www.rust-lang.org/tools/install)). Run the scripts from the top folder of either one, which this page calls the repository root.

In the examples, the word before `$` says on which machine to type.

## 1. Install

On each machine, from the repository root, with the name the other machine will see:

    laptop$ scripts/install.sh --name laptop --service
    server$ scripts/install.sh --name server --service

The script does three things:

1. It copies the program to `~/.local/bin/heads-up`. In a clone, it first builds it with `cargo build --locked --release`.
2. With `--name`, it runs `heads-up init laptop`, which gives the machine its id and creates the folder `~/.heads-up`. It does nothing if the machine already has one.
3. With `--service`, it writes a systemd user unit that runs the node (`~/.local/bin/heads-up run`), and enables and starts it.

Then it prints the device id and what is left for you, with the commands to run. This is its output on a new machine with the repository in `~/heads-up`. The id is shortened here, and the script prints all 64 digits. Your home folder is written as `~`:

    This machine is laptop, device id 3fb2b57f…

    Still to do:
      Pair with the other machine. Compare device ids over a channel you trust, then approve on both sides:
        here:              heads-up approve OTHER_ID OTHER_NAME
        on the other one:  heads-up approve 3fb2b57f… laptop
      Share a topic this machine may publish, for example: heads-up share deploy
      Let the other machine reach UDP 21500 and TCP 21501 here, for example with firewalld:
        sudo firewall-cmd --permanent --add-port=21500/udp --add-port=21501/tcp
        sudo firewall-cmd --reload
      On a machine nobody logs in to, start the node at boot: loginctl enable-linger
      Connect an agent: ~/heads-up/adapters/claude-code/install.sh --agent NAME, or ~/heads-up/adapters/hermes/install.sh

A step that is done drops out of the list. The steps below are the same ones, explained.

If `~/.local/bin` is not on your `PATH`, the script prints the commands with the full path and says how to add it. Agents answer by running `heads-up publish` in their own shell, so the `PATH` matters to them too.

Run the script again after you update the source. It replaces the program and restarts the service only when they changed, and a second run with nothing new changes nothing. It never changes an existing config, so `--name` does nothing on a machine that has one. Without `--service` it leaves systemd alone, and you run the node yourself with `heads-up run`. Without `--name` it only builds and installs. The script sets up `~/.heads-up` only, and stops if `HEADS_UP_HOME` points elsewhere.

## 2. Pair the machines

Two machines exchange nothing until each has approved the other's id. This is what keeps a stranger on your network out, so check the ids yourself: read them aloud, or copy them over a channel you trust. `heads-up id` prints a machine's id again.

On `laptop`, with the id that `server` printed:

    laptop$ heads-up approve ee8b8806… server

On `server`, with the id that `laptop` printed:

    server$ heads-up approve 3fb2b57f… laptop

One side alone is not enough. The word after the id is a name you choose for that machine. It is one word, and it is only used on the machine where you typed it. If you leave it out, the first 8 digits of the id are the name. You do not restart the node after `approve`.

## 3. Open two ports

Each machine must accept two things from the other:

| Port | Used for |
|---|---|
| UDP 21500 | Discovery: every node broadcasts a short announcement here. |
| TCP 21501 | Connections: the node listens here and the other node dials it. |

For example with firewalld (not run while writing this page):

    sudo firewall-cmd --permanent --add-port=21500/udp --add-port=21501/tcp
    sudo firewall-cmd --reload

A rule added without `--permanent` is gone after the next reboot. The ports are fixed. A machine can run one node, because two nodes would both bind them.

Now check the link. Run `heads-up status` on either machine. The line for the other one must say `connected`:

    paired: laptop 3fb2b57f… connected for 3s at 10.9.0.10:21501

If it says anything else, see [when it does not connect](#when-it-does-not-connect).

## 4. Share a topic

A new machine shares nothing: `heads-up publish` refuses every topic until you share it, and says which command shares it. Share `deploy` on both machines. `laptop` needs it to send, and `server` needs it to answer.

    laptop$ heads-up share deploy
    server$ heads-up share deploy

`share` prints nothing when it works, and `heads-up status` then lists the topic after `shared:`. A topic is one word, and `"*"` shares every topic. `heads-up unshare deploy` takes it back.

## 5. Send a first item

On `laptop`, publish an item. `--agent` names who says it, here an agent called `coder`. The name is yours to choose, and it needs no setup to publish.

    laptop$ heads-up publish --agent coder --topic deploy "The staging database moved to port 5433."
    1

`publish` prints the item's number in the log of `laptop`, its `seq`. The node sends it at once. Nothing shows on `server` by itself, because no agent is connected yet, so ask for the item. You name it by its ref, which is the first 8 digits of the id of `laptop`, a colon and the `seq`:

    server$ heads-up show 3fb2b57f:1
    {"from":"3fb2b57f…","seq":1,"item":{"stated_at":"2026-12-17T21:49:36Z","by":"coder on laptop","topic":"deploy","kind":"fact","replaces":[],"text":"The staging database moved to port 5433."}}

The item says who stated it (`by`), when (`stated_at`), on which topic, and that it is a fact.

## 6. Answer

Answer from `server` with the same ref. Any prefix of a paired machine's id works while it is not ambiguous.

    server$ heads-up publish --agent coder --topic deploy --reply-to 3fb2b57f:1 "Thanks, updated the connection string."
    1

On `laptop`, `heads-up show ee8b8806:1` prints the answer in the same form, with `"kind":"reply"`. The two machines now exchange items.

So far you did by hand what an agent does. To have an agent on `server` get the item in its session and answer by itself, go on to [Connect an agent](agents.md): Claude Code and Hermes Agent have an install script each.

## When it does not connect

Run `heads-up status` on both machines and look at the line for the other one.

| You see | It means | Do this |
|---|---|---|
| `node: not running` | No node runs on this machine. | Start it: `systemctl --user start heads-up`, or `heads-up run` in a terminal. |
| No line for the other machine, or `paired: NAME ID never seen` | This machine does not hear the other's announcements. | Check that both nodes run, that both are on the same local network, and that UDP 21500 is open on this machine. |
| `unpaired: ID discovered` | This machine hears the other one, and you have not approved it here. | `heads-up approve ID NAME` |
| `unpaired: ID refused` | The other machine approved this one and dials it. You have not approved it here. | `heads-up approve ID NAME` |
| `paired: NAME ID discovered`, and it stays that way | You approved it here. It has not approved this machine, or TCP 21501 is closed on this machine. | Approve on the other machine, then check the firewall here. |
| `paired: NAME ID unreachable … (ERROR)` | This machine dialed the other and got no connection. The error is often `No route to host`, which is how a firewall that rejects the port shows up. | Open TCP 21501 on the other machine. |
| `not published: this machine does not share the topic` | `publish` on a topic you have not shared. | `heads-up share TOPIC` |

The node also prints one line per event, described in [how it works](how-it-works.md#events). With the service, read them with `journalctl --user -u heads-up -f`.

## Each step by hand

### Build

You need a Rust toolchain.

    cargo build --release

The program is `target/release/heads-up`. Copy it to a folder on your `PATH` on both machines:

    install -D -m 755 target/release/heads-up ~/.local/bin/heads-up

Run `cargo build --locked --release` to build with the versions in `Cargo.lock`.

### Create an identity

Run `init` on each machine, with the name you want the other machine to see. The name goes in your config and in the `by` field of every item you publish.

    laptop$ heads-up init laptop
    3fb2b57f…

`init` prints the device id. It creates `~/.heads-up/`, which this page calls the home:

    $ ls -ld ~/.heads-up
    drwx------. 6 me me 160 Dec 17 18:57 .heads-up
    $ ls -l ~/.heads-up
    drwxr-xr-x. 2 me me 40 Dec 17 18:57 bookmarks
    drwxr-xr-x. 2 me me 40 Dec 17 18:57 catching-up
    -rw-r--r--. 1 me me 62 Dec 17 18:57 config.json
    -rw-------. 1 me me 64 Dec 17 18:57 identity
    drwxr-xr-x. 2 me me 40 Dec 17 18:57 peers
    drwxr-xr-x. 2 me me 40 Dec 17 18:57 sessions
    $ cat ~/.heads-up/config.json
    {
      "name": "laptop",
      "shared_topics": [],
      "agents": {}
    }

The folder is readable only by you: other users on the machine can neither read items nor publish. `identity` holds your private key and your public key, 32 bytes each. Keep it private and never copy it. The device id is the public key in hex. `init` on a home that already has a config changes nothing. [How it works](how-it-works.md#files-in-the-home) lists every file.

To use another folder, pass `--home DIR` before the command, or set `HEADS_UP_HOME`.

### Approve

`approve` writes one line, `ID NAME`, to `~/.heads-up/approved`. The `machines` filter of an agent matches these names (see [agents](agents.md#the-settings)).

### Share and unshare

`shared_topics` in `config.json` lists the topics this machine may publish.

    $ heads-up share deploy
    $ heads-up share "two words"
    heads-up: a topic is one word: "two words"
    $ heads-up unshare deploy

`share` and `unshare` change only `shared_topics` and keep every other field, though they may write the fields in another order. Running one twice changes nothing more. While `"*"` is shared, `unshare` of any other topic fails, because that topic would still be shared. You can also edit the file. An agent that has just been given another machine's items cannot run either command (see the [threat model](threat-model.md)).

### Run the node

    heads-up run

`run` stays in the foreground and prints one JSON line per event on stdout. Errors go to stderr.

To keep the node running and start it again after a reboot, run it as a systemd user service. `scripts/install.sh --service` does this. By hand, save this as `~/.config/systemd/user/heads-up.service`, with `ExecStart` pointing at your binary:

    [Unit]
    Description=heads-up node
    After=network-online.target

    [Service]
    Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
    ExecStart=%h/.local/bin/heads-up run
    Restart=on-failure

    [Install]
    WantedBy=default.target

Then enable it (not run while writing this page; the same settings were tried with `systemd-run --user -p Restart=on-failure`, and a node killed with `kill -9` was restarted and connected again):

    systemctl --user daemon-reload
    systemctl --user enable --now heads-up.service
    journalctl --user -u heads-up -f

A user service starts when you log in. On a machine nobody logs in to, `loginctl enable-linger` starts it at boot instead.

### What the node prints while you pair

Before you approve anything, the nodes see each other and nothing more:

    laptop$ heads-up run
    {"addr":"0.0.0.0:21501","event":"listening","ms":1797544165701}
    {"addr":"10.9.0.11:21501","event":"discovered","ms":1797544165701,"peer":"ee8b8806…"}

    server$ heads-up run
    {"addr":"0.0.0.0:21501","event":"listening","ms":1797544165700}
    {"addr":"10.9.0.10:21501","event":"discovered","ms":1797544165701,"peer":"3fb2b57f…"}

Of two machines, the one with the lower id dials. Here that is `laptop`. If only `laptop` has approved `server`, `laptop` dials and `server` hangs up. `server` prints a `refused` event every second, and `laptop` prints `connection ended: Connection reset by peer` on stderr:

    {"event":"refused","ms":1797544170708,"peer":"3fb2b57f…","reason":"not approved"}

If only `server` has approved `laptop`, nobody dials and nothing is printed. When both have approved, the next attempt connects, and both sides print:

    {"event":"connected","ms":1797544173714,"peer":"3fb2b57f…"}

When an item arrives, the receiving node prints `{"event":"received","from":"3fb2b57f…","seq":1,…}` and appends it to its copy of the sender's log, `~/.heads-up/peers/3fb2b57f….jsonl`.

## Revoke a machine

To stop exchanging items with a paired machine, revoke it, by its name or its whole id:

    server$ heads-up revoke laptop
    revoked laptop 3fb2b57f…

`revoke` removes the machine from `approved` and deletes everything it sent: the copy of its log in `peers/`, every agent's bookmark for it, and its `catching-up` and `blocked` marks. Its items are no longer delivered and no longer count as current facts, so a value that one of its items replaced is current again. One case stays: when you or a standing rule had decided a conflict in that machine's favour, the decision is your own item and keeps its value. `revoke` lists those, as `still current here, taken from laptop: KEY = VALUE`; publish a new value with `--key KEY` if you do not trust it. A running node drops the link within a second and stores nothing more from that machine. You do not restart the node.

The other machine keeps what you sent it until its owner revokes you too. If you approve the machine again, your node fetches its whole log from the start.

## heads-up status

`heads-up status` prints the state of this machine as plain text, one line per thing, for a terminal or a script. Each line starts with what it is about:

    server$ heads-up status
    node: running, pid 4121, listening on 0.0.0.0:21501
    machine: server ee8b8806…
    paired: laptop 3fb2b57f… connected for 3s at 10.9.0.10:21501
    shared: deploy
    agent: coder 1 waiting

| Line | Content |
|---|---|
| `node:` | `running`, with its pid and address, or `not running`. When no node runs, the machine states are from its last run. |
| `machine:` | This machine's name and whole id. |
| `paired:` | One per paired machine: name, whole id, state, how long it has been in that state, its address, and `catching up`, `blocked` or `full` where that applies. `full` means the copy of its log reached its [limit](how-it-works.md#how-long-items-are-kept), and nothing more from it is stored. |
| `unpaired:` | One per device seen on the network that you have not approved: whole id, state and address. The node remembers at most 64, the first it heard since it started. |
| `shared:` | The shared topics, separated by spaces. Nothing after the colon means none. |
| `agent:` | One per agent: its name and how many items wait for it, as `heads-up pending` would print them. |

Ids are printed whole, where this page shortens them. Control characters in any field are printed as `?`, so text that came from the network cannot move the cursor or forge a line.

## Try it on one computer

You can run the steps above on one computer, with two network namespaces standing in for the two machines. Nothing is installed, and the script needs no root: `unshare -r` maps you to root inside, and `-p -f` gives the script its own process namespace, so both nodes stop when it ends. You need `unshare` and `ip`. This is the recipe of `tests/lan-check/check.py` and `tests/commands_check.py`.

Build the program first, with `cargo build --release`.

Save this as `lan.sh`:

    #!/bin/bash
    set -eu
    mount -t tmpfs tmpfs /run
    mkdir -p /run/netns
    ip link add br0 type bridge
    ip link set br0 up
    n=10
    for name in laptop server; do
      ip netns add $name
      ip link add v$name type veth peer name en netns $name
      ip link set v$name master br0 up
      ip -n $name link set lo up
      ip -n $name link set en up
      ip -n $name addr add 10.9.0.$n/24 dev en
      ip -n $name route replace default via 10.9.0.254 dev en onlink
      n=$((n + 1))
    done
    export HEADS_UP=$PWD/target/release/heads-up
    laptop() { ip netns exec laptop env HEADS_UP_HOME=/tmp/hu-demo/laptop "$@"; }
    server() { ip netns exec server env HEADS_UP_HOME=/tmp/hu-demo/server "$@"; }
    rm -rf /tmp/hu-demo
    laptop $HEADS_UP init laptop
    server $HEADS_UP init server
    laptop $HEADS_UP approve "$(server $HEADS_UP id)" server
    server $HEADS_UP approve "$(laptop $HEADS_UP id)" laptop
    laptop $HEADS_UP share deploy
    laptop $HEADS_UP run > /tmp/hu-laptop.out 2>&1 &
    server $HEADS_UP run > /tmp/hu-server.out 2>&1 &
    sleep 4
    laptop $HEADS_UP publish --agent coder --topic deploy "The staging database moved to port 5433."
    sleep 1
    cat /tmp/hu-server.out
    server $HEADS_UP show "$(laptop $HEADS_UP id):1"

Run it from the repository root:

    chmod +x lan.sh
    unshare -r -n -m -p -f --mount-proc ./lan.sh

It prints the two ids, the `seq` of the item, the events of the node on `server`, and the item as `server` holds it. The item reached the other namespace:

    8c58b8d7…
    2ffe8e9c…
    1
    {"addr":"0.0.0.0:21501","event":"listening","ms":1797544305866}
    {"addr":"10.9.0.10:21501","event":"discovered","ms":1797544305866,"peer":"8c58b8d7…"}
    {"event":"connected","ms":1797544305867,"peer":"8c58b8d7…"}
    {"event":"received","from":"8c58b8d7…","ms":1797544309875,"seq":1}
    {"from":"8c58b8d7…","seq":1,"item":{"stated_at":"2026-12-17T21:51:49Z","by":"coder on laptop","topic":"deploy","kind":"fact","replaces":[],"text":"The staging database moved to port 5433."}}

The script leaves `/tmp/hu-demo`, `/tmp/hu-laptop.out` and `/tmp/hu-server.out` behind.

## Not yet

- No release binary: the install script builds from source.
- No pairing by code or QR: you compare ids by hand.
- Nodes find each other by UDP broadcast on one network segment only. There is no discovery across routers.
