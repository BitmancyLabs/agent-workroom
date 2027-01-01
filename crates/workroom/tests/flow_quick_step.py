"""The flow check's `quick_step` part, in a Workroom of its own: `flow.py WORKROOM --only quick_step` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, subprocess
from flowlib import at_gate, check, GATE, new_repo, open_gate, open_gates_until, rested, step_yaml, until, workflow_yaml, Workroom, WORKROOM

# It finds a word in the files the task changed, and prints how the stand-in agent puts it right.
LOOK = """if xargs -0 grep -Hn wrong -- < "$WORKROOM_CHANGED_FILES"; then echo "writenow page.txt right"; exit 1; fi"""


# fits: crates/workroom/src/engine/actions/quick_step.rs crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/quick_after.rs
# seconds: 40
def quick_step(base, others):
    """`run_quick_check`: an item waits in a step of its workflow for the project's quick check of its last work, and goes
    on by what that said: it found nothing, it found something, or it could not run. The run after the turn is the one it
    waits for, and no work gets two. The wait goes through a restart, a stop, a discard, changed work and the limit on heavy
    commands as the one for the full check does, and the full check is still needed at Finish."""
    try:
        cfg = base / "qs-settings" / "config.toml"
        root = cfg.parent
        (root / "prompts").mkdir(parents=True)
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h = Workroom(base / "h-qs", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

        def project(name, quick, command="true"):
            p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
            h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "quick": quick, "when": "finish"} if quick else {"command": command, "when": "asked"})
            return p

        def flow(id, **ways):
            ways = {"nothing-found": "ready", "found": "build", **ways}
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "look"}),
                step_yaml("look", "Quick look", "active", on={"enter": ["run_quick_check"]}, outcomes=ways),
                step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
                step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"again": "build"}),
                step_yaml("finished", "Finished", "done"))})
        flow("looked"); flow("looked-on", **{"not-run": "decide"}); flow("to-the-end", **{"nothing-found": "finished"})

        def start(p, title, workflow="looked", prompt="writenow page.txt draft"):
            task = h.new_task(p, prompt, title=title, workflow=workflow, mode="accept-edits")
            h.move(task, "build")
            return task
        way = lambda task: [e["detail"]["to"] for e in h.entries("task.move", task=task)]
        full = lambda task: [e["detail"]["state"] for e in h.entries("check.run", task=task)]
        quick = lambda task: [e["detail"]["state"] for e in h.entries("check.quick", task=task)]
        said = lambda task: [e["detail"]["result"] for e in h.acted(task, "run_quick_check") if e["detail"]["result"] != "waiting"]
        prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        waits = lambda v: (v["workflow"]["running"] or {}).get("action") == "run_quick_check"
        yours = lambda v: rested(v) and (v["task"]["step"] in ("ready", "decide", "finished") or v["workflow"]["needs_person"])
        end = lambda task: h.wait(task, yours, secs=60)
        status = lambda task: h.ok("GET", f"/api/tasks/{task}/status")

        # It finds something: the item goes where `found` leads, and not to its last step. Put right, it goes on.
        p = project("repo-qs", LOOK)
        a = start(p, "Found first", prompt="writenow page.txt wrong")
        v = end(a)
        check(way(a) == ["build", "look", "build", "look", "ready"] and said(a) == ["found", "nothing-found"], "what the quick check found sends the item where found leads; put right, it goes on", json.dumps([way(a), said(a)]))
        # Counted by what the conversation says began: one that another took the place of leaves no entry in the record.
        begun = lambda v: [e["data"]["check_quick"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick") in ("running", "dropped")]
        check(quick(a) == ["found", "nothing"] and begun(v) == ["running"] * 2 and full(a) == [], "the run after each turn is the one the step waits for: one for each work, and no full one", json.dumps([quick(a), begun(v), full(a)]))
        back = prompts(v)[1]
        check("quick check" in back and "found something in the item's last work" in back and "page.txt:1:wrong" in back and "not the project's check" in back and "runs when the person finishes" in back,
              "the next agent is told what it found, that it is not the project's check, and that the full one still comes", back)
        check(not any(x.startswith("Workroom ran the project's") for x in prompts(v)) and v["check"] is None, "only the workflow acts on it", json.dumps(prompts(v))[:900])

        # The same work comes into the step again: what is known of it is used.
        h.move(a, "look")
        v = h.wait(a, lambda v: yours(v) and len(said(a)) == 3)
        check(said(a)[-1] == "nothing-found" and len(quick(a)) == 2, "a quick check that has ended on this very work is used, not made again", json.dumps([said(a), quick(a)]))

        # A workflow that leads "found nothing" to its last step: the full check is still needed at Finish.
        strict = project("repo-qs-strict", LOOK, command="grep -q best page.txt")
        b = start(strict, "To the end", "to-the-end")
        end(b)
        before = (way(b), full(b))
        h.finish(b)
        h.wait(b, lambda v: full(b) and v["task"]["state"] != "working")
        v = h.task(b)
        check(before == (["build", "look", "finished"], []) and full(b)[0] == "failed" and v["task"]["state"] != "merged", "a quick check that found nothing lets nothing in: the full check runs at Finish, and holds the work back", json.dumps([before, full(b), v["task"]["state"]]))

        # No quick check: it could not run. The person is told why, or the step's own way for it is taken.
        bare = project("repo-qs-bare", "")
        h.ok("POST", f"/api/projects/{bare}/settings", {"key": "workflow", "value": "looked"})
        warned = [w["text"] for w in h.ok("GET", "/api/orgs/default/workflows/looked")["warnings"]]
        c, d = start(bare, "None set"), start(bare, "None set, goes on", "looked-on")
        v = end(c)
        check(way(c) == ["build", "look"] and v["workflow"]["needs_person"] and "quick check could not run" in v["workflow"]["why"] and "the project has none" in v["workflow"]["why"], "with no quick check the item waits for the person, who is told why", json.dumps(v["workflow"]["why"]))
        end(d)
        check(way(d) == ["build", "look", "decide"] and said(d) == ["not-run"] and quick(d) == [] and full(d) == [], "or goes the way of not-run; the full check does not stand in", json.dumps([way(d), said(d), full(d)]))
        check(len(warned) == 1 and "quick check" in warned[0] and "repo-qs-bare has none" in warned[0], "the workflow's page says which project has none", json.dumps(warned))
        # A part of it nobody waited for: it is not known whether it looked at everything.
        e = start(project("repo-qs-half", "true & echo began"), "Not known", "looked-on")
        end(e)
        check(way(e) == ["build", "look", "decide"] and quick(e) == ["unsure"], "one that is not known to have looked at everything goes the same way", json.dumps([way(e), quick(e)]))

        # While it waits, the command line says for what; Workroom restarts; and the item goes on.
        slow = project("repo-qs-slow", GATE + "\n" + LOOK)
        f = start(slow, "Restarted")
        h.wait(f, waits); at_gate(h)
        port = h.url.rsplit(":", 1)[1]
        shown = subprocess.run([WORKROOM, "task", "show", str(f), "--port", port], env=h.env, cwd=base, capture_output=True, text=True, timeout=60).stdout
        check("waiting in its step for the project's quick check" in shown and status(f)["step_waits"] == "run_quick_check", "the command line says what the item waits for", shown)
        h.kill(signal.SIGTERM); h.start()
        open_gates_until(h, lambda: said(f), "the quick check to be made again and followed")
        end(f)
        check(way(f) == ["build", "look", "ready"] and said(f) == ["nothing-found"], "the wait survives a restart of Workroom", json.dumps([way(f), said(f), quick(f)]))

        # It finds something by chance, and the builder rightly changes nothing: it is made once more, through a restart.
        chance = project("repo-qs-chance", "touch at-gate; until test -e go; do sleep 0.05; done; if grep -q away go; then rm at-gate go; echo the service was away; exit 1; fi; rm at-gate go")
        n = start(chance, "By chance")
        at = at_gate(h)
        (at / "word").write_text("away"); (at / "word").rename(at / "go")
        h.wait(n, lambda v: said(n) == ["found"] and waits(v) and v["quick_check"]["state"] == "running"); at_gate(h)
        h.kill(signal.SIGTERM); h.start()
        open_gates_until(h, lambda: len(said(n)) == 2, "the quick check to be made once more and followed")
        v = end(n)
        shown = [e["data"].get("text", "") for e in v["events"]]
        check(way(n) == ["build", "look", "build", "look", "ready"] and said(n) == ["found", "nothing-found"] and not h.acted(n, "run_quick_check")[-1]["detail"]["ran_before"],
              "work that has not changed is not sent back a second time by the old result", json.dumps([way(n), said(n), quick(n)]))
        check(any(x == "The work is the same as when the quick check found something, so it runs once more." for x in shown) and any(x.endswith("found nothing in what it looked at; on the same work it had found something before") for x in shown),
              "the conversation says that it runs once more, and names both results", json.dumps(shown)[-1500:])

        # The work changes while it waits: what the quick check says of the older work moves nothing.
        g = start(slow, "Changed", prompt="writenow page.txt wrong")
        h.wait(g, waits); at_gate(h)
        old = h.task(g)["quick_check"]["head"]
        h.prompt(g, "writenow page.txt right")
        # For a moment there is none: the older one is ended before the newer one begins.
        h.wait(g, lambda v: waits(v) and (one := v["quick_check"]) and one["head"] != old and one["state"] == "running")
        open_gates_until(h, lambda: said(g), "the quick check of the newer work to be followed")
        end(g)
        check(way(g) == ["build", "look", "ready"] and said(g) == ["nothing-found"], "a new turn that changes the work gets a quick check of its own, and only that one moves the item", json.dumps([way(g), said(g), quick(g)]))

        # The person stops the wait: the item stays, whatever the quick check says then.
        i = start(slow, "Stopped", prompt="writenow page.txt wrong")
        h.wait(i, waits); at_gate(h)
        h.ok("POST", f"/api/tasks/{i}/stop")
        v = h.wait(i, lambda v: v["workflow"]["needs_person"])
        why = v["workflow"]["why"]
        open_gate(h)
        until(lambda: quick(i), "the quick check to end")
        v = h.task(i)
        check("you stopped its wait for the project's quick check" in why and v["workflow"]["can_run_again"] and way(i) == ["build", "look"], "a stopped wait stays stopped", json.dumps([why, way(i)]))

        # Discarded while it waits: nothing of it runs on.
        j = start(slow, "Discarded")
        h.wait(j, waits); at_gate(h)
        h.ok("POST", f"/api/tasks/{j}/discard")
        until(lambda: not list((h.home / "checks").glob("*/work/at-gate")), "the quick check to be ended")
        check(h.task(j)["task"]["state"] == "discarded" and way(j) == ["build", "look"], "a discard ends the quick check with the item", json.dumps(way(j)))

        # One heavy command at once: the second item's quick check waits for its place, and is followed then.
        cfg.write_text((cfg.read_text() if cfg.exists() else "") + '\n[machine]\ncommands = "1"\n')
        k = start(slow, "Has the place")
        h.wait(k, waits); at_gate(h)
        m = start(p, "Waits for the place")
        v = h.wait(m, lambda v: waits(v) and v["task"]["command_waits"])
        what = v["task"]["command_waits"]["what"]
        open_gate(h)
        end(k); end(m)
        check(what == "The project's quick check" and way(m) == ["build", "look", "ready"] and quick(m) == ["nothing"], "a quick check that waits for its place is waited for, and followed once", json.dumps([what, way(m), quick(m)]))
    except Exception:  # noqa: BLE001 -- a part that breaks is a failed check, with why
        import traceback
        check(False, "the quick_step part ran to its end", traceback.format_exc())
