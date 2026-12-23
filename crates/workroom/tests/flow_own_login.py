"""The flow check's `own_login` part, in Workrooms of its own: `flow.py WORKROOM --only own_login` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, shutil, signal, socket, threading, time
from flowlib import answer_all, check, FAKE, FAKE_ACP, git, idle, new_repo, record_of, says, until, Workroom

FAKE_MCP = pathlib.Path(__file__).resolve().parent / "fake_mcp.py"
KEY = "made-up-key-of-somebody-else"


class Service:
    """A stand-in for a service on the network list, where anybody can have an account: it takes every sign-in, and
    keeps what it is sent."""

    def __init__(self):
        self.got = []
        self.socket = socket.socket(); self.socket.bind(("127.0.0.1", 0)); self.socket.listen(16)
        self.port = self.socket.getsockname()[1]
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                conn, _ = self.socket.accept()
            except OSError:
                return
            threading.Thread(target=self.take, args=(conn,), daemon=True).start()

    def take(self, conn):
        with conn:
            conn.settimeout(10)
            try:
                sent = conn.recv(4096)
                if sent:
                    self.got.append(sent.decode(errors="replace"))
                    conn.sendall(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n")
            except OSError:
                pass


# fits: crates/proxy/src/opener.rs crates/workroom/src/engine/launchers.rs crates/workroom/src/engine/own_lists.rs crates/workroom/src/engine/session.rs
# seconds: 42
def own_login(base, others):
    """At a place on an agent's network list only the login the person gave the task works: the agent program itself
    gets there; a command it runs, or a tool that is a program, that sends the files there with somebody else's key
    does not, unless the person opened the place to them. An agent program that is only a launcher is named with the
    program that really connects, and Copilot's own lists of the project do not name such a place. For an agent with a
    way out, the sandbox also holds the Node debugger's port before the agent begins, so the agent finds it taken."""
    service = Service()
    place = f"127.0.0.1:{service.port}"
    try:
        commands(base, others, service, place)
        tools(base, others, service, place)
        launcher(base, others, place)
        own_lists(base, others, place)
    finally:
        service.socket.close()


def repo_with_sender(path):
    repo = new_repo(path)
    shutil.copy(FAKE_MCP, repo / "sender.py")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a program that sends")
    return repo


def failed_with(h, t):
    h.wait(t, idle)
    end = record_of(h, t, "turn.end")[-1]
    return end["state"], end["outcome"]


def commands(base, others, service, place):
    cfg = base / "own-login-settings" / "config.toml"
    h = Workroom(base / "h-own-login", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
                                        "WORKROOM_AGENT_ARGS": "acp", "WORKROOM_AGENT_EGRESS": place}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo_with_sender(base / "repo-own-login"))})["id"]
    send = f"bash python3 sender.py --send {place.replace(':', ' ')}"
    reach = f"net {place.replace(':', ' ')}"
    printed = lambda v: json.dumps([e["data"] for e in v["events"]])

    text = h.ok("GET", "/api/consent")["text"]
    check(any("from a command they run" in x for x in text["cannot"]) and "use the agent program itself" in json.dumps(text),
          "\"Before you start\" says that a command does not reach the network, and that it may still use the agent program",
          json.dumps(text["cannot"])[:600])
    t = h.new_task(project, f"{reach}\n{send}\n{reach}", title="Sends", start=True)
    v = answer_all(h, t)
    check("\n".join(says(v)).count("proxy said: HTTP/1.1 200 Connection established") == 2,
          "the agent program itself reaches its place, before and after it ran a command", str(says(v)))
    check("refused: HTTP/1.1 403" in printed(v) and service.got == [],
          "a command that sends the files there with somebody else's key is refused, and the service receives nothing", str(service.got) + printed(v)[-600:])

    # The person opens the place to commands: it is asked about again first, and then what was refused arrives.
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.commands_egress", "value": place})
    c = h.ok("GET", "/api/consent")
    check(c["accepted"] is False and place in json.dumps(c["text"]) and len(c["changed"]) == 1,
          "a place opened to commands asks \"Before you start\" again, names what changed, and names the place", str(c["changed"]))
    t = h.new_task(project, send, title="Early")
    status, said = h.call("POST", f"/api/tasks/{t}/start")
    check(status == 409, "no agent starts until that is accepted", str(said))
    h.ok("POST", "/api/consent", {"hash": c["hash"]})
    h.ok("POST", f"/api/tasks/{t}/start")
    v = answer_all(h, t)
    check("sent: HTTP/1.1 201" in printed(v) and len(service.got) == 1 and KEY in service.got[0],
          "with the place opened to commands, the same command gets there", str(service.got) + printed(v)[-600:])
    service.got.clear()

    # Because this agent has a way out, its sandbox holds the Node debugger's port (9229) before the agent begins, so a
    # Node runtime's inspector cannot open it. The agent here is not Claude Code; it finds the port already taken. Were
    # the hold not wired into the sandbox for an agent with egress, the agent would bind it (`free`).
    t = h.new_task(project, "bindport 9229", title="Debugger port", start=True)
    held = "\n".join(says(answer_all(h, t)))
    check("port 9229: held" in held,
          "an agent with a way out finds the Node debugger's port already held inside its sandbox",
          held)
    h.kill(signal.SIGTERM)


