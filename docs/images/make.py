import html, json, os, re, shutil, signal, subprocess as sp, sys, tempfile, time, unicodedata

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.dirname(os.path.abspath(__file__))
HEADS_UP = f"{ROOT}/target/release/heads-up"

if os.environ.get("MAKE_IMAGES_INSIDE") != "1":
    sp.run(["cargo", "build", "--locked", "--release"], cwd=ROOT, check=True)
    env = dict(os.environ, MAKE_IMAGES_INSIDE="1")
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
os.makedirs(f"{WORK}/bin")
os.symlink(HEADS_UP, f"{WORK}/bin/heads-up")
SOCKET = f"{WORK}/tmux"
UTF8 = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8"}
nodes = []


def eventually(check, what, timeout=20):
    deadline = time.time() + timeout
    while not check():
        assert time.time() < deadline, f"{what} did not happen in {timeout} s"
        time.sleep(0.1)


class Machine:
    def __init__(self, name):
        self.name = name
        self.home = f"{WORK}/{name}/.heads-up"
        self.env = dict(UTF8, PATH=f"{WORK}/bin:/usr/bin:/bin", HOME=f"{WORK}/{name}", HEADS_UP_HOME=self.home)
        self.id = self.run("init", name)

    def run(self, *args):
        done = sp.run([HEADS_UP, *args], env=self.env, input="", capture_output=True, text=True, timeout=10)
        assert done.returncode == 0, done
        return done.stdout.strip()

    def configure(self, config):
        with open(f"{self.home}/config.json", "w") as f:
            json.dump(dict(config, name=self.name), f)

    def start(self):
        process = sp.Popen(["ip", "netns", "exec", self.name, HEADS_UP, "run"], env=self.env, stdout=sp.DEVNULL, stderr=sp.DEVNULL, start_new_session=True)
        nodes.append(process)
        return process

    def entries(self):
        with open(f"{self.home}/log.jsonl") as f:
            return f.read()

    def copy_of(self, other):
        try:
            with open(f"{self.home}/peers/{other.id}.jsonl") as f:
                return f.read()
        except FileNotFoundError:
            return ""

    def device_state(self, other):
        try:
            with open(f"{self.home}/status.json") as f:
                return json.load(f)["devices"].get(other.id, {}).get("state")
        except (FileNotFoundError, json.JSONDecodeError):
            return None


def tmux(*args):
    return sp.run(["tmux", "-u", "-f", "/dev/null", "-S", SOCKET, *args], env=dict(os.environ, **UTF8), check=True, capture_output=True, text=True).stdout


def open_terminal(session, machine, columns, rows, *command):
    env = [f"{key}={value}" for key, value in machine.env.items()] + ["TERM=tmux-256color", f"PS1=\\[\\e[1;32m\\]{machine.name}$\\[\\e[0m\\] "]
    command = command or ("bash", "--norc", "--noprofile")
    tmux("new-session", "-d", "-s", session, "-x", str(columns), "-y", str(rows), "ip", "netns", "exec", machine.name, "env", "-i", *env, *command)
    tmux("set-option", "-t", session, "status", "off")


def screen(session):
    return tmux("capture-pane", "-t", session, "-e", "-p").rstrip("\n").split("\n")


def plain(session):
    return re.sub(r"\x1b\[[0-9;]*m", "", "\n".join(screen(session)))


def prompts(session):
    return len(re.findall(r"^\w+\$( |$)", plain(session), re.M))


def type_line(session, text, wait=True):
    before = prompts(session)
    tmux("send-keys", "-t", session, "-l", text)
    tmux("send-keys", "-t", session, "Enter")
    if wait:
        eventually(lambda: prompts(session) > before, f"{text!r} finishing")


def press(session, *keys):
    for key in keys:
        tmux("send-keys", "-t", session, key)
        time.sleep(0.3)
    time.sleep(1.2)


PALETTE = ["#1b1f24", "#f47067", "#57ab5a", "#c69026", "#539bf5", "#b083f0", "#39c5cf", "#909dab",
           "#636e7b", "#ff938a", "#6bc46d", "#daaa3f", "#6cb6ff", "#dcbdfb", "#56d4dd", "#cdd9e5"]
FG, BG, FRAME, TITLE = "#d6dde6", "#161b22", "#30363d", "#8b949e"
CELL_W, CELL_H, FONT = 8.4, 18, 14
LINES = {"─": "lr", "│": "ud", "┌": "rd", "┐": "ld", "└": "ru", "┘": "lu", "├": "udr", "┤": "udl", "┬": "lrd", "┴": "lru", "┼": "lrud"}


