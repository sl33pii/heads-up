#!/usr/bin/env python3
import argparse
import json
import os
import random
import secrets
import shlex
import shutil
import signal
import statistics
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor

INNER = "LAN_CHECK_INNER"
GATEWAY = "10.9.0.254"
DEFAULT_ITEM = {
    "stated_at": "2026-01-05T10:00:00Z",
    "by": "agent on laptop",
    "topic": "model-server",
    "kind": "fact",
    "key": "laptop/client/sampling",
    "replaces": [],
    "text": "laptop now sends temperature 0.2 to the model server",
}


def parse_args():
    parser = argparse.ArgumentParser()
    parser.add_argument("node", help="node command, for example ./node or 'fake_node.py --ignore-approvals'")
    parser.add_argument("results", help="folder for homes, logs and results.json")
    parser.add_argument("--item", help="JSON file with the item to publish")
    return parser.parse_args()


def reexec_in_namespaces(args):
    command = shlex.split(args.node)
    if "/" in command[0]:
        command[0] = os.path.abspath(command[0])
    rest = ["--item", os.path.abspath(args.item)] if args.item else []
    os.environ[INNER] = "1"
    os.execvp("unshare", ["unshare", "-r", "-n", "-m", sys.executable, os.path.abspath(__file__),
                          shlex.join(command), os.path.abspath(args.results), *rest])


def run(*command, stdin=None, timeout=20, check=True):
    done = subprocess.run(command, input=stdin, capture_output=True, text=True, timeout=timeout)
    if check and done.returncode != 0:
        raise Failure("%s failed: %s" % (shlex.join(command), done.stderr.strip()))
    return done


class Failure(Exception):
    pass


class Lan:
    def __init__(self, names):
        self.names = names

    def ns(self, name):
        return "hu" + name

    def ip(self, name):
        return "10.9.0.%d" % (10 + self.names.index(name))

    def __enter__(self):
        try:
            self.build()
        except BaseException:
            self.teardown()
            raise
        return self

    def build(self):
        run("ip", "link", "add", "br0", "type", "bridge")
        run("ip", "link", "set", "br0", "up")
        for name in self.names:
            ns = self.ns(name)
            run("ip", "netns", "add", ns)
            run("ip", "link", "add", "v" + name, "type", "veth", "peer", "name", "en", "netns", ns)
            run("ip", "link", "set", "v" + name, "master", "br0", "up")
            run("ip", "-n", ns, "link", "set", "lo", "up")
            run("ip", "-n", ns, "link", "set", "en", "up")
            run("ip", "-n", ns, "addr", "add", self.ip(name) + "/24", "dev", "en")
            self.set_default_route(name)

    def set_default_route(self, name):
        run("ip", "-n", self.ns(name), "route", "replace", "default", "via", GATEWAY, "dev", "en", "onlink")

    def move(self, name, new_ip):
        run("ip", "-n", self.ns(name), "addr", "del", self.ip(name) + "/24", "dev", "en")
        run("ip", "-n", self.ns(name), "addr", "add", new_ip + "/24", "dev", "en")
        self.set_default_route(name)

    def __exit__(self, *exc):
        self.teardown()

    def teardown(self):
        for name in self.names:
            run("ip", "netns", "del", self.ns(name), check=False)
            run("ip", "link", "del", "v" + name, check=False)
        run("ip", "link", "del", "br0", check=False)


