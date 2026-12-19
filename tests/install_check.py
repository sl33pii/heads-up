import json, os, shlex, shutil, subprocess as sp, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = tempfile.mkdtemp()
HOME = f"{WORK}/home"
FAKES = f"{WORK}/fakes"
CALLS = f"{WORK}/calls.jsonl"
HEADS_UP = f"{HOME}/.local/bin/heads-up"
os.makedirs(HOME)
os.makedirs(FAKES)

STAND_IN = r"""#!/usr/bin/env python3
import json, os, sys
work = os.environ["INSTALL_CHECK_WORK"]
state_path = f"{work}/hermes-state.json"
state = json.load(open(state_path)) if os.path.exists(state_path) else {"plugins": [], "mcp": {}}
args = sys.argv[1:]
answers = []


def ask():
    line = sys.stdin.readline()
    answers.append(line)
    return line.strip()


def finish(code=0):
    with open(f"{work}/calls.jsonl", "a") as f:
        f.write(json.dumps({"program": os.path.basename(sys.argv[0]), "args": args, "answers": answers}) + "\n")
    json.dump(state, open(state_path, "w"))
    sys.exit(code)


if os.path.basename(sys.argv[0]) == "systemctl":
    finish()
home = os.environ.get("HERMES_HOME") or os.path.expanduser("~/.hermes")
if args[:2] == ["mcp", "get"]:
    server = state["mcp"].get(args[2])
    print(json.dumps(dict(server, name=args[2], enabled=True)) if server else f"Server '{args[2]}' not found in config.")
    finish(0 if server else 1)
if args[:2] == ["mcp", "add"]:
    name, command, rest = args[2], args[4], args[6:]
    assert args[3] == "--command" and args[5] == "--args", args
    if name in state["mcp"] and ask() != "y":
        finish()
    if ask() not in ("y", ""):
        finish()
    if not answers[-1]:
        finish()
    state["mcp"][name] = {"command": command, "args": rest}
    finish()
if args[:2] == ["mcp", "remove"]:
    if ask() in ("y", ""):
        state["mcp"].pop(args[2], None)
    finish()
if args[0] == "plugins" and args[1] in ("enable", "disable"):
    if not os.path.isdir(f"{home}/plugins/{args[2]}"):
        print(f"Plugin '{args[2]}' is not installed")
        finish(1)
    state["plugins"] = [p for p in state["plugins"] if p != args[2]] + ([args[2]] if args[1] == "enable" else [])
    finish()
print("stand-in hermes: unexpected arguments", args)
finish(2)
"""
for name in ("hermes", "systemctl"):
    with open(f"{FAKES}/{name}", "w") as f:
        f.write(STAND_IN)
    os.chmod(f"{FAKES}/{name}", 0o755)

ENV = {key: value for key, value in os.environ.items() if not key.startswith(("HEADS_UP", "HERMES", "XDG_"))}
ENV.update(
    HOME=HOME,
    PATH=f"{FAKES}:{os.environ['PATH']}",
    CARGO_HOME=os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")),
    RUSTUP_HOME=os.environ.get("RUSTUP_HOME", os.path.expanduser("~/.rustup")),
    INSTALL_CHECK_WORK=WORK,
)


def run(script, *args, ok=True):
    done = sp.run([f"{ROOT}/{script}", *args], env=ENV, capture_output=True, text=True, timeout=600)
    assert (done.returncode == 0) == ok, f"{script} {args} exited {done.returncode}:\n{done.stdout}{done.stderr}"
    return done.stdout + done.stderr


def calls():
    if not os.path.exists(CALLS):
        return []
    with open(CALLS) as f:
        found = [json.loads(line) for line in f]
    os.remove(CALLS)
    return found


def snapshot():
    files = {}
    for folder, _, names in os.walk(HOME):
        for name in names:
            path = os.path.join(folder, name)
            with open(path, "rb") as f:
                files[os.path.relpath(path, HOME)] = (os.stat(path).st_mode, f.read())
    return files


def load(path):
    with open(f"{HOME}/{path}") as f:
        return json.load(f)


def save(path, value):
    os.makedirs(os.path.dirname(f"{HOME}/{path}"), exist_ok=True)
    with open(f"{HOME}/{path}", "w") as f:
        f.write(json.dumps(value, indent=2) + "\n")


out = run("scripts/install.sh")
assert os.access(HEADS_UP, os.X_OK) and "installed" in out, out
assert "Create this machine's identity" in out and "is not on your PATH" in out, out
assert calls() == []

for script in ("adapters/claude-code/install.sh", "adapters/hermes/install.sh"):
    out = run(script, ok=False)
    assert "run scripts/install.sh --name NAME first" in out, out
assert not os.path.exists(f"{HOME}/.claude") and not os.path.exists(f"{HOME}/.hermes")

