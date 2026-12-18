import json, os, shutil, signal, subprocess as sp, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HEADS_UP = os.environ.get("HEADS_UP_BIN", f"{ROOT}/target/debug/heads-up")

if os.environ.get("OWNER_CHECK_INSIDE") != "1":
    env = dict(os.environ, OWNER_CHECK_INSIDE="1")
    sys.exit(sp.run(["unshare", "-r", "-n", "-m", sys.executable, os.path.abspath(__file__)], env=env).returncode)


def ip(*args):
    sp.run(["ip", *args], check=True)


sp.run(["mount", "-t", "tmpfs", "tmpfs", "/run"], check=True)
os.makedirs("/run/netns")
ip("link", "add", "br0", "type", "bridge")
ip("link", "set", "br0", "up")
for name, address in [("laptop", "10.9.0.10"), ("server", "10.9.0.11")]:
    ip("netns", "add", name)
    ip("link", "add", f"v{name}", "type", "veth", "peer", "name", "en", "netns", name)
    ip("link", "set", f"v{name}", "master", "br0", "up")
    ip("-n", name, "link", "set", "lo", "up")
    ip("-n", name, "link", "set", "en", "up")
    ip("-n", name, "addr", "add", f"{address}/24", "dev", "en")
    ip("-n", name, "route", "replace", "default", "via", "10.9.0.254", "dev", "en", "onlink")

WORK = tempfile.mkdtemp()
processes = []


def heads_up(home, *args, stdin=None, check=True):
    done = sp.run([HEADS_UP, "--home", home, *args], input=stdin, capture_output=True, text=True)
    if check:
        assert done.returncode == 0, f"heads-up {' '.join(args)} failed: {done.stderr}"
    return done


def output(home, *args):
    return heads_up(home, *args).stdout


class Running:
    def __init__(self, namespace, home):
        self.events = []
        self.cv = threading.Condition()
        self.process = sp.Popen(["ip", "netns", "exec", namespace, HEADS_UP, "--home", home, "run"],
                                stdout=sp.PIPE, stderr=sp.DEVNULL, text=True, start_new_session=True)
        processes.append(self.process)
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for text in self.process.stdout:
            with self.cv:
                self.events.append(json.loads(text))
                self.cv.notify_all()

    def wait(self, matches, timeout=15, since=0):
        deadline = time.time() + timeout
        with self.cv:
            while True:
                for index in range(since, len(self.events)):
                    if matches(self.events[index]):
                        return index
                if time.time() >= deadline:
                    raise AssertionError(f"no matching event in {timeout} s; saw {self.events[since:]}")
                self.cv.wait(deadline - time.time())

    def stop(self):
        os.killpg(self.process.pid, signal.SIGKILL)
        self.process.wait()


def kind(name, **fields):
    return lambda event: event.get("event") == name and all(event.get(key) == value for key, value in fields.items())


def received(peer, seq):
    return kind("received", seq=seq, **{"from": peer})


laptop_home, server_home = f"{WORK}/laptop", f"{WORK}/server"
laptop_id = output(laptop_home, "init", "laptop").strip()
server_id = output(server_home, "init", "server").strip()
config_path = f"{server_home}/config.json"

config = json.load(open(config_path))
config["agents"] = {"coder": {"topics": ["deploy"], "allowed_commands": [["git", "status"]]}}
config["rules"] = {"default": "server"}
config["added_later"] = {"kept": True}
json.dump(config, open(config_path, "w"))

for topic in ["deploy", "deploy", "*"]:
    heads_up(server_home, "share", topic)
assert json.load(open(config_path))["shared_topics"] == ["deploy", "*"]
for topic in ["*", "ci"]:
    heads_up(server_home, "unshare", topic)
config = json.load(open(config_path))
assert config["shared_topics"] == ["deploy"], config
assert config["name"] == "server" and config["rules"] == {"default": "server"} and config["added_later"] == {"kept": True}, config
assert config["agents"] == {"coder": {"topics": ["deploy"], "allowed_commands": [["git", "status"]]}}, config
heads_up(server_home, "share", "*")
narrowed = heads_up(server_home, "unshare", "deploy", check=False)
assert narrowed.returncode != 0 and "still shares every topic" in narrowed.stderr, narrowed
heads_up(server_home, "unshare", "*")
for topic in ["two words", "", "tab\tbed"]:
    refused = heads_up(server_home, "share", topic, check=False)
    assert refused.returncode != 0 and "one word" in refused.stderr, refused
assert json.load(open(config_path)) == config
heads_up(laptop_home, "share", "deploy")

for command in ["heads-up revoke laptop", f"heads-up revoke {laptop_id}", "heads-up share secrets", "heads-up unshare deploy",
                f"heads-up --home {server_home} share secrets", "heads-up publish --agent coder --topic deploy x; heads-up share secrets"]:
    assert heads_up(server_home, "allowed", "coder", stdin=command, check=False).returncode == 1, command

itself = heads_up(server_home, "approve", server_id, "me", check=False)
assert itself.returncode != 0 and "this machine" in itself.stderr, itself
heads_up(laptop_home, "approve", server_id, "server")
heads_up(server_home, "approve", laptop_id, "laptop")

status = output(server_home, "status")
assert "node: not running" in status, status
assert f"machine: server {server_id}\n" in status, status
assert f"paired: laptop {laptop_id} never seen\n" in status, status
assert "shared: deploy\n" in status and "agent: coder 0 waiting\n" in status, status

