#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/../../scripts/common.sh"

usage="usage: adapters/hermes/install.sh [--agent NAME] [--uninstall]"
agent=hermes
action=install
while [ $# -gt 0 ]; do
    case "$1" in
        --agent)
            [ $# -ge 2 ] || fail "$usage"
            agent=$2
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
command -v hermes >/dev/null || fail "hermes is not on the PATH"
hermes_home="${HERMES_HOME:-$HOME/.hermes}"
plugin_dir="$hermes_home/plugins/heads-up"
env_file="$hermes_home/.env"

registered() {
    hermes mcp get heads_up --json 2>/dev/null | python3 -c '
import json, sys
try:
    server = json.load(sys.stdin)
except ValueError:
    print("none")
    sys.exit()
same = server.get("command") == sys.argv[1] and server.get("args") == ["mcp", sys.argv[2]] and server.get("enabled")
print("same" if same else "other")' "$heads_up" "$agent"
}

set_env() {
    python3 - "$env_file" "$@" <<'EOF'
import os, re, sys

path, *pairs = sys.argv[1:]
path = os.path.realpath(path)
wanted = dict(pair.split("=", 1) for pair in pairs)
try:
    with open(path) as f:
        lines = f.readlines()
except FileNotFoundError:
    lines = []
result, seen = [], set()
for line in lines:
    match = re.match(r"\s*(?:export\s+)?(HEADS_UP_BIN|HEADS_UP_AGENT)\s*=", line)
    if not match:
        result.append(line)
    elif match[1] in wanted and match[1] not in seen:
        result.append(f"{match[1]}={wanted[match[1]]}\n")
        seen.add(match[1])
for key, value in wanted.items():
    if key not in seen:
        if result and not result[-1].endswith("\n"):
            result[-1] += "\n"
        result.append(f"{key}={value}\n")
if result == lines:
    print("same")
    sys.exit()
os.makedirs(os.path.dirname(path), exist_ok=True)
mode = os.stat(path).st_mode & 0o777 if os.path.exists(path) else 0o600
with os.fdopen(os.open(path + ".heads-up.new", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode), "w") as f:
    f.write("".join(result))
os.chmod(path + ".heads-up.new", mode)
os.replace(path + ".heads-up.new", path)
print("changed")
EOF
}

echo "Hermes, agent $agent:"
if [ "$action" = uninstall ]; then
    if [ "$(registered)" = none ]; then
        say "Hermes has no MCP server heads_up"
    else
        printf 'y\n' | hermes mcp remove heads_up
        say "removed the MCP server heads_up"
    fi
    if [ -d "$plugin_dir" ]; then
        hermes plugins disable heads-up < /dev/null
        rm -rf "$plugin_dir"
        say "removed $plugin_dir"
    else
        say "$plugin_dir is already gone"
    fi
    [ "$(set_env)" = same ] || say "removed HEADS_UP_BIN and HEADS_UP_AGENT from $env_file"
    say "the agent $agent stays in the heads-up config"
    echo
    echo "Still to do: run \`hermes gateway stop\`, because a running gateway keeps the old plugin."
    exit
fi

need_setup
"$heads_up" 2>&1 | grep -q 'hermes-hook AGENT \[MOMENT\]' ||
    fail "$heads_up is older than this plugin; run scripts/install.sh first"
add_agent "$agent"
changed=no
mkdir -p "$plugin_dir"
for file in plugin.yaml __init__.py; do
    if ! cmp -s "$here/$file" "$plugin_dir/$file"; then
        cp "$here/$file" "$plugin_dir/$file"
        changed=yes
    fi
done
if [ "$changed" = yes ]; then
    say "copied the plugin to $plugin_dir"
else
    say "$plugin_dir is up to date"
fi
hermes plugins enable heads-up < /dev/null
if [ "$(set_env "HEADS_UP_BIN=$heads_up" "HEADS_UP_AGENT=$agent")" = changed ]; then
    changed=yes
    say "set HEADS_UP_BIN=$heads_up and HEADS_UP_AGENT=$agent in $env_file"
else
    say "$env_file already sets HEADS_UP_BIN and HEADS_UP_AGENT"
fi
if [ "$(registered)" = same ]; then
    say "the MCP server heads_up already runs $heads_up mcp $agent"
else
    printf 'y\ny\n' | hermes mcp add heads_up --command "$heads_up" --args mcp "$agent"
fi
[ "$(registered)" = same ] || fail "hermes did not save the MCP server; run: hermes mcp add heads_up --command $heads_up --args mcp $agent"

echo
if [ "$changed" = yes ]; then
    echo "Still to do: run \`hermes gateway stop\`, because a running gateway keeps the old plugin."
    say "Sessions that are already open keep it too: start new ones."
else
    echo "Nothing else to do."
fi
warn_if_not_on_path