out = run("scripts/install.sh", "--name", "laptop", "--service")
unit = open(f"{HOME}/.config/systemd/user/heads-up.service").read()
assert f"ExecStart={HEADS_UP} run\n" in unit, unit
assert "Environment=PATH=%h/.local/bin:" in unit, unit
assert load(".heads-up/config.json")["name"] == "laptop"
own_id = sp.run([HEADS_UP, "id"], env=ENV, capture_output=True, text=True, check=True).stdout.strip()
for expected in (f"heads-up approve {own_id} laptop", "Share a topic this machine may publish, for example: ", "heads-up share deploy", "--add-port=21500/udp --add-port=21501/tcp", "claude-code/install.sh"):
    assert expected in out, f"missing {expected!r}:\n{out}"
assert [c["args"] for c in calls()] == [["--user", "daemon-reload"], ["--user", "try-restart", "heads-up.service"], ["--user", "enable", "--now", "--quiet", "heads-up.service"]]

before = snapshot()
out = run("scripts/install.sh", "--name", "laptop", "--service")
assert snapshot() == before and "changes nothing" in out, out
assert [c["args"] for c in calls()] == [["--user", "enable", "--now", "--quiet", "heads-up.service"]]

with open(HEADS_UP, "ab") as f:
    f.write(b"\0")
out = run("scripts/install.sh")
assert "restarted heads-up.service" in out, out
assert [c["args"] for c in calls()] == [["--user", "try-restart", "heads-up.service"]]

for script in ("scripts/install.sh", "adapters/claude-code/install.sh", "adapters/hermes/install.sh"):
    ENV["HEADS_UP_HOME"] = f"{WORK}/elsewhere"
    out = run(script, ok=False)
    del ENV["HEADS_UP_HOME"]
    assert "HEADS_UP_HOME" in out and not os.path.exists(f"{WORK}/elsewhere"), out
calls()

with open(HEADS_UP, "rb") as f:
    current = f.read()
with open(HEADS_UP, "w") as f:
    f.write('#!/bin/sh\necho "  hermes-hook AGENT         print items" >&2\nexit 2\n')
out = run("adapters/hermes/install.sh", ok=False)
assert "run scripts/install.sh first" in out and not os.path.exists(f"{HOME}/.hermes/plugins"), out
with open(HEADS_UP, "wb") as f:
    f.write(current)

config = load(".heads-up/config.json")
config["shared_topics"] = ["deploy"]
config["agents"] = {"scribe": {"topics": ["deploy"], "allowed_paths": ["/srv/notes"], "allowed_commands": [["curl", "-s", "http://127.0.0.1:9000/*"]]}}
save(".heads-up/config.json", config)
with open(f"{HOME}/.heads-up/approved", "w") as f:
    f.write("ee8b8806" + "0" * 56 + " server\n")
approved = open(f"{HOME}/.heads-up/approved").read()
out = run("scripts/install.sh")
assert "approve" not in out and "Share a topic" not in out, out

with open(f"{ROOT}/adapters/claude-code/settings.json") as f:
    template = json.load(f)["hooks"]
user_settings = {
    "model": "sonnet",
    "permissions": {"allow": ["Bash(git status)"]},
    "hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": "notify-send done"}]}],
        "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "~/bin/check-bash", "timeout": 5}]}],
    },
}
save(".claude/settings.json", user_settings)
original = open(f"{HOME}/.claude/settings.json").read()
out = run("adapters/claude-code/install.sh")
settings = load(".claude/settings.json")
assert {key: settings[key] for key in ("model", "permissions")} == {key: user_settings[key] for key in ("model", "permissions")}
assert settings["hooks"]["Stop"][0] == user_settings["hooks"]["Stop"][0]
assert settings["hooks"]["PreToolUse"][0] == user_settings["hooks"]["PreToolUse"][0]
for event, groups in template.items():
    for hook in (hook for group in groups for hook in group["hooks"]):
        words = shlex.split(hook["command"])
        wanted = dict(hook, command=shlex.join([HEADS_UP, *words[1:]]))
        found = [h for group in settings["hooks"][event] for h in group["hooks"] if h == wanted]
        assert len(found) == 1, f"{event}: {wanted} found {len(found)} times"
backups = [name for name in os.listdir(f"{HOME}/.claude") if name.endswith(".bak")]
assert len(backups) == 1 and open(f"{HOME}/.claude/{backups[0]}").read() == original, backups
config = load(".heads-up/config.json")
assert config["agents"]["coder"] == {} and config["agents"]["scribe"]["allowed_commands"] and config["shared_topics"] == ["deploy"], config
assert open(f"{HOME}/.heads-up/approved").read() == approved

before = snapshot()
out = run("adapters/claude-code/install.sh")
assert snapshot() == before and "nothing changed" in out, out

out = run("adapters/claude-code/install.sh", "--uninstall")
assert load(".claude/settings.json") == user_settings, load(".claude/settings.json")
before = snapshot()
out = run("adapters/claude-code/install.sh", "--uninstall")
assert snapshot() == before and "nothing changed" in out, out

