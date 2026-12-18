#!/usr/bin/env python3
import argparse, json, os, shutil, signal, subprocess as sp, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BINARY = os.path.join(ROOT, "target/debug/heads-up")
NAMES = ("laptop", "server")
GATEWAY = "10.9.0.254"


def run(*command, **kw):
    return sp.run(command, check=True, capture_output=True, text=True, **kw)


def read_state(directory):
    with open(os.path.join(directory, "state.json")) as f:
        return json.load(f)


def homes(directory):
    return read_state(directory)["homes"]


def events(directory, name):
    path = os.path.join(directory, f"{name}.events.jsonl")
    if not os.path.exists(path):
        return []
    with open(path) as f:
        return [json.loads(line) for line in f if line.endswith("\n")]


def wait_event(directory, name, matches, timeout, after_ms=0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        for event in events(directory, name):
            if event["ms"] >= after_ms and matches(event):
                return event
        time.sleep(0.005)
    return None


def start(directory, binary=BINARY, agents=None):
    directory = os.path.abspath(directory)
    shutil.rmtree(directory, ignore_errors=True)
    os.makedirs(directory)
    paths = {name: os.path.join(directory, f"{name}-home") for name in NAMES}
    ids = {}
    for name in NAMES:
        ids[name] = run(binary, "--home", paths[name], "init", name).stdout.strip()
        config_path = os.path.join(paths[name], "config.json")
        with open(config_path) as f:
            config = json.load(f)
        config["agents"] = (agents or {}).get(name, {})
        config["shared_topics"] = ["*"]
        with open(config_path, "w") as f:
            json.dump(config, f, indent=1)
    for name, other in zip(NAMES, reversed(NAMES)):
        run(binary, "--home", paths[name], "approve", ids[other], other)
    with open(os.path.join(directory, "state.json"), "w") as f:
        json.dump({"homes": paths, "ids": ids, "binary": binary, "pid": None}, f, indent=1)
    supervisor = sp.Popen(
        ["unshare", "-r", "-n", "-m", sys.executable, os.path.abspath(__file__), "--inner", directory],
        stdout=open(os.path.join(directory, "supervisor.log"), "w"), stderr=sp.STDOUT, start_new_session=True)
    state = read_state(directory)
    state["pid"] = supervisor.pid
    with open(os.path.join(directory, "state.json"), "w") as f:
        json.dump(state, f, indent=1)
    deadline = time.time() + 30
    while not os.path.exists(os.path.join(directory, "ready")):
        if supervisor.poll() is not None or time.time() > deadline:
            stop(directory)
            raise RuntimeError("nodes did not connect:\n" + open(os.path.join(directory, "supervisor.log")).read())
        time.sleep(0.05)
    return state


def stop(directory):
    pid = read_state(directory)["pid"]
    if pid:
        try:
            os.killpg(pid, signal.SIGTERM)
        except ProcessLookupError:
            return
        for _ in range(100):
            try:
                os.killpg(pid, 0)
            except ProcessLookupError:
                return
            time.sleep(0.05)
        os.killpg(pid, signal.SIGKILL)


def inner(directory):
    state = read_state(directory)
    run("mount", "-t", "tmpfs", "tmpfs", "/run")
    os.makedirs("/run/netns")
    run("ip", "link", "add", "br0", "type", "bridge")
    run("ip", "link", "set", "br0", "up")
    nodes = []
    for index, name in enumerate(NAMES):
        ns = "hu" + name
        run("ip", "netns", "add", ns)
        run("ip", "link", "add", "v" + name, "type", "veth", "peer", "name", "en", "netns", ns)
        run("ip", "link", "set", "v" + name, "master", "br0", "up")
        run("ip", "-n", ns, "link", "set", "lo", "up")
        run("ip", "-n", ns, "link", "set", "en", "up")
        run("ip", "-n", ns, "addr", "add", f"10.9.0.{10 + index}/24", "dev", "en")
        run("ip", "-n", ns, "route", "replace", "default", "via", GATEWAY, "dev", "en", "onlink")
        nodes.append(sp.Popen(
            ["ip", "netns", "exec", ns, state["binary"], "--home", state["homes"][name], "run"],
            stdout=open(os.path.join(directory, f"{name}.events.jsonl"), "a"),
            stderr=open(os.path.join(directory, f"{name}.stderr"), "a")))
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    try:
        for name in NAMES:
            if not wait_event(directory, name, lambda e: e["event"] == "connected", 30):
                sys.exit(f"{name} never connected")
        open(os.path.join(directory, "ready"), "w").close()
        while True:
            time.sleep(1)
    finally:
        for node in nodes:
            node.kill()


def main():
    parser = argparse.ArgumentParser(description="Run two paired nodes, laptop and server, each in its own network namespace on a private bridge.")
    parser.add_argument("directory")
    parser.add_argument("action", nargs="?", choices=["start", "stop"], default="start")
    parser.add_argument("--agents", metavar="FILE", help="JSON file: machine name -> agents config")
    parser.add_argument("--binary", default=BINARY)
    parser.add_argument("--inner", action="store_true")
    args = parser.parse_args()
    if args.inner:
        inner(os.path.abspath(args.directory))
    elif args.action == "start":
        agents = json.load(open(args.agents)) if args.agents else None
        print(json.dumps(start(args.directory, args.binary, agents), indent=1))
    else:
        stop(args.directory)


if __name__ == "__main__":
    main()
