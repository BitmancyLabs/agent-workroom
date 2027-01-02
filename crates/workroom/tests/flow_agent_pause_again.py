"""The flow check's parts about starting a paused agent again, each in a Workroom of its own: `flow.py WORKROOM --only
agent_pause_again` runs the first alone. The classes they share are in flow_agent_pause.py and flow_agent_pause_waits.py."""
import contextlib, http.client, json, signal, sqlite3, time
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import beside, notes, Pausing, working, WORKS
from flow_agent_pause_waits import Ahead
from flowlib import at_gate, check, GATE, idle, open_gate, record_of, rested, says, step_yaml, until


def began(h, tasks):
    """The tasks in the order in which their last turns began."""
    return [t for _, t in sorted((h.task(t)["turns"][-1]["id"], t) for t in tasks)]


# fits: crates/workroom/src/engine/agent_stop.rs
# seconds: 35
def agent_pause_again(base, others):
    """Start again: with one turn at a time everything starts once, the stopped turns first and in their old order, also
    where Workroom is restarted right after. What held a turn besides the pause holds it still."""
    w = Ahead(base, others, "pa", holds=("AGENT_AGAIN_HOLD",))
    h, p = w.h, w.p

    def held_four(n):
        """Two stopped turns and two that never began."""
        stopped = [w.new("say begun\nwaitfor go\nsay it-ran", f"Stopped {n}{x}") for x in "ab"]
        for t in stopped:
            w.ran(t, "begun")
        w.pause()
        waiting = [w.new("waitfor go\nsay it-ran", f"Waits {n}{x}") for x in "cd"]
        for t in (*stopped, *waiting):
            w.held(t)
        return stopped, waiting

    stopped, waiting = held_four(1)
    view = w.view()
    check([(x["task"], x["title"]) for x in view["stopped"]] == list(zip(stopped, ("Stopped 1a", "Stopped 1b")))
          and [(x["task"], x["title"]) for x in view["waiting"]] == list(zip(waiting, ("Waits 1c", "Waits 1d"))),
          "the box to start it again lists the stopped turns and what waits, each with its task", json.dumps(view))
    settings = w.cfg.read_text()
    w.cfg.write_text(settings + '[machine]\nturns = "1"\n')
    w.again()
    for t in stopped:
        until(lambda: working(h.task(t)), f"task {t} to go on")
        check(sum(working(h.task(x)) for x in (*stopped, *waiting)) == 1, "one goes at a time")
        h.go(t)
        w.turns(t, 2)
    for t in waiting:
        until(lambda: working(h.task(t)), f"task {t} to start")
        h.go(t)
        w.turns(t, 1)
    check(began(h, (*stopped, *waiting)) == stopped + waiting, "the stopped turns go on first, in their old order, and then the rest, oldest first", str(began(h, (*stopped, *waiting))))
    w.cfg.write_text(settings)

    # Workroom ends right after the line knows of it.
    stopped, waiting = held_four(2)
    w.hold["AGENT_AGAIN_HOLD"].write_text("")
    pressed = beside(lambda: h.call("POST", "/api/orgs/default/agents/careful/resume", {"how": "all"}))
    w.held_at("AGENT_AGAIN_HOLD")
    h.kill()
    with contextlib.suppress(AssertionError):
        pressed()  # Workroom ended under it
    w.let("AGENT_AGAIN_HOLD")
    h.start()
    # The clock looks along the line too, and may have begun one before Workroom ended: that turn is cut, and goes on.
    whole = lambda v: [x for x in v["turns"] if x["state"] != "interrupted"]
    for t in stopped:
        h.go(t)
        h.wait(t, lambda v: len(whole(v)) == 2 and idle(v))
    for t in waiting:
        h.go(t)
        h.wait(t, lambda v: len(whole(v)) == 1 and idle(v))
    time.sleep(2)  # nothing is to start a second time
    ends = [(len(whole(v)), says(v).count("it-ran")) for v in map(h.task, (*stopped, *waiting))]
    check(ends == [(2, 1), (2, 1), (1, 1), (1, 1)] and not w.view()["paused"],
          "a restart right after \"Start again\" loses nothing and starts nothing twice", str(ends))

    # The project paused as well, and lifted in either order.
    for order in ("project", "agent"):
        t = w.new("say begun\nwaitfor go\nsay it-ran", f"Both paused, {order} first")
        w.ran(t, "begun")
        w.pause()
        w.held(t)
        h.ok("POST", f"/api/projects/{p}/pause", {})
        lift = {"project": lambda: h.ok("POST", f"/api/projects/{p}/pause", {"paused": False}), "agent": w.again}
        lift.pop(order)()
        time.sleep(3)  # with one of the two still there nothing is to start
        still = len(h.task(t)["turns"])
        lift.popitem()[1]()
        h.go(t)
        v = w.turns(t, 2)
        check(still == 1 and "it-ran" in says(v), f"with the project paused too, a turn goes on once both are lifted, the {order} first", str(still))

    # A budget refuses after Start again as before it.
    t = w.new("say one", "Past its budget")
    w.turns(t, 1)
    w.pause()
    h.prompt(t, "say two")
    w.held(t)
    h.ok("POST", "/api/budgets", {"id": "per-item", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
    w.again()
    v = until(lambda: (lambda v: "the budget for each work item" in json.dumps([notes(v), v["task"]["line"], v["queued"]]) and v)(h.task(t)), "the budget to be named")
    check(len(v["turns"]) == 1, "a budget still refuses the turn after Start again", json.dumps(notes(v)[-2:]))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 40
def agent_pause_left(base, others):
    """A stopped turn goes with the step it was of: moved by hand, by the workflow, or run again. What the person wrote
    stays. A stopped turn that is cut once more is finished before the next one, and one that cannot start lets it go."""
    w = Ahead(base, others, "pl")
    h, p = w.h, w.p
    w.says_at("work", "say work-begun\nwaitfor go\nsay work-ran\noutcome done")
    w.says_at("next", "say next-ran\noutcome done")
    w.flow("steps", step_yaml("work", "Work", "active", agent="careful", prompt="prompts/work.md", on={**WORKS, "unblocked": ["start_agent"]}, outcomes={"done": "next"}),
           step_yaml("next", "Next", "active", agent="quick", prompt="prompts/next.md", on=WORKS, outcomes={"done": "end"}))

    def stopped(title):
        t = h.new_task(p, "Work.", title=title, workflow="steps")
        h.move(t, "work")
        w.ran(t, "work-begun")
        return t
    hand, flow, again, wrote = (stopped(x) for x in ("Moved by hand", "Moved by its outcome", "Run again", "Written to, then moved"))
    w.pause()
    for t in (hand, flow, again, wrote):
        w.held(t)
    h.prompt(wrote, "say your-words")
    h.move(hand, "todo")
    h.ok("POST", f"/api/tasks/{flow}/outcome", {"word": "done"})
    h.move(again, "work", again=True)
    h.move(wrote, "todo")
    w.ran(flow, "next-ran")
    said = [[n for n in notes(h.task(t)) if "does not go on" in n] for t in (hand, flow, again, wrote)]
    w.again()
    h.go(again)
    v = h.wait(again, lambda v: rested(v) and v["task"]["step"] == "end")
    w.ran(wrote, "your-words")
    time.sleep(2)  # no stopped turn is to go on
    turns = [len(h.task(t)["turns"]) for t in (hand, flow, again, wrote)]
    check(all(len(x) == 1 for x in said) and turns == [1, 2, 3, 2] and not any("The person paused you" in x["prompt"] for t in (hand, flow, again, wrote) for x in h.task(t)["turns"]),
          "a stopped turn is dropped, and the task says so, when its item is moved by hand or by the workflow, or its step is run again", json.dumps([said, turns]))
    check(sum("your-words" in x["prompt"] for x in h.task(wrote)["turns"]) == 1, "what you had written is still there after a move by hand, and goes")

    # With a start of its step behind it, the stopped turn is cut again by a restart, then by a limit.
    def followed_still(t):
        with contextlib.closing(sqlite3.connect(h.home / "workroom.db", timeout=10)) as con:
            return "ended" in json.loads(con.execute("SELECT flow FROM tasks WHERE id = ?", (t,)).fetchone()[0] or "{}")

    def two(title, prompt):
        """An item with a stopped turn and another start of its step behind it."""
        w.says_at("work", prompt)
        first = w.new("say done", f"Blocks {title}", agent="quick")
        w.turns(first, 1)
        t = h.new_task(p, "Work.", title=title, workflow="steps")
        h.ok("POST", f"/api/tasks/{t}/links", {"task": first, "as": "blocked_by"})
        h.move(t, "work")
        w.ran(t, "work-begun")
        w.pause()
        w.held(t)
        # Until the end of its turn is taken up, a blocker that ends counts as one that ended while the turn ran: then the
        # second start comes only after the stopped turn.
        until(lambda: not followed_still(t), "the end of the stopped turn to be taken up")
        w.says_at("work", "say second-ran\noutcome done")
        h.ok("POST", f"/api/tasks/{first}/discard")
        until(lambda: t in [x["task"] for x in w.view()["waiting"]], "the second start to wait")
        return t
    t = two("Cut by a restart", "say work-begun\nwaitfor go\nsay work-ran")
    w.again()
    h.wait(t, lambda v: working(v) and v["turns"][-1]["state"] == "running" and len(v["turns"]) == 2 and says(v).count("work-begun") == 2)
    h.kill(); h.start()
    h.wait(t, lambda v: working(v) and len(v["turns"]) == 3)
    h.go(t)
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "end")
    order = [s for s in says(v) if s in ("work-ran", "second-ran")]
    check(order == ["work-ran", "second-ran"], "a stopped turn that a restart cuts again is finished before the second one begins", json.dumps(order))

    t = two("Cut by a limit", f"say work-begun\nwaitfor go\nlimit {2 * HOUR}\nsay work-ran")
    w.again()
    h.go(t)
    until(lambda: record_of(h, t, "account.rest"), "the limit")
    h.wait(t, idle)
    time.sleep(2)  # the second one is not to begin meanwhile
    n = len(h.task(t)["turns"])
    w.later(2 * HOUR + MARGIN)
    h.wait(t, lambda v: len(v["turns"]) == n + 1)
    h.go(t)
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "end")
    order = [s for s in says(v) if s in ("work-ran", "second-ran")]
    check(n == 2 and order == ["work-ran", "second-ran"], "and so is one that a limit cuts", json.dumps([n, order]))

    # The first cannot start at all (what it is of is not there any more): the second one begins.
    t = two("Cannot start", "say work-begun\nwaitfor go")
    h.kill(signal.SIGTERM)
    with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as con:
        con.execute("UPDATE turn_line SET session_id = 9999 WHERE task_id = ?", (t,)); con.commit()
    h.start()
    w.again()
    w.ran(t, "second-ran")
    check(True, "where the first cannot start, the second begins")

    # Workroom waits to restart when the agent is started again.
    w.says_at("work", "say work-begun\nwaitfor go\nsay work-ran\noutcome done")
    kept = stopped("Before a restart")
    w.pause()
    w.held(kept)
    checks = w.project("checks")
    h.ok("POST", f"/api/projects/{checks}/check-command", {"command": GATE, "fix_rounds": 0})
    w.new("writenow a.txt one", "Its check keeps the restart waiting", agent="quick", project=checks, mode="accept-edits")
    at_gate(h, "c*")
    run = h.ok("GET", "/api/restart")["run"]
    asked = h.ok("POST", "/api/restart")
    w.again()
    time.sleep(2)  # nothing is to start while the restart waits
    waits = len(h.task(kept)["turns"]) if asked["restarting"] is False else 0
    open_gate(h, "c*")
    until(lambda: _another_run(h, run), "Workroom to have started again", 60)
    until(lambda: len(h.task(kept)["turns"]) == 2, "the stopped turn to go on after the restart", 60)
    h.go(kept)
    v = h.wait(kept, lambda v: rested(v) and v["task"]["step"] == "end", 60)
    check(waits == 1 and "work-ran" in says(v), "one that is started again while Workroom waits to restart goes on after it", json.dumps(says(v)))
    h.kill(signal.SIGTERM)


