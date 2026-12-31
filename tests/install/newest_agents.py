#!/usr/bin/env python3
"""Do the agent programs on PATH still start in a real Workroom? With no sign-in, and no model but a stand-in server here.

    python3 tests/install/newest_agents.py WORKROOM [--only NAME ...]

NAME: claude, pi, hermes, copilot, antigravity (default: all). It installs nothing (install_newest_agents.sh does).
claude, pi and hermes do a whole turn: they ask the stand-in server, run the command it names, and the file comes back in
the task's commit. copilot and antigravity have no model without a sign-in: they start, answer the first request, and the
task says that the agent is not signed in. Each has a Workroom and a new home folder of its own, so one that fails
does not stop the others. The last lines name each program, its version as Workroom read it, and "works" or what went
wrong; exit 1 when one failed, one that is not on PATH too."""
import argparse, http.server, json, os, pathlib, re, shutil, signal, subprocess, sys, tempfile, threading

TESTS = pathlib.Path(__file__).resolve().parents[2] / "crates" / "workroom" / "tests"
COMMAND, DONE = "head -1 README.md > first.txt", "The first line is in first.txt."
SHELLS = ("Bash", "bash", "terminal")
SIGNED_OUT = "the agent is not signed in: "
# What each needs on PATH. The first three run on a model server, the others only with a sign-in.
PROGRAMS = {"claude": ["claude"], "pi": ["pi", "pi-acp"], "hermes": ["hermes"], "copilot": ["copilot"], "antigravity": ["agy"]}
WHOLE_TURN = ("claude", "pi", "hermes")
# How many seconds one program may take in all.
LIMIT = 180


def next_step(sent):
    """The shell tool to call, or None for the closing sentence: once a tool has answered, or when none is offered."""
    def answered(m):
        parts = m.get("content") if isinstance(m.get("content"), list) else []
        return m.get("role") == "tool" or any(isinstance(p, dict) and p.get("type") == "tool_result" for p in parts)
    names = [t.get("name") or t.get("function", {}).get("name") for t in sent.get("tools") or []]
    return None if any(map(answered, sent.get("messages", []))) else next((n for n in names if n in SHELLS), None)


