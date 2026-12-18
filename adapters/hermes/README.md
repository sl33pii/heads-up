# Hermes Agent plugin

Hands heads-up items to a Hermes Agent session, and makes turns that items start ask the owner before they act.

## Install

1. Add an agent to `~/.heads-up/config.json`, for example `"agents": {"hermes": {}}`.
2. Copy this folder to `$HERMES_HOME/plugins/heads-up`.
3. Add `heads-up` to `plugins.enabled` in Hermes's config.
4. Set these in Hermes's environment:
   - `HEADS_UP_BIN`: the path of the `heads-up` binary. Without it the plugin looks on the `PATH`, then for `~/.local/bin/heads-up`, because Hermes may run without your shell's `PATH`.
   - `HEADS_UP_AGENT`: the agent's name in the heads-up config (default `hermes`).

## How items arrive

- By default the plugin appends new items to the next tool result (`transform_tool_result`), so a busy session sees them at its next tool call.
- With `HEADS_UP_WAKE=inject`, the gateway runs `heads-up wait` in a thread and passes each batch to `ctx.inject_message`. An idle session starts a turn with it, and a busy one gets it as its next turn. This needs `plugins.entries.heads-up.allow_gateway_injection: true`.

## Guard

A peer wrote the text of an item. A turn that carries items is guarded: the plugin notes one whose message starts with the heads-up header (`pre_llm_call`), one whose tool result it appended items to, and one in which `check_messages` returned items, and it blocks every later tool call in it (`pre_tool_call`), except the tools named in `HEADS_UP_FREE_TOOLS` (default `mcp__heads_up__publish`), `read_file` and `search_files` on paths that `heads-up readable AGENT` accepts (the agent's `allowed_paths`), and `terminal` commands that `heads-up allowed AGENT` accepts: a plain `heads-up publish`, or one the agent's `allowed_commands` lists (see `docs/agents.md`). The block message tells the agent to propose the action in its answer, so the owner decides. `HEADS_UP_GUARD=ask` sends those calls to Hermes's approval gate instead, and `HEADS_UP_GUARD=off` turns the guard off.

Blocking is the default because an injected turn belongs to the gateway, not to the terminal: the classic CLI paints that turn but does not answer its approval requests, so the call waits for `approvals.timeout` (300 s by default) and is then denied. Use `ask` where something answers the gateway's approvals, such as a messaging platform.

To let the agent reply through the guard, give Hermes the MCP server `heads-up mcp <agent>` under the name `heads_up`.
