"""The flow check's parts about the line that turns wait in for room, each in a Workroom of its own: `flow.py WORKROOM --only
turn_line` runs the first alone. What the parts share is in flowlib.py."""
import http.client, json, pathlib, signal, threading, time
from flowlib import answer_all, check, GATE, git, idle, new_repo, open_gate, at_gate, says, step_yaml, until, workflow_yaml, Workroom

GB = 1024 * 1024  # in the kB of /proc/meminfo
# How long a turn that has just started keeps the next one waiting when memory is limited, in milliseconds: 15 seconds
# for a person.
SETTLE = "500"


# fits: crates/workroom/src/engine/turn_line.rs
# seconds: 14
def little_memory(base, others):
    """Less memory is free than must be, and stays so, as when other programs hold it: one turn alone starts, the next
    waits, and after ten minutes (each a fifth of a second here) its task says once what holds it."""
    try:
        cfg, clock, memory = base / "tm-config.toml", base / "tm-clock", base / "tm-meminfo"
        clock.write_text("0")
        memory.write_text(f"MemTotal: {64 * GB} kB\nMemAvailable: {5 * GB} kB\n")
        cfg.write_text('[machine]\nfree_memory = "8"\n')
        h = Workroom(base / "h-tm", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MINUTE_SECS": "0.2",
                                     "WORKROOM_TEST_MEMINFO_FILE": str(memory), "WORKROOM_TEST_SETTLE_MS": SETTLE}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tm"))})["id"]
        line = lambda t: h.task(t)["task"]["line"]
        running = lambda v: v["task"]["state"] == "working"
        said = lambda t: [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and "It has waited for memory" in e["data"].get("text", "")]
        a, b, c = (h.new_task(project, p, title=p) for p in ("sleep 100", "sleep 101", "say c-ran"))

        for t in (a, b, c):
            h.ok("POST", f"/api/tasks/{t}/start")
        h.wait(a, running)
        l = line(b)
        check(l and l["for"] == "memory" and "this computer reports 5.0 GB as free" in l["why"] and line(c)["ahead"] == 1 and not h.task(b)["turns"],
              "too little memory and nothing running: one starts, and the second waits", json.dumps(l))
        until(lambda: said(b), "the task to say what holds it", 40)
        time.sleep(3)
        note = said(b)[0]
        check(len(said(b)) == 1 and not said(c) and "error" not in note and "warn" not in note
              and all(w in note["text"] for w in ("more than 10 minutes", "8 GB must be free", "reports 5.0 GB as free", "other programs on this computer", "Memory that must stay free")),
              "after ten minutes the first in line says once, and not as an error, what holds it", json.dumps([said(b), said(c)]))
        check(running(h.task(a)) and not h.task(b)["turns"], "too little memory and one running: none starts, however long it waits")

        # A restart in the middle: the cut turn goes on alone, the line stands, and nothing is said a second time.
        h.kill(signal.SIGTERM)
        h.start()
        h.wait(a, running)
        time.sleep(3)  # past SETTLE and more looks at the line: give a start that must NOT come the time to show
        check(running(h.task(a)) and [(line(t) or {}).get("ahead") for t in (b, c)] == [0, 1] and len(said(b)) == 1,
              "after a restart the cut turn has its place, the rest wait, and it is not said again", str([line(b), line(c), len(said(b))]))

        # The one that ran ends, and the memory is as short as before.
        h.ok("POST", f"/api/tasks/{a}/stop")
        h.wait(b, running)
        check(line(c)["for"] == "memory" and not h.task(c)["turns"], "once none runs the next starts, with no memory come free, and the last waits on")

        # A limit by number that is reached holds the next as ever, and is what the task names.
        cfg.write_text('[machine]\nturns = "1"\nfree_memory = "8"\n')
        l = line(c)
        check(l["for"] == "turns" and l["why"] == "this machine runs 1 turn at once", "a limit by number that is reached holds the next one", json.dumps(l))
        h.ok("POST", f"/api/tasks/{b}/stop")
        h.wait(c, lambda v: idle(v) and "c-ran" in says(v))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of the line with little memory could not run to their end", f"{type(e).__name__}: {str(e)[:600]}")


