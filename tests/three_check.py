import json, os, shutil, signal, subprocess as sp, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HEADS_UP = os.environ.get("HEADS_UP_BIN", f"{ROOT}/target/debug/heads-up")

if os.environ.get("THREE_CHECK_INSIDE") != "1":
    env = dict(os.environ, THREE_CHECK_INSIDE="1")
    sys.exit(sp.run(["unshare", "-r", "-n", "-m", sys.executable, os.path.abspath(__file__)], env=env).returncode)


def ip(*args):
    sp.run(["ip", *args], check=True)


sp.run(["mount", "-t", "tmpfs", "tmpfs", "/run"], check=True)
os.makedirs("/run/netns")
ip("link", "add", "br0", "type", "bridge")
ip("link", "set", "br0", "up")
for name, address in [("laptop", "10.9.0.10"), ("server", "10.9.0.11"), ("desk", "10.9.0.12")]:
    ip("netns", "add", name)
    ip("link", "add", f"v{name}", "type", "veth", "peer", "name", "en", "netns", name)
    ip("link", "set", f"v{name}", "master", "br0", "up")
    ip("-n", name, "link", "set", "lo", "up")
    ip("-n", name, "link", "set", "en", "up")
    ip("-n", name, "addr", "add", f"{address}/24", "dev", "en")
    ip("-n", name, "route", "replace", "default", "via", "10.9.0.254", "dev", "en", "onlink")

WORK = tempfile.mkdtemp()
machines = []


def read(path):
    try:
        with open(path, "rb") as f:
            return f.read()
    except FileNotFoundError:
        return b""


