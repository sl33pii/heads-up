#!/usr/bin/env python3
import argparse
import fcntl
import json
import os
import secrets
import socket
import sys
import threading
import time

TCP_PORT = 4100
UDP_PORT = 4101
ANNOUNCE_SECONDS = 0.25
REDIAL_SECONDS = 1.0

parser = argparse.ArgumentParser()
parser.add_argument("--home", required=True)
parser.add_argument("--ignore-approvals", action="store_true")
parser.add_argument("--forget-on-restart", action="store_true")
parser.add_argument("command", choices=["id", "approve", "publish", "run"])
parser.add_argument("device", nargs="?")
args = parser.parse_args()

HOME = args.home
os.makedirs(os.path.join(HOME, "peers"), exist_ok=True)


def path(name):
    return os.path.join(HOME, name)


def read_lines(name):
    try:
        with open(path(name), "rb") as f:
            return [line for line in f.read().split(b"\n") if line]
    except FileNotFoundError:
        return []


def own_id():
    if not os.path.exists(path("id")):
        with open(path("id"), "w") as f:
            f.write(secrets.token_hex(8) + "\n")
    with open(path("id")) as f:
        return f.read().strip()


def approved(device):
    return args.ignore_approvals or device.encode() in read_lines("approved")


def publish(me):
    item = json.load(sys.stdin)
    with open(path("log.lock"), "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        lines = read_lines("log.jsonl")
        seq = json.loads(lines[-1])["seq"] + 1 if lines else 1
        line = json.dumps({"from": me, "seq": seq, "item": item}) + "\n"
        fd = os.open(path("log.jsonl"), os.O_WRONLY | os.O_APPEND | os.O_CREAT)
        os.write(fd, line.encode())
        os.close(fd)


class Connection:
    def __init__(self, sock, ip):
        self.sock = sock
        self.ip = ip
        self.alive = True
        self.send_lock = threading.Lock()

    def send(self, message):
        with self.send_lock:
            self.sock.sendall(json.dumps(message).encode() + b"\n")

    def close(self):
        self.alive = False
        try:
            self.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.sock.close()


class Node:
    def __init__(self, me):
        self.me = me
        self.lock = threading.Lock()
        self.connections = {}
        self.addresses = {}
        self.last_dial = {}
        self.dialing = set()
        self.last_seq = {}

    def emit(self, event, **fields):
        with self.lock:
            print(json.dumps({"ms": int(time.time() * 1000), "event": event, **fields}), flush=True)

    def stored_seq(self, peer):
        if args.forget_on_restart:
            return 0
        lines = read_lines("peers/%s.jsonl" % peer)
        return json.loads(lines[-1])["seq"] if lines else 0

    def local_ip(self):
        probe = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        probe.connect(("192.0.2.1", 9))
        ip = probe.getsockname()[0]
        probe.close()
        return ip

    def serve(self):
        server = socket.socket()
        server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        server.bind(("", TCP_PORT))
        server.listen()
        self.emit("listening", addr="%s:%d" % (self.local_ip(), TCP_PORT))
        while True:
            sock, (ip, _) = server.accept()
            threading.Thread(target=self.handle, args=(sock, ip), daemon=True).start()

    def announce(self):
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        message = json.dumps({"id": self.me, "port": TCP_PORT}).encode()
        while True:
            try:
                sock.sendto(message, ("255.255.255.255", UDP_PORT))
            except OSError:
                pass
            time.sleep(ANNOUNCE_SECONDS)

    def listen_for_announcements(self):
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("", UDP_PORT))
        while True:
            data, (ip, _) = sock.recvfrom(2048)
            try:
                peer = json.loads(data)["id"]
            except (ValueError, KeyError, TypeError):
                continue
            if peer == self.me or not approved(peer):
                continue
            self.saw(peer, ip)

    def saw(self, peer, ip):
        with self.lock:
            moved = self.addresses.get(peer) != ip
            self.addresses[peer] = ip
            current = self.connections.get(peer)
            wants = (current is None and self.me < peer) or (current is not None and current.ip != ip)
            if peer in self.dialing or time.time() - self.last_dial.get(peer, 0) < REDIAL_SECONDS:
                wants = False
            if wants:
                self.dialing.add(peer)
                self.last_dial[peer] = time.time()
        if moved:
            self.emit("discovered", peer=peer, addr="%s:%d" % (ip, TCP_PORT))
        if wants:
            threading.Thread(target=self.dial, args=(peer, ip), daemon=True).start()

    def dial(self, peer, ip):
        try:
            sock = socket.create_connection((ip, TCP_PORT), timeout=3)
        except OSError:
            sock = None
        with self.lock:
            self.dialing.discard(peer)
        if sock:
            self.handle(sock, ip)

    def read_message(self, reader):
        line = reader.readline()
        return json.loads(line) if line else None

    def handle(self, sock, ip):
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        sock.settimeout(3)
        connection = Connection(sock, ip)
        reader = sock.makefile("r")
        peer = None
        try:
            connection.send({"hello": self.me})
            peer = self.read_message(reader)["hello"]
            if not approved(peer):
                self.emit("refused", peer=peer, reason="not approved")
                return
            connection.send({"ok": True})
            if not self.read_message(reader).get("ok"):
                return
            sock.settimeout(None)
            with self.lock:
                old = self.connections.get(peer)
                self.connections[peer] = connection
                self.last_seq[peer] = self.stored_seq(peer)
                have = self.last_seq[peer]
            if old:
                old.close()
            self.emit("connected", peer=peer)
            connection.send({"have": have})
            self.talk(connection, reader, peer)
        except (OSError, ValueError, TypeError, KeyError, AttributeError):
            pass
        finally:
            connection.close()
            with self.lock:
                mine = peer is not None and self.connections.get(peer) is connection
                if mine:
                    del self.connections[peer]
            if mine:
                self.emit("disconnected", peer=peer)

    def talk(self, connection, reader, peer):
        for line in reader:
            message = json.loads(line)
            if "have" in message:
                threading.Thread(target=self.push, args=(connection, message["have"]), daemon=True).start()
            elif "entry" in message:
                self.store(peer, message["entry"])

    def store(self, peer, entry):
        if entry["from"] != peer or entry["seq"] <= self.last_seq[peer]:
            return
        if entry["seq"] != self.last_seq[peer] + 1:
            raise ValueError("gap")
        fd = os.open(path("peers/%s.jsonl" % peer), os.O_WRONLY | os.O_APPEND | os.O_CREAT)
        os.write(fd, json.dumps(entry).encode() + b"\n")
        os.close(fd)
        self.last_seq[peer] = entry["seq"]
        self.emit("received", **{"from": peer, "seq": entry["seq"]})

    def push(self, connection, have):
        position = 0
        try:
            while connection.alive:
                if not os.path.exists(path("log.jsonl")):
                    time.sleep(0.03)
                    continue
                with open(path("log.jsonl"), "rb") as log:
                    log.seek(position)
                    line = log.readline()
                if not line.endswith(b"\n"):
                    time.sleep(0.03)
                    continue
                position += len(line)
                entry = json.loads(line)
                if entry["seq"] > have:
                    connection.send({"entry": entry})
        except OSError:
            pass


me = own_id()
if args.command == "id":
    print(me)
elif args.command == "approve":
    if args.device.encode() not in read_lines("approved"):
        with open(path("approved"), "a") as f:
            f.write(args.device + "\n")
elif args.command == "publish":
    publish(me)
else:
    node = Node(me)
    for target in (node.announce, node.listen_for_announcements):
        threading.Thread(target=target, daemon=True).start()
    node.serve()
