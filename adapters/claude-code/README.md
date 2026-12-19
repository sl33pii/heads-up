# Claude Code

This folder connects Claude Code to heads-up, so a session gets the items (messages) that your other machines publish. Read it when you set that up or want to know what each hook does. `docs/agents.md` has the settings and the details.

Claude Code runs hooks, which are commands, at fixed moments of a session. `settings.json` holds the hooks that hand items to an agent called `coder`, and `install.sh` adds them to your own settings.

With the default setting (`"when": "now"`), an idle session is woken as soon as an item arrives. A busy one gets it when its turn ends, because items that land in the middle of a turn are often read and then ignored. After a session has been given items, it may only reply until your next prompt: every other action asks you first. `docs/agents.md` says how to allow more.

## Install

After `scripts/install.sh` (see `docs/install.md`), from the repository root:

    adapters/claude-code/install.sh --agent coder

It adds `coder` to the heads-up config if it is missing, and merges the hooks of `settings.json` into `~/.claude/settings.json` with the full path of `~/.local/bin/heads-up` in every command. It backs the file up first and keeps every hook and setting already there. A second run changes nothing. `--settings FILE` picks another settings file, and `--uninstall` removes the agent's heads-up hooks again. `docs/agents.md` has the details.

By hand:

1. Add the agent to `~/.heads-up/config.json`, for example `"agents": {"coder": {"topics": ["*"], "machines": ["server"], "max_chars": 4000}}`.
2. Merge the `hooks` of `settings.json` into `~/.claude/settings.json` or the project's `.claude/settings.json`. Make sure `heads-up` is on the `PATH`.
3. Start a session. Items published on `server` and synced to `laptop` reach it.

The agent answers with `heads-up publish --agent coder --topic TOPIC --reply-to REF "answer"`, which its shell can run.

## What each hook does

- `heads-up wait coder`, an `asyncRewake` hook, waits until there are items and the session is idle, prints them to stderr and exits with code 2, which wakes the session. Only one waiter runs per session: a second one exits at once. Every open session of the agent gets every item, unless its entry in the config says `"sessions": "one"` (see `docs/agents.md`). A waiter whose session has ended exits without delivering.
- `UserPromptSubmit` runs `heads-up hook coder UserPromptSubmit`. It marks the session busy and adds any waiting items to the prompt, which guards that turn. Claude Code runs it for the turn the waiter wakes too, so a prompt that contains the heads-up header, or one that comes less than 5 s after the turn was marked, stays guarded.
- The waiter is started by `SessionStart`, `UserPromptSubmit` and `Stop`, each with a `timeout` of a week. Without one Claude Code cancels the waiter after 600 seconds, and the idle session is not woken again.
- `Interrupt` and `StopFailure` mark the session idle, because an interrupted turn or one ended by an API error runs no `Stop`. `Interrupt` needs Claude Code 2.1.335 or newer.
- `Stop` runs `heads-up hook coder Stop`. If items are waiting, it prints a `block` decision that carries them, so the session goes on with them instead of stopping. Otherwise it marks the session idle. A new waiter is needed after each wake-up, because each one ends after one.
- `SessionStart` marks the session idle and starts the first waiter. For an agent whose `when` is `next-turn` or `session-start`, it also adds the waiting items to the new session, and the session's first turn is guarded, however late the first prompt comes.
- `PreToolUse` runs `heads-up hook coder PreToolUse`. In a turn that carries items (woken by the waiter, continued by `Stop`, given items with your prompt, or the first turn of a session that started with items), it asks the owner before every tool call except `Read`, `Grep` and `Glob` on paths the agent's `allowed_paths` covers, and a plain `heads-up publish` command: one program, no `;`, `|`, `&`, redirections or `$(…)` outside single quotes. `HEADS_UP_FREE_TOOLS`, a comma-separated list of tool names, adds more, and so does the agent's `allowed_commands` in the config (see `docs/agents.md`) for shell commands. That list only stops the guard from asking; Claude Code's own permissions still decide, so allow those commands there too. The owner typing a prompt with no items to add ends the guarded turn. Each session has its own mark.

The marks are files such as `sessions/coder.SESSION.busy` in the heads-up home, one set per Claude Code session.
