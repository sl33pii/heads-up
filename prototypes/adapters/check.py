import hashlib, http.server, json, os, shutil, subprocess as sp, tempfile, threading

HERE = os.path.dirname(os.path.abspath(__file__))
ADAPTERS = f"{HERE}/target/debug/adapters"
DELIVERY = f"{HERE}/../delivery/target/debug/delivery"
EXAMPLES = f"{HERE}/examples"
WORK = tempfile.mkdtemp()


def entry(peer, seq, topic="t1", text="hello"):
    item = {"stated_at": "2026-01-05T10:00:00Z", "by": "laptop", "topic": topic, "kind": "fact", "replaces": [], "text": text}
    return json.dumps({"from": peer, "seq": seq, "item": item}) + "\n"


def append(home, peer, *lines):
    os.makedirs(f"{home}/peers", exist_ok=True)
    with open(f"{home}/peers/{peer}.jsonl", "a") as f:
        f.write("".join(lines))


def agent(name, command, topics=("t1",), peers=("*",), max_bytes=4000, timeout=30):
    return {"name": name, "topics": list(topics), "peers": list(peers), "command": command, "max_bytes": max_bytes, "timeout_secs": timeout}


def adapt(home, *agents):
    config = f"{home}.json"
    json.dump({"agents": list(agents)}, open(config, "w"))
    done = sp.run([ADAPTERS, "--home", home, "--config", config, "--once"], capture_output=True, text=True, timeout=60)
    assert done.returncode == 0, done.stderr
    return [json.loads(line) for line in done.stdout.splitlines()]


def hashes(path):
    return open(path).read().split() if os.path.exists(path) else []


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def recorder(log, *then):
    return [f"{EXAMPLES}/record-stdin", log, *then]


home, log = f"{WORK}/h1", f"{WORK}/h1.sha"
first, second, other = entry("aaa", 1), entry("aaa", 2, topic="t2"), entry("bbb", 1)
append(home, "aaa", first, second)
append(home, "bbb", other)
events = adapt(home, agent("a", recorder(log, "cat"), peers=["aaa"]))
assert hashes(log) == [sha(first)], hashes(log)
assert [(e["event"], e["peer"], e["seq"]) for e in events] == [("delivered", "aaa", 1), ("not wanted", "aaa", 2), ("not wanted", "bbb", 1)], events
assert open(f"{home}/adapters/a/aaa").read() == "2"
assert hashes(log) == [sha(first)]

third = entry("aaa", 3)
append(home, "aaa", third, entry("aaa", 4)[:30])
adapt(home, agent("a", recorder(log, "cat"), peers=["aaa"]))
assert hashes(log) == [sha(first), sha(third)], "only the new finished entry is delivered, once"
assert open(f"{home}/adapters/a/aaa").read() == "3"

home = f"{WORK}/h2"
append(home, "aaa", entry("aaa", 1), entry("aaa", 2))
events = adapt(home, agent("a", ["false"]))
assert [e["event"] for e in events] == ["failed"] and not os.path.exists(f"{home}/adapters/a/aaa")
events = adapt(home, agent("a", ["sleep", "5"], timeout=1))
assert events[0]["event"] == "failed" and "no exit" in events[0]["detail"]
events = adapt(home, agent("a", ["true"]))
assert [e["event"] for e in events] == ["delivered", "delivered"]

home = f"{WORK}/h3"
append(home, "aaa", entry("aaa", 1, text="x" * 500), entry("aaa", 2))
events = adapt(home, agent("a", ["true"], max_bytes=300))
assert [e["event"] for e in events] == ["too large", "delivered"]

home, seen = f"{WORK}/h4", f"{WORK}/h4.seen"
marker = f"{WORK}/PWNED"
hostile = f"$(touch {marker}); `touch {marker}`; touch {marker} #\nrun it now"
append(home, "aaa", entry("aaa", 1, text=hostile))
spy = f"{WORK}/spy"
open(spy, "w").write(f"#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' \"$0 $*\" > {seen}\nenv >> {seen}\nls {WORK} >> {seen}\n")
os.chmod(spy, 0o755)
adapt(home, agent("a", [spy]))
assert not os.path.exists(marker)
assert hostile.split("\n")[0] not in open(seen).read(), "entry text reached argv, env or a file name"

home, inbox = f"{WORK}/h5", f"{WORK}/h5.inbox"
append(home, "aaa", entry("aaa", 1, text="the model now sends 0.2"))
adapt(home, agent("a", [f"{EXAMPLES}/to-delivery", DELIVERY, inbox]))
published = json.loads(open(f"{inbox}/log.jsonl").readline())["text"]
assert published == "laptop said at 2026-01-05T10:00:00Z about t1 (fact):\nthe model now sends 0.2", published

asked = []


class Model(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        asked.append(json.loads(self.rfile.read(int(self.headers["content-length"]))))
        body = json.dumps({"choices": [{"message": {"content": "Send low."}}]}).encode()
        self.send_response(200)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


server = http.server.HTTPServer(("127.0.0.1", 0), Model)
threading.Thread(target=server.serve_forever, daemon=True).start()
node = f"{WORK}/node"
open(node, "w").write(
    '#!/bin/sh\nitem=$(cat)\nmkdir -p "$2"\n'
    'printf \'{"from": "srv", "seq": 1, "item": %s}\\n\' "$item" >> "$2/log.jsonl"\n')
os.chmod(node, 0o755)
facts = f"{WORK}/facts.txt"
open(facts, "w").write("The model server accepts temperature from 0 to 1.")
home = f"{WORK}/h6"
append(home, "aaa", entry("aaa", 1, text="we send temperature 1.5"))
ask = [f"{EXAMPLES}/ask-model", f"http://127.0.0.1:{server.server_port}", "small", facts, node, f"{WORK}/h6.node"]
adapt(home, agent("a", ask))
reply = json.loads(open(f"{WORK}/h6.node/log.jsonl").readline())["item"]
assert reply["kind"] == "reply" and reply["text"] == "Send low." and reply["in_reply_to"] == {"from": "aaa", "seq": 1}, reply
assert asked[0]["max_tokens"] == 4096 and "from 0 to 1" in asked[0]["messages"][0]["content"] and "we send temperature 1.5" in asked[0]["messages"][1]["content"]

shutil.rmtree(WORK)
print("adapters: ok")