def by_messages(sent):
    """Anthropic's Messages API: the answer whole, and as its events."""
    tool, given = next_step(sent), {"command": COMMAND}
    if tool:
        block, empty = {"type": "tool_use", "id": "toolu_1", "name": tool, "input": given}, {"input": {}}
        delta, why = {"type": "input_json_delta", "partial_json": json.dumps(given)}, "tool_use"
    else:
        block, empty = {"type": "text", "text": DONE}, {"text": ""}
        delta, why = {"type": "text_delta", "text": DONE}, "end_turn"
    whole = {"id": "msg_1", "type": "message", "role": "assistant", "model": sent.get("model"), "content": [block],
             "stop_reason": why, "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
    events = [{"type": "message_start", "message": {**whole, "content": [], "stop_reason": None}},
              {"type": "content_block_start", "index": 0, "content_block": {**block, **empty}},
              {"type": "content_block_delta", "index": 0, "delta": delta},
              {"type": "content_block_stop", "index": 0},
              {"type": "message_delta", "delta": {"stop_reason": why, "stop_sequence": None}, "usage": {"output_tokens": 1}},
              {"type": "message_stop"}]
    return whole, "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events)


def by_chat(sent):
    """The OpenAI chat API: the answer whole, and as its chunks."""
    tool = next_step(sent)
    call = {"id": "call_1", "type": "function", "function": {"name": tool, "arguments": json.dumps({"command": COMMAND})}}
    said = {"role": "assistant", "content": None, "tool_calls": [call]} if tool else {"role": "assistant", "content": DONE}
    why = "tool_calls" if tool else "stop"
    top = {"id": "chat_1", "created": 1, "model": sent.get("model")}
    used = {"usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}}
    delta = {**said, "tool_calls": [{"index": 0, **call}]} if tool else said
    chunks = [{"choices": [{"index": 0, "delta": delta, "finish_reason": None}]},
              {"choices": [{"index": 0, "delta": {}, "finish_reason": why}], **used}]
    whole = {**top, "object": "chat.completion", "choices": [{"index": 0, "message": said, "finish_reason": why}], **used}
    lines = [json.dumps({**top, "object": "chat.completion.chunk", **c}) for c in chunks]
    return whole, "".join(f"data: {line}\n\n" for line in [*lines, "[DONE]"])


class Model(http.server.BaseHTTPRequestHandler):
    """The stand-in model server: it calls a shell tool once, then ends with a sentence."""
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def answer(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0))
        sent, path = json.loads(body) if body else {}, self.path.split("?")[0]
        speak = {"/v1/messages": by_messages, "/v1/chat/completions": by_chat}.get(path) if self.command == "POST" else None
        whole, stream = speak(sent) if speak else (None, "")
        if path == "/v1/messages/count_tokens":
            whole = {"input_tokens": 1}
        elif path == "/v1/models":
            whole = {"object": "list", "data": [{"id": "stand-in", "object": "model", "type": "model"}], "has_more": False}
        streams = bool(speak and sent.get("stream"))
        data = (stream if streams else json.dumps(whole or {"error": {"message": "no such path"}})).encode()
        self.send_response(200 if whole else 404)
        self.send_header("content-type", "text/event-stream" if streams else "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    do_GET = do_POST = answer


def set_up(name, base):
    """A Workroom for this program, not started yet, with an empty home folder."""
    from flowlib import Workroom
    home = base / "home"
    home.mkdir(parents=True)
    h = Workroom(base / "data", {"HOME": str(home), "WORKROOM_CONFIG": str(base / "settings.toml")})
    # The first three name flowlib's stand-in; by the last two a program could reach the person's keyring.
    for var in ("WORKROOM_AGENT_PROGRAM", "WORKROOM_AGENT_LOGIN_FILE", "WORKROOM_AGENT_EGRESS", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"):
        h.env.pop(var, None)
    # Workroom reads where Hermes' Python is from `~/.hermes/installs`, which holds no settings, keys or sign-ins: that one
    # folder of the install is linked into the empty home.
    if name == "hermes" and (installs := pathlib.Path(shutil.which("hermes")).parents[2] / ".hermes" / "installs").is_dir():
        (home / ".hermes").mkdir()
        (home / ".hermes" / "installs").symlink_to(installs)
    return h


def run_task(h, name, base, url, seen):
    from flowlib import answer_all, new_repo
    h.start()
    kind = name
    if name in WHOLE_TURN:
        kind = f"newest-{name}"
        h.ok("POST", "/api/accounts", {"id": kind, "kind": name, "base_url": url, "model": "stand-in",
                                       **({} if name == "claude" else {"context_tokens": 131072})})
    h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": kind})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo"))})
    # A real program does what the stand-in server says, whatever is asked; the stand-in programs do these two lines.
    seen["task"] = h.new_task(project, f"bash {COMMAND}\nsay {DONE}", title=name, kind=kind, start=True)
    while True:  # answer_all gives up after 60 seconds, which a turn of Hermes has taken: LIMIT is what ends this
        try:
            return answer_all(h, seen["task"])
        except AssertionError as e:
            if "did not come to rest" not in str(e):
                raise


