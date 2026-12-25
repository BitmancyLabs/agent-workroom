"""The flow check's `quick_beside` part, in a Workroom of its own: `flow.py WORKROOM --only quick_beside` runs it alone.
What the parts share is in flowlib.py."""
import json, signal
from flowlib import at_gate, check, GATE, new_repo, open_gate, open_gates_until, rested, step_yaml, until, workflow_yaml, Workroom

# It finds a word in the files the task changed, and prints how the stand-in agent puts it right.
LOOK = """if xargs -0 grep -Hn wrong -- < "$WORKROOM_CHANGED_FILES"; then echo "writenow page.txt right"; exit 1; fi"""


# fits: crates/workroom/src/engine/actions/quick_step.rs crates/workroom/src/engine/actions/beside.rs crates/workroom/src/engine/ended_early.rs
# seconds: 30
def quick_beside(base, others):
    """`beside: [run_quick_check]`: the project's quick check runs while the step's agent reads the same work. What it
    finds goes before the agent's word, and with `stop_rest_on` the first of the two to settle it ends the other."""
    try:
        cfg = base / "qb-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        for name in ("builder", "reviewer"):
            (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h = Workroom(base / "h-qb", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

        def project(name, quick):
            p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
            h.ok("POST", f"/api/projects/{p}/check-command", {"command": "true", "quick": quick, "when": "finish"} if quick else {"command": "true", "when": "asked"})
            return p

        def flow(id, reads, **more):
            """The reader takes `reads`; what goes back waits for the person, so that each word is seen alone."""
            (root / "prompts" / f"{id}.md").write_text(reads)
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=2, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "review"}),
                step_yaml("review", "In review", "active", agent="reviewer", prompt=f"prompts/{id}.md", access="read", beside="[run_quick_check]", **more,
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "ready", "changes": "decide", "found": "build"}),
                step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
                step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"again": "review"}),
                step_yaml("finished", "Finished", "done"))})
        stops = {"stop_rest_on": "[found, changes]"}
        flow("approves", "md Read.\noutcome approve\n")
        # It reads until the test lets it go on, which is never where the quick check ends its turn.
        flow("held", "waitfor go\nmd I read it all.\noutcome approve\n", **stops)
        flow("changes", "md The end is weak.\noutcome changes\n", **stops)

        def start(p, title, workflow, prompt="writenow page.txt draft"):
            task = h.new_task(p, prompt, title=title, workflow=workflow, mode="accept-edits")
            h.move(task, "build")
            return task
        way = lambda task: [e["detail"]["to"] for e in h.entries("task.move", task=task)]
        quick = lambda task: [e["detail"]["state"] for e in h.entries("check.quick", task=task)]
        prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        now = lambda v: v["workflow"]["running"] or {}
        reads = lambda v: v["task"]["step"] == "review" and now(v).get("action") == "start_agent" and v["task"]["state"] == "working"
        yours = lambda v: rested(v) and (v["task"]["step"] in ("ready", "decide") or v["workflow"]["needs_person"])
        end = lambda task: h.wait(task, yours, secs=60)

        # The agent approves while the quick check still looks: its word waits, and what is found goes before it.
        slow = project("repo-qb-slow", GATE + "\n" + LOOK)
        a = start(slow, "Approved, then found", "approves", "writenow page.txt wrong")
        v = h.wait(a, lambda v: now(v).get("said"))
        check(now(v)["action"] == "run_quick_check" and now(v)["said"]["word"] == "approve" and v["workflow"]["can_stop_check"], "the agent's word waits for the quick check that still runs", json.dumps(v["workflow"])[:700])
        open_gate(h)
        h.wait(a, lambda v: quick(a) == ["found"] and now(v).get("said"))
        open_gate(h)
        v = end(a)
        check(way(a) == ["build", "review", "build", "review", "ready"] and quick(a) == ["found", "nothing"], "what it found goes before the agent's approval; put right, the agent's word leads", json.dumps([way(a), quick(a)]))
        told, back = prompts(v)[1], prompts(v)[2]
        check("quick check looks at this same commit beside you" in told and told.rstrip().endswith("one of: approve, changes."), "the reader is told of the quick check beside it, and offered only its own words", told)
        check("found something in the item's last work" in back and "page.txt:1:wrong" in back and "not the project's check" in back and "reported `approve`" in back, "the builder is told what was found and what the reader said", back)

        # It finds something while the agent reads, and `found` settles that: the reading is ended.
        b = start(slow, "Found while reading", "held", "writenow page.txt wrong")
        h.wait(b, reads); at_gate(h); open_gate(h)
        v = h.wait(b, lambda v: way(b) == ["build", "review", "build", "review"] and reads(v))
        cut = [(t["state"], t["outcome"]) for t in v["turns"]][1]
        check(cut == ("stopped", "ended early: the project's quick check had found something already") and any("The project's quick check had found something already, so the agent's turn was ended" in n for n in notes(v)),
              "what the quick check finds ends the reading beside it, and the item says why", json.dumps([cut, notes(v)])[:900])
        # The second round: nothing found, so the reader's word is waited for.
        open_gate(h)
        until(lambda: quick(b) == ["found", "nothing"], "the second quick check to end")
        still = way(b)
        h.go(b)
        end(b)
        check(still == ["build", "review", "build", "review"] and way(b)[4:] == ["ready"], "one that found nothing leaves the reader to its end", json.dumps([still, way(b)]))

        # The reader wants changes while the quick check runs: that is ended, says nothing, and never becomes a find.
        c = start(slow, "Changes first", "changes", "writenow page.txt wrong")
        v = end(c)
        until(lambda: not list((h.home / "checks").glob("*/work/at-gate")), "the quick check to be ended")
        check(way(c) == ["build", "review", "decide"] and quick(c) in ([], ["dropped"]), "a reader who wants changes ends the quick check", json.dumps([way(c), quick(c)]))

        # The person ends the quick check alone: the agent reads on, and the item then waits for the person.
        d = start(slow, "Quick check stopped", "held")
        h.wait(d, reads); at_gate(h)
        h.ok("POST", f"/api/tasks/{d}/check/stop")
        until(lambda: not list((h.home / "checks").glob("*/work/at-gate")), "the quick check to be ended")
        working = h.task(d)["task"]["state"]
        h.go(d)
        v = end(d)
        why = v["workflow"]["why"]
        check(working == "working" and way(d) == ["build", "review"] and "you stopped the project's quick check" in why and "reported approve" in why, "a quick check the person stopped is not taken as one that found nothing", json.dumps([working, way(d), why]))

        # A restart in the middle of both.
        e = start(slow, "Restarted", "approves")
        h.wait(e, lambda v: now(v).get("said")); at_gate(h)
        h.kill(signal.SIGTERM); h.start()
        open_gates_until(h, lambda: way(e)[2:], "the quick check to be made again and followed")
        end(e)
        check(way(e) == ["build", "review", "ready"], "the wait goes on after a restart", json.dumps([way(e), quick(e)]))

        # No quick check: said before the agent takes a turn.
        f = start(project("repo-qb-bare", ""), "None set", "approves")
        v = end(f)
        check(way(f) == ["build", "review"] and v["workflow"]["needs_person"] and "quick check" in v["workflow"]["why"] and "none" in v["workflow"]["why"], "a project with no quick check is said, and nothing is approved without it", json.dumps([v["workflow"]["why"], len(prompts(v))]))
    except Exception:  # noqa: BLE001 -- a part that breaks is a failed check, with why
        import traceback
        check(False, "the quick_beside part ran to its end", traceback.format_exc())
