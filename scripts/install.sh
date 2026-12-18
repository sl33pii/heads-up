#!/bin/sh
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
. "$repo/scripts/common.sh"

usage="usage: scripts/install.sh [--name NAME] [--service]"
name=
service=no
while [ $# -gt 0 ]; do
    case "$1" in
        --name)
            [ $# -ge 2 ] || fail "$usage"
            name=$2
            shift 2
            ;;
        --service)
            service=yes
            shift
            ;;
        *) fail "$usage" ;;
    esac
done
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
unit="$unit_dir/heads-up.service"
if [ "$service" = yes ]; then
    [ -f "$config" ] || [ -n "$name" ] || fail "--service needs this machine's name the first time: add --name NAME"
    command -v systemctl >/dev/null || fail "systemctl not found; run \`heads-up run\` yourself instead"
fi

echo "heads-up:"
(cd "$repo" && cargo build --locked --release --quiet)
say "built $repo/target/release/heads-up"
binary_changed=no
if cmp -s "$repo/target/release/heads-up" "$heads_up"; then
    say "$heads_up is up to date"
else
    mkdir -p "$bin_dir"
    cp "$repo/target/release/heads-up" "$heads_up.new"
    chmod 755 "$heads_up.new"
    mv -f "$heads_up.new" "$heads_up"
    binary_changed=yes
    say "installed $heads_up"
fi

if [ -f "$config" ]; then
    [ -z "$name" ] || say "$heads_up_home already exists, so --name $name changes nothing"
elif [ -n "$name" ]; then
    "$heads_up" init "$name" >/dev/null
    say "created $heads_up_home for the machine $name"
fi

if [ "$service" = yes ]; then
    unit_text="[Unit]
Description=heads-up node
After=network-online.target

[Service]
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
ExecStart=$heads_up run
Restart=on-failure

[Install]
WantedBy=default.target"
    unit_changed=no
    if [ "$(cat "$unit" 2>/dev/null)" = "$unit_text" ]; then
        say "$unit is up to date"
    else
        mkdir -p "$unit_dir"
        printf '%s\n' "$unit_text" > "$unit"
        unit_changed=yes
        say "wrote $unit"
        systemctl --user daemon-reload
    fi
    if [ "$unit_changed" = yes ] || [ "$binary_changed" = yes ]; then
        systemctl --user try-restart heads-up.service
    fi
    systemctl --user enable --now --quiet heads-up.service
    say "heads-up.service is enabled and running; its log: journalctl --user -u heads-up -f"
elif [ -f "$unit" ] && [ "$binary_changed" = yes ]; then
    systemctl --user try-restart heads-up.service
    say "restarted heads-up.service with the new binary"
fi

hu=heads-up
on_path || hu=$heads_up
echo
if [ ! -f "$config" ]; then
    echo "Still to do:"
    say "Create this machine's identity: $repo/scripts/install.sh --name NAME"
    warn_if_not_on_path
    exit
fi
id=$("$heads_up" id)
machine=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["name"])' "$config")
shares=$(python3 -c 'import json, sys; print(len(json.load(open(sys.argv[1])).get("shared_topics", [])))' "$config")
echo "This machine is $machine, device id $id"
echo
echo "Still to do:"
if [ ! -s "$heads_up_home/approved" ]; then
    say "Pair with the other machine. Compare device ids over a channel you trust, then approve on both sides:"
    say "  here:              $hu approve OTHER_ID OTHER_NAME"
    say "  on the other one:  heads-up approve $id $machine"
fi
if [ "$shares" = 0 ]; then
    say "Share a topic: in $config, set \"shared_topics\" to the topics this machine may publish, for example [\"deploy\"]."
fi
say "Let the other machine reach UDP 21500 and TCP 21501 here, for example with firewalld:"
say "  sudo firewall-cmd --permanent --add-port=21500/udp --add-port=21501/tcp"
say "  sudo firewall-cmd --reload"
if [ -f "$unit" ]; then
    say "On a machine nobody logs in to, start the node at boot: loginctl enable-linger"
else
    say "Run the node: $hu run, or rerun this script with --service to keep it running"
fi
say "Connect an agent: $repo/adapters/claude-code/install.sh --agent NAME, or $repo/adapters/hermes/install.sh"
warn_if_not_on_path