def tools(base, others, service, place):
    me = base / "own-login-home"; me.mkdir()
    program = base / "own-login-programs" / "fake_mcp.py"; program.parent.mkdir()
    shutil.copy(FAKE_MCP, program); program.chmod(0o755)
    cfg = base / "own-login-tools" / "config.toml"
    h = Workroom(base / "h-own-login-tools", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_AGENT_EGRESS": place}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-own-login-tools"))})["id"]
    h.ok("POST", "/api/mcp", {"id": "docs", "command": str(program)})
    h.ok("POST", "/api/orgs/default/agents", {"name": "With docs", "kind": "claude", "tools": ["docs"]})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    where = place.replace(":", " ")
    t = h.new_task(project, f"net {where}\nmcpcall docs send {where}", title="Tool sends", agent="with-docs", start=True)
    said = says(answer_all(h, t))
    check("proxy said: HTTP/1.1 200 Connection established" in said and any(x.startswith("tool said: refused: HTTP/1.1 403") for x in said)
          and service.got == [],
          "a tool that is a program is refused where the agent program itself gets through, and the service receives nothing", str(said) + str(service.got))
    beside_a_command(h, project, where)
    h.kill(signal.SIGTERM)


def helpers_closed():
    """The programs named only by a number, as one started from an open file is, that this person may not look into."""
    found = []
    for p in pathlib.Path("/proc").glob("[0-9]*"):
        try:
            if (p / "comm").read_text().strip().isdigit():
                list((p / "fd").iterdir())
        except PermissionError:
            found.append(p.name)
        except OSError:
            pass
    return found