class Bench:
    """A Workroom whose limits and free memory a part sets, a project, and two tasks of it at rest, `a` and `b`."""
    def __init__(self, base, others, name):
        self.cfg = base / f"{name}-settings" / "config.toml"
        (self.cfg.parent / "agents").mkdir(parents=True)
        (self.cfg.parent / "prompts").mkdir()
        (self.cfg.parent / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        (self.cfg.parent / "prompts" / "work.md").write_text("say worked\noutcome done\n")
        clock, self.memory = base / f"{name}-clock", base / f"{name}-meminfo"
        clock.write_text("0")  # the look that starts what has room is each second
        self.free(32)
        self.cfg.write_text("")
        self.h = h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(self.cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock),
                                                   "WORKROOM_TEST_MEMINFO_FILE": str(self.memory), "WORKROOM_TEST_SETTLE_MS": SETTLE}).start()
        others.append(h)
        self.repo = new_repo(base / f"repo-{name}-a")
        self.pa = h.ok("POST", "/api/projects", {"path": str(self.repo)})["id"]
        self.a, self.b = (h.new_task(self.pa, "say made", title=t, start=True) for t in ("A", "B"))
        for t in (self.a, self.b):
            h.wait(t, lambda v: idle(v) and v["turns"])

    def free(self, gb):
        new = self.memory.with_suffix(".new")
        new.write_text(f"MemTotal: {64 * GB} kB\nMemAvailable: {gb * GB} kB\n")
        new.replace(self.memory)

    def limits(self, agent="", **machine):
        self.cfg.write_text((f'[agent]\nturns_at_once = "{agent}"\n' if agent else "")
                            + "[machine]\n" + "".join(f'{k} = "{v}"\n' for k, v in machine.items()))

    def line(self, t):
        return self.h.task(t)["task"]["line"]

    def ahead(self, *tasks):
        return [(self.line(t) or {}).get("ahead") for t in tasks]

    def stop(self, t):
        self.h.ok("POST", f"/api/tasks/{t}/stop")

    def act(self, t, what):
        return self.h.call("POST", f"/api/tasks/{t}/line/{what}")


running = lambda v: v["task"]["state"] == "working"
said = lambda what: lambda v: idle(v) and what in says(v)