hostile = {"devices": {
    laptop_id: {"state": "connected\x1b[2J", "addr": "10.9.0.10:21501\npaired: forged", "since_ms": 1, "detail": "\x07bell"},
    "ab\x1b]52;c;aGk=\x07cd": {"state": "discovered\r", "addr": "10.9.0.12:21501"}}}
json.dump(hostile, open(f"{server_home}/status.json", "w"))
status = output(server_home, "status")
assert all(c.isprintable() or c == "\n" for c in status), repr(status)
assert all(line.split(":")[0] in ("node", "machine", "paired", "unpaired", "shared", "agent") for line in status.splitlines()), status
assert [line.split()[0] for line in status.splitlines()].count("paired:") == 1 and "52;c;aGk=" in status, status
os.remove(f"{server_home}/status.json")

copy = f"{server_home}/peers/{laptop_id}.jsonl"
bookmark = f"{server_home}/bookmarks/coder/{laptop_id}"
catching_up = f"{server_home}/catching-up/{laptop_id}"
blocked = f"{server_home}/blocked/{laptop_id}"
ghost = "ee" * 32

try:
    server = Running("server", server_home)
    laptop = Running("laptop", laptop_home)
    server.wait(kind("connected", peer=laptop_id))

    output(server_home, "publish", "--agent", "ops", "--topic", "deploy", "--key", "db-port", "The database listens on 5432.")
    laptop.wait(received(server_id, 1))
    output(laptop_home, "publish", "--agent", "ops", "--topic", "deploy", "A note from the laptop.")
    output(laptop_home, "publish", "--agent", "ops", "--topic", "deploy", "--key", "db-port", "The database listens on 6543.")
    server.wait(received(laptop_id, 2))
    os.makedirs(os.path.dirname(bookmark), exist_ok=True)
    open(bookmark, "w").write("1")

    announce = (f"import socket, time\n"
                f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
                f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
                f"s.sendto(b'{{\"heads-up\":0,\"device\":\"{ghost}\",\"port\":21599,\"started\":1}}', ('10.9.0.255', 21500))\n")
    sp.run(["ip", "netns", "exec", "laptop", sys.executable, "-c", announce], check=True)
    server.wait(kind("discovered", peer=ghost))

    status = output(server_home, "status")
    assert "node: running, pid " in status and ", listening on 0.0.0.0:21501\n" in status, status
    assert f"paired: laptop {laptop_id} connected for " in status and " at 10.9.0.10:" in status, status
    assert f"unpaired: {ghost} discovered at 10.9.0.10:21599\n" in status, status
    assert "agent: coder 1 waiting\n" in status, status
    pending = output(server_home, "pending", "coder")
    assert "6543" in pending and "5432" not in pending and "A note" not in pending, pending

    open(catching_up, "w").write("9")
    os.makedirs(os.path.dirname(blocked), exist_ok=True)
    open(blocked, "w").write("an invented reason\n")
    mark = len(server.events)
    started = time.time()
    revoked = output(server_home, "revoke", "laptop")
    assert revoked == f"revoked laptop {laptop_id}\n", revoked
    server.wait(kind("disconnected", peer=laptop_id), since=mark, timeout=5)
    took = time.time() - started
    print(f"owner: the link dropped {took:.2f} s after revoke")
    assert took < 1.5, took
    for path in [copy, bookmark, catching_up, blocked]:
        assert not os.path.exists(path), f"{path} is still there"
    assert laptop_id not in open(f"{server_home}/approved").read()

    output(laptop_home, "publish", "--agent", "ops", "--topic", "deploy", "Sent after the revoke.")
    time.sleep(2.5)
    after = server.events[mark:]
    assert not [e for e in after if e["event"] in ("received", "connected") and laptop_id in (e.get("from"), e.get("peer"))], after
    assert not os.path.exists(copy), open(copy).read()

    pending = output(server_home, "pending", "coder")
    assert "5432" in pending and "6543" not in pending and "after the revoke" not in pending, pending
    status = output(server_home, "status")
    assert not [line for line in status.splitlines() if line.startswith("paired:")] and f"unpaired: {laptop_id} " in status, status
    again = heads_up(server_home, "revoke", "laptop", check=False)
    assert again.returncode != 0 and "no paired machine" in again.stderr, again

    mark = len(server.events)
    heads_up(server_home, "approve", laptop_id, "laptop")
    server.wait(received(laptop_id, 3), since=mark)
    assert [json.loads(line)["seq"] for line in open(copy)] == [1, 2, 3], open(copy).read()
    pending = output(server_home, "pending", "coder")
    assert "A note" in pending and "6543" in pending and "after the revoke" in pending and "5432" not in pending, pending

    server.stop()
    heads_up(server_home, "publish", "--agent", "ops", "--topic", "deploy", "--key", "color", "red")
    item = {"stated_at": "2026-12-17T10:00:00Z", "by": "ops on laptop", "topic": "deploy", "kind": "fact", "key": "color", "text": "blue"}
    with open(copy, "a") as f:
        f.write(json.dumps({"from": laptop_id, "seq": 4, "item": item}) + "\n")
    heads_up(server_home, "pick", "color", f"{laptop_id[:8]}:4")
    revoked = output(server_home, "revoke", laptop_id)
    assert revoked == f"revoked laptop {laptop_id}\nstill current here, taken from laptop: color = blue\n" and not os.path.exists(copy), revoked
finally:
    for process in processes:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    shutil.rmtree(WORK, ignore_errors=True)

print("owner: ok")