class Machine:
    def __init__(self, world, name):
        self.name = name
        self.home = f"{WORK}/{world}/{name}"
        self.id = self.run("init", name)
        self.events = []
        self.process = None
        machines.append(self)
        self.configure(shared_topics=["*"], agents={"reader": {}})

    def run(self, *args):
        done = sp.run([HEADS_UP, "--home", self.home, *args], input="", capture_output=True, text=True, timeout=10)
        assert done.returncode == 0, done
        return done.stdout.strip()

    def configure(self, **changes):
        path = f"{self.home}/config.json"
        with open(path) as f:
            config = json.load(f)
        config.update(changes)
        with open(path, "w") as f:
            json.dump(config, f)

    def start(self):
        self.process = sp.Popen(["ip", "netns", "exec", self.name, HEADS_UP, "--home", self.home, "run"],
                                stdout=sp.PIPE, stderr=sp.DEVNULL, text=True, start_new_session=True)
        self.reader = threading.Thread(target=lambda out: self.events.extend(map(json.loads, out)), args=[self.process.stdout], daemon=True)
        self.reader.start()

    def stop(self):
        if self.process is None:
            return
        try:
            os.killpg(self.process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.process.wait()
        self.reader.join()
        self.process = None

    def publish(self, key, text):
        return self.run("publish", "--agent", "ops", "--topic", "ops", "--key", key, text)

    def agent_reads(self):
        out = self.run("hook", "reader", "Stop")
        return json.loads(out)["reason"] if out else ""

    def log(self):
        return read(f"{self.home}/log.jsonl")

    def copy_of(self, owner):
        return read(f"{self.home}/peers/{owner.id}.jsonl")


def describe(world):
    parts = []
    for machine in world:
        copies = {other.name: len(machine.copy_of(other).splitlines()) for other in world if other is not machine}
        parts.append(f"\n{machine.name} {machine.id[:8]}: own entries {len(machine.log().splitlines())}, copies {copies}, "
                     f"catching up {os.listdir(f'{machine.home}/catching-up')}\n  conflicts: {machine.run('conflicts')!r}\n  events: "
                     + "\n  ".join(json.dumps(event) for event in machine.events[-20:]))
    return "".join(parts)


def eventually(check, world, what, timeout=20):
    deadline = time.time() + timeout
    while not check():
        assert time.time() < deadline, f"{what} did not happen in {timeout} s{describe(world)}"
        time.sleep(0.05)


def synced(world):
    return all(here.copy_of(owner) == owner.log() for here in world for owner in world if owner is not here) \
        and not any(os.listdir(f"{here.home}/catching-up") for here in world)


def sync(*world):
    eventually(lambda: synced(world), world, "byte-equal copies on " + ", ".join(m.name for m in world))


def settle(*world, quiet=3):
    state, since = None, time.time()

    def unchanged_long_enough():
        nonlocal state, since
        now = [machine.log() for machine in world]
        if now != state or not synced(world):
            state, since = now, time.time()
        return time.time() - since >= quiet

    eventually(unchanged_long_enough, world, "a state that stays put", timeout=40)


def three(world, pairs=(("laptop", "server"), ("laptop", "desk"), ("server", "desk"))):
    trio = {name: Machine(world, name) for name in ["laptop", "server", "desk"]}
    for one, other in pairs:
        trio[one].run("approve", trio[other].id, other)
        trio[other].run("approve", trio[one].id, one)
    return list(trio.values())


def every_publish_reaches_both_others():
    world = laptop, server, desk = three("reach")
    for machine in world:
        machine.start()
    for author in world:
        text = f"the {author.name} build cache is on the fast volume"
        author.publish(f"{author.name}-cache", text)
        sync(*world)
        for reader in world:
            if reader is not author:
                got = reader.agent_reads()
                assert text in got, f"the agent on {reader.name} did not get the item from {author.name}: {got!r}"


def a_returning_machine_catches_up_from_both():
    world = three("return")
    for machine in world:
        machine.start()
    for away in world:
        others = [machine for machine in world if machine is not away]
        away.stop()
        texts = []
        for ordinal in ["first", "second"]:
            for author in others:
                texts.append(f"the {ordinal} report from {author.name} while {away.name} was away")
                author.publish(f"{ordinal}-{author.name}-{away.name}", texts[-1])
        sync(*others)
        assert all(away.copy_of(owner) != owner.log() for owner in others), "the stopped machine was not behind"
        away.start()
        sync(*world)
        got = away.agent_reads()
        assert all(text in got for text in texts), f"the agent on {away.name} missed an item: {got!r}"


def nothing_is_relayed():
    world = laptop, server, desk = three("relay", pairs=[("laptop", "server"), ("server", "desk")])
    for machine in world:
        machine.start()
    laptop.publish("laptop-cache", "the laptop cache holds forty gigabytes")
    sync(laptop, server)
    server.publish("server-cache", "the server cache holds ninety gigabytes")
    desk.publish("desk-cache", "the desk cache holds ten gigabytes")
    sync(laptop, server)
    sync(server, desk)
    time.sleep(3)
    for here, stranger in [(desk, laptop), (laptop, desk)]:
        assert not os.path.exists(f"{here.home}/peers/{stranger.id}.jsonl"), f"{here.name} holds a copy of {stranger.name}'s log"
        held = b"".join(read(os.path.join(folder, file)) for folder, _, files in os.walk(here.home) for file in files if file != "approved")
        assert f"the {stranger.name} cache".encode() not in held, f"{here.name} holds an item from {stranger.name}"
        got = here.agent_reads()
        assert "the server cache holds ninety gigabytes" in got, got
        assert f"the {stranger.name} cache" not in got, got


VALUES = ["the blue volume", "the green volume", "the amber volume"]
BASE, FROM_LAPTOP, FROM_SERVER = [f"backups go to {value}" for value in VALUES]


def assert_held(world):
    for machine in world:
        got = machine.agent_reads()
        assert "CONFLICT: backup-target has 2 values" in got, f"no notice on {machine.name}: {got!r}"
        assert not [value for value in VALUES if value in got], f"a held fact showed a value on {machine.name}: {got!r}"


def assert_same_listing(world):
    listings = {machine.name: machine.run("conflicts") for machine in world}
    assert len(set(listings.values())) == 1, f"the machines list different conflicts: {listings}"
    return listings["desk"]


def pick_clears_it_everywhere(world, picker, side, chosen):
    picker.run("pick", "backup-target", side)
    sync(*world)
    listing = assert_same_listing(world)
    assert listing == "", f"the pick left a conflict: {listing!r}"
    for machine in world:
        got = machine.agent_reads()
        assert "key backup-target, decision" in got and chosen in got and "CONFLICT" not in got, f"{machine.name}: {got!r}"
        assert not [value for value in VALUES if value in got and value not in chosen], f"{machine.name}: {got!r}"


def share_a_first_value(world):
    for machine in world:
        machine.start()
    world[0].publish("backup-target", BASE)
    sync(*world)
    for machine in world:
        got = machine.agent_reads()
        assert BASE in got, f"{machine.name}: {got!r}"


def change_the_value_twice_while_desk_is_away(world):
    laptop, server, desk = world
    share_a_first_value(world)
    for machine in world:
        machine.stop()
    laptop.publish("backup-target", FROM_LAPTOP)
    server_seq = server.publish("backup-target", FROM_SERVER)
    laptop.start()
    server.start()
    sync(laptop, server)
    return server_seq


def a_conflict_is_the_same_on_all_three():
    world = laptop, server, desk = three("conflict")
    server_seq = change_the_value_twice_while_desk_is_away(world)
    desk.start()
    sync(*world)
    listing = assert_same_listing(world)
    assert listing.startswith("backup-target:") and FROM_LAPTOP in listing and FROM_SERVER in listing and BASE not in listing, listing
    assert_held([desk, laptop, server])
    pick_clears_it_everywhere(world, desk, f"{server.id[:8]}:{server_seq}", FROM_SERVER)


def rules_that_both_fire_leave_the_fact_held():
    world = laptop, server, desk = three("rules-held")
    change_the_value_twice_while_desk_is_away(world)
    laptop.stop()
    server.stop()
    for machine in [laptop, server]:
        machine.configure(rules={"default": machine.name})
        machine.start()
        eventually(lambda: f"rule on {machine.name}".encode() in machine.log(), world, f"the rule on {machine.name}")
        machine.stop()
    for machine in world:
        machine.start()
    settle(*world)
    listing = assert_same_listing(world)
    sides = sorted(line.split("(rule on ")[1].split(",")[0] + " " + line.rsplit(": ", 1)[1] for line in listing.splitlines()[1:])
    assert sides == [f"laptop {FROM_LAPTOP}", f"server {FROM_SERVER}"], f"expected the two rule decisions to be held, got {listing!r}"
    assert_held(world)
    side = next(line.split()[0] for line in listing.splitlines() if "(rule on laptop," in line)
    pick_clears_it_everywhere(world, desk, side, FROM_LAPTOP)


def a_rule_decision_that_arrived_first_stands():
    world = laptop, server, desk = three("rules-first")
    change_the_value_twice_while_desk_is_away(world)
    laptop.configure(rules={"default": "laptop"})
    desk.start()
    settle(*world)
    server.configure(rules={"default": "server"})
    settle(*world)
    listing = assert_same_listing(world)
    assert listing == "", f"the first decision did not clear the conflict: {listing!r}"
    assert b"rule on server" not in server.log(), "the second rule overturned the first decision"
    for machine in world:
        got = machine.agent_reads()
        assert FROM_LAPTOP in got and FROM_SERVER not in got and "CONFLICT" not in got, f"{machine.name}: {got!r}"


def rules_that_race_still_end_the_same_everywhere():
    world = laptop, server, desk = three("rules-race")
    for machine in [laptop, server]:
        machine.configure(rules={"default": machine.name})
    share_a_first_value(world)
    laptop.stop()
    server.stop()
    laptop.publish("backup-target", FROM_LAPTOP)
    server.publish("backup-target", FROM_SERVER)
    laptop.start()
    server.start()
    settle(*world)
    listing = assert_same_listing(world)
    if listing:
        assert listing.count("(rule on laptop,") == 1 and listing.count("(rule on server,") == 1 and len(listing.splitlines()) == 3, listing
        assert_held(world)
        return "both rules fired, held for the owner"
    current = {}
    for machine in world:
        got = machine.agent_reads()
        current[machine.name] = [value for value in VALUES if value in got]
        assert "CONFLICT" not in got, got
    assert current["laptop"] == current["server"] == current["desk"], current
    assert len(current["desk"]) == 1 and current["desk"][0] != VALUES[0], current
    return f"one rule fired first, {current['desk'][0]} everywhere"


def a_full_disk_loses_no_item():
    laptop, server = Machine("full", "laptop"), None
    home = f"{WORK}/full/server"
    os.makedirs(home)
    sp.run(["mount", "-t", "tmpfs", "-o", "size=300k", "tmpfs", home], check=True)
    server = Machine("full", "server")
    server.configure(agents={})
    laptop.run("approve", server.id, "server")
    server.run("approve", laptop.id, "laptop")
    for number in range(1, 31):
        laptop.run("publish", "--agent", "ops", "--topic", "ops", f"report {number} " + "x " * 2000)
    with open(f"{home}/filler", "wb") as filler:
        filler.write(b"0" * (200 * 1024))
    laptop.start()
    server.start()
    eventually(lambda: server.copy_of(laptop) and len(server.copy_of(laptop).splitlines()) > 3, [laptop, server], "a first few items")
    time.sleep(2)
    assert server.copy_of(laptop) != laptop.log(), "the disk did not fill"
    os.remove(f"{home}/filler")
    eventually(lambda: server.copy_of(laptop) == laptop.log(), [laptop, server], "every item after space is freed")


def woken_while_server_answers_late(desk, server):
    waiter = sp.Popen([HEADS_UP, "--home", desk.home, "wait", "reader"], stdout=sp.DEVNULL, stderr=sp.PIPE, text=True, start_new_session=True)
    time.sleep(0.5)
    assert waiter.poll() is None, "the waiter had something to say before desk was back"
    os.killpg(server.process.pid, signal.SIGSTOP)
    desk.start()
    time.sleep(0.5)
    os.killpg(server.process.pid, signal.SIGCONT)
    return waiter.communicate(timeout=30)[1]


def a_peer_that_answers_late_is_waited_for_before_a_replaced_value_is_given():
    world = laptop, server, desk = three("late-replaced")
    share_a_first_value(world)
    desk.stop()
    laptop.publish("backup-target", FROM_LAPTOP)
    sync(laptop, server)
    server.publish("backup-target", FROM_SERVER)
    sync(laptop, server)
    woken = woken_while_server_answers_late(desk, server)
    assert FROM_SERVER in woken and FROM_LAPTOP not in woken, f"desk was woken with a replaced value: {woken!r}"


def a_peer_that_answers_late_is_waited_for_before_a_disputed_value_is_given():
    world = laptop, server, desk = three("late-disputed")
    change_the_value_twice_while_desk_is_away(world)
    woken = woken_while_server_answers_late(desk, server)
    assert "CONFLICT: backup-target has 2 values" in woken, f"desk was not told of the dispute: {woken!r}"
    assert not [value for value in VALUES if value in woken], f"desk was woken with a disputed value: {woken!r}"


def a_peer_that_stays_away_delays_delivery_only_briefly():
    world = laptop, server, desk = three("away")
    share_a_first_value(world)
    server.stop()
    desk.stop()
    laptop.publish("backup-target", FROM_LAPTOP)
    began = time.time()
    desk.start()
    eventually(lambda: FROM_LAPTOP in desk.agent_reads(), world, "delivery with server off", timeout=8)
    waited = time.time() - began
    assert waited > 1.5, f"delivered after {waited:.2f} s, before server had a chance to connect"
    return f"{waited:.1f} s with server off"


try:
    for scenario in [
        every_publish_reaches_both_others,
        a_returning_machine_catches_up_from_both,
        nothing_is_relayed,
        a_conflict_is_the_same_on_all_three,
        rules_that_both_fire_leave_the_fact_held,
        a_rule_decision_that_arrived_first_stands,
        rules_that_race_still_end_the_same_everywhere,
        a_peer_that_answers_late_is_waited_for_before_a_replaced_value_is_given,
        a_peer_that_answers_late_is_waited_for_before_a_disputed_value_is_given,
        a_peer_that_stays_away_delays_delivery_only_briefly,
        a_full_disk_loses_no_item,
    ]:
        began = time.time()
        outcome = scenario()
        for machine in machines:
            machine.stop()
            assert not os.path.exists(f"{machine.home}/blocked"), f"{machine.home} blocked an honest peer"
            assert not [e for e in machine.events if e["event"] in ("equivocation", "refused")], machine.events
        machines.clear()
        print(f"  {scenario.__name__}: ok in {time.time() - began:.1f} s" + (f" ({outcome})" if outcome else ""), flush=True)
finally:
    for machine in machines:
        machine.stop()
    shutil.rmtree(WORK, ignore_errors=True)

print("three: ok")