# seconds: 19
def turn_line(base, others):
    """Turns wait in line when the machine or an account is full, and start by themselves, oldest first. A wait is no
    error for whoever started the turn. It survives a restart at its place; a stop, a pause, a budget and Discard hold
    for it. The person lets one go first, starts one anyway, or takes it out. Talking never waits."""
    try:
        w = Bench(base, others, "tl")
        h, pa, a, b, free, limits, line, ahead, stop, act = w.h, w.pa, w.a, w.b, w.free, w.limits, w.line, w.ahead, w.stop, w.act
        pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tl-b"))})["id"]

        # Nothing set: two run at once and nobody waits.
        for t in (a, b):
            h.prompt(t, "sleep 60")
        check(all(running(h.wait(t, running)) for t in (a, b)) and not h.entries("turn.line"), "with no limit set turns run side by side and none waits")
        stop(b)
        h.wait(b, idle)

        # One place on the machine, taken by A. Everything else waits, in the order it came, and is told so as a success.
        limits(turns=1)
        h.prompt(b, "say b-ran")
        c = h.new_task(pa, "say c-ran", title="C")
        status, started = h.call("POST", f"/api/tasks/{c}/start")
        l = line(b)
        check(status == 200 and started["task"]["line"]["ahead"] == 1 and l["words"] == "Waiting for room: it is next" and l["why"] == "this machine runs 1 turn at once",
              "a start with no room is a success that says its place and what it waits for", json.dumps([status, started.get("error"), l]))
        check([q["text"] for q in h.task(b)["queued"]] == ["say b-ran"] and h.task(c)["task"]["state"] == "new",
              "a message that waits is in the task, where it can be changed")
        state = {t["id"]: t["line"] for t in h.ok("GET", "/api/state")["tasks"]}
        check(state[b]["ahead"] == 0 and state[c]["words"] == "Waiting for room: 1 ahead of it" and state[a] is None
              and h.ok("GET", f"/api/tasks/{c}/status")["standing"] == "in_line", "the list says it too", json.dumps(state))

        # A workflow's step waits like the rest, and so does what the coordinator starts, which project_status tells it.
        status, got = h.call("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("lined", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("work", "Working", "active", agent="builder", prompt="prompts/work.md",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"))})
        check(status == 200, "the workflow is made", json.dumps(got)[:300])
        f = h.new_task(pa, "Do the work.", title="Flow", workflow="lined")
        h.move(f, "work")
        until(lambda: line(f), "the workflow's step to wait in line")
        lead = h.ok("POST", f"/api/projects/{pb}/coordinator", {"on": True, "may": "make"})["task"]
        h.wait(lead, idle)
        h.prompt(lead, 'wr start_task {"title": "Led", "prompt": "say led-ran"}\nwr project_status {}')
        v = h.wait(lead, lambda v: idle(v) and len(v["turns"]) >= 2)
        words = " ".join(says(v))
        led = next(t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Led")
        check("Waiting for room: 3 ahead of it" in words and "no error" in words and words.count("Waiting for room") >= 2 and line(lead) is None,
              "the coordinator talks at once, and hears that its task waits as a success, in project_status too", words[-900:])
        chat = h.ok("POST", "/api/chats", {"prompt": "say chatted"})["id"]
        if h.task(chat)["task"]["state"] == "new":
            h.ok("POST", f"/api/tasks/{chat}/start")
        h.wait(chat, said("chatted"))
        check(running(h.task(a)), "a quick chat answers at once")
        check(ahead(b, c, f, led) == [0, 1, 2, 3], "all stand in one line, oldest first", str(ahead(b, c, f, led)))

        # A restart: A's cut turn has its place still, and the others theirs.
        h.kill(signal.SIGTERM)
        h.start()
        h.wait(a, running)
        check(ahead(b, c, f, led) == [0, 1, 2, 3] and h.task(f)["workflow"]["waiting"] is False, "a restart keeps the line, and the turn it cut goes on before it",
              str((ahead(b, c, f, led), h.task(f)["workflow"]["why"])))

        # First, out, stop, Discard and a pause.
        status, _ = act(led, "first")
        check(status == 200 and ahead(led, b, c, f) == [0, 1, 2, 3], "one can be let go first", str(ahead(led, b, c, f)))
        out = act(b, "out")[0]
        v = h.task(b)
        check(out == 200 and v["task"]["line"] is None and [q["text"] for q in v["queued"]] == ["say b-ran"] and act(b, "out")[0] == 409,
              "one taken out of the line waits no more, and its message is kept")
        stop(f)
        v = h.task(f)
        check(v["task"]["line"] is None and v["workflow"]["waiting"], "a stop takes a workflow's turn out of the line, and the item waits for the person", v["workflow"]["why"])
        gone = h.new_task(pa, "say never", title="Gone", start=True)
        h.ok("POST", f"/api/tasks/{gone}/discard")
        h.ok("POST", f"/api/projects/{pb}/pause", {})
        check(line(led)["for"] == "held" and "is paused" in line(led)["why"] and act(led, "now")[0] == 409, "a paused project's task keeps its place and does not start", json.dumps(line(led)))
        stop(a)
        h.wait(c, said("c-ran"))
        check(line(led) is not None and len(h.task(led)["turns"]) == 0 and len(h.task(gone)["turns"]) == 0 and says(h.task(b)).count("b-ran") == 0,
              "when the place comes free the next one that may start does, past the one that is held")
        h.ok("POST", f"/api/projects/{pb}/pause", {"paused": False})
        h.wait(led, said("led-ran"))
        check(True, "resumed, it starts by itself")

        # Two that race for the last place: one gets it, the other waits and goes after it.
        h.wait(a, idle)
        got = {}
        race = [threading.Thread(target=lambda t=t: got.update({t: h.call("POST", f"/api/tasks/{t}/prompt", {"text": "waitfor go\nsay raced"})})) for t in (a, c)]
        for t in race: t.start()
        for t in race: t.join()
        waits = [t for t in (a, c) if got[t][1]["task"]["line"]]
        check([got[t][0] for t in (a, c)] == [200, 200] and len(waits) == 1, "of two that race for the last place one gets it", str([got[t][0] for t in got]))
        for t in sorted((a, c), key=lambda t: t in waits):  # the one that got the place first
            h.wait(t, running)
            h.go(t)
            h.wait(t, said("raced"))
        spans = sorted((h.task(t)["turns"][-1]["started_ts"], h.task(t)["turns"][-1]["ended_ts"]) for t in (a, c))
        check(spans[0][1] <= spans[1][0], "and the other one after it", str(spans))

        # A budget is asked when its time comes; "start it now anyway" goes past the limits.
        h.prompt(a, "sleep 60"); h.wait(a, running)
        h.prompt(c, "say now-ran")
        check(act(c, "now")[0] == 200 and said("now-ran")(h.wait(c, said("now-ran"))) and running(h.task(a)), "one can start now, whatever runs")
        h.prompt(c, "say over")
        used = sum(len(h.task(t)["turns"]) for t in (a, b, c, f, lead, led, chat))
        h.ok("POST", "/api/budgets", {"id": "spent", "scope": "org:default", "measure": "turns", "limit": used, "period": "total"})
        stop(a)
        v = h.wait(c, lambda v: v["task"]["line"] is None)
        until(lambda: "the budget for the organization Default" in json.dumps(h.task(c)["events"][-6:]), "the refusal to be said")
        check("over" not in says(h.task(c)), "a budget used up meanwhile refuses it when its turn comes, and says so")
        h.ok("POST", "/api/budgets/spent/remove")

        # A message from another agent that would wake one: the sender hears that it waits as a success, and it is given.
        h.prompt(a, "wr send_message " + json.dumps({"to": b, "text": "Which colour?", "needs_reply": True}))
        answer_all(h, a)
        told = " ".join(says(h.task(a)))
        check(f"item {b} waits in line for room" in told and "That is no error" in told, "an agent whose message wakes one there is no room for is told that it waits", told[-500:])
        # The message kept when B was taken out of the line goes right after that turn, so B's last turn may be either.
        v = h.wait(b, lambda v: idle(v) and "b-ran" in says(v))
        given = [m["state"] for m in h.ok("GET", f"/api/tasks/{b}/messages")["messages"] if m["to_task"] == b]
        check(given == ["delivered"] and [t["by"] for t in v["turns"][-2:]] == ["workroom", "person"],
              "and the message is given when its turn comes, and the one kept in the task goes after it", str((given, [t["by"] for t in v["turns"]])))

        # An account's own limit, and a changed limit starts the next.
        limits(agent="claude=1")
        h.prompt(a, "sleep 60"); h.wait(a, running)
        h.prompt(b, "say b-late")
        check("takes 1 turn at once" in (line(b) or {}).get("why", ""), "an account's limit is named", json.dumps(line(b)))
        limits(agent="claude=2")
        h.wait(b, said("b-late"))
        check(running(h.task(a)), "a limit that is raised starts the next with no turn ending")
        stop(a)
        h.wait(a, idle)

        # Memory: short, it waits; free again, it starts, with no turn ending.
        limits(free_memory=8)
        free(20)
        h.prompt(a, "sleep 60"); h.wait(a, running)
        free(5)
        h.prompt(b, "say b-memory")
        check(line(b)["for"] == "memory" and "this computer reports 5.0 GB as free" in line(b)["why"], "with too little memory free it waits and says how much there is", json.dumps(line(b)))
        free(20)
        h.wait(b, said("b-memory"))
        check(running(h.task(a)), "it starts once the memory is free, with no turn ending")
        stop(a)
        h.wait(a, idle)

        ran = [x["detail"] for x in h.entries("turn.line")]
        check(len(ran) >= 6 and {"turn.line.first", "turn.line.now", "turn.line.out"} <= {x["action"] for x in h.entries(prefix="turn.line")},
              "the waits and what the person did are in the record")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of the line for room could not run to their end", f"{type(e).__name__}: {str(e)[:600]}")


# fits: crates/workroom/src/engine/turn_line.rs
# seconds: 12
def turn_line_under_way(base, others):
    """Three new tasks wait for room, and then a fourth's reader sends it back: its mend goes first once a place is free,
    after a restart too."""
    w = Bench(base, others, "tu")
    h, a = w.h, w.a
    (w.cfg.parent / "prompts" / "read.md").write_text("waitfor go\noutcome again\n")
    works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("mends", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("build", "Building", "active", agent="builder", prompt="prompts/work.md", on=works, outcomes={"done": "read"}),
        step_yaml("read", "Being read", "active", agent="builder", prompt="prompts/read.md", access="read", on=works, outcomes={"again": "build", "good": "end"}),
        step_yaml("end", "End", "done"))})
    d = h.new_task(w.pa, "Do the work.", title="Sent back", workflow="mends")
    h.move(d, "build")
    h.wait(d, lambda v: v["task"]["step"] == "read" and running(v) and len(v["turns"]) == 2)
    w.limits(turns=1)
    h.prompt(a, "sleep 300")
    h.wait(a, running)
    new = [h.new_task(w.pa, "say new-ran", title=f"New {n}", start=True) for n in range(3)]
    check(w.ahead(*new) == [0, 1, 2], "new tasks wait in the order they came", str(w.ahead(*new)))
    h.go(d)
    until(lambda: w.line(d), "the mend to stand in line")
    why = w.line(new[0])["why"]
    check(w.ahead(d, *new) == [0, 1, 2, 3] and why == "this machine runs 1 turn at once; work that is under way goes first",
          "a mend stands before the new tasks that came earlier, and they say why", json.dumps([w.ahead(d, *new), why]))
    h.kill(signal.SIGTERM)
    h.start()
    h.wait(a, running)
    check(w.ahead(d, *new) == [0, 1, 2, 3], "a restart gives the same order", str(w.ahead(d, *new)))
    w.stop(a)
    for t in new:
        h.wait(t, said("new-ran"))
    began = [h.task(d)["turns"][2]["id"], *(h.task(t)["turns"][0]["id"] for t in new)]
    check(began == sorted(began), "once the place is free the mend goes first, and the new tasks after it in their order", str(began))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/made.rs crates/workroom/src/engine/update_waits.rs
