# Hermes Agent plugin

This folder connects Hermes Agent to heads-up, so a session gets the items (messages) that your other machines publish. Read it when you set that up. `docs/agents.md` has the settings and the details.

Another machine wrote the text of an item. So after a session has been given items, it may only reply, and read and run what you allowed beforehand, until your next message. The plugin blocks every other action and has the agent propose it to you instead.

## Install

After `scripts/install.sh` (see `docs/install.md`), from the repository root:

    adapters/hermes/install.sh --agent hermes

It adds the agent to the heads-up config if it is missing, copies the plugin to `$HERMES_HOME/plugins/heads-up` and enables it, sets `HEADS_UP_BIN` and `HEADS_UP_AGENT` in `$HERMES_HOME/.env`, and registers the MCP server `heads_up`. A second run changes nothing, and `--uninstall` undoes it. Then run `hermes gateway stop`, because a running gateway keeps the old plugin. `docs/agents.md` has the details.

By hand:

1. Add an agent to `~/.heads-up/config.json`, for example `"agents": {"hermes": {}}`.
2. Copy this folder to `$HERMES_HOME/plugins/heads-up`.
3. Add `heads-up` to `plugins.enabled` in Hermes's config.
4. Set these in Hermes's environment:
   - `HEADS_UP_BIN`: the path of the `heads-up` binary. Without it the plugin looks on the `PATH`, then for `~/.local/bin/heads-up`, because Hermes may run without your shell's `PATH`. In that case each delivery tells the agent to answer with the whole path, and the guard accepts `publish` from that path as it does `heads-up publish`.
   - `HEADS_UP_AGENT`: the agent's name in the heads-up config (default `hermes`).

## How items arrive

- By default the plugin appends new items to the next tool result (`transform_tool_result`), so a busy session sees them at its next tool call.
- With `HEADS_UP_WAKE=inject`, the gateway runs `heads-up wait` in a thread and passes each batch to `ctx.inject_message`. An idle session starts a turn with it, and a busy one gets it as its next turn. This needs `plugins.entries.heads-up.allow_gateway_injection: true`.
- In both cases, at the start of each turn (`pre_llm_call`) the plugin runs `heads-up hermes-hook AGENT turn-start`, and on a session's first turn `heads-up hermes-hook AGENT session-start` first, and Hermes appends the items to the message. This is how an agent whose `when` is `next-turn` or `session-start` gets its items. `docs/agents.md` lists which hook delivers for each `when`.

## Guard

A peer wrote the text of an item. A turn that carries items is guarded: the plugin notes one whose message starts with the heads-up header (`pre_llm_call`), one whose message or tool result it added items to, and one in which `check_messages` returned items, and it blocks every later tool call in it (`pre_tool_call`), except the tools named in `HEADS_UP_FREE_TOOLS` (default `mcp__heads_up__publish`), `read_file` and `search_files` on paths that `heads-up readable AGENT` accepts (the agent's `allowed_paths`), and `terminal` commands that `heads-up allowed AGENT` accepts: a plain `heads-up publish`, or one the agent's `allowed_commands` lists (see `docs/agents.md`). The block message tells the agent to propose the action in its answer, so the owner decides. `HEADS_UP_GUARD=ask` sends those calls to Hermes's approval gate instead, and `HEADS_UP_GUARD=off` turns the guard off.

Items go only to the session you talk to. Subagents (`delegate_task`) get none, and the guard refuses their `check_messages`, so they cannot carry a peer's text back to a free turn. Hermes's background copies of a session (its memory and skill review, `/btw`, a plugin's fork) are held like a guarded turn once that session has carried an item, so they cannot save a peer's text to memory or skills. The marks survive Hermes reloading its plugins, a restart (they are kept in `$HERMES_HOME/heads-up/`) and `/branch`.

Blocking is the default because an injected turn belongs to the gateway, not to the terminal: the classic CLI paints that turn but does not answer its approval requests, so the call waits for `approvals.timeout` (300 s by default) and is then denied. Use `ask` where something answers the gateway's approvals, such as a messaging platform.

To let the agent reply through the guard, give Hermes the MCP server `heads-up mcp <agent>` under the name `heads_up`.