def _another_run(h, before):
    """Whether another run of Workroom than `before` answers. The one that restarts answers until it goes, so an answer
    alone does not say that the next one gets one too."""
    try:
        return h.ok("GET", "/api/restart")["run"] != before
    except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
        return False


# fits: crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/who_runs.rs
# seconds: 25
def agent_pause_changed(base, others):
    """The agent's file is changed while it is paused: a task goes on with it as it is now and says so. What a person
    picked for the task stays, and a stopped turn stays on the account that has its conversation."""
    me = base / "pc-home"
    for login, words in ((me / ".claude", "default sign-in"), (me / "logins" / "b", "sign-in of b")):
        login.mkdir(parents=True)
        (login / ".credentials.json").write_text(words + "\n")
    w = Pausing(base, others, "pc", env={"HOME": str(me), "WORKROOM_AGENT_LOGIN_FILE": ""},
                settings='[agent]\nkinds = "claude,b"\n[accounts.b]\nkind = "claude"\nlabel = "Second plan"\nlogin_dir = "~/logins/b"\n')
    h, p = w.h, w.p
    w.agent("careful", "Careful reviewer", "old-rule", "model: sonnet\n")
    runs = w.new("say begun\nwaitfor go\nblocks\ntold", "Stopped")
    w.ran(runs, "begun")
    w.pause()
    w.held(runs)
    waits = w.new("blocks", "Never began")
    picked = w.new("blocks", "Its own model", model="haiku", mode="plan")
    for t in (waits, picked):
        w.held(t)
    w.agent("careful", "Careful reviewer", "new-rule", "model: opus\naccount: b\n")
    w.again()
    h.go(runs)
    vr, vw, vp = w.turns(runs, 2), w.turns(waits, 1), w.turns(picked, 1)
    row = lambda v: (v["task"]["agent_notes"], v["task"]["model"], v["task"]["kind"])
    check(row(vr) == ("new-rule", "opus", "") and "stays on" not in json.dumps(notes(vr)) and any("was changed while it was paused: this task goes on with it as it is now." in n and "which has its conversation" in n for n in notes(vr)),
          "a stopped turn goes on with the new instructions, on the account that has its conversation, and the task says so", json.dumps([row(vr), notes(vr)[-4:]]))
    check(row(vw) == ("new-rule", "opus", "b") and any("It runs on Second plan from here on" in n for n in notes(vw)),
          "a turn that never began takes the agent as its file is now, its account too", json.dumps([row(vw), notes(vw)]))
    check(vp["task"]["model"] == "haiku" and vp["task"]["mode"] == "plan" and vp["task"]["agent_notes"] == "new-rule", "a model and a mode picked for the task stay", json.dumps(row(vp)))
    ran = " ".join(says(vr)) + " ".join(says(vw))
    check(len(vr["turns"]) == 2 and vr["sessions"][0]["agent_session"], "and its conversation is the same", ran[:600])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/composer/mod.rs
