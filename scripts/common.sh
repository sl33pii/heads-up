bin_dir="$HOME/.local/bin"
heads_up="$bin_dir/heads-up"
heads_up_home="${HEADS_UP_HOME:-$HOME/.heads-up}"
config="$heads_up_home/config.json"

fail() {
    echo "$0: $*" >&2
    exit 1
}

[ "$heads_up_home" = "$HOME/.heads-up" ] ||
    fail "HEADS_UP_HOME is set, but the service and the agents would not see it. These scripts only set up ~/.heads-up."

say() {
    echo "  $*"
}

on_path() {
    case ":$PATH:" in
        *":$bin_dir:"*) return 0 ;;
        *) return 1 ;;
    esac
}

warn_if_not_on_path() {
    on_path && return
    echo
    echo "Warning: $bin_dir is not on your PATH."
    say "Agents answer by running \`heads-up publish\` in their own shell, so it must be found there."
    say "Add this line to ~/.profile, then log out and in again:"
    say "  export PATH=\"\$HOME/.local/bin:\$PATH\""
}

check_agent_name() {
    case "$1" in
        "" | *[!A-Za-z0-9_.-]*) fail "the agent name must be letters, digits, '_', '.' or '-': \"$1\"" ;;
    esac
}

need_setup() {
    [ -x "$heads_up" ] || fail "$heads_up is missing; run scripts/install.sh first"
    [ -f "$config" ] || fail "$config is missing; run scripts/install.sh --name NAME first"
}

add_agent() {
    python3 - "$config" "$1" <<'EOF'
import json, os, sys

path, name = sys.argv[1:]
with open(path) as f:
    config = json.load(f)
agents = config.setdefault("agents", {})
if name in agents:
    print(f"  agent {name} is already in {path}")
    sys.exit()
agents[name] = {}
with open(path + ".new", "w") as f:
    f.write(json.dumps(config, indent=2, ensure_ascii=False) + "\n")
os.replace(path + ".new", path)
print(f"  added agent {name} to {path}, with every topic from every machine")
EOF
}
