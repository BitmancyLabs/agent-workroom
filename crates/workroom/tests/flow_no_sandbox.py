"""The flow check's `no_sandbox` part, in Workrooms of its own: `flow.py WORKROOM --only no_sandbox` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import answer_all, check, FAKE_ACP, git, idle, ModelServer, new_repo, record_of, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# fits: crates/fence/src/none.rs crates/fence/src/pause.rs crates/settings/src/sandbox_off.rs crates/workroom/src/engine/how_runs.rs crates/workroom/src/engine/session.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn/spawn.rs crates/agent/src/mcp.rs crates/workroom/src/tools_bridge.rs
# needs the network: an account with a key is started, and Workroom sends no key with no list of authorities to check a server by
# seconds: 20
def no_sandbox(base, others):
    """An agent with no sandbox, where the person chose that: it runs as the person, with their files and network in
    reach, still in a copy of the project whose changes are brought back and committed, with every tool of Workroom's
    and the same questions before it writes or runs something. Only what a person started runs so where the computer
    says `attended`: work that another agent's message starts is in the sandbox, and says why. An organization that
    requires the sandbox ends what runs without one. The person chooses it in two places, this computer's switch and the
    project's own word, and reads "Before you start" again first."""
    cfg = base / "open-settings" / "config.toml"
    bin_dir, me = base / "open-bin", base / "open-home"
    for folder in (cfg.parent, bin_dir, me / ".claude"):
        folder.mkdir(parents=True)
    sign_in = me / ".claude" / ".credentials.json"
    sign_in.write_text("not a real sign-in\n")
    outside = base / "open-outside.txt"
    outside.write_text("a file of the person's\n")
    h = Workroom(base / "h-open", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_AGENT_LOGIN_FILE": str(sign_in), "HOME": str(me)}).start(); others.append(h)
    repo = new_repo(base / "repo-open")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "grep -q open made.txt"})
    notes_of = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note"]
    ready = lambda v: [n for n in notes_of(v) if n.get("text", "").startswith(("Sandbox ready", "No sandbox"))]

    def turn(t, text):
        before = len(says(h.task(t)))
        h.prompt(t, text)
        return says(answer_all(h, t))[before:]

    # The project's own word alone turns nothing off, asks nothing again, and says why it is not used.
    row = lambda v, key="agent.sandbox": next(r for r in v["settings"] if r["key"] == key)
    level = lambda v: next(r for r in v["levels"]["rows"] if r["key"] == "agent.sandbox")
    own = h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.sandbox", "value": "off"})
    check(row(own)["value"] == "off" and level(own)["in_use"] == "on" and level(own)["held"] and "this computer does not let" in level(own)["not_as_set"]
          and own["consent_needed"] is False, "a project's word alone turns no sandbox off, and its settings say why", json.dumps(level(own)))
    kept = h.new_task(project, f"bash cat {outside}", title="Kept in", start=True)
    v = answer_all(h, kept)
    check(ready(v)[0]["text"].startswith("Sandbox ready") and v["no_sandbox"] is False and "a file of the person's" not in json.dumps(v["events"]),
          "its agents stay in the sandbox", json.dumps(ready(v))[:600])
    # With the computer's switch it is: "Before you start" is asked again, says what is given up, and nothing starts before.
    on = h.ok("POST", "/api/settings", {"key": "sandbox.off", "value": "attended"})
    asked = h.ok("GET", "/api/consent")
    said = " ".join(asked["text"].get("no_sandbox", []))
    check(on["consent_needed"] is True and asked["accepted"] is False and asked["changed"] == ["what runs with no sandbox"]
          and "repo-open" in said and "delete whatever you can" in said, "with this computer's switch, \"Before you start\" is asked again and says what is given up", json.dumps(asked)[:900])
    t = h.ok("POST", "/api/tasks", {"project_id": project, "title": "Too soon", "prompt": "say hi"})["id"]
    status, why = h.call("POST", f"/api/tasks/{t}/start", {})
    check(status >= 400 and "Before you start" in json.dumps(why), "no agent starts before that is accepted", f"{status} {why}")
    h.ok("POST", "/api/consent", {"hash": asked["hash"]})
    check(h.ok("GET", "/api/state")["agent"]["some_open"] is True and h.task(t)["no_sandbox"] is True, "accepted, the page is told which work has no sandbox")
    levels = h.ok("GET", f"/api/tasks/{t}/levels")
    check(levels["task"]["no_sandbox"] is True and next(r for r in levels["rows"] if r["key"] == "agent.sandbox")["from"] == "project", "and the task says that its project chose it")

    # What the person started runs with none, and says so in the conversation and the record.
    t = h.new_task(project, f"write made.txt by an open agent\nbash cat {outside}\nenv CLAUDE_SECURESTORAGE_CONFIG_DIR\nenv HTTPS_PROXY\n"
                            "env NO_PROXY\nargv\nmcp\nwr list", title="Open", start=True)
    v = h.wait(t, lambda v: v["permissions"])
    wt = pathlib.Path(v["task"]["worktree"])
    check(v["permissions"][0]["tool"] == "Write" and not (wt / "made.txt").exists(), "with no sandbox a change is still asked about first", json.dumps(v["permissions"])[:300])
    v = answer_all(h, t)
    said = says(v)
    got = json.dumps([e["data"] for e in v["events"] if e["kind"] in ("result", "tool_result")])
    check((wt / "made.txt").read_text() == "by an open agent\n" and git(repo, "show", f"{v['task']['branch']}:made.txt").strip() == "by an open agent",
          "its work comes back and is committed as any agent's", str(said)[-600:])
    # A side question may only read, which nothing holds here: the task says so, and none is begun.
    aside = h.ok("GET", f"/api/tasks/{t}/sides")
    status, refused = h.call("POST", f"/api/tasks/{t}/sides", {"text": "say aside"})
    check("without a sandbox" in (aside["why_not"] or "") and status >= 400 and "without a sandbox" in json.dumps(refused)
          and h.ok("GET", f"/api/tasks/{t}/sides")["sides"] == [], "no side question is asked where no sandbox would hold it to reading", f"{aside} {status} {refused}"[:600])
    check("a file of the person's" in json.dumps(v["events"]), "it reads a file outside its working folder", got[-600:])
    check(f"CLAUDE_SECURESTORAGE_CONFIG_DIR={sign_in.parent}" in said and sign_in.read_text() == "not a real sign-in\n",
          "Claude Code is told where the person's own sign-in is kept", str(said)[-600:])
    check("HTTPS_PROXY is not set" in said and "NO_PROXY is not set" in said, "it connects by itself: no way out of Workroom's is named to it", str(said)[-600:])
    words = ready(v)
    check(len(words) == 1 and words[0]["text"].startswith("No sandbox, as you chose") and any("runs as you" in l for l in words[0]["lines"])
          and not any("this sandbox" in l or "read-only at" in l for l in words[0]["lines"]),
          "the conversation says that there is no sandbox, and claims nothing one would hold", json.dumps(words)[:1500])
    sandbox = record_of(h, t, "session.sandbox")[-1]
    check(sandbox["backend"] == "not fenced" and "not held" in sandbox["network"] and "not held" in sandbox["commands_network"], "so does the record", json.dumps(sandbox)[:600])
    args = next(x for x in said if x.startswith("args: "))
    settings = h.home / "open" / f"s{v['sessions'][0]['id']}" / "settings.json"
    check(f"--settings {settings}" in args and "No sandbox holds you" in args and "/opt/workroom" not in args and "/etc/claude-code" not in args,
          "the agent is told that nothing holds it, and is given no place that only a sandbox has", args[:1500])
    tools = next(x for x in said if x.startswith("mcp servers: "))
    check(f"workroom (stdio {h.home}/open/" in tools and any("list_peers" in x and "run_check" in x for x in said),
          "Workroom's tools are given to it as a program, and answer", str(said)[-900:])

    # The same conversation goes on, in the same session.
    said = turn(t, "say again\nwr run_check {}\nwr list_peers {}")
    v = h.task(t)
    check("turn 2" in " ".join(said) and len(ready(v)) == 1, "the next turn goes on with the conversation, in the session that is there", str(said))
    check(any(x.startswith("workroom said: ") and "passed" in x for x in said) and any('"peers"' in x for x in said), "its tools for the check and for messages work", str(said)[-900:])

    # A shared folder is found where it is.
    notes = base / "open-notes"; notes.mkdir(); (notes / "plan.txt").write_text("the plan in the notes\n")
    took = h.ok("POST", "/api/shares", {"task_id": t, "folder": str(notes), "for": "task"})
    h.wait(t, idle)
    said = turn(t, f"cat {took['at']}/plan.txt\nargv")
    check(any("the plan in the notes" in x for x in said) and f"--add-dir {settings.parent}/ref {notes}" in " ".join(said), "a folder shared with it is named where it finds it", str(said)[-900:])

    # What it leaves running, in a session of its own, ends with its turn, and after a stop.
    running = lambda of: [p.name for p in pathlib.Path("/proc").iterdir() if p.name.isdigit() and of in read(p / "cmdline")]
    turn(t, "ticker left.txt\nsleep 1")
    check(list(h.home.rglob("left.txt")) and running(b"/left.txt'; sleep") == [], "nothing an agent left running goes on after its turn", str(running(b"/left.txt'; sleep")))
    h.prompt(t, "ticker ticks.txt\nsleep 30")
    ticks = lambda: list(h.home.rglob("ticks.txt"))
    until(lambda: ticks() and ticks()[0].stat().st_size > 0, "the ticker's file")
    ticking = f">> '{ticks()[0]}'".encode()
    h.ok("POST", f"/api/tasks/{t}/stop")
    h.wait(t, idle)
    left = running(ticking)
    check(left == [], "a stop ends every process below the agent's program, one in a session of its own too", str(left))

    # Work that another agent's message starts is in the sandbox, and says why.
    other = h.new_task(project, "say here", title="Asked", start=True)
    h.wait(other, idle)
    turn(t, f'wr send_message {{"to": {other}, "text": "bash cat {outside}", "needs_reply": true}}')
    v = h.wait(other, lambda v: len(v["turns"]) == 2 and (idle(v) or v["permissions"]))
    v = answer_all(h, other)
    last = ready(v)[-1]
    check([r["text"].split()[0] for r in ready(v)][:2] == ["No", "Sandbox"] and any("sandbox: on: " in l and "began by itself" in l for l in last["lines"]),
          "what another agent's message starts runs in the sandbox where only the person's own may go without", json.dumps(ready(v))[:900])
    check("a file of the person's" not in json.dumps(v["events"]), "and there it does not read the person's file")

    # What an account's model server asks for is out of the agent's reach only in the sandbox: it runs there always.
    server = ModelServer()
    try:
        server.password = "not-a-real-word"
        h.ok("POST", "/api/accounts", {"id": "mine", "kind": "claude", "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen",
                                       "wants_password": True, "offer": True})
        h.ok("POST", "/api/accounts/mine/key", {"key": server.password})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        v = h.wait(h.new_task(project, "model hello", title="On my own server", kind="mine", start=True), lambda v: idle(v) and v["turns"])
        check(ready(v)[-1]["text"].startswith("Sandbox ready") and any("uses an API key or a password" in l for l in ready(v)[-1]["lines"])
              and "model said: pong from stand-in-qwen" in says(v),
              "an agent on an account with a password runs in the sandbox all the same, and says why", json.dumps(ready(v)[-1])[:600])
    finally:
        server.close()

    # An organization that requires the sandbox holds for the whole computer, at once.
    h.prompt(t, "sleep 60")
    h.wait(t, lambda v: v["turns"][-1]["state"] == "running")
    folder = cfg.parent / "orgs" / "clinic"
    folder.mkdir(parents=True)
    (folder / "org.md").write_text("---\nschema_version: 1\nname: Clinic\nsandbox.off: never\n---\n")
    v = h.wait(t, idle)
    outcome = v["turns"][-1]["outcome"]
    check("an organization on this computer requires it" in outcome and "Clinic" not in json.dumps(v["events"]) and "Its work so far is kept" in outcome,
          "a turn with no sandbox ends as soon as an organization requires one, and says so without naming it", outcome)
    said = turn(t, f"say back\nbash cat {outside}")
    v = h.task(t)
    check(ready(v)[-1]["text"].startswith("Sandbox ready") and any("requires it" in l for l in ready(v)[-1]["lines"]) and any("back" in x for x in said),
          "its next turn goes on in the sandbox", json.dumps(ready(v)[-1])[:600])
    now = h.ok("GET", f"/api/projects/{project}/settings")
    check(level(now)["in_use"] == "on" and "an organization on this computer requires it" in level(now)["not_as_set"] and "Clinic" not in json.dumps(level(now)),
          "the project's settings say that an organization requires it, not which", json.dumps(level(now)))
    check(not settings.parent.exists(), "and nothing that the agent could change before is gone on with")
    h.proc.terminate(); h.proc.wait(timeout=30)

    # An agent of another kind, on a computer where also what began by itself may run so.
    token = base / "open-agy-sign-in"
    token.write_text("not a real sign-in\n")
    rel = ".gemini/antigravity-cli/antigravity-oauth-token"
    a = Workroom(base / "h-open-acp", {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": f"acp --sign-in {rel}",
                                       "WORKROOM_AGENT_LOGIN_FILE": str(token), "WORKROOM_CONFIG": str(base / "open-acp-settings" / "config.toml"),
                                       "WORKROOM_SANDBOX_OFF": "always", "WORKROOM_AGENT_SANDBOX": "off"}).start(); others.append(a)
    project = a.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-open-acp"))})["id"]
    a.ok("POST", f"/api/projects/{project}/check-command", {"command": "echo 3 passed"})
    t = a.new_task(project, f"writenow b.txt hi\nsignin\nmcp\nwr list_peers {{}}\nbash cat {outside}\nbash run-check", title="Open too", start=True)
    v = answer_all(a, t)
    said, out = "\n".join(says(v)), json.dumps(v["events"])
    sid = v["sessions"][0]["id"]
    check((pathlib.Path(v["task"]["worktree"]) / "b.txt").read_text() == "hi\n" and "a file of the person's" in out and "3 passed" in out,
          "an agent of another kind runs so too, and its command `run-check` runs the project's check", out[-1500:])
    check(f"{a.home}/open/s{sid}/bin/workroom-tools" in said and '"peers"' in said, "it is given Workroom's tools as a program", said[-900:])
    check("no sign-in at" in said and token.read_text() == "not a real sign-in\n" and list((a.home / "sign-in" / f"s{sid}").iterdir()) == [],
          "its sign-in is there until its conversation is open, and is taken out before the prompt", said[-900:])
    # The words of a no to a command it gave `run_check` come with the call's answer, and not once more as a message.
    a.prompt(t, 'wr run_check {"command": "touch made-by-run-check"}')
    a.wait(t, lambda v: v["permissions"])
    v = answer_all(a, t, "deny", message="use the quick one")
    check(sum("use the quick one" in s for s in says(v)) == 1 and len(v["turns"]) == 2 and "I said no" not in json.dumps(v),
          "the words of a no to its command in run_check reach it once", json.dumps([says(v)[-3:], len(v["turns"])])[:900])
    other = a.new_task(project, "say here", title="Asked too", start=True)
    answer_all(a, other)
    a.prompt(t, f'wr send_message {{"to": {other}, "text": "say woken", "needs_reply": true}}')
    v = a.wait(other, lambda v: idle(v) and len(v["turns"]) == 2)
    check(all(r["text"].startswith("No sandbox") for r in ready(v)), "where the computer says `always`, so does what another agent's message starts", json.dumps(ready(v))[:600])


    # A task's setup, its check and the commands of its agent run as its agent does.
    c = Workroom(base / "h-open-checks", {"WORKROOM_CONFIG": str(base / "open-checks-settings" / "config.toml"),
                                          "WORKROOM_SANDBOX_OFF": "attended", "WORKROOM_AGENT_SANDBOX": "off"}).start(); others.append(c)
    project = c.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-open-checks"))})["id"]
    c.ok("POST", f"/api/projects/{project}/setup", {"command": f"cp {outside} from-setup.txt"})
    # It leaves a program running that holds its output open, as a test that starts a server may.
    c.ok("POST", f"/api/projects/{project}/check-command", {"command": f"cat {outside} && setsid -f sleep 77.7 && echo 1 passed", "fix_rounds": 0})
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    t = c.new_task(project, f'writenow d.txt one\ncat from-setup.txt\nwr run_check {{"command": "cat {outside}"}}', title="Checked", start=True)
    # It is a command of the agent's own, asked about as its others are: this one reads a file outside its folder.
    answer_all(c, t)
    v = c.wait(t, lambda v: idle(v) and checks(v))
    ran = checks(v)[-1]
    check(ran["state"] == "passed" and "a file of the person's" in ran["output"] and ran["no_sandbox"] is True and ran["duration_ms"] < 20000,
          "its check runs with no sandbox, says so, and is not held up by what it left running", json.dumps(ran)[:600])
    check(running(b"sleep\x0077.7") == [], "which is ended with it", str(running(b"sleep\x0077.7")))
    said = says(v)
    check(any(x.startswith("cat from-setup.txt: a file of the person's") for x in said) and any(x.startswith("workroom said: ") and "a file of the person's" in x for x in said),
          "so do the project's setup and what the agent runs with run_check", str(said)[-900:])
    check(record_of(c, t, "check.tried")[-1]["no_sandbox"] is True and record_of(c, t, "check.run")[-1]["no_sandbox"] is True, "the record says so of each")
    # A command of the agent's own that does more than read is asked about there, as its other commands are.
    c.prompt(t, 'wr run_check {"command": "touch made-by-run-check; echo ran it"}')
    v = c.wait(t, lambda v: v["permissions"])
    card, tried = v["permissions"][0], len(record_of(c, t, "check.tried"))
    v = answer_all(c, t, "deny")
    check("touch made-by-run-check" in json.dumps(card) and len(record_of(c, t, "check.tried")) == tried and any("Nothing was run" in x for x in says(v)),
          "with no sandbox the person is asked about a command of the agent's own in run_check", json.dumps([card, says(v)[-3:]])[:900])
    c.prompt(t, 'wr run_check {"command": "touch made-by-run-check; echo ran it"}')
    c.wait(t, lambda v: v["permissions"])
    v = answer_all(c, t)
    check(any("ran it" in x for x in says(v)) and record_of(c, t, "check.tried")[-1]["no_sandbox"] is True, "and allowed, it runs", json.dumps(says(v)[-3:])[:900])
    # A workflow's command too.
    c.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looks", "look",
        step_yaml("look", "Look", "active", on={"enter": ['run_command: { run: ["cat", "%s"], timeout: 30 }' % outside]}, outcomes={"ok": "good", "failed": "bad"}),
        step_yaml("good", "Good", "done"), step_yaml("bad", "Bad", "stopped"))})
    w = c.new_task(project, "say hi", title="Looks", workflow="looks")
    v = c.wait(w, lambda v: v["task"]["step"] in ("good", "bad"))
    check(v["task"]["step"] == "good" and c.acted(w, "run_command")[-1]["detail"]["no_sandbox"] is True, "a workflow's command runs so where a person made its task",
          json.dumps(c.acted(w, "run_command"))[:600])
    # One that runs when an organization comes to require the sandbox is ended, and the next is in it.
    c.ok("POST", f"/api/projects/{project}/check-command", {"command": f"cat {outside} && sleep 60", "fix_rounds": 0})
    c.ok("POST", f"/api/tasks/{t}/check")
    c.wait(t, lambda v: (v["check"] or {}).get("state") == "running")
    folder = base / "open-checks-settings" / "orgs" / "clinic"
    folder.mkdir(parents=True)
    before = len(checks(c.task(t)))
    (folder / "org.md").write_text("---\nschema_version: 1\nname: Clinic\nsandbox.off: never\n---\n")
    v = c.wait(t, lambda v: len(checks(v)) > before)
    check(checks(v)[-1]["state"] == "error" and "an organization on this computer requires it" in checks(v)[-1]["why"], "a check is ended when an organization requires the sandbox", json.dumps(checks(v)[-1])[:500])
    c.ok("POST", f"/api/tasks/{t}/check")
    v = c.wait(t, lambda v: len(checks(v)) > before + 1)
    check(checks(v)[-1]["state"] == "failed" and checks(v)[-1]["no_sandbox"] is False, "and the next one runs in the sandbox, where the person's file is not there", json.dumps(checks(v)[-1])[:500])
    no_sandbox_can_be_made(base, others, outside)


