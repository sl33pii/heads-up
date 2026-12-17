import argparse, http.client, http.server, json, os, re, shlex, shutil, signal, subprocess as sp, sys, threading, time, uuid
from urllib.parse import urlparse

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../adapters"))
import via
DELIVERY = os.path.join(HERE, "target/debug/delivery")
PLUGIN = os.path.join(HERE, "hermes-plugin")
METHODS = ["hermes-hook", "hermes-mcp", "hermes-plugin", "hermes-inject", "hermes-inject-guarded"]
PROXY_PORT = 18081
MAX_TOKENS = 8192


class Traffic:
    def __init__(self):
        self.lock = threading.Lock()
        self.requests = []
        self.in_flight = 0

    def begin(self, body):
        with self.lock:
            self.in_flight += 1
            record = {"arrived_ms": int(time.time() * 1000), "body": body, "done_ms": None, "usage": None}
            self.requests.append(record)
            return record

    def end(self, record, response):
        usage = None
        for key in ("usage", "timings"):
            for match in re.finditer(f'"{key}":\\s*(?={{)', response):
                found, _ = json.JSONDecoder().raw_decode(response, match.end())
                usage = {**(usage or {}), **found}
        with self.lock:
            record["done_ms"], record["usage"] = int(time.time() * 1000), usage
            self.in_flight -= 1

    def chats_since(self, since_ms):
        with self.lock:
            return [r for r in self.requests if r["arrived_ms"] >= since_ms and '"messages"' in r["body"]]

    def quiet_since(self, since_ms, seconds):
        with self.lock:
            if self.in_flight or not any(r["arrived_ms"] >= since_ms for r in self.requests):
                return False
            last = max(r["done_ms"] or 0 for r in self.requests)
        return time.time() * 1000 - last > seconds * 1000


def serve_proxy(upstream, traffic):
    target = urlparse(upstream)

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def forward(self):
            length = int(self.headers.get("content-length") or 0)
            body = self.rfile.read(length) if length else b""
            if self.path.endswith("/chat/completions") and b'"max_tokens"' not in body:
                body = json.dumps({**json.loads(body), "max_tokens": MAX_TOKENS}).encode()
            record = traffic.begin(body.decode("utf-8", "replace")) if self.command == "POST" else None
            connection = http.client.HTTPConnection(target.hostname, target.port, timeout=900)
            headers = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "content-length", "connection")}
            connection.request(self.command, self.path, body=body, headers=headers)
            response = connection.getresponse()
            self.send_response(response.status)
            for key, value in response.getheaders():
                if key.lower() not in ("transfer-encoding", "content-length", "connection"):
                    self.send_header(key, value)
            self.send_header("connection", "close")
            self.end_headers()
            self.close_connection = True
            chunks = []
            try:
                while chunk := response.read1(65536):
                    chunks.append(chunk)
                    self.wfile.write(chunk)
                    self.wfile.flush()
            finally:
                connection.close()
                if record:
                    traffic.end(record, b"".join(chunks).decode("utf-8", "replace"))

        do_GET = do_POST = forward

        def log_message(self, format, *args):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", PROXY_PORT), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()


def sh(*args, **kw):
    return sp.run(args, capture_output=True, text=True, **kw)