# seconds: 12
def agent_pause_whole(base, others):
    """A turn stopped before its agent was given anything begins with its whole message: its files and pictures as well."""
    from flow_attachments import b64, PNG
    w = Pausing(base, others, "ph", ("WRITTEN_HOLD",))
    h = w.h
    pdf = b"%PDF-1.7\n1 0 obj\n\x00\x01 not text\nendobj\n%%EOF\n"
    t = h.new_task(w.p, "attached\nblocks", title="With files", agent="careful", attachments=[
        {"name": "shot.png", "type": "image/png", "data": PNG}, {"name": "notes.txt", "text": "remember this"}, {"name": "report.pdf", "type": "application/pdf", "data": b64(pdf)}])
    w.hold["WRITTEN_HOLD"].write_text("")
    started = beside(lambda: h.call("POST", f"/api/tasks/{t}/start"))
    w.held_at("WRITTEN_HOLD")
    pressed = beside(w.pause)
    until(lambda: w.view()["paused"], "the hold")
    w.let("WRITTEN_HOLD")
    pressed(); started()
    w.held(t)
    h.kill(); h.start()  # it is kept whole, also over a restart
    w.again()
    v = w.turns(t, 2)
    said = " ".join(says(v))
    check(f"report.pdf at .workroom/attachments/report.pdf: {len(pdf)} bytes" in said and "notes.txt in the message" in said and "images: image/png" in said and "The person paused you" not in v["turns"][-1]["prompt"],
          "one stopped before it had a conversation begins with its whole message, files and pictures", said[:900])
    h.kill(signal.SIGTERM)