def no_sandbox_can_be_made(base, others, outside):
    """A computer with no bubblewrap (no_bubblewrap.py), where the person turned the sandbox off. What the choice covers
    runs. What it does not cover is refused when it starts, and never runs without a sandbox instead: an account whose API
    key is behind the sandbox, a project that keeps it, and work that began by itself."""
    warned = base / "open-none-said.txt"
    n = Workroom(base / "h-open-none", {"WORKROOM_CONFIG": str(base / "open-none-settings" / "config.toml"), "WORKROOM_SANDBOX_OFF": "attended",
                                        "WORKROOM_AGENT_SANDBOX": "off", "FEW_NAMESPACES_OF": WORKROOM, "NO_BUBBLEWRAP_SAYS": str(warned)})
    n.program = pathlib.Path(__file__).resolve().parent / "no_bubblewrap.py"
    n.start(); others.append(n)
    check("Whatever still needs one does not start" in warned.read_text(), "a computer that can make no sandbox starts where some work needs none, and warns", warned.read_text()[-900:])
    n.ok("POST", "/api/accounts", {"id": "keyed", "kind": "claude", "base_url": "https://127.0.0.1:9", "key_header": "x-api-key", "model": "stand-in"})
    n.ok("POST", "/api/accounts/keyed/key", {"key": "kk-" + "0123456789abcdef" * 2 + "-Zz9z"})
    n.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "claude,keyed"})
    project = n.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-open-none"))})["id"]
    fenced = n.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-open-fenced"))})["id"]
    n.ok("POST", f"/api/projects/{fenced}/settings", {"key": "agent.sandbox", "value": "on"})
    n.ok("POST", "/api/consent", {"hash": n.ok("GET", "/api/consent")["hash"]})
    here = base / "open-none-ran"
    here.mkdir()
    ran = lambda name: f"bash cat {outside} > {here / name}"

    t = n.new_task(project, ran("open"), title="Open here", start=True)
    v = answer_all(n, t)
    check((here / "open").read_text() == "a file of the person's\n", "the work it was turned off for runs", json.dumps(v["events"])[-900:])

    def refused(name, title, project, **more):
        t = n.new_task(project, ran(name), title=title, **more)
        status, why = n.call("POST", f"/api/tasks/{t}/start")
        v = n.wait(t, lambda v: "the start failed" in (v["task"]["note"] or "") or says(v))
        said = json.dumps(why) + str(v["task"]["note"]) + json.dumps(v["events"])
        check(not (here / name).exists() and says(v) == [] and "No sandbox, as you chose" not in said and "/usr/bin/bwrap" in said and "cannot be run" in said,
              f"{title} is refused there, with the reason, and does not run without a sandbox instead", f"{status} {said}"[-900:])

    refused("keyed", "work of an account with an API key", project, kind="keyed")
    refused("fenced", "work of a project that keeps the sandbox", fenced)
    # Another agent's message starts it: that is not the person, who is there for what they start.
    other = n.new_task(project, "say here", title="Woken", start=True)
    answer_all(n, other)
    n.prompt(t, f'wr send_message {{"to": {other}, "text": "{ran("woken")}", "needs_reply": true}}')
    told = "\n".join(says(answer_all(n, t)))
    v = n.task(other)
    check(not (here / "woken").exists() and len(v["turns"]) == 1 and "could not be started" in told and "cannot be run" in told and "your message waits" in told,
          "so is what another agent's message starts, and its sender is told", told[-900:])


def read(path):
    try:
        return path.read_bytes()
    except OSError:
        return b""
