#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/../../scripts/common.sh"

usage="usage: adapters/claude-code/install.sh [--agent NAME] [--settings FILE] [--uninstall]"
agent=coder
settings="$HOME/.claude/settings.json"
action=install
while [ $# -gt 0 ]; do
    case "$1" in
        --agent)
            [ $# -ge 2 ] || fail "$usage"
            agent=$2
            shift 2
            ;;
        --settings)
            [ $# -ge 2 ] || fail "$usage"
            settings=$2
            shift 2
            ;;
        --uninstall)
            action=uninstall
            shift
            ;;
        *) fail "$usage" ;;
    esac
done
check_agent_name "$agent"

echo "Claude Code, agent $agent:"
if [ "$action" = install ]; then
    need_setup
    add_agent "$agent"
fi

python3 - "$here/settings.json" "$settings" "$heads_up" "$agent" "$action" <<'EOF'
import json, os, shlex, shutil, sys, time

template, settings, heads_up, agent, action = sys.argv[1:]


def ours(hook):
    try:
        words = shlex.split(hook.get("command", ""))
    except ValueError:
        return False
    return len(words) >= 3 and os.path.basename(words[0]) == "heads-up" and words[1] in ("hook", "wait") and words[2] == agent


def without_ours(current):
    result = json.loads(json.dumps(current))
    events = result.get("hooks")
    if not isinstance(events, dict):
        return result
    for event in list(events):
        kept = []
        for group in events[event]:
            hooks = group.get("hooks", [])
            mine = [hook for hook in hooks if ours(hook)]
            if mine and len(mine) == len(hooks):
                continue
            group["hooks"] = [hook for hook in hooks if not ours(hook)]
            kept.append(group)
        if kept or not events[event]:
            events[event] = kept
        else:
            del events[event]
    if not events and current["hooks"]:
        del result["hooks"]
    return result


def with_ours(current):
    with open(template) as f:
        wanted = json.load(f)["hooks"]
    result = without_ours(current)
    events = result.setdefault("hooks", {})
    for event, groups in wanted.items():
        for group in groups:
            for hook in group["hooks"]:
                words = shlex.split(hook["command"])
                words[0], words[2] = heads_up, agent
                hook["command"] = shlex.join(words)
        events.setdefault(event, []).extend(groups)
    return result


def write(result):
    real = os.path.realpath(settings)
    if os.path.exists(real):
        stamp = time.strftime("%Y%m%d-%H%M%S")
        backup, n = f"{settings}.{stamp}.bak", 1
        while os.path.exists(backup):
            backup, n = f"{settings}.{stamp}-{n}.bak", n + 1
        shutil.copy2(real, backup)
        print(f"  backed up {settings} to {backup}")
    else:
        os.makedirs(os.path.dirname(real), exist_ok=True)
    with open(real + ".heads-up.new", "w") as f:
        f.write(json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    if os.path.exists(real):
        shutil.copymode(real, real + ".heads-up.new")
    os.replace(real + ".heads-up.new", real)


try:
    with open(settings) as f:
        current = json.load(f)
except FileNotFoundError:
    current = {}
except ValueError as error:
    sys.exit(f"{settings} is not valid JSON, so it was left as it is: {error}")
if not isinstance(current, dict):
    sys.exit(f"{settings} does not hold a JSON object, so it was left as it is")

result = with_ours(current) if action == "install" else without_ours(current)
if result == current:
    print(f"  {settings} already has {'every' if action == 'install' else 'no'} heads-up hook for {agent}; nothing changed")
    sys.exit()
write(result)
if action == "install":
    print(f"  added the heads-up hooks for {agent} to {settings}, each running {heads_up}")
    print("  new Claude Code sessions use them, and a session that is already open may pick them up at once")
else:
    print(f"  removed the heads-up hooks for {agent} from {settings}")
    print(f"  the agent {agent} stays in the heads-up config")
EOF
if [ "$action" = install ]; then
    warn_if_not_on_path
fi