manual = json.loads(json.dumps(user_settings))
manual["hooks"]["Stop"][0]["hooks"].append({"type": "command", "command": "heads-up wait coder", "asyncRewake": True})
save(".claude/settings.json", manual)
run("adapters/claude-code/install.sh")
stop_hooks = [h["command"] for group in load(".claude/settings.json")["hooks"]["Stop"] for h in group["hooks"]]
assert stop_hooks.count(f"{HEADS_UP} wait coder") == 1 and "heads-up wait coder" not in stop_hooks, stop_hooks
run("adapters/claude-code/install.sh", "--uninstall")
assert load(".claude/settings.json") == user_settings

project = f"{WORK}/project/.claude/settings.json"
run("adapters/claude-code/install.sh", "--agent", "reviewer", "--settings", project)
assert sorted(json.load(open(project))["hooks"]) == sorted(template)
assert "reviewer" in load(".heads-up/config.json")["agents"]
with open(project, "w") as f:
    f.write("{not json")
out = run("adapters/claude-code/install.sh", "--settings", project, ok=False)
assert "not valid JSON" in out and open(project).read() == "{not json", out
out = run("adapters/claude-code/install.sh", "--agent", "a b", ok=False)
assert "agent name" in out, out
calls()

env_text = "LLM_URL=http://127.0.0.1:9000\nTZ=UTC\n"
os.makedirs(f"{HOME}/.hermes")
with open(f"{HOME}/.hermes/.env", "w") as f:
    f.write(env_text)
os.chmod(f"{HOME}/.hermes/.env", 0o600)
hermes_before = {path: value for path, value in snapshot().items() if path.startswith(".hermes")}

out = run("adapters/hermes/install.sh")
for name in ("plugin.yaml", "__init__.py"):
    assert open(f"{HOME}/.hermes/plugins/heads-up/{name}").read() == open(f"{ROOT}/adapters/hermes/{name}").read()
assert open(f"{HOME}/.hermes/.env").read() == env_text + f"HEADS_UP_BIN={HEADS_UP}\nHEADS_UP_AGENT=hermes\n"
assert os.stat(f"{HOME}/.hermes/.env").st_mode & 0o777 == 0o600
made = calls()
assert ["plugins", "enable", "heads-up"] in [c["args"] for c in made], made
added = [c for c in made if c["args"][:2] == ["mcp", "add"]]
assert len(added) == 1 and added[0]["args"] == ["mcp", "add", "heads_up", "--command", HEADS_UP, "--args", "mcp", "hermes"] and added[0]["answers"] == ["y\n"], added
assert "hermes gateway stop" in out, out
assert "hermes" in load(".heads-up/config.json")["agents"]

before = snapshot()
out = run("adapters/hermes/install.sh")
assert snapshot() == before and "Nothing else to do" in out, out
assert not [c for c in calls() if c["args"][:2] == ["mcp", "add"]]

run("adapters/hermes/install.sh", "--agent", "helper")
assert open(f"{HOME}/.hermes/.env").read() == env_text + f"HEADS_UP_BIN={HEADS_UP}\nHEADS_UP_AGENT=helper\n"
added = [c for c in calls() if c["args"][:2] == ["mcp", "add"]]
assert added[0]["args"][-2:] == ["mcp", "helper"] and added[0]["answers"] == ["y\n", "y\n"], added

out = run("adapters/hermes/install.sh", "--uninstall")
assert {path: value for path, value in snapshot().items() if path.startswith(".hermes")} == hermes_before
state = json.load(open(f"{WORK}/hermes-state.json"))
assert state == {"plugins": [], "mcp": {}}, state
assert "hermes gateway stop" in out, out
before = snapshot()
run("adapters/hermes/install.sh", "--uninstall")
assert snapshot() == before

config = load(".heads-up/config.json")
assert config["shared_topics"] == ["deploy"] and config["agents"]["scribe"] == {"topics": ["deploy"], "allowed_paths": ["/srv/notes"], "allowed_commands": [["curl", "-s", "http://127.0.0.1:9000/*"]]}
assert open(f"{HOME}/.heads-up/approved").read() == approved

PACKED = f"{WORK}/packed"
shutil.copytree(f"{ROOT}/scripts", f"{PACKED}/scripts")
shutil.copy2(HEADS_UP, f"{PACKED}/heads-up")
with open(f"{FAKES}/cargo", "w") as f:
    f.write("#!/bin/sh\necho 'a packaged install must not build' >&2\nexit 1\n")
os.chmod(f"{FAKES}/cargo", 0o755)
os.remove(HEADS_UP)
done = sp.run([f"{PACKED}/scripts/install.sh"], env=ENV, capture_output=True, text=True, timeout=600)
assert done.returncode == 0 and f"installed {HEADS_UP}" in done.stdout, done.stdout + done.stderr
assert os.access(HEADS_UP, os.X_OK)

print("install: ok")
