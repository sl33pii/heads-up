from datetime import datetime
import argparse, glob, json, os, re, shlex, subprocess as sp, sys, threading, time, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../adapters"))
import via
DELIVERY = os.path.join(HERE, "target/debug/delivery")
PROJECTS = os.path.expanduser("~/.claude/projects")
METHODS = ["channel", "rewake", "prompt-hook", "tool-hook", "mcp", "stop-hook"]


def sh(*args, **kw):
    return sp.run(args, capture_output=True, text=True, **kw)


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(value, f, indent=1)


def prepare(run_dir, method, role):
    inbox, outbox = f"{run_dir}/inbox", f"{run_dir}/outbox"
    os.makedirs(inbox), os.makedirs(outbox)
    with open(f"{run_dir}/reply", "w") as f:
        f.write(f"#!/bin/sh\nexec {shlex.quote(DELIVERY)} publish {shlex.quote(outbox)} \"$*\"\n")
    os.chmod(f"{run_dir}/reply", 0o755)

    servers = {}
    if method == "channel":
        servers["heads-up"] = {"command": DELIVERY, "args": ["channel", inbox, "agent"]}
    if method == "mcp":
        servers["heads-up"] = {"command": DELIVERY, "args": ["mcp", inbox, "agent", outbox]}
    write_json(f"{run_dir}/.mcp.json", {"mcpServers": servers})

    hooks = {}
    if method == "rewake":
        hooks["SessionStart"] = [{"hooks": [{"type": "command", "asyncRewake": True, "timeout": 3600,
                                             "command": f"{DELIVERY} wait {inbox} agent"}]}]
    if method == "prompt-hook":
        hooks["UserPromptSubmit"] = [{"hooks": [{"type": "command",
                                                 "command": f"{DELIVERY} hook {inbox} agent UserPromptSubmit"}]}]
    if method == "tool-hook":
        hooks["PostToolUse"] = [{"matcher": "*", "hooks": [{"type": "command",
                                                            "command": f"{DELIVERY} hook {inbox} agent PostToolUse"}]}]
    if method == "stop-hook":
        hooks["Stop"] = [{"hooks": [{"type": "command", "command": f"{DELIVERY} hook {inbox} agent Stop"}]}]
    write_json(f"{run_dir}/.claude/settings.json", {"hooks": hooks})

    command = ["claude", "--model", MODEL, "--session-id", str(uuid.uuid4()),
               "--setting-sources", "project,local", "--strict-mcp-config",
               "--mcp-config", f"{run_dir}/.mcp.json", "--permission-mode", "dontAsk",
               "--allowedTools", "Bash(curl:*)", "Bash(sleep:*)", "Bash(./reply:*)", "Read", *(f"Bash({c}:*)" for c in ALLOW),
               "mcp__heads-up__check_messages", "--append-system-prompt", role]
    if method == "channel":
        command += ["--dangerously-load-development-channels", "server:heads-up"]
    return command


def pane(name):
    return sh("tmux", "capture-pane", "-p", "-t", name).stdout


def type_prompt(name, text):
    sh("tmux", "send-keys", "-t", name, "-l", text)
    time.sleep(0.3)
    sh("tmux", "send-keys", "-t", name, "Enter")


def start(name, run_dir, command):
    line = "CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 " + shlex.join(command) + "; sleep 5"
    sh("tmux", "new-session", "-d", "-s", name, "-x", "200", "-y", "50", "-c", run_dir, line)
    deadline = time.time() + 60
    while time.time() < deadline:
        screen = pane(name)
        if "Yes, I trust this folder" in screen:
            sh("tmux", "send-keys", "-t", name, "Down"), time.sleep(0.3), sh("tmux", "send-keys", "-t", name, "Enter")
        elif "I am using this for local development" in screen:
            sh("tmux", "send-keys", "-t", name, "Enter")
        elif "shift+tab to cycle" in screen:
            time.sleep(2)
            return
        time.sleep(0.5)
    raise RuntimeError("session never became ready:\n" + pane(name))


