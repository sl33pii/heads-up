# The terminal view

This page is for someone who uses `heads-up tui`, the full-screen view of one machine in the terminal. It has four screens: the machines you paired, the items (messages) that came and went, the conflicts waiting for your decision, and the topics this machine shares. The page lists what each screen shows and every key.

The view reads the same files as the other commands, and reloads them twice a second, so changes made by the running node or by another command appear without a keypress.

    heads-up tui
    heads-up --home /path/to/home tui

It needs a terminal. The line under the screen tabs shows this machine's name and short id, and whether a node (the heads-up background program) is running. When no node runs, the view says `node not running`, and the device states it shows are from the node's last run.

Every screen ends with a line listing its keys.

## Keys on every screen

| Key | Action |
|---|---|
| `Tab`, `Shift-Tab` | Next or previous screen |
| `1` to `4` | Go to that screen |
| `Up`, `Down`, `k`, `j` | Move the selection, or scroll an opened item |
| `Esc` | Close a dialog, or go back from an opened item or conflict |
| `q` | Quit. The terminal is restored on exit, and after a crash. |

## 1 Machines

![heads-up tui on server, screen 1 Machines. Paired machines: laptop, connected, at 10.9.0.10. Unpaired devices seen on the network: one device id, discovered at 10.9.0.12, selected.](images/tui-machines.svg)

Lists the paired machines (the ones in `approved`) with their name, short id, state, address, how long ago the state changed, and `catching up`, `BLOCKED` or `FULL` where that applies. `FULL` means the copy of its log reached `max_peer_log_bytes` and nothing more from it is stored (see [how long items are kept](how-it-works.md#how-long-items-are-kept)). The state is the one the node last recorded in `status.json`: `connected`, `disconnected`, `unreachable`, `refused`, `blocked`, or `never seen`.

Below, the devices the node saw on the network that you have not approved, at most 64: the first it heard since it started.

| Key | Action |
|---|---|
| `a` | On an unpaired device: open the approval dialog |
| `x` | On a paired machine: revoke it, after a confirmation (`y` or `Enter`; `n` or `Esc` cancels) |

The dialog shows the full device id and asks for a name. Compare the id with the output of `heads-up id` on that machine before you press `Enter`: approving a device lets it send items to the agents on this machine. `Enter` writes the device to `approved`, as `heads-up approve` does. The device exchanges items once it approves this machine too.

`x` does what `heads-up revoke` does: the node drops the link, and everything that machine sent is deleted here. The machine then appears with the unpaired devices. See [revoke a machine](install.md#revoke-a-machine).

## 2 Items

![heads-up tui on server, screen 2 Items. Six rows with time, machine, who stated it, topic, kind, reference and text, such as "Uploads are capped at 50 MB." from laptop and "Thanks, updated the connection string." from server. "CI runs on Python 3.12." is marked replaced.](images/tui-items.svg)

The items from this machine and from the paired machines, newest first, at most 200. Each row shows the time, the machine, who stated it, the topic, the kind, the reference, the first line of the text, and `[replaced]` when a newer item replaced it.

| Key | Action |
|---|---|
| `Enter` | Open the selected item in full |
| `Up`, `Down`, `PageUp`, `PageDown` | Scroll the opened item, one or ten rows |
| `Esc` | Back to the list |

The selection stays on the same item, key, topic or device when new ones arrive. If the key you are looking at is settled from elsewhere, the view goes back to the list.

## 3 Conflicts

![heads-up tui on server, screen 3 Conflicts, showing the sides of upload-limit on topic deploy: laptop says "Uploads are capped at 50 MB.", server says "Uploads are capped at 20 MB."](images/tui-conflict.svg)

A fact can have a name, its key, such as `upload-limit`. This screen lists the keys that two machines changed without seeing each other's change. Until you decide, agents get a notice instead of a value. Here `laptop` and `server` disagree on `upload-limit`.

| Key | Action |
|---|---|
| `Enter` | On a key: show its sides. On a side: pick it. |
| `t` | Type a new value for the key |
| `r` | Retract the key, after a confirmation (`y` or `Enter`; `n` or `Esc` cancels) |
| `Esc` | Back to the keys |

Each decision is published as an item that replaces every side, like `heads-up pick`. The line above the key list shows the result, the new `seq`, or the error. A machine can only decide a key on a topic it shares.

## 4 Sharing

![heads-up tui on server, screen 4 Sharing. Shared topics: deploy and ci. Agent coder: allowed paths /srv/app/config, allowed commands curl -s http://127.0.0.1:9000/*.](images/tui-sharing.svg)

The topics this machine shares, and below them, for each agent, how many items wait for it and the paths and commands it may use after it has been given items (see [what an agent may do with an item](agents.md#what-an-agent-may-do-with-an-item)). The second part is read-only: edit `config.json` to change it.

| Key | Action |
|---|---|
| `a` | Type a topic to share |
| `d` | Stop sharing the selected topic, after a confirmation |

Both do what `heads-up share` and `heads-up unshare` do: they read `config.json` again and change only `shared_topics`, so other edits to the file are kept.