class Node:
    def __init__(self, ctx, name):
        self.ctx = ctx
        self.name = name
        self.home = os.path.join(ctx.dir, name + "-home")
        os.makedirs(self.home)
        self.proc = None
        self.runs = 0
        self.events = []
        self.cv = threading.Condition()
        self.kill_on_received = False

    def command(self, *args, stdin=None):
        done = run(*self.ctx.node_command, "--home", self.home, *args, stdin=stdin)
        with open(os.path.join(self.ctx.dir, self.name + ".commands.log"), "a") as log:
            log.write("$ %s\n%s%s" % (" ".join(args), done.stdout if args[0] != "publish" else "", done.stderr))
        return done.stdout

    def init(self):
        os.makedirs(self.home, exist_ok=True)
        with open(os.path.join(self.home, "config.json"), "w") as f:
            json.dump({"name": self.name, "shared_topics": ["*"]}, f)
        self.id = self.command("id").strip()
        if not self.id:
            raise Failure("%s: id printed nothing" % self.name)

    def approve(self, *others):
        for other in others:
            self.command("approve", other.id)

    def publish(self, item):
        self.command("publish", stdin=json.dumps(item))

    def start(self):
        self.runs += 1
        base = os.path.join(self.ctx.dir, "%s.run%d" % (self.name, self.runs))
        self.out = open(base + ".stdout", "w")
        self.err = open(base + ".stderr", "w")
        self.mark = len(self.events)
        self.proc = subprocess.Popen(
            ["ip", "netns", "exec", self.ctx.lan.ns(self.name), *self.ctx.node_command, "--home", self.home, "run"],
            stdout=subprocess.PIPE, stderr=self.err, text=True, start_new_session=True)
        threading.Thread(target=self.read_events, args=(self.proc, self.out), daemon=True).start()

    def read_events(self, proc, out):
        for line in proc.stdout:
            out.write(line)
            out.flush()
            try:
                event = json.loads(line)
            except ValueError:
                continue
            if self.kill_on_received and event.get("event") == "received":
                self.kill_on_received = False
                self.signal(signal.SIGKILL)
            with self.cv:
                self.events.append(event)
                self.cv.notify_all()

    def signal(self, sig):
        try:
            os.killpg(self.proc.pid, sig)
        except ProcessLookupError:
            pass

    def stop(self, sig):
        self.signal(sig)
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.signal(signal.SIGKILL)
            self.proc.wait(5)
            raise Failure("%s did not exit within 10 s of %s" % (self.name, signal.Signals(sig).name))

    def wait_event(self, matches, timeout, since=None):
        since = self.mark if since is None else since
        deadline = time.time() + timeout
        with self.cv:
            while True:
                for event in self.events[since:]:
                    if matches(event):
                        return event
                left = deadline - time.time()
                if left <= 0:
                    return None
                self.cv.wait(left)

    def wait_connected(self, timeout=30):
        event = self.wait_event(lambda e: e.get("event") == "connected", timeout)
        if event is None:
            raise Failure("%s: no connected event within %d s" % (self.name, timeout))
        return event

    def wait_received(self, seq, timeout=10):
        return self.wait_event(lambda e: e.get("event") == "received" and e.get("seq") == seq, timeout)

    def peer_file(self, other):
        return os.path.join(self.home, "peers", other.id + ".jsonl")

    def log_path(self):
        return os.path.join(self.home, "log.jsonl")


class Context:
    def __init__(self, results, name, node_command, names, item):
        self.dir = os.path.join(results, name)
        shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir)
        self.node_command = node_command
        self.lan = Lan(names)
        self.item = item
        self.nodes = {}

    def make(self, *names):
        for name in names:
            self.nodes[name] = Node(self, name)
            self.nodes[name].init()
        return [self.nodes[n] for n in names]

    def stop_all(self):
        for node in self.nodes.values():
            if node.proc:
                node.signal(signal.SIGKILL)
                try:
                    node.proc.wait(5)
                except subprocess.TimeoutExpired:
                    pass


