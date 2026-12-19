import json, os, shutil, signal, subprocess as sp, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HEADS_UP = os.environ.get("HEADS_UP_BIN", f"{ROOT}/target/debug/heads-up")

if os.environ.get("NODE_CHECK_INSIDE") != "1":
    env = dict(os.environ, NODE_CHECK_INSIDE="1")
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


def heads_up(home, *args):
    done = sp.run([HEADS_UP, "--home", home, *args], capture_output=True, text=True, check=True)
    return done.stdout.strip()


def new_machine(name):
    home = f"{WORK}/{name}"
    return home, heads_up(home, "init", name)


homes = [new_machine("a"), new_machine("b")]
(laptop_home, laptop_id), (server_home, server_id) = sorted(homes, key=lambda home: home[1])
heads_up(laptop_home, "approve", server_id, "server")
heads_up(server_home, "approve", laptop_id, "laptop")


def item(text):
    return {"stated_at": "2026-01-05T10:00:00Z", "by": "laptop", "topic": "t1", "kind": "fact", "replaces": [], "text": text}


def line(seq, text):
    return json.dumps({"from": laptop_id, "seq": seq, "item": item(text)}) + "\n"


def write_log(text):
    path = f"{laptop_home}/log.jsonl"
    with open(f"{path}.new", "w") as f:
        f.write(text)
    os.replace(f"{path}.new", path)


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


first, second = line(1, "the laptop sends temperature 0.2"), line(1, "the laptop sends temperature 0.9")
write_log(first + second)
blocked = f"{server_home}/blocked/{laptop_id}"
copy = f"{server_home}/peers/{laptop_id}.jsonl"