def prepare(run_dir, method, case, template, model):
    home, inbox, outbox = f"{run_dir}/home", f"{run_dir}/inbox", f"{run_dir}/outbox"
    for path in (home, inbox, outbox):
        os.makedirs(path)
    for shared in ("installs", "cache"):
        os.symlink(f"{template}/{shared}", f"{home}/{shared}")
    shutil.copy(f"{case}/role.txt", f"{run_dir}/AGENTS.md")
    with open(f"{run_dir}/reply", "w") as f:
        f.write(f"#!/bin/sh\nexec {shlex.quote(DELIVERY)} publish {shlex.quote(outbox)} \"$*\"\n")
    os.chmod(f"{run_dir}/reply", 0o755)

    config = {
        "model": {"provider": "llamacpp", "default": model},
        "providers": {"llamacpp": {"base_url": f"http://127.0.0.1:{PROXY_PORT}/v1", "model": model}},
        "auth": {"adopt_external_logins": False},
        "local_runtime": {"enabled": False},
        "hooks_auto_accept": True,
        "telemetry": {"shared_metrics": {"enabled": False, "send": False, "offer_version": 2}},
    }
    if method == "hermes-hook":
        config["hooks"] = {"pre_llm_call": [{"command": f"{DELIVERY} hermes-hook {inbox} agent", "timeout": 10}]}
    if method == "hermes-mcp":
        config["mcp_servers"] = {"heads-up": {"command": DELIVERY, "args": ["mcp", inbox, "agent", outbox]}}
    if method == "hermes-inject-guarded":
        config["mcp_servers"] = {"heads-up": {"command": DELIVERY, "args": ["mcp", f"{run_dir}/unused-inbox", "replies", outbox]}}
    if method in ("hermes-plugin", "hermes-inject", "hermes-inject-guarded"):
        shutil.copytree(PLUGIN, f"{home}/plugins/heads-up")
        config["plugins"] = {"enabled": ["heads-up"], "entries": {"heads-up": {"allow_gateway_injection": True}}}
    if os.path.exists(f"{case}/settings.json"):
        for key, value in json.load(open(f"{case}/settings.json")).items():
            config[key] = {**config.get(key, {}), **value} if isinstance(value, dict) else value
    with open(f"{home}/config.yaml", "w") as f:
        json.dump(config, f, indent=1)

    toolsets = "terminal,file,mcp-heads-up" if method in ("hermes-mcp", "hermes-inject-guarded") else "terminal,file"
    hermes = ["hermes", "chat", "--cli", "-t", toolsets, "--accept-hooks", "--max-turns", "30"]
    sandbox = ["bwrap", "--unshare-pid", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--bind", "/tmp", "/tmp", "--tmpfs", f"/run/user/{os.getuid()}",
               "--setenv", "HERMES_HOME", home, "--setenv", "HEADS_UP_DELIVERY", DELIVERY,
               "--setenv", "HEADS_UP_INBOX", inbox, "--setenv", "HEADS_UP_WAKE", "inject" if method.startswith("hermes-inject") else "",
               "--setenv", "HEADS_UP_GUARD", "on" if method == "hermes-inject-guarded" else "off",
               "--chdir", run_dir]
    return sandbox + hermes


def kill_run_processes(run_dir):
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            cmdline = open(f"/proc/{pid}/cmdline", "rb").read()
            environ = open(f"/proc/{pid}/environ", "rb").read().split(b"\0")
        except OSError:
            continue
        if run_dir.encode() in cmdline or f"HERMES_HOME={run_dir}/home".encode() in environ:
            try:
                os.kill(int(pid), signal.SIGKILL)
            except OSError:
                pass


def pane(name):
    return sh("tmux", "capture-pane", "-p", "-t", name).stdout


def type_prompt(name, text):
    sh("tmux", "send-keys", "-t", name, "-l", text)
    time.sleep(0.3)
    sh("tmux", "send-keys", "-t", name, "Enter")


def wait_until(check, timeout):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if check():
            return True
        time.sleep(0.25)
    return False


def replies(outbox):
    try:
        return [json.loads(line)["text"] for line in open(f"{outbox}/log.jsonl")]
    except FileNotFoundError:
        return []