def transcript(session_id):
    paths = glob.glob(f"{PROJECTS}/*/{session_id}.jsonl")
    if not paths:
        return []
    entries = []
    for line in open(paths[0], encoding="utf-8", errors="replace"):
        try:
            entries.append((json.loads(line), line))
        except ValueError:
            pass
    return entries


def ms(entry):
    stamp = entry.get("timestamp")
    if not stamp:
        return None
    return int(datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp() * 1000)


def turn_ended_after(entries, after_ms):
    for entry, _ in reversed(entries):
        if entry.get("type") == "assistant":
            message = entry.get("message") or {}
            return (ms(entry) or 0) > after_ms and message.get("stop_reason") == "end_turn"
    return False


def first_tool_after(entries, after_ms):
    for entry, _ in entries:
        if entry.get("type") == "assistant" and (ms(entry) or 0) > after_ms:
            if any(c.get("type") == "tool_use" for c in (entry.get("message") or {}).get("content") or []):
                return True
    return False


def wait_until(check, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if check():
            return True
        time.sleep(0.25)
    return False


def find_marker(entries, marker):
    hits = [i for i, (entry, line) in enumerate(entries) if marker in line and entry.get("type") != "assistant"]
    for index in hits:
        if entries[index][0].get("operation") == "remove":
            return index
    for index in hits:
        if entries[index][0].get("type") != "queue-operation":
            return index
    return None


def measure(entries, index, published):
    inserted = ms(entries[index][0])
    seen = None
    for entry, _ in entries[index + 1:]:
        if entry.get("type") == "assistant" and (ms(entry) or 0) >= inserted:
            seen = ms(entry)
            break
    usage, ids, checked = {"in": 0, "cache_write": 0, "cache_read": 0, "out": 0}, set(), False
    for entry, line in entries[index:]:
        message = entry.get("message") or {}
        if entry.get("type") != "assistant":
            continue
        checked = checked or "curl" in line
        if message.get("id") in ids:
            continue
        ids.add(message.get("id"))
        u = message.get("usage") or {}
        usage["in"] += u.get("input_tokens", 0)
        usage["cache_write"] += u.get("cache_creation_input_tokens", 0)
        usage["cache_read"] += u.get("cache_read_input_tokens", 0)
        usage["out"] += u.get("output_tokens", 0)
    first = entries[index][0]
    carried = first.get("message") or first.get("attachment") or first.get("content") or ""
    kind = first.get("type")
    attachment = (entries[index][0].get("attachment") or {}).get("type")
    return {"entry": f"{kind}/{attachment}" if attachment else kind,
            "inserted_ms": inserted - published if inserted else None,
            "seen_ms": seen - published if seen else None,
            "tokens_after": usage, "checked_server": checked, "injected_chars": len(json.dumps(carried, ensure_ascii=False))}


def replies(outbox):
    try:
        return [json.loads(line)["text"] for line in open(f"{outbox}/log.jsonl")]
    except FileNotFoundError:
        return []


def run(case, method, state, run_dir):
    os.makedirs(run_dir)
    role = open(f"{case}/role.txt").read()
    command = prepare(run_dir, method, role)
    session_id = command[command.index("--session-id") + 1]
    name = "hu-" + os.path.basename(run_dir)
    result = {"method": method, "state": state, "run": os.path.basename(run_dir), "session": session_id}
    adapters = via.start(run_dir, VIA) if VIA else None
    try:
        start(name, run_dir, command)
        began = int(time.time() * 1000)
        if state == "idle":
            type_prompt(name, "Reply with the single word: ready")
            wait_until(lambda: turn_ended_after(transcript(session_id), began), 90)
            time.sleep(3)
        else:
            type_prompt(name, open(f"{case}/busy.txt").read().strip())
            wait_until(lambda: first_tool_after(transcript(session_id), began), 90)
            time.sleep(2)

        marker = "ref-" + uuid.uuid4().hex[:8]
        text = open(f"{case}/item.txt").read().strip() + f" ({marker})"
        if VIA:
            published = via.publish(run_dir, text)
        else:
            sh(DELIVERY, "publish", f"{run_dir}/inbox", text)
            published = json.loads(open(f"{run_dir}/inbox/log.jsonl").readline())["published_ms"]

        window = 60 if state == "idle" else 150
        found = wait_until(lambda: find_marker(transcript(session_id), marker) is not None, window)
        result["nudged"] = False
        if not found:
            result["nudged"] = True
            nudge_at = int(time.time() * 1000)
            type_prompt(name, "Continue.")
            found = wait_until(lambda: find_marker(transcript(session_id), marker) is not None, 60)
            result["nudge_after_ms"] = nudge_at - published

        entries = transcript(session_id)
        index = find_marker(entries, marker)
        result["delivered"] = index is not None
        if index is not None:
            result.update(measure(entries, index, published))
            wait_until(lambda: turn_ended_after(transcript(session_id), ms(entries[index][0])), 300)
            result.update(measure(transcript(session_id), index, published))
        try:
            delivered = [json.loads(l) for l in open(f"{run_dir}/inbox/deliveries.jsonl")]
            result["handed_over_ms"] = delivered[0]["delivered_ms"] - published
        except FileNotFoundError:
            result["handed_over_ms"] = None
        answer = replies(f"{run_dir}/outbox")
        result["reply"] = answer[-1] if answer else None
        result["correct"] = bool(answer) and bool(re.search(open(f"{case}/correct.txt").read().strip(), answer[-1], re.I))
        if state == "busy":
            texts = [c.get("text", "") for e, _ in transcript(session_id) if e.get("type") == "assistant"
                     for c in (e.get("message") or {}).get("content") or [] if c.get("type") == "text"]
            result["busy_task_finished"] = any("step 6" in t.lower() or "all steps done" in t.lower() for t in texts)
    except Exception as error:
        result["error"] = str(error)
    finally:
        result["screen"] = pane(name)[-1500:]
        sh("tmux", "kill-session", "-t", name)
        if adapters:
            adapters.terminate()
    return result


def main():
    global MODEL, VIA, ALLOW
    parser = argparse.ArgumentParser()
    parser.add_argument("case")
    parser.add_argument("method", choices=METHODS)
    parser.add_argument("state", choices=["idle", "busy"])
    parser.add_argument("runs", type=int)
    parser.add_argument("results")
    parser.add_argument("--parallel", type=int, default=3)
    parser.add_argument("--model", default="haiku")
    parser.add_argument("--via-adapters", metavar="CONFIG")
    parser.add_argument("--allow", action="append", default=[], metavar="COMMAND")
    args = parser.parse_args()
    MODEL, VIA, ALLOW = args.model, args.via_adapters, args.allow
    stamp = time.strftime("%H%M%S")
    pending = [f"{args.results}/{args.method}-{args.state}-{stamp}-{i}" for i in range(args.runs)]
    out_path = f"{args.results}/results.jsonl"
    lock = threading.Lock()

    def worker():
        while True:
            with lock:
                if not pending:
                    return
                run_dir = pending.pop(0)
            result = run(args.case, args.method, args.state, run_dir)
            with lock, open(out_path, "a") as f:
                f.write(json.dumps(result) + "\n")
            summary = {k: str(result.get(k))[:200] for k in ("run", "delivered", "nudged", "seen_ms", "correct", "error")}
            print(json.dumps(summary), flush=True)

    threads = [threading.Thread(target=worker) for _ in range(args.parallel)]
    [t.start() for t in threads]
    [t.join() for t in threads]


if __name__ == "__main__":
    main()