try:
    server = Running("server", server_home)
    laptop = Running("laptop", laptop_home)

    found = server.wait(kind("equivocation", peer=laptop_id, seq=1))
    assert os.path.exists(blocked), "no blocked file"
    reason = open(blocked).read()
    assert "seq 1" in reason, reason
    assert open(copy).read() == first, "the copy is not exactly the first line"

    time.sleep(3)
    after = server.events[found + 1:]
    refusals = [e for e in after if e["event"] == "refused"]
    assert refusals, f"laptop was never refused after the block: {after}"
    assert all(e["reason"] == "blocked" and e["peer"] == laptop_id and e["file"] == blocked for e in refusals), refusals
    assert not [e for e in after if e["event"] == "connected"], f"connected after the block: {after}"
    assert open(copy).read() == first

    write_log(first + line(2, "the laptop now sends temperature 0.5"))
    mark = len(server.events)
    os.remove(blocked)
    server.wait(kind("connected", peer=laptop_id), since=mark)
    server.wait(kind("received", seq=2, **{"from": laptop_id}), since=mark)
    assert open(copy).read() == first + line(2, "the laptop now sends temperature 0.5")

    laptop.stop()
    mark = len(server.events)
    laptop = Running("laptop", laptop_home)
    server.wait(kind("connected", peer=laptop_id), since=mark)
    time.sleep(3)
    assert not [e for e in server.events[mark:] if e["event"] in ("equivocation", "refused")], server.events[mark:]
    assert not os.path.exists(blocked), "an honest laptop was blocked"
    assert not [e for e in server.events[mark:] if e["event"] == "received"]

    laptop.stop()
    server.stop()
    chain = "".join(
        json.dumps({"from": laptop_id, "seq": seq, "item": dict(item(f"value {seq}"), key="temp", replaces=[{"from": laptop_id, "seq": seq - 1}] if seq > 3 else [])}) + "\n"
        for seq in range(3, 2003))
    write_log(first + line(2, "the laptop now sends temperature 0.5") + chain)
    config_path = f"{server_home}/config.json"
    config = json.load(open(config_path))
    config["agents"] = {"reader": {}}
    json.dump(config, open(config_path, "w"))
    os.makedirs(f"{server_home}/bookmarks/reader", exist_ok=True)
    open(f"{server_home}/bookmarks/reader/{laptop_id}", "w").write("2")
    server = Running("server", server_home)
    waiter = sp.Popen([HEADS_UP, "--home", server_home, "wait", "reader"], stdout=sp.DEVNULL, stderr=sp.PIPE, text=True, start_new_session=True)
    processes.append(waiter)
    laptop = Running("laptop", laptop_home)
    server.wait(kind("caught-up", peer=laptop_id, seq=2002), timeout=60)
    _, woken = waiter.communicate(timeout=10)
    assert waiter.returncode == 2, woken
    values = [text.strip() for text in woken.splitlines() if text.strip().startswith("value ")]
    assert values == ["value 2002"], f"the agent saw a fact from the middle of the catch-up: {values}"
    assert os.listdir(f"{server_home}/catching-up") == []

    limit = os.path.getsize(copy)
    config = json.load(open(config_path))
    config["max_peer_log_bytes"] = limit
    config["agents"]["late"] = {}
    json.dump(config, open(config_path, "w"))
    laptop_log = open(f"{laptop_home}/log.jsonl").read()
    write_log(laptop_log + "".join(json.dumps({"from": laptop_id, "seq": seq, "item": item(f"value {seq}")}) + "\n" for seq in (2003, 2004)))
    mark = len(server.events)
    time.sleep(3)
    assert os.path.getsize(copy) == limit, "the copy grew past its limit"
    assert not [e for e in server.events[mark:] if e["event"] in ("received", "connected", "disconnected")], server.events[mark:]
    status = heads_up(server_home, "status")
    assert f"paired: laptop {laptop_id} connected" in status and ", full" in status, status
    assert "value 2002" in heads_up(server_home, "pending", "late"), "a full copy is no longer delivered"

    mark = len(server.events)
    laptop.stop()
    laptop = Running("laptop", laptop_home)
    server.wait(kind("connected", peer=laptop_id), since=mark)
    time.sleep(1)
    settled = len(server.events)
    time.sleep(3)
    assert os.listdir(f"{server_home}/catching-up") == [], "a full peer stays marked as catching up"
    assert not [e for e in server.events[mark:] if e["event"] == "received"], server.events[mark:]
    assert not [e for e in server.events[settled:] if e["event"] in ("connected", "disconnected")], server.events[settled:]

    mark = len(server.events)
    heads_up(server_home, "revoke", "laptop")
    assert not os.path.exists(copy), "revoke left the copy"
    server.wait(kind("disconnected", peer=laptop_id), since=mark)
    mark = len(server.events)
    heads_up(server_home, "approve", laptop_id, "laptop")
    server.wait(kind("received", seq=1, **{"from": laptop_id}), since=mark)
    server.wait(kind("received", seq=2002, **{"from": laptop_id}), since=mark, timeout=60)
    time.sleep(1)
    assert not [e for e in server.events[mark:] if e["event"] == "received" and e["seq"] == 2003], "the cap did not hold after approving again"
    assert os.path.getsize(copy) == limit

    ghost = "ff" * 32
    heads_up(laptop_home, "approve", ghost, "ghost")
    mark = len(laptop.events)
    announce = (f"import socket, time\n"
                f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
                f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
                f"for _ in range(4):\n"
                f"    s.sendto(b'{{\"heads-up\":0,\"device\":\"{ghost}\",\"port\":21599,\"started\":1}}', ('10.9.0.255', 21500))\n"
                f"    time.sleep(1)\n")
    sp.run(["ip", "netns", "exec", "server", sys.executable, "-c", announce], check=True)
    laptop.wait(kind("unreachable", peer=ghost, addr="10.9.0.11:21599"), since=mark)
    time.sleep(1)
    unreachable = [e for e in laptop.events[mark:] if e["event"] == "unreachable"]
    assert len(unreachable) == 1 and "error" in unreachable[0], f"one event per outage, not per announcement: {unreachable}"
    status = json.load(open(f"{laptop_home}/status.json"))
    assert status["node"]["listening"] == "0.0.0.0:21501", status["node"]
    assert status["devices"][server_id]["state"] == "connected" and status["devices"][server_id]["addr"] == "10.9.0.11:21501", status
    assert status["devices"][ghost]["state"] == "unreachable" and "refused" in status["devices"][ghost]["detail"], status
    second = sp.run(["ip", "netns", "exec", "laptop", HEADS_UP, "--home", laptop_home, "run"], capture_output=True, text=True, timeout=10)
    assert second.returncode != 0 and "another node is already running" in second.stderr, second

    mark = len(laptop.events)
    forged = (f"import socket, time\n"
              f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
              f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
              f"for started in range(5):\n"
              f"    s.sendto(('{{\"heads-up\":0,\"device\":\"{server_id}\",\"port\":21599,\"started\":%d}}' % started).encode(), ('10.9.0.255', 21500))\n"
              f"    time.sleep(0.2)\n")
    sp.run(["ip", "netns", "exec", "server", sys.executable, "-c", forged], check=True)
    time.sleep(1.5)
    after = [e for e in laptop.events[mark:] if e.get("peer") == server_id]
    assert not [e for e in after if e["event"] in ("disconnected", "connected", "unreachable")], f"an unproven announcement disturbed the link: {after}"
    with open(f"{laptop_home}/status.json") as status:
        assert json.load(status)["devices"][server_id]["state"] == "connected"

    mark = len(laptop.events)
    junk = "../not a device id"
    shout = (f"import socket\n"
             f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
             f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
             f"s.sendto(b'{{\"heads-up\":0,\"device\":\"{junk}\",\"port\":21501,\"started\":3}}', ('10.9.0.255', 21500))\n")
    sp.run(["ip", "netns", "exec", "server", sys.executable, "-c", shout], check=True)
    time.sleep(1)
    assert not [e for e in laptop.events[mark:] if e.get("peer") == junk], "an announcement without a device id was taken as a peer"

    ip("netns", "add", "bare")
    ip("link", "add", "vbare", "type", "veth", "peer", "name", "en", "netns", "bare")
    ip("link", "set", "vbare", "master", "br0", "up")
    ip("-n", "bare", "link", "set", "en", "up")
    mark = len(laptop.events)
    nobody = (f"import socket, time\n"
              f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
              f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
              f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, b'en')\n"
              f"for _ in range(3):\n"
              f"    s.sendto(b'{{\"heads-up\":0,\"device\":\"{ghost}\",\"port\":21501,\"started\":2}}', ('255.255.255.255', 21500))\n"
              f"    time.sleep(0.5)\n")
    sp.run(["ip", "netns", "exec", "bare", sys.executable, "-c", nobody], check=True)
    time.sleep(1)
    from_nowhere = [e for e in laptop.events[mark:] if e["event"] == "discovered" and e["addr"].startswith("0.0.0.0")]
    assert not from_nowhere, f"an announcement with no source address was taken as a peer: {from_nowhere}"

    strangers = [f"{n:064x}" for n in range(1, 101)]
    newcomer = "fe" * 32
    heads_up(laptop_home, "approve", newcomer, "newcomer")
    mark = len(laptop.events)
    flood = (f"import socket, time\n"
             f"s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
             f"s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)\n"
             f"for device in {strangers + [newcomer]!r}:\n"
             f"    s.sendto(('{{\"heads-up\":0,\"device\":\"%s\",\"port\":21599,\"started\":1}}' % device).encode(), ('10.9.0.255', 21500))\n"
             f"    time.sleep(0.01)\n")
    sp.run(["ip", "netns", "exec", "server", sys.executable, "-c", flood], check=True)
    laptop.wait(kind("discovered", peer=newcomer), since=mark)
    time.sleep(1)
    heard = [e["peer"] for e in laptop.events[mark:] if e["event"] == "discovered" and e["peer"] in strangers]
    assert len(heard) == 64, f"the node remembered {len(heard)} of 100 unapproved devices"
    unpaired = heads_up(laptop_home, "status").count("\nunpaired: ")
    assert unpaired == 64, f"status lists {unpaired} unpaired devices"
finally:
    for process in processes:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    shutil.rmtree(WORK, ignore_errors=True)

print("node: ok")