# seconds: 22
def turn_line_held(base, others):
    """What Workroom starts itself waits in line as well: the turn that combines clashing files, and the one that sees to
    files a command writes. While Workroom waits to restart, or that command runs, the line starts nothing."""
    try:
        w = Bench(base, others, "th")
        h, pa, a, b, repo, limits, line, ahead, stop, act = w.h, w.pa, w.a, w.b, w.repo, w.limits, w.line, w.ahead, w.stop, w.act

        # A check that runs until it is let go, for the restart below to wait for.
        pc = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-th-checked"))})["id"]
        h.ok("POST", f"/api/projects/{pc}/check-command", {"command": f"{GATE}; echo checked"})
        checked = h.new_task(pc, "writenow c.txt c\nsay wrote", title="Checked", mode="accept-edits", start=True)
        h.wait(checked, lambda v: idle(v) and v["turns"])

        # An update that has to combine clashing files waits like the rest, and its note says that it waits.
        e = h.new_task(pa, "onclash both.txt both-sides\nwritenow both.txt task-side", title="Clashes", start=True)
        h.wait(e, lambda v: idle(v) and v["turns"])
        (repo / "both.txt").write_text("main-side\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "main: both.txt")
        limits(turns=1)
        h.prompt(a, "sleep 60"); h.wait(a, running)
        v = h.ok("POST", f"/api/tasks/{e}/update")
        notes = lambda t: [x["data"]["text"] for x in h.task(t)["events"] if x["kind"] == "note" and x["data"].get("combine")]
        check(v["task"]["line"] and len(notes(e)) == 1 and "waits in line, and" in notes(e)[0] and "is combining" not in notes(e)[0],
              "the note of an update whose turn waits says that it waits", str(notes(e)))

        # While Workroom waits to restart the line starts nothing, though there is room; called off, it goes on. A
        # restart waits for a check that runs, not for a turn: so another project's check stands at a gate meanwhile.
        restart = lambda what="": h.ok("POST", f"/api/restart{what}")
        at_gate(h)
        h.prompt(b, "say b-called-off")
        turns = {t: len(h.task(t)["turns"]) for t in (b, e)}
        restart()
        limits(turns=9)
        kept = h.new_task(pa, "say kept-ran", title="Kept", start=True)
        time.sleep(3)  # the line is looked at each second
        l = line(b)
        check(all(len(h.task(t)["turns"]) == n and line(t) for t, n in turns.items()) and h.task(kept)["turns"] == [],
              "a restart that waits starts nothing of the line, whatever room there is")
        check(l["for"] == "restart" and l["why"] == "Workroom is restarting. This task goes on by itself afterwards." and act(b, "now")[0] == 409,
              "and the task says so", json.dumps(l))
        restart("/cancel")
        h.wait(b, said("b-called-off")); h.wait(kept, said("kept-ran"))
        v = h.wait(e, lambda v: idle(v) and len(v["turns"]) > turns[e])
        check(running(h.task(a)) and (pathlib.Path(v["task"]["worktree"]) / "both.txt").read_text() == "both-sides\n", "called off, all of it starts")

        # The same with a restart that is made: the line keeps its order, what was held stands behind it, and each runs once.
        limits(turns=1)
        h.prompt(b, "say b-once")
        run = h.ok("GET", "/api/restart")["run"]
        restart()
        held = h.new_task(pa, "say held-ran", title="Held", start=True)
        check(h.task(held)["task"]["starts_after_restart"] and line(held) is None, "a task started meanwhile is kept for after the restart")
        h.restart_now({"now": True})
        def again():
            try: return h.ok("GET", "/api/restart")["run"] != run
            except (OSError, http.client.HTTPException): return False  # not up yet, or it closed in the middle of an answer
        until(again, "Workroom to have started again", 60)
        h.wait(a, running)
        until(lambda: line(held), "the held task to stand in line")
        check(ahead(b, held) == [0, 1], "after the restart the cut turn goes on, and the line stands as it did, the held one behind it", str(ahead(b, held)))
        stop(a)
        h.wait(b, said("b-once")); h.wait(held, said("held-ran"))
        time.sleep(2)
        check(says(h.task(b)).count("b-once") == 1 and len(h.task(held)["turns"]) == 1 and line(b) is None and line(held) is None, "each starts once")
        open_gate(h)  # the check that the restart cut began again: it ends here
        h.wait(checked, lambda v: (v["check"] or {}).get("state") == "passed")

        # Files a command writes: once the agent has combined the rest, the command fails, and the turn that is to see to
        # it waits in line. The next Update runs the command again: when it works, that turn is not needed and goes.
        limits(turns=2)
        repo = new_repo(base / "repo-tl-made")
        (repo / "src").mkdir()
        for name in ("both.txt", "out.txt", "src/a.txt", "src/b.txt"):
            (repo / name).write_text("old\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "sources")
        pm = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        command = lambda c: h.ok("POST", f"/api/projects/{pm}/made-files", {"files": "out.txt", "command": c})
        command(f"{GATE}; exit 4")
        m = h.new_task(pm, "onclash both.txt both-sides\nwritenow both.txt task-side\nwritenow src/b.txt b1\nwritenow out.txt b1 only", title="Made", start=True)
        h.wait(m, lambda v: idle(v) and v["turns"])
        for name, text in (("both.txt", "main-side\n"), ("src/a.txt", "a1\n"), ("out.txt", "a1 only\n")):
            (repo / name).write_text(text)
        git(repo, "commit", "-qam", "main: all of them")
        h.prompt(a, "sleep 90"); h.wait(a, running)
        h.ok("POST", f"/api/tasks/{m}/update")
        at_gate(h, f"m{m}", "setups")  # the command runs at the end of the combining turn
        limits(turns=1)
        open_gate(h, f"m{m}", "setups")
        until(lambda: line(m), "the turn that sees to the command to stand in line")
        command("exit 4")
        h.ok("POST", f"/api/tasks/{m}/update")
        check(line(m) and [n for n in notes(m) if "sees to out.txt when its turn comes" in n] and len(h.task(m)["turns"]) == 2,
              "an update whose command fails again says that the agent waits in line to see to it", str(notes(m)))
        command(f"{GATE}; cat src/*.txt > out.txt")
        updating = threading.Thread(target=lambda: h.call("POST", f"/api/tasks/{m}/update"), daemon=True)
        updating.start()
        at_gate(h, f"m{m}", "setups")
        h.prompt(m, "say made-after")
        l = line(m)
        check(l and l["for"] == "held" and "a command writes" in l["why"] and len(h.task(m)["queued"]) == 1,
              "while the command runs the task's turn starts not, and a message waits", json.dumps(l))
        limits(turns=9)
        open_gate(h, f"m{m}", "setups")
        updating.join(30)
        v = h.wait(m, said("made-after"))
        time.sleep(2)
        v = h.task(m)
        check((pathlib.Path(v["task"]["worktree"]) / "out.txt").read_text() == "a1\nb1\n" and v["task"]["line"] is None and len(v["turns"]) == 3
              and not any("It did not work" in t["prompt"] for t in v["turns"]),
              "written by Workroom, nothing of it stands in the line, and the message goes to the result", str([t["prompt"][:80] for t in v["turns"]]))
        stop(a)
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of what the line holds could not run to their end", f"{type(e).__name__}: {str(e)[:600]}")
