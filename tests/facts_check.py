import json, os, subprocess as sp, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
B = os.environ.get("HEADS_UP_BIN", f"{ROOT}/target/debug/heads-up")

if os.environ.get("FACTS_CHECK_INSIDE") != "1":
    env = dict(os.environ, FACTS_CHECK_INSIDE="1")
    sys.exit(sp.run(["unshare", "-r", "-n", sys.executable, os.path.abspath(__file__)], env=env).returncode)

sp.run(["ip", "link", "set", "lo", "up"], check=True)
LAPTOP = "1" * 64
HOME = tempfile.mkdtemp()


def hu(*args):
    r = sp.run([B, "--home", HOME, *args], input="", capture_output=True, text=True, timeout=10)
    assert r.returncode == 0, r
    return r.stdout


def fails(*args):
    r = sp.run([B, "--home", HOME, *args], input="", capture_output=True, text=True, timeout=10)
    assert r.returncode != 0, r
    return r.stderr


def config(**changes):
    path = f"{HOME}/config.json"
    c = json.load(open(path))
    c.update(changes)
    json.dump(c, open(path, "w"))


def peer_says(seq, key, text, replaces=(), decision=False, topic="model"):
    item = {"stated_at": f"2026-12-17T10:{seq:02d}:00Z", "by": "ops on laptop", "topic": topic, "kind": "fact", "key": key,
            "replaces": [{"from": f, "seq": s} for f, s in replaces], "text": text}
    if decision:
        item["decision"] = True
    with open(f"{HOME}/peers/{LAPTOP}.jsonl", "a") as f:
        f.write(json.dumps({"from": LAPTOP, "seq": seq, "item": item}) + "\n")


def say(key, text, topic="model"):
    return int(hu("publish", "--agent", "ops", "--topic", topic, "--key", key, text))


def own(seq):
    return json.loads(open(f"{HOME}/log.jsonl").read().splitlines()[seq - 1])["item"]


def delivered_text(agent="reader"):
    out = hu("hook", agent, "Stop")
    return json.loads(out)["reason"] if out else ""


SELF = hu("init", "server").strip()
hu("approve", LAPTOP, "laptop")
config(agents={"reader": {}}, shared_topics=["*"])

peer_says(1, "temperature", "max temperature is 1.0")
assert say("temperature", "max temperature is 2.0") == 1
assert own(1)["replaces"] == [{"from": LAPTOP, "seq": 1}]
text = delivered_text()
assert "max temperature is 1.0" not in text, "a replaced item is not delivered"
assert "max temperature is 2.0" in text and f"key temperature, replaces {LAPTOP[:8]}:1" in text

peer_says(2, "temperature", "max temperature is 1.5", replaces=[(LAPTOP, 1)])
peer_says(3, "batch", "the largest batch is 64 rows")
text = delivered_text()
assert text.count("CONFLICT: temperature has 2 values stated without seeing each other") == 1
assert f"{SELF[:8]}:1 from server" in text and f"{LAPTOP[:8]}:2 from laptop" in text
assert "1.5" not in text and "2.0" not in text, "a held fact shows no value"
assert "the largest batch is 64 rows" in text, "other facts keep flowing"

assert say("temperature", "max temperature is 2.5") == 2
assert own(2)["replaces"] == [{"from": SELF, "seq": 1}], "a publish into a held key replaces only this machine's side"
listing = hu("conflicts")
assert "temperature:" in listing and "max temperature is 2.5" in listing and "max temperature is 1.5" in listing
assert "2.0" not in listing
assert "CONFLICT: temperature has 2 values" in delivered_text()

assert "not one of the sides" in fails("pick", "temperature", "ffffffff:9")
assert "not in conflict" in fails("pick", "batch", "--text", "x")
assert hu("pick", "temperature", f"{LAPTOP[:8]}:2").strip() == "3"
decision = own(3)
assert decision["decision"] is True and decision["by"] == "owner on server" and decision["text"] == "max temperature is 1.5"
assert sorted((r["from"], r["seq"]) for r in decision["replaces"]) == sorted([(SELF, 2), (LAPTOP, 2)])
assert hu("conflicts") == ""
text = delivered_text()
assert "key temperature, decision" in text and "max temperature is 1.5" in text and "CONFLICT" not in text

say("power", "the model server is on", topic="power")
peer_says(4, "power", None, topic="power")
assert "(retracted)" in hu("conflicts"), "a retraction against a change is a conflict"

say("gpu", "the gpu has 24 GB", topic="hardware")
peer_says(5, "gpu", "the gpu has 32 GB", topic="hardware")

say("port", "the model server listens on 9000")
peer_says(6, "port", "the model server listens on 9001", decision=True)

config(rules={"default": "laptop", "topics": {"hardware": "server"}})
node = sp.Popen([B, "--home", HOME, "run"], stdout=sp.DEVNULL, stderr=sp.DEVNULL)
try:
    deadline = time.time() + 5
    while time.time() < deadline and any(key in hu("conflicts") for key in ["power:", "gpu:"]):
        time.sleep(0.1)
    time.sleep(1)
finally:
    node.terminate()
    node.wait()
rule_decisions = {own(n)["key"]: own(n) for n in range(1, len(open(f"{HOME}/log.jsonl").read().splitlines()) + 1) if own(n)["by"] == "rule on server"}
assert set(rule_decisions) == {"power", "gpu"}, rule_decisions
assert rule_decisions["power"]["text"] is None, "the default machine's side wins"
assert rule_decisions["gpu"]["text"] == "the gpu has 24 GB", "a topic rule beats the default"
assert all(d["decision"] for d in rule_decisions.values())
listing = hu("conflicts")
assert listing.startswith("port:") and "power" not in listing and "gpu" not in listing, "rules never overturn a decision"

say("fan", "the fan runs at 40 percent", topic="lab")
peer_says(7, "fan", "the fan runs at 60 percent", topic="lab")
config(shared_topics=["model", "hardware"])
node = sp.Popen([B, "--home", HOME, "run"], stdout=sp.DEVNULL, stderr=sp.PIPE, text=True)
time.sleep(1.5)
node.terminate()
_, node_errors = node.communicate()
assert hu("conflicts").count("fan:") == 1, "a rule does not decide a topic this machine does not share"
assert "could not publish" not in node_errors, node_errors
assert "does not share the topic" in fails("pick", "fan", "--text", "the fan runs at 50 percent")

config(shared_topics=["*"])
node = sp.Popen([B, "--home", HOME, "run"], stdout=sp.DEVNULL, stderr=sp.DEVNULL)
try:
    time.sleep(0.5)
    open(f"{HOME}/catching-up/{LAPTOP}", "w").write("99")
    say("valve", "the valve opens at 3 bar")
    peer_says(8, "valve", "the valve opens at 4 bar")
    time.sleep(1.5)
    assert "valve:" in hu("conflicts"), "a rule decided on half of what the peer had to say"
    os.remove(f"{HOME}/catching-up/{LAPTOP}")
    deadline = time.time() + 5
    while time.time() < deadline and "valve:" in hu("conflicts"):
        time.sleep(0.1)
    assert "valve:" not in hu("conflicts"), "the rule did not decide once the catch-up ended"
finally:
    node.terminate()
    node.wait()

print("facts: ok")