def color(codes, i):
    if codes[i + 1] == 5:
        n = codes[i + 2]
        if n < 16:
            return PALETTE[n], i + 3
        if n < 232:
            n -= 16
            levels = [0, 95, 135, 175, 215, 255]
            return "#%02x%02x%02x" % (levels[n // 36], levels[n // 6 % 6], levels[n % 6]), i + 3
        gray = 8 + 10 * (n - 232)
        return "#%02x%02x%02x" % (gray, gray, gray), i + 3
    return "#%02x%02x%02x" % tuple(codes[i + 2:i + 5]), i + 5


def cells(line):
    style = {"fg": None, "bg": None, "bold": False, "dim": False, "italic": False, "underline": False, "reverse": False}
    result = []
    for part in re.split(r"(\x1b\[[0-9;]*m)", line):
        if not part.startswith("\x1b"):
            for char in part:
                result.append((char, dict(style)))
                if unicodedata.east_asian_width(char) in "WF":
                    result.append(("", dict(style)))
            continue
        codes = [int(code) if code else 0 for code in part[2:-1].split(";")]
        i = 0
        while i < len(codes):
            code = codes[i]
            i += 1
            if code == 0:
                style = {key: None if key in ("fg", "bg") else False for key in style}
            elif code in (1, 2, 3, 4, 7):
                style[{1: "bold", 2: "dim", 3: "italic", 4: "underline", 7: "reverse"}[code]] = True
            elif code == 22:
                style["bold"] = style["dim"] = False
            elif code in (23, 24, 27):
                style[{23: "italic", 24: "underline", 27: "reverse"}[code]] = False
            elif 30 <= code <= 37 or 90 <= code <= 97:
                style["fg"] = PALETTE[code - 30 if code < 90 else code - 82]
            elif 40 <= code <= 47 or 100 <= code <= 107:
                style["bg"] = PALETTE[code - 40 if code < 100 else code - 92]
            elif code in (38, 48):
                style["fg" if code == 38 else "bg"], i = color(codes, i - 1)
            elif code == 39:
                style["fg"] = None
            elif code == 49:
                style["bg"] = None
    return result


def colors(style):
    fg, bg = style["fg"] or FG, style["bg"] or BG
    return (bg, fg) if style["reverse"] else (fg, bg)


def render(lines, top, left):
    out, strokes = [], {}
    for row, line in enumerate(lines):
        y = top + row * CELL_H
        line_cells = cells(line)
        col = 0
        while col < len(line_cells):
            bg = colors(line_cells[col][1])[1]
            end = col
            while end < len(line_cells) and colors(line_cells[end][1])[1] == bg:
                end += 1
            if bg != BG:
                out.append(f'<rect x="{left + col * CELL_W:g}" y="{y}" width="{(end - col) * CELL_W:g}" height="{CELL_H}" fill="{bg}"/>')
            col = end
        words = []
        for col, (char, style) in enumerate(line_cells):
            fg = colors(style)[0]
            if char in LINES:
                for side in LINES[char]:
                    if side in "lr":
                        strokes.setdefault((fg, "h", row), set()).add(2 * col + (side == "r"))
                    else:
                        strokes.setdefault((fg, "v", col), set()).add(2 * row + (side == "d"))
                continue
            if char in ("", " "):
                continue
            look = (fg, style["bold"], style["dim"], style["italic"], style["underline"])
            if words and words[-1][0] == look and words[-1][1][-1] == col - 1:
                words[-1][1].append(col)
                words[-1][2].append(char)
            else:
                words.append((look, [col], [char]))
        spans = []
        for (fg, bold, dim, italic, underline), columns, chars in words:
            attributes = f' fill="{fg}"' if fg != FG else ""
            attributes += ' font-weight="bold"' * bold + ' opacity="0.6"' * dim + ' font-style="italic"' * italic + ' text-decoration="underline"' * underline
            xs = " ".join(f"{left + col * CELL_W:g}" for col in columns)
            spans.append(f'<tspan x="{xs}"{attributes}>{html.escape("".join(chars))}</tspan>')
        if spans:
            out.append(f'<text y="{y + CELL_H * 0.75:g}">{"".join(spans)}</text>')
    paths = {}
    for (fg, direction, at), halves in sorted(strokes.items()):
        for start, end in runs(sorted(halves)):
            if direction == "h":
                y = top + (at + 0.5) * CELL_H
                paths.setdefault(fg, []).append(f"M{left + start * CELL_W / 2:g} {y:g}H{left + end * CELL_W / 2:g}")
            else:
                x = left + (at + 0.5) * CELL_W
                paths.setdefault(fg, []).append(f"M{x:g} {top + start * CELL_H / 2:g}V{top + end * CELL_H / 2:g}")
    out += [f'<path d="{"".join(parts)}" stroke="{fg}" stroke-width="1.2" fill="none"/>' for fg, parts in paths.items()]
    return out


def runs(halves):
    start = previous = halves[0]
    for half in halves[1:] + [None]:
        if half != previous + 1:
            yield start, previous + 1
            if half is not None:
                start = half
        previous = half


def picture(name, description, panels):
    pad, bar, gap = 12, 26, 14
    width = max(columns for _, _, columns in panels) * CELL_W + 2 * pad
    out, top = [], 0
    for title, lines, columns in panels:
        height = bar + len(lines) * CELL_H + 2 * pad
        out.append(f'<rect x="0.5" y="{top + 0.5}" width="{width - 1:g}" height="{height - 1}" rx="6" fill="{BG}" stroke="{FRAME}"/>')
        out.append(f'<text x="{pad}" y="{top + 18}" fill="{TITLE}">{html.escape(title)}</text>')
        out.append(f'<path d="M0.5 {top + bar}H{width - 0.5:g}" stroke="{FRAME}"/>')
        out += render(lines, top + bar + pad, pad)
        top += height + gap
    height = top - gap
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width:g}" height="{height}" viewBox="0 0 {width:g} {height}" role="img">\n'
           f"<title>{html.escape(description)}</title>\n"
           f'<g font-family="ui-monospace, SFMono-Regular, Menlo, Consolas, \'DejaVu Sans Mono\', \'Liberation Mono\', monospace" font-size="{FONT}" fill="{FG}">\n'
           + "\n".join(out) + "\n</g>\n</svg>\n")
    with open(f"{OUT}/{name}", "w") as f:
        f.write(svg)
    print(f"wrote docs/images/{name}")


