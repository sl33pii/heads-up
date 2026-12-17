import importlib.util, os, sys, signal, subprocess, time, json, shlex

CHECK = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "lan-check", "check.py")
FORGE = os.path.abspath(sys.argv[2])
if os.environ.get("FORGE_INNER") != "1":
    os.environ["FORGE_INNER"] = "1"
    os.execvp("unshare", ["unshare", "-r", "-n", "-m", sys.executable, os.path.abspath(__file__), *sys.argv[1:]])

spec = importlib.util.spec_from_file_location("lan_check", CHECK)
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)
c.run("mount", "-t", "tmpfs", "tmpfs", "/run")
os.makedirs("/run/netns")
signal.signal(signal.SIGALRM, c.on_alarm)

def forge_scenario(ctx):
    a, b, f = ctx.make("A", "B", "C")
    for x, y in ((a, b), (a, f), (b, f)):
        x.approve(y)
        y.approve(x)
    a.start()
    b.start()
    forger = subprocess.Popen(["ip", "netns", "exec", ctx.lan.ns("C"), FORGE, "--home", f.home, a.id],
                              stdout=subprocess.DEVNULL, stderr=open(os.path.join(ctx.dir, "forge.stderr"), "w"), start_new_session=True)
    time.sleep(6)
    a.publish(c.make_item(ctx.item, "real"))
    time.sleep(3)
    os.killpg(forger.pid, signal.SIGKILL)
    peers = os.path.join(b.home, "peers", a.id + ".jsonl")
    text = open(peers).read() if os.path.exists(peers) else ""
    forged = "forged" in text
    real = open(a.log_path()).read()
    return (not forged and text == real), {}, "B's copy of A: %d bytes; forged text present: %s; equals A's log: %s" % (len(text), forged, text == real)

outcome = c.run_check(sys.argv[3], shlex.split(sys.argv[1]), c.DEFAULT_ITEM, "forge", forge_scenario, ["A", "B", "C"], 60)
print("PASS" if outcome["passed"] else "FAIL", outcome["text"], outcome.get("peer_problems"))