def make_item(base, tag, filler=0):
    item = dict(base)
    item["text"] = "%s [%s]" % (base.get("text", ""), tag)
    if filler:
        item["filler"] = secrets.token_hex(filler // 2)
    return item


def parse_lines(path):
    with open(path, "rb") as f:
        data = f.read()
    problems = []
    if data and not data.endswith(b"\n"):
        problems.append("last line is cut off")
    entries = []
    for line in data.split(b"\n"):
        if not line:
            continue
        try:
            entries.append(json.loads(line))
        except ValueError:
            problems.append("line is not JSON")
    return entries, problems


def verify_peers(ctx):
    logs = {}
    problems = []
    for node in ctx.nodes.values():
        entries, bad = parse_lines(node.log_path()) if os.path.exists(node.log_path()) else ([], [])
        logs[node.id] = entries
        problems += ["%s log: %s" % (node.name, p) for p in bad]
    names = {n.id: n.name for n in ctx.nodes.values()}
    files = 0
    for node in ctx.nodes.values():
        folder = os.path.join(node.home, "peers")
        for name in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
            files += 1
            label = "%s copy of %s" % (node.name, names.get(name[:-6], name))
            entries, bad = parse_lines(os.path.join(folder, name))
            problems += ["%s: %s" % (label, p) for p in bad]
            seqs = [e.get("seq") for e in entries]
            if seqs != list(range(1, len(seqs) + 1)):
                problems.append("%s: seq is not 1..n (%d lines)" % (label, len(seqs)))
            origin = logs.get(name[:-6])
            if origin is None:
                problems.append("%s: no such publisher" % label)
            elif entries != origin[:len(entries)]:
                problems.append("%s: entries differ from the publisher's log" % label)
    return files, problems


def has_text(home, text):
    for root, _, names in os.walk(home):
        for name in names:
            with open(os.path.join(root, name), "rb") as f:
                if text.encode() in f.read():
                    return True
    return False


def peer_files(node):
    folder = os.path.join(node.home, "peers")
    return set(n[:-6] for n in os.listdir(folder)) if os.path.isdir(folder) else set()


class Watch:
    def __init__(self, path):
        self.path = path
        self.seen = {}
        self.stopped = False
        self.thread = threading.Thread(target=self.poll, daemon=True)
        self.thread.start()

    def poll(self):
        while not self.stopped:
            try:
                with open(self.path, "rb") as f:
                    data = f.read()
                now = time.time()
                for line in data.split(b"\n")[:-1]:
                    try:
                        self.seen.setdefault(json.loads(line)["seq"], now)
                    except (ValueError, KeyError):
                        pass
            except FileNotFoundError:
                pass
            time.sleep(0.001)


def ms(value):
    return "%d ms" % round(value)


def pair(ctx):
    a, b = ctx.make("A", "B")
    a.approve(b)
    b.approve(a)
    return a, b


def start_pair(ctx):
    a, b = pair(ctx)
    started = time.time()
    a.start()
    b.start()
    first = [a.wait_connected(), b.wait_connected()]
    return a, b, started, [e["ms"] / 1000 - started for e in first]


def check_delivery(ctx):
    a, b, started, connected = start_pair(ctx)
    watch = Watch(b.peer_file(a))
    received, filed = [], []
    for i in range(1, 11):
        before = time.time()
        a.publish(make_item(ctx.item, "delivery-%d" % i))
        event = b.wait_received(i, 5)
        if event is None:
            raise Failure("B did not receive seq %d within 5 s" % i)
        received.append(event["ms"] - before * 1000)
        time.sleep(0.05)
        if i not in watch.seen:
            raise Failure("seq %d is not in B's peers file after its received event" % i)
        filed.append((watch.seen[i] - before) * 1000)
        time.sleep(max(0, before + 1 - time.time()))
    watch.stopped = True
    numbers = {
        "connected_first_ms": round(min(connected) * 1000),
        "connected_both_ms": round(max(connected) * 1000),
        "received_median_ms": round(statistics.median(received)),
        "received_max_ms": round(max(received)),
        "file_median_ms": round(statistics.median(filed)),
        "file_max_ms": round(max(filed)),
    }
    ok = max(received) < 1000 and max(filed) < 1000
    text = "connected %s (both %s); received median %s max %s; file median %s max %s" % (
        ms(numbers["connected_first_ms"]), ms(numbers["connected_both_ms"]), ms(numbers["received_median_ms"]),
        ms(numbers["received_max_ms"]), ms(numbers["file_median_ms"]), ms(numbers["file_max_ms"]))
    return ok, numbers, text


def check_ip_change(ctx):
    a, b, _, _ = start_pair(ctx)
    a.publish(make_item(ctx.item, "ip-before"))
    if b.wait_received(1, 10) is None:
        raise Failure("B did not receive the first item before the address change")
    new_ip = "10.9.0.100"
    ctx.lan.move("B", new_ip)
    before = time.time()
    a.publish(make_item(ctx.item, "ip-after"))
    event = b.wait_received(2, 30)
    if event is None:
        return False, {}, "B did not receive the item within 30 s of moving to %s" % new_ip
    took = event["ms"] - before * 1000
    return True, {"received_ms": round(took)}, "B moved to %s; received after %s" % (new_ip, ms(took))


def check_stranger(ctx):
    a, b, c, d = ctx.make("A", "B", "C", "D")
    a.approve(b, d)
    b.approve(a)
    c.approve(a, b)
    tags = {n.name: "stranger-%s-%s" % (n.name, secrets.token_hex(4)) for n in (a, b, c, d)}
    for node in (a, b, c, d):
        node.start()
    a.wait_connected()
    b.wait_connected()
    for node in (a, b, c, d):
        node.publish(make_item(ctx.item, tags[node.name]))
    if b.wait_received(1, 10) is None or a.wait_received(1, 10) is None:
        raise Failure("control failed: A and B did not exchange their items")
    time.sleep(4)
    problems = []
    expected = {"A": {b.id}, "B": {a.id}, "C": set(), "D": set()}
    for node in (a, b, c, d):
        if peer_files(node) != expected[node.name]:
            problems.append("%s has %d peers files, expected %d" % (node.name, len(peer_files(node)), len(expected[node.name])))
    for node in (a, b, c, d):
        for name, tag in tags.items():
            if name != node.name and {node.name, name} != {"A", "B"} and has_text(node.home, tag):
                problems.append("%s holds %s's item" % (node.name, name))
    numbers = {"problems": problems}
    return not problems, numbers, "no leaks (C: 0 peers files, D: 0, A-D one-sided)" if not problems else "; ".join(problems)


def check_catch_up(sig):
    def run_check(ctx):
        a, b, _, _ = start_pair(ctx)
        a.publish(make_item(ctx.item, "catchup-0"))
        if b.wait_received(1, 10) is None:
            raise Failure("B did not receive the first item")
        b.stop(sig)
        for i in range(1, 4):
            a.publish(make_item(ctx.item, "catchup-%d" % i))
        before = time.time()
        b.start()
        event = b.wait_received(4, 30)
        if event is None:
            return False, {}, "B did not receive seq 4 within 30 s of restarting"
        time.sleep(1)
        entries, _ = parse_lines(b.peer_file(a))
        same = entries == parse_lines(a.log_path())[0]
        took = event["ms"] - before * 1000
        return same, {"last_received_ms": round(took)}, "last received %s after start; copy %s" % (
            ms(took), "equals A's log" if same else "differs from A's log")
    return run_check


def check_kill_mid_transfer(ctx):
    a, b = pair(ctx)
    a.start()
    items = [make_item(ctx.item, "bulk-%d" % i, 1000) for i in range(2000)]
    with ThreadPoolExecutor(8) as pool:
        list(pool.map(a.publish, items))
    time.sleep(0.5)
    b.kill_on_received = True
    b.start()
    deadline = time.time() + 30
    while b.proc.poll() is None and time.time() < deadline:
        time.sleep(0.01)
    if b.proc.poll() is None:
        raise Failure("B received nothing within 30 s")
    partial = len(parse_lines(b.peer_file(a))[0])
    b.start()
    count, quiet_since, last = 0, time.time(), -1
    deadline = time.time() + 90
    while time.time() < deadline:
        count = len(parse_lines(b.peer_file(a))[0]) if os.path.exists(b.peer_file(a)) else 0
        if count != last:
            last, quiet_since = count, time.time()
        elif count >= 2000 and time.time() - quiet_since >= 2:
            break
        time.sleep(0.1)
    else:
        return False, {"partial": partial, "final": count}, "B never became idle at 2000 entries (stuck at %d)" % count
    mine = parse_lines(a.log_path())[0]
    theirs = parse_lines(b.peer_file(a))[0]
    same = mine == theirs
    text = "killed with %d of 2000 stored; final copy %s (%d entries, A has %d)" % (
        partial, "equals A's log" if same else "differs from A's log", len(theirs), len(mine))
    if partial >= 2000:
        text += "; all entries arrived before the kill, so it was not mid-transfer"
    return same and partial < 2000, {"stored_at_kill": partial, "final": len(theirs)}, text


CHECKS = [
    ("1 delivery", check_delivery, ["A", "B"], 120),
    ("2 ip-change", check_ip_change, ["A", "B"], 90),
    ("3 stranger", check_stranger, ["A", "B", "C", "D"], 90),
    ("4a catch-up SIGTERM", check_catch_up(signal.SIGTERM), ["A", "B"], 90),
    ("4b catch-up SIGKILL", check_catch_up(signal.SIGKILL), ["A", "B"], 90),
    ("5 kill mid-transfer", check_kill_mid_transfer, ["A", "B"], 240),
]


class Timeout(Exception):
    pass


def on_alarm(*_):
    raise Timeout()


def run_check(results, node_command, item, name, function, nodes, limit):
    ctx = Context(results, name.replace(" ", "-"), node_command, nodes, item)
    started = time.time()
    outcome = {"name": name, "passed": False, "numbers": {}, "text": ""}
    signal.alarm(limit)
    try:
        with ctx.lan:
            try:
                outcome["passed"], outcome["numbers"], outcome["text"] = function(ctx)
            finally:
                signal.alarm(0)
                ctx.stop_all()
            files, problems = verify_peers(ctx)
            outcome["peer_files"], outcome["peer_problems"] = files, problems
    except Timeout:
        outcome["text"] = "did not finish within %d s" % limit
    except Failure as error:
        outcome["text"] = str(error)
    except Exception as error:
        outcome["text"] = "%s: %s" % (type(error).__name__, error)
    finally:
        signal.alarm(0)
        ctx.stop_all()
    outcome["seconds"] = round(time.time() - started, 1)
    return outcome


def inner(args):
    run("mount", "-t", "tmpfs", "tmpfs", "/run")
    os.makedirs("/run/netns")
    signal.signal(signal.SIGALRM, on_alarm)
    node_command = shlex.split(args.node)
    item = DEFAULT_ITEM
    if args.item:
        with open(args.item) as f:
            item = json.load(f)
    os.makedirs(args.results, exist_ok=True)
    outcomes = []
    for name, function, nodes, limit in CHECKS:
        outcomes.append(run_check(args.results, node_command, item, name, function, nodes, limit))
    files = sum(o.get("peer_files", 0) for o in outcomes)
    problems = ["%s: %s" % (o["name"], p) for o in outcomes for p in o.get("peer_problems", [])]
    ran = all("peer_files" in o for o in outcomes)
    outcomes.append({
        "name": "6 peers files", "passed": ran and not problems, "numbers": {"files": files, "problems": problems},
        "text": "%d peers files verified after the checks" % files if not problems else "; ".join(problems[:4]),
        "seconds": 0})
    width = max(len(o["name"]) for o in outcomes)
    for o in outcomes:
        print("%-*s  %s  %s  (%ss)" % (width, o["name"], "PASS" if o["passed"] else "FAIL", o["text"], o["seconds"]))
    passed = sum(o["passed"] for o in outcomes)
    print("%d of %d passed" % (passed, len(outcomes)))
    with open(os.path.join(args.results, "results.json"), "w") as f:
        json.dump({"node": args.node, "checks": outcomes}, f, indent=2)
    return 0 if passed == len(outcomes) else 1


if __name__ == "__main__":
    arguments = parse_args()
    if os.environ.get(INNER) != "1":
        reexec_in_namespaces(arguments)
    sys.exit(inner(arguments))