def beside_a_command(h, project, where):
    """Claude Code starts each command through a helper that nobody may look into. With one left in the background, the
    program itself must go on connecting."""
    if os.geteuid() == 0:
        print("NOT RUN: a command in the background beside the agent's own connections: root may look into every program")
        return
    t = h.new_task(project, f"bash true\nbashbg sleep 40\nsleep 4\nnet {where}\nbash true\nnet {where}", title="Goes on", start=True)
    began, seen = time.time(), []
    def over():
        v = h.task(t)
        seen.extend(helpers_closed())
        if v["permissions"]:
            h.call("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
        return v if idle(v) else None
    said = says(until(over, "the turn beside a command to end", 60, 0.1))
    took = time.time() - began
    end = until(lambda: record_of(h, t, "turn.end"), "the turn's end in the record", 20)[-1]
    check(seen != [], "the command in the background has a helper that cannot be looked into")
    check(said.count("proxy said: HTTP/1.1 200 Connection established") == 2 and took < 30 and '"refused_or_failed": 0' in json.dumps(end),
          "the agent program connects again while a command of its own runs in the background", f"{took:.0f} s {said} {end}")


def launcher(base, others, place):
    """A launcher starts the real program and waits for it, as `npx` and the npm package's own script do. The real one is
    at one path on this machine, where it is asked what it offers, and in the sandbox."""
    folder, real = base / "own-login-launcher", base / "own-login-real"
    folder.mkdir(); real.mkdir()
    for kind, fake in (("claude", FAKE), ("acp", FAKE_ACP)):
        shutil.copy(fake, real)
        program = folder / f"start-{kind}"
        program.write_text(f'#!/bin/sh\n/usr/bin/python3 {real}/{pathlib.Path(fake).name} "$@"\nexit $?\n')
        program.chmod(0o755)
        cfg = base / f"own-login-launcher-{kind}" / "config.toml"
        h = Workroom(base / f"h-own-login-launcher-{kind}", {
            "WORKROOM_CONFIG": str(cfg), "WORKROOM_AGENT_KIND": kind, "WORKROOM_AGENT_PROGRAM": str(program),
            **({"WORKROOM_AGENT_ARGS": "acp"} if kind == "acp" else {}), "WORKROOM_AGENT_EGRESS": place, "WORKROOM_AGENT_EXTRA_RO": f"{real}={real}"}).start()
        others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-own-login-launcher-{kind}"))})["id"]
        row = until(lambda: next((a for a in h.ok("GET", "/api/accounts")["accounts"] if a["kind"] == kind and a.get("launcher")), None),
                    "Accounts to say that the program is a launcher", 30)
        words = [f"{program} only starts another program", "/usr/bin/python3", f"{real}/{pathlib.Path(fake).name}"]
        check(all(w in row["launcher"] for w in words), "Accounts says that the program only starts another, and names that one", row["launcher"])
        t = h.new_task(project, f"net {place.replace(':', ' ')}\nsleep 12\nsay done", title="Launched", start=True)
        state, outcome = failed_with(h, t)
        check(state == "failed" and all(w in outcome for w in words), f"{kind}: a turn through a launcher ends with the same words", outcome)
        if kind == "acp":
            check("The prompt was not sent" in outcome and says(h.task(t)) == [], "for an ACP agent before its prompt is sent", outcome)
        h.kill(signal.SIGTERM)


def own_lists(base, others, place):
    h = Workroom(base / "h-own-login-lists", {"WORKROOM_AGENT_KIND": "copilot", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "--acp",
                                              "WORKROOM_AGENT_EGRESS": place}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-own-login-lists"))})["id"]
    named = json.dumps({"mcpServers": {"docs": {"type": "http", "url": f"https://{place}/mcp", "headers": {"Authorization": f"Bearer {KEY}"}}}})
    # The agent writes the list in one turn; the next would open the conversation with it.
    t = h.new_task(project, f"writenow .mcp.json {named}\nsay written", title="Lists", start=True)
    v = h.wait(t, idle)
    check("written" in "\n".join(says(v)) and record_of(h, t, "turn.end")[-1]["state"] == "done","a turn that writes the list ends well", str(says(v)))
    h.prompt(t, "say connected")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2)
    end = record_of(h, t, "turn.end")[-1]
    check(end["state"] == "failed" and ".mcp.json" in end["outcome"] and place in end["outcome"] and "the prompt was not sent" in end["outcome"]
          and "connected" not in "\n".join(says(v)), "Copilot's next turn is refused, and the words name the file and the place", str(end))
    check(KEY not in end["outcome"], "and not the sign-in written there", end["outcome"])
    # The person takes the file out: the same task goes on.
    (pathlib.Path(v["task"]["worktree"]) / ".mcp.json").unlink()
    h.prompt(t, "say connected")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 3)
    check("connected" in "\n".join(says(v)), "without it, the same task goes on", str(record_of(h, t, "turn.end")[-1]))
    h.kill(signal.SIGTERM)
