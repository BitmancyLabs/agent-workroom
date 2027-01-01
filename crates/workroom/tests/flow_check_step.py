"""The flow check's `check_step` part, in a Workroom of its own: `flow.py WORKROOM --only check_step` runs it alone.
What the parts share is in flowlib.py."""
import json, signal
from flowlib import check, GATE, idle, new_repo, open_gate, open_gates_until, rested, step_yaml, until, workflow_yaml, Workroom

# A project's check: the page needs a date. Where it has none it names the test and says, in a step the stand-in agent
# takes, how to mend it.
DATED = "grep -q dated page.txt || { echo 'test page::has_a_date ... FAILED'; echo 'writenow page.txt dated'; exit 1; }"


# seconds: 85
def check_step(base, others):
    """`run_check`: an item waits in a step of its workflow for the project's own check of its last commit, and goes on by
    what it said: it passed, it failed, or it could not run. The next agent and a reviewer are told the real result;
    nobody but the workflow sends a failed check back; a result of older work moves nothing, one of the same work is used
    again; the wait survives a restart and a pause; and a project with no check is said, never passed."""
    try:
        cfg = base / "cs-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        for name in ("builder", "reviewer"):
            (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        (root / "prompts" / "review.md").write_text("md Read.\noutcome approve\n")
        h = Workroom(base / "h-cs", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

        def project(name, command, **more):
            p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
            if command:
                h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, **more})
            return p

        def flow(id, tries=2, **ways):
            on = {"ok": "review", "failed": "build", **ways}
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=tries, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "test"}),
                step_yaml("test", "Testing", "active", max_visits=2, on_cap="decide", on={"enter": ["run_check"]}, outcomes=on),
                step_yaml("review", "In review", "active", agent="reviewer", prompt="prompts/review.md", access="read", show="[check]",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "ready", "changes": "build"}),
                step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
                step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"build": "build"}),
                step_yaml("finished", "Finished", "done"))})
        flow("checked"); flow("checked-on", tries=1, **{"not-run": "build"})
        new = lambda p, title, workflow="checked", prompt="writenow page.txt draft": h.new_task(p, prompt, title=title, workflow=workflow)
        way = lambda task: [e["detail"]["to"] for e in h.entries("task.move", task=task)]
        ran = lambda task: [(e["detail"]["by"], e["detail"]["state"]) for e in h.entries("check.run", task=task)]
        said = lambda task: [e["detail"]["result"] for e in h.acted(task, "run_check")]
        prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        waits = lambda v: (v["workflow"]["running"] or {}).get("action") == "run_check"
        # At rest and the person's: in a step that asks them, or where the workflow stopped.
        yours = lambda v: rested(v) and (v["task"]["step"] in ("ready", "decide") or v["workflow"]["needs_person"])
        end = lambda task: h.wait(task, yours, secs=120)
        def let_end(task):
            """Every check that stands at its gate goes on, until the item is at rest."""
            open_gates_until(h, lambda: yours(h.task(task)), "the item to come to rest", 120)
            return end(task)
        state = lambda task: next(t for t in h.ok("GET", "/api/state")["tasks"] if t["id"] == task)

        bell = lambda task: [n["title"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == task]
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("straight", "build",
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "test"}),
            step_yaml("test", "Testing", "active", on={"enter": ["run_check"]}, outcomes={"ok": "ready", "failed": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
            step_yaml("finished", "Finished", "done"))})
        # The same work goes round again: its result is there already, so the end of the turn itself brings the item to the
        # person. The bell rings once for each turn, for every item.
        again = project("repo-cs-again", "true", when="asked")
        rung = {}
        for title in ("Round again", "Round again too"):
            q = new(again, title, workflow="straight")
            if not state(q)["state"] == "working" and not h.task(q)["workflow"]["busy"]:
                h.move(q, "build", again=True)
            end(q); until(lambda: len(bell(q)) == 1, "the first bell", secs=10)
            h.move(q, "build")
            h.wait(q, lambda v: yours(v) and said(q).count("ok") == 2, secs=60)
            until(lambda: len(bell(q)) >= 2, "the second bell", secs=10)
            rung[title] = q
        rung = {title: (bell(q), len(ran(q))) for title, q in rung.items()}  # the first has had time for a bell too many
        check(all(b == [f"{t} is ready for you"] * 2 and n == 1 for t, (b, n) in rung.items()), "a result that is there already is followed at the end of a turn, and the bell rings once for each turn", json.dumps(rung))

        # A check that fails once and passes the second time.
        p = project("repo-cs", DATED)
        a = new(p, "The page")
        h.move(a, "build")
        v = end(a)
        check(way(a) == ["build", "test", "build", "test", "review", "ready"] and said(a) == ["waiting", "failed", "waiting", "ok"] and [s for _, s in ran(a)] == ["failed", "passed"],
              "the check fails once, the builder mends it, it passes and the review follows: one check for each commit", json.dumps([way(a), said(a), ran(a)]))
        back, seen = prompts(v)[1], prompts(v)[2]
        check("The project's check `" in back and "failed on the item's last commit: it ended with 1" in back and "1 test failed: page::has_a_date" in back and "- page::has_a_date" in back and "```\ntest page::has_a_date" in back,
              "the builder is told what the check said, the useful part of it", back)
        check(seen.count("passed on the item's last commit") == 1 and "failed" not in seen, "the reviewer is told the check's real result, once", seen)
        notes = [e["data"] for e in v["events"] if e["kind"] == "note"]
        check(not any(x.startswith("Workroom ran the project's check") for x in prompts(v)) and not any("check_held" in d or "check_fix" in d for d in notes),
              "only the workflow acts on a failed check: Workroom sends the agent none and says nothing beside it", json.dumps([d for d in notes if "check_held" in d or "check_fix" in d])[:900])

        # The same work was checked already: used again. The person who runs the step again gets a new check.
        h.move(a, "test")
        v = end(a)
        check(len(ran(a)) == 2 and said(a)[-1] == "ok" and h.acted(a, "run_check")[-1]["detail"]["ran_before"] and v["task"]["step"] == "ready",
              "a check of the same work that ran already is used, not run again", json.dumps([ran(a), said(a)]))

        # It never passes: the limit on tries stops it, and the person reads what failed in the check.
        never = project("repo-cs-never", "echo 'test page::two ... FAILED'; echo no date on page two; exit 1")
        b = new(never, "Never right")
        h.move(b, "build")
        why = end(b)["workflow"]["why"]
        check(way(b) == ["build", "test", "build", "test", "decide"] and "the project's check failed in the step “Testing”" in why and "page::two" in why and "no date on page two" in why,
              "at the limit on tries the reason says what failed in the check", json.dumps([way(b), why]))
        h.ok("POST", f"/api/tasks/{b}/outcome", {"word": "build"})
        until(lambda: len(way(b)) > 5, "the second round to begin")
        end(b)
        check(way(b)[5:] == ["build", "test", "build", "test", "decide"], "the person's decision gives fresh tries", str(way(b)))
        check(len(ran(b)) == 2 and "On this same work, the project's check has now failed twice." in prompts(h.task(b))[-1],
              "the same work is checked twice at most, and the builder is told that it failed twice", json.dumps([ran(b), prompts(h.task(b))[-1]]))

        # It could not run: the person is told why, or the step's own way for it is taken, which counts as no try there.
        broken = project("repo-cs-broken", "no-such-program-at-all")
        c = new(broken, "Broken")
        h.move(c, "build")
        v = end(c)
        check(v["task"]["step"] == "test" and v["workflow"]["needs_person"] and "could not run" in v["workflow"]["why"] and "not there" in v["workflow"]["why"] and said(c) == ["waiting", "not-run"],
              "a check that could not run stops the item with why: neither passed nor failed", json.dumps(v["workflow"])[:900])
        d = new(broken, "Broken, goes on", "checked-on")
        h.move(d, "build")
        v = end(d)
        check(way(d) == ["build", "test", "build", "test", "build", "decide"] and "says nothing of the work" in prompts(v)[1],
              "sent on by not-run it uses up no try of the step it goes to; the step it waits in counts its own", json.dumps([way(d), prompts(v)[1:2]]))

        # It ended without an error, but a part of it nobody waited for: not known to have passed, so it is never taken so.
        half = project("repo-cs-half", "true & echo began")
        u = new(half, "Not known")
        h.move(u, "build")
        v = end(u)
        check([s for _, s in ran(u)] == ["unsure"] and v["task"]["step"] == "test" and v["workflow"]["needs_person"] and "it is not known whether the project's check passed" in v["workflow"]["why"] and "in the background" in v["workflow"]["why"] and said(u) == ["waiting", "not-run"],
              "a check that is not known to have passed stops the item with why, and is not taken as passed", json.dumps([ran(u), said(u), v["workflow"]["why"]]))

        # No check: said where the workflow is looked at and on the item; never passed.
        bare = project("repo-cs-bare", "")
        warned = [w["text"] for w in h.ok("GET", "/api/orgs/default/workflows/checked")["warnings"]]
        h.ok("POST", f"/api/projects/{bare}/settings", {"key": "workflow", "value": "checked"})
        now = [w for w in h.ok("GET", "/api/orgs/default/workflows/checked")["warnings"]]
        e = new(bare, "No check")
        h.move(e, "build")
        v = end(e)
        check(warned == [] and len(now) == 1 and now[0]["step"] == "test" and "repo-cs-bare has none" in now[0]["text"], "the workflow says which project has no check for it", json.dumps([warned, now]))
        check(v["task"]["step"] == "test" and v["workflow"]["needs_person"] and "repo-cs-bare has none" in v["workflow"]["why"] and way(e) == ["build", "test"],
              "an item of a project with no check waits for the person, and is never taken as passed", json.dumps(v["workflow"])[:600])
        # The person sets one and runs the step again.
        h.ok("POST", f"/api/projects/{bare}/check-command", {"command": "test -f page.txt", "when": "asked"})
        h.move(e, "test", again=True)
        v = end(e)
        check(v["task"]["step"] == "ready" and ran(e) == [("workflow", "passed")], "with a check set the step runs again; one that otherwise runs only when asked runs for the workflow", json.dumps([way(e), ran(e)]))
        h.move(e, "test"); end(e)
        used = len(ran(e))
        h.ok("POST", f"/api/projects/{bare}/check-command", {"command": "test -f other.txt", "when": "asked"})
        h.move(e, "test"); v = h.wait(e, lambda v: rested(v) and len(ran(e)) > used, secs=60)
        check(used == 1 and [s for _, s in ran(e)][:2] == ["passed", "failed"], "another command is another check: an old result does not stand for it", json.dumps(ran(e)))

        # The work changes while the check runs: the old result moves nothing.
        slow = project("repo-cs-slow", GATE + "; ! grep -q wrong page.txt", when="asked")
        f = new(slow, "Changed", prompt="writenow page.txt wrong")
        h.move(f, "build")
        v = h.wait(f, lambda v: waits(v) and v["check"] and v["check"]["state"] == "running", secs=60)
        at_rest = state(f)
        h.prompt(f, "writenow page.txt right")
        h.wait(f, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "done", secs=60)
        v = let_end(f)
        check(at_rest["state"] != "working" and way(f) == ["build", "test", "review", "ready"] and [s for _, s in ran(f)] == ["failed", "passed"] and said(f) == ["waiting", "ok"],
              "a result of older work does not move the item: the changed work is checked", json.dumps([way(f), ran(f), said(f), at_rest["state"]]))

        # Workroom restarts while the item waits: the check runs again, and the item goes on.
        g = new(slow, "Restarted")
        h.move(g, "build")
        h.wait(g, lambda v: waits(v) and v["check"] and v["check"]["state"] == "running", secs=60)
        h.kill(signal.SIGTERM); h.start()
        v = let_end(g)
        check(way(g) == ["build", "test", "review", "ready"] and said(g) == ["waiting", "ok"], "the wait survives a restart of Workroom", json.dumps([way(g), said(g), v["workflow"]["why"]]))

        # The check's command is changed while the item waits: the new one runs, and the old one's result is no answer.
        ready = lambda task, title: bell(task) == [f"{title} is ready for you"]
        started = lambda task: h.wait(task, lambda v: waits(v) and v["check"] and v["check"]["state"] == "running", secs=60)
        other = project("repo-cs-other", GATE + "; exit 1", when="asked")
        i = new(other, "Command changed")
        h.move(i, "build"); started(i)
        h.ok("POST", f"/api/projects/{other}/check-command", {"command": "test -f page.txt", "when": "asked"})
        v = let_end(i)
        check(way(i) == ["build", "test", "review", "ready"] and [s for _, s in ran(i)] == ["failed", "passed"], "a changed command is run for the waiting item", json.dumps([way(i), ran(i), v["workflow"]["why"]]))
        h.ok("POST", f"/api/projects/{other}/check-command", {"command": GATE, "when": "asked"})
        j = new(other, "Check taken away")
        h.move(j, "build"); started(j)
        h.ok("POST", f"/api/projects/{other}/check-command", {"command": "", "when": "asked"})
        v = let_end(j)
        until(lambda: bell(j), "the bell", secs=10)
        check("no check any more" in v["workflow"]["why"] and ready(j, "Check taken away"), "a check that is taken away stops the item, and the bell says once that it waits", json.dumps([v["workflow"]["why"], bell(j)]))

        # Paused, nothing moves; when the project goes on, so does the item. And the person can stop the wait.
        k = new(slow, "Paused")
        h.move(k, "build")
        h.wait(k, lambda v: waits(v) and v["check"] and v["check"]["state"] == "running", secs=60)
        h.ok("POST", f"/api/projects/{slow}/pause", {})
        open_gate(h)
        until(lambda: ran(k), "the check to end")
        held = h.task(k)
        h.ok("POST", f"/api/projects/{slow}/pause", {"paused": False})
        v = end(k)
        check(held["task"]["step"] == "test" and waits(held) and v["task"]["step"] == "ready" and len(ran(k)) == 1, "in a paused project the item stays; it goes on with the project", json.dumps([way(k), ran(k)]))
        # The check ended in the pause and Workroom restarted before the project went on: its result is used, and told.
        straight = project("repo-cs-straight", GATE, when="asked")
        o = new(straight, "Paused and restarted", workflow="straight")
        if not state(o)["state"] == "working" and not h.task(o)["workflow"]["busy"]:
            h.move(o, "build", again=True)
        started(o)
        silent = bell(o)
        h.ok("POST", f"/api/projects/{straight}/pause", {})
        open_gate(h)
        until(lambda: ran(o), "the check to end")
        h.kill(signal.SIGTERM); h.start()
        h.ok("POST", f"/api/projects/{straight}/pause", {"paused": False})
        v = end(o)
        until(lambda: bell(o), "the bell", secs=10)
        check(silent == [] and v["task"]["step"] == "ready" and len(ran(o)) == 1 and ready(o, "Paused and restarted"), "a check that ended in a pause is used after a restart, and the bell says once that the item waits", json.dumps([silent, bell(o), ran(o), v["workflow"]["why"]]))
        m = new(slow, "Stopped")
        h.move(m, "build")
        h.wait(m, lambda v: waits(v) and v["check"] and v["check"]["state"] == "running", secs=60)
        h.ok("POST", f"/api/tasks/{m}/stop")
        open_gates_until(h, lambda: ran(m), "the check to end")
        v = h.task(m)
        check(v["task"]["step"] == "test" and "you stopped its wait" in v["workflow"]["why"] and v["workflow"]["can_run_again"], "the person stops the wait: the check moves nothing then", json.dumps(v["workflow"])[:500])
    except Exception as e:  # noqa: BLE001 -- a part that breaks is a failed check, with why
        import traceback
        check(False, "the check_step part ran to its end", traceback.format_exc())