def shell_lines(session):
    lines = screen(session)
    if re.sub(r"\x1b\[[0-9;]*m", "", lines[-1]).strip().endswith("$"):
        lines = lines[:-1]
    return lines


try:
    laptop, server, desk = Machine("laptop"), Machine("server"), Machine("desk")
    laptop.run("approve", server.id, "server")
    server.run("approve", laptop.id, "laptop")
    laptop.configure({"shared_topics": ["deploy", "ci"], "agents": {"coder": {}}})
    server.configure({"shared_topics": ["deploy"], "agents": {"coder": {"machines": ["laptop"]}}})

    open_terminal("laptop", laptop, 100, 30)
    open_terminal("server-run", server, 100, 30)
    open_terminal("server", server, 100, 30)
    laptop_node = laptop.start()
    type_line("server-run", "heads-up run", wait=False)
    eventually(lambda: server.device_state(laptop) == "connected" and laptop.device_state(server) == "connected", "laptop and server connecting")
    type_line("server", "heads-up wait coder", wait=False)
    time.sleep(0.5)
    type_line("laptop", 'heads-up publish --agent coder --topic deploy "The staging database moved to port 5433."')
    said = shell_lines("laptop")
    eventually(lambda: prompts("server") == 2, "the waiter on server printing the item")
    type_line("server", f'heads-up publish --agent coder --topic deploy --reply-to {laptop.id[:8]}:1 "Thanks, updated the connection string."')
    type_line("laptop", "heads-up wait coder")
    picture("send-and-answer.svg", "laptop publishes an item; the agent on server is given it and answers; the agent on laptop is given the answer", [
        ("1. laptop: say what changed", said, 100),
        ("2. server: what the agent there is given, and the command it answers with", shell_lines("server"), 100),
        ("3. laptop: what the agent there is given", shell_lines("laptop")[len(said):], 100),
    ])

    laptop.run("publish", "--agent", "coder", "--topic", "ci", "--key", "ci-python", "CI runs on Python 3.12.")
    eventually(lambda: server.copy_of(laptop) == laptop.entries(), "server copying laptop's log")
    os.killpg(laptop_node.pid, signal.SIGKILL)
    laptop_node.wait()
    laptop.run("publish", "--agent", "coder", "--topic", "ci", "--key", "ci-python", "CI runs on Python 3.13.")
    laptop.run("publish", "--agent", "ops", "--topic", "deploy", "--key", "upload-limit", "Uploads are capped at 50 MB.")
    server.run("publish", "--agent", "ops", "--topic", "deploy", "--key", "upload-limit", "Uploads are capped at 20 MB.")
    laptop.start()
    desk.start()
    eventually(lambda: server.copy_of(laptop) == laptop.entries() and laptop.copy_of(server) == server.entries(), "laptop and server catching up")
    eventually(lambda: server.device_state(desk) is not None and server.device_state(laptop) == "connected", "server seeing desk")
    server.configure({"shared_topics": ["deploy", "ci"], "agents": {"coder": {"machines": ["laptop"], "allowed_paths": ["/srv/app/config"],
                                                                          "allowed_commands": [["curl", "-s", "http://127.0.0.1:9000/*"]]}}})

    open_terminal("tui", server, 128, 14, "heads-up", "tui")
    press("tui", "Down")
    picture("tui-machines.svg", "heads-up tui on server, screen 1: laptop is paired and connected; desk was seen on the network and waits for approval", [("server: heads-up tui", screen("tui"), 128)])
    press("tui", "2")
    picture("tui-items.svg", "heads-up tui on server, screen 2: the items from laptop and server, newest first", [("server: heads-up tui", screen("tui"), 128)])
    press("tui", "3", "Enter")
    picture("tui-conflict.svg", "heads-up tui on server, screen 3: the two sides of the key upload-limit, stated by laptop and server without seeing each other", [("server: heads-up tui", screen("tui"), 128)])
    press("tui", "Escape", "4")
    picture("tui-sharing.svg", "heads-up tui on server, screen 4: the topics server shares, and what its agent may read and run in a turn that items started", [("server: heads-up tui", screen("tui"), 128)])
finally:
    sp.run(["tmux", "-S", SOCKET, "kill-server"], capture_output=True)
    for process in nodes:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait()
    shutil.rmtree(WORK, ignore_errors=True)
