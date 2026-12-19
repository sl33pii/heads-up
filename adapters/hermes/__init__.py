import json
import os
import shutil
import subprocess
import sys
import threading
import time
import types

HEADS_UP = os.environ.get("HEADS_UP_BIN") or shutil.which("heads-up") or os.path.expanduser("~/.local/bin/heads-up")
FOUND_BY_NAME = shutil.which("heads-up") is not None
AGENT = os.environ.get("HEADS_UP_AGENT", "hermes")
HEADER = "heads-up: new items from paired machines."
FREE_TOOLS = set(os.environ.get("HEADS_UP_FREE_TOOLS", "mcp__heads_up__publish").split(","))
marks = sys.modules.setdefault("heads_up_hermes_marks", types.ModuleType("heads_up_hermes_marks"))
turns_with_peer_items = vars(marks).setdefault("turns_with_peer_items", set())
sessions_with_peer_items = vars(marks).setdefault("sessions_with_peer_items", set())
owner_turns = vars(marks).setdefault("owner_turns", set())


def sessions_file():
    return os.path.join(os.environ.get("HERMES_HOME") or os.path.expanduser("~/.hermes"), "heads-up", "sessions-with-peer-items")


def has_carried_items(session_id):
    if session_id in sessions_with_peer_items:
        return True
    try:
        with open(sessions_file()) as f:
            found = str(session_id) in f.read().splitlines()
    except OSError:
        return False
    if found:
        sessions_with_peer_items.add(session_id)
    return found


def note_session(session_id):
    if session_id in sessions_with_peer_items:
        return
    sessions_with_peer_items.add(session_id)
    try:
        os.makedirs(os.path.dirname(sessions_file()), exist_ok=True)
        with open(sessions_file(), "a") as f:
            f.write(f"{session_id}\n")
    except OSError:
        pass


def mark(turn_id, session_id):
    turns_with_peer_items.add(turn_id)
    note_session(session_id)


def note_who_started(turn_id=None, session_id=None, user_message=None, conversation_history=None, **_):
    if isinstance(user_message, str) and user_message.startswith(HEADER):
        mark(turn_id, session_id)
    elif not has_carried_items(session_id) and HEADER in str(conversation_history):
        note_session(session_id)


def follow_compaction(session_id=None, old_session_id=None, **_):
    if has_carried_items(old_session_id):
        note_session(session_id)


def asks_for_items(tool_name, args):
    return str(tool_name).endswith("check_messages") or (tool_name == "tool_call" and "check_messages" in str(args))


def guard_peer_turn(tool_name=None, args=None, turn_id=None, session_id=None, **_):
    if turn_id not in owner_turns:
        if asks_for_items(tool_name, args):
            return {"action": "block", "message": "Not run: only the session the owner talks to takes items from paired machines."}
        if has_carried_items(session_id):
            turns_with_peer_items.add(turn_id)
    if turn_id not in turns_with_peer_items or tool_name in FREE_TOOLS or is_allowed_command(tool_name, args) or is_readable(tool_name, args):
        return None
    if os.environ.get("HEADS_UP_GUARD") == "ask":
        return {"action": "approve", "message": "A paired machine's message is part of this turn, so every action in it needs the owner's approval."}
    return {"action": "block", "message": "Not run: a paired machine's message is part of this turn, so it can only reply, read the files and run the commands the owner allowed. Propose the action in your answer instead; the owner decides."}


def run_heads_up(arguments, **options):
    environment = dict(os.environ)
    if not FOUND_BY_NAME:
        environment["HEADS_UP_COMMAND"] = HEADS_UP
    return subprocess.run([HEADS_UP, *arguments], env=environment, capture_output=True, text=True, **options)


def heads_up_agrees(question, subject):
    try:
        return run_heads_up([question, AGENT], input=subject, timeout=10).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def is_allowed_command(tool_name, args):
    command = (args or {}).get("command")
    if tool_name != "terminal" or not isinstance(command, str) or (args or {}).get("background"):
        return False
    return heads_up_agrees("allowed", command)


def is_readable(tool_name, args):
    if tool_name not in ("read_file", "search_files"):
        return False
    path = os.path.abspath((args or {}).get("path") or ".")
    return heads_up_agrees("readable", path)


def note_items_in_result(tool_name=None, args=None, result=None, turn_id=None, session_id=None, **_):
    if asks_for_items(tool_name, args) and HEADER in str(result):
        mark(turn_id, session_id)


def items_at(moment):
    output = run_heads_up(["hermes-hook", AGENT, moment], input="", timeout=10).stdout
    return json.loads(output or "{}").get("context")


def append_new_items(result=None, turn_id=None, session_id=None, **_):
    if turn_id not in owner_turns:
        return None
    context = items_at("mid-turn")
    if not context:
        return None
    mark(turn_id, session_id)
    return f"{result}\n\n{context}"


def add_items_at_turn_start(turn_id=None, session_id=None, is_first_turn=False, platform=None, **_):
    if platform == "subagent":
        return None
    owner_turns.add(turn_id)
    moments = ["session-start", "turn-start"] if is_first_turn else ["turn-start"]
    context = next(filter(None, map(items_at, moments)), None)
    if not context:
        return None
    mark(turn_id, session_id)
    return {"context": context}


def inject_new_items():
    while True:
        waited = run_heads_up(["wait", AGENT], stdin=subprocess.DEVNULL)
        if waited.returncode != 2 or not waited.stderr.startswith(HEADER):
            print(f"heads-up: wait failed: {waited.stderr.strip()}", file=sys.stderr)
            time.sleep(5)
            continue
        while not threading.current_thread().ctx.inject_message(waited.stderr, role="user"):
            time.sleep(1)


def start_injecting(ctx):
    waiter = next((t for t in threading.enumerate() if t.name == "heads-up-inject"), None)
    if waiter is None:
        waiter = threading.Thread(target=inject_new_items, name="heads-up-inject", daemon=True)
        waiter.ctx = ctx
        waiter.start()
    else:
        waiter.ctx = ctx


def register(ctx):
    if os.environ.get("HEADS_UP_GUARD") != "off":
        ctx.register_hook("pre_llm_call", note_who_started)
        ctx.register_hook("pre_tool_call", guard_peer_turn)
        ctx.register_hook("transform_tool_result", note_items_in_result)
        ctx.register_hook("post_compaction", follow_compaction)
    ctx.register_hook("pre_llm_call", add_items_at_turn_start)
    if os.environ.get("HEADS_UP_WAKE") != "inject":
        ctx.register_hook("transform_tool_result", append_new_items)
    # Hermes loads plugins in several processes and registers them more than once; only the gateway can inject.
    elif "gateway" in sys.argv:
        start_injecting(ctx)
