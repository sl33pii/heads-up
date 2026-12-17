import json, os, subprocess as sp, tempfile, time
B = os.path.join(os.path.dirname(os.path.abspath(__file__)), "target/debug/delivery")
d = tempfile.mkdtemp()
def until_bound(p):
    for _ in range(100):
        if os.path.exists(p): return
        time.sleep(.02)
    raise SystemExit("FAIL: socket never appeared")
def publish(p, t): return sp.run([B, "publish", p, t], capture_output=True, text=True, timeout=5)

r = publish(d + "/none", "x"); assert r.returncode == 1 and r.stderr, r

s = d + "/wait"
for text in ["one line", "two\nlines ñ"]:
    w = sp.Popen([B, "wait", s], stdout=sp.PIPE, stderr=sp.PIPE, text=True); until_bound(s)
    time.sleep(.3); assert w.poll() is None, "wait must block"
    assert publish(s, text).returncode == 0
    out, err = w.communicate(timeout=5)
    assert (w.returncode, out, err.strip()) == (2, "", text), (w.returncode, out, err)
    assert not os.path.exists(s), "wait leaves its socket behind"

s = d + "/chan"
left = sp.Popen([B, "channel", s], stdin=sp.PIPE, stdout=sp.PIPE); until_bound(s); left.kill(); left.wait()
assert os.path.exists(s)
c = sp.Popen([B, "channel", s], stdin=sp.PIPE, stdout=sp.PIPE, text=True, bufsize=1)
def send(**m): c.stdin.write(json.dumps({"jsonrpc": "2.0", **m}) + "\n"); c.stdin.flush()
def recv(): return json.loads(c.stdout.readline())
send(id=0, method="initialize", params={"protocolVersion": "2025-06-18", "capabilities": {}})
m = recv(); assert m["id"] == 0; m = m["result"]
assert m["protocolVersion"] == "2025-06-18" and m["serverInfo"]["name"] == "heads-up" and m["instructions"]
assert m["capabilities"] == {"experimental": {"claude/channel": {}}}
send(method="notifications/initialized")
send(id="p", method="ping"); m = recv(); assert m["id"] == "p" and m["result"] == {}, m
send(id=2, method="nope"); m = recv(); assert m["id"] == 2 and m["error"]["code"] == -32601, m
for text in ["hello", 'quote " and\nnewline ñ']:
    assert publish(s, text).returncode == 0
    m = recv(); assert m["method"] == "notifications/claude/channel" and m["params"]["content"] == text and "id" not in m, m
c.stdin.close(); assert c.wait(5) == 0 and not os.path.exists(s)
print("ALL PASS")