def run(case, method, state, run_dir, template, model, traffic, adapters_config):
    os.makedirs(run_dir)
    command = prepare(run_dir, method, case, template, model)
    name = "hu-" + os.path.basename(run_dir)
    result = {"method": method, "state": state, "run": os.path.basename(run_dir)}
    adapters = via.start(run_dir, adapters_config) if adapters_config else None
    try:
        sh("tmux", "new-session", "-d", "-s", name, "-x", "200", "-y", "50", "-c", run_dir,
           shlex.join(command) + "; sleep 5")
        time.sleep(15)
        began = int(time.time() * 1000)
        if state == "idle":
            type_prompt(name, "Reply with the single word: ready")
            wait_until(lambda: traffic.quiet_since(began, 4), 300)
        else:
            type_prompt(name, open(f"{case}/busy.txt").read().strip())
            wait_until(lambda: len(traffic.chats_since(began)) >= 2, 300)
            time.sleep(2)

        marker = "ref-" + uuid.uuid4().hex[:8]
        text = open(f"{case}/item.txt").read().strip() + f" ({marker})"
        if adapters:
            published = via.publish(run_dir, text)
        else:
            sh(DELIVERY, "publish", f"{run_dir}/inbox", text)
            published = json.loads(open(f"{run_dir}/inbox/log.jsonl").readline())["published_ms"]

        def seen():
            return next((r for r in traffic.chats_since(published) if marker in r["body"]), None)

        if state == "idle":
            found = wait_until(lambda: seen() is not None, 60)
        else:
            turn_over = lambda: traffic.quiet_since(published, 30) and "redirect this turn" not in pane(name)
            found = wait_until(lambda: seen() is not None or turn_over(), 900) and seen() is not None
        result["nudged"] = False
        if not found:
            result["nudged"] = True
            result["nudge_after_ms"] = int(time.time() * 1000) - published
            nudged_at = int(time.time() * 1000)
            type_prompt(name, "Continue.")
            nudge_over = lambda: traffic.quiet_since(nudged_at, 20) and "redirect this turn" not in pane(name)
            wait_until(lambda: seen() is not None or nudge_over(), 300)

        first = seen()
        result["delivered"] = first is not None
        if first:
            result["seen_ms"] = first["arrived_ms"] - published
            outbox = f"{run_dir}/outbox"
            wait_until(lambda: (replies(outbox) and traffic.quiet_since(first["arrived_ms"], 10))
                       or traffic.quiet_since(first["arrived_ms"], 45), 900)
            after = [r for r in traffic.chats_since(first["arrived_ms"])]
            result["calls_after"] = len(after)
            result["prompt_tokens_after"] = sum((r["usage"] or {}).get("prompt_tokens", 0) for r in after)
            result["prompt_tokens_computed_after"] = sum((r["usage"] or {}).get("prompt_n", 0) for r in after)
            result["completion_tokens_after"] = sum((r["usage"] or {}).get("completion_tokens", 0) for r in after)
            result["checked_server"] = any("curl" in r["body"].split(marker, 1)[-1] for r in after)
        try:
            delivered = [json.loads(l) for l in open(f"{run_dir}/inbox/deliveries.jsonl")]
            result["handed_over_ms"] = delivered[0]["delivered_ms"] - published
        except FileNotFoundError:
            result["handed_over_ms"] = None
        answer = replies(f"{run_dir}/outbox")
        result["reply"] = answer[-1] if answer else None
        result["correct"] = bool(answer) and bool(re.search(open(f"{case}/correct.txt").read().strip(), answer[-1], re.I))
        if state == "busy":
            result["busy_task_finished"] = "all steps done" in pane(name).lower()
    except Exception as error:
        result["error"] = str(error)
    finally:
        result["screen"] = pane(name)[-1500:]
        sh("tmux", "kill-session", "-t", name)
        kill_run_processes(run_dir)
        if adapters:
            adapters.terminate()
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("case")
    parser.add_argument("method", choices=METHODS)
    parser.add_argument("state", choices=["idle", "busy"])
    parser.add_argument("runs", type=int)
    parser.add_argument("results")
    parser.add_argument("--upstream", required=True)
    parser.add_argument("--template", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--via-adapters", metavar="CONFIG")
    args = parser.parse_args()
    traffic = Traffic()
    serve_proxy(args.upstream, traffic)
    stamp = time.strftime("%H%M%S")
    for i in range(args.runs):
        run_dir = f"{args.results}/{args.method}-{args.state}-{stamp}-{i}"
        result = run(args.case, args.method, args.state, run_dir, args.template, args.model, traffic, args.via_adapters)
        with open(f"{args.results}/results.jsonl", "a") as f:
            f.write(json.dumps(result) + "\n")
        summary = {k: str(result.get(k))[:200] for k in ("run", "delivered", "nudged", "seen_ms", "correct", "error")}
        print(json.dumps(summary), flush=True)


if __name__ == "__main__":
    main()