def fault(name, view):
    """What is wrong with the task after its turn, or None."""
    from flowlib import git, says
    turn = view["turns"][-1]
    if name not in WHOLE_TURN:
        return None if turn["state"] == "failed" and turn["outcome"].startswith(SIGNED_OUT) else \
            f"the task does not say that the agent is not signed in, but: {turn['state']}, {turn['outcome']}"
    if turn["state"] != "done":
        return f"the turn ended as {turn['state']}: {turn['outcome']}"
    if name == "claude" and not any(e["kind"] == "answer" and e["data"].get("tool") == "Bash" and e["data"].get("by") == "person"
                                    for e in view["events"]):
        return "it ran without asking about its command"
    try:
        got = git(view["task"]["worktree"], "show", "HEAD:first.txt")
    except subprocess.CalledProcessError:
        return "first.txt is not in the task's commit: the command was not run, or its file did not come back"
    if got != git(view["task"]["worktree"], "show", "HEAD:README.md").splitlines(True)[0]:
        return f"first.txt is not README.md's first line, but {got[:200]!r}"
    # A program may send all its words as one message: its last line counts.
    last = (says(view) or [""])[-1].strip().split("\n")[-1]
    return None if last == DONE else f"its last words are not the stand-in server's, but {last[:200]!r}"


def part(name, base, url):
    """Try one program: its version as Workroom read it, and what went wrong or None."""
    from flowlib import at_most, processes_of, TookTooLong, WORKROOM
    away = [p for p in PROGRAMS[name] if not shutil.which(p)]
    if away:
        return "", f"not here: {' and '.join(away)} not found on PATH"
    h, seen, view, wrong = set_up(name, base), {}, {"events": []}, None
    try:
        with at_most(LIMIT, name):
            view = run_task(h, name, base, url, seen)
            wrong = fault(name, view)
    except (Exception, SystemExit, TookTooLong) as e:
        wrong = f"{type(e).__name__}: {e}"
        try:
            if "task" in seen:
                view = h.task(seen["task"])
            else:  # doctor says why Workroom leaves a program out
                said = subprocess.run([WORKROOM, "doctor", "--home", str(h.home)], env=h.env, capture_output=True, text=True, timeout=60)
                print(f"{name}: it got no task; workroom doctor says:\n{said.stdout[-3000:]}", flush=True)
        except Exception:
            pass  # Workroom itself is gone: `wrong` says what is known
    finally:
        try:
            if h.proc and h.proc.poll() is None:
                h.kill(signal.SIGTERM)
        except subprocess.TimeoutExpired:
            h.proc.kill()
            wrong = wrong or "Workroom did not stop within 10 seconds"
        for pid, _ in processes_of(base):
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
    notes = [e["data"].get("text", "") for e in view["events"] if e["kind"] == "note"]
    started = next((n for n in notes if n.startswith("Agent started: ")), "")
    version = re.search(r"run by the program (.+?), (?:a new|its) conversation", started)
    if wrong and view["events"]:
        print(f"{name}: the last events of its task:", flush=True)
        for e in view["events"][-8:]:
            print(f"  {e['kind']}: {json.dumps(e['data'], ensure_ascii=False)[:400]}", flush=True)
    return version[1] if version else started.removeprefix("Agent started: ").rstrip("."), wrong or (None if started else "the task does not say that it started")


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("workroom", metavar="WORKROOM")
    ask.add_argument("--only", nargs="+", choices=PROGRAMS, metavar="NAME", default=list(PROGRAMS))
    asked = ask.parse_args()
    sys.argv[1:] = [asked.workroom]  # flowlib reads the program under test there
    sys.path.insert(0, str(TESTS))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    # Not under /tmp, which an agent's sandbox replaces, nor in the checkout, where a socket's path can get too long.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-newest-", dir="/var/tmp")).resolve()
    try:
        ends = {name: part(name, base / name, f"http://127.0.0.1:{server.server_port}") for name in dict.fromkeys(asked.only)}
    finally:
        shutil.rmtree(base, ignore_errors=True)
    for name, (version, wrong) in ends.items():
        print(f"{name}: {version or 'no version read'}: {' '.join(wrong.split())[:600] if wrong else 'works'}")
    return 1 if any(wrong for _, wrong in ends.values()) else 0


if __name__ == "__main__":
    sys.exit(main())
