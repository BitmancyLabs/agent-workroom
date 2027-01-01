"""The flow check's `stop_rest` part, in a Workroom of its own: `flow.py WORKROOM --only stop_rest` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, GATE, open_gates_until, new_repo, rested, step_yaml, until, workflow_yaml, Workroom


# seconds: 60
def stop_rest(base, others):
    """`stop_rest_on`: where a step's agent reads beside the project's check, the first of the two to say one of these
    words settles where the item goes, and the other is stopped. What was stopped says nothing of the work."""
    try:
        cfg = base / "sr-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        for name in ("builder", "reviewer"):
            (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h = Workroom(base / "h-sr", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

        def project(name, command):
            p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
            h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "when": "asked"})
            return p

        def flow(id, reads, words="[failed, changes]", changes="build", **more):
            (root / "prompts" / f"{id}.md").write_text(reads)
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=2, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "review"}),
                step_yaml("review", "In review", "active", agent="reviewer", prompt=f"prompts/{id}.md", access="read", beside="[run_check]", stop_rest_on=words,
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                          outcomes={"approve": "ready", "changes": changes, "failed": "build", **more}),
                step_yaml("proof", "Checked again", "active", on={"enter": ["run_check"]}, outcomes={"ok": "ready", "failed": "decide"}),
                step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
                step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"again": "review"}),
                step_yaml("finished", "Finished", "done"))})
        flow("slow", "sleep 40\nmd I read it all.\noutcome approve\n")
        flow("changes", "md The end is weak.\noutcome changes\n")
        flow("proof", "md Look at the end.\noutcome changes\n", changes="proof")
        flow("quick", "md Read.\noutcome approve\n")
        flow("unsure", "sleep 40\nmd I read it all.\noutcome approve\n", words="[not-run]", **{"not-run": "decide"})

        def start(p, title, workflow, prompt="writenow page.txt draft"):
            task = h.new_task(p, prompt, title=title, workflow=workflow)
            h.move(task, "build")
            return task
        way = lambda task: [e["detail"]["to"] for e in h.entries("task.move", task=task)]
        ran = lambda task: [e["detail"]["state"] for e in h.entries("check.run", task=task)]
        prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        turns = lambda v: [(t["state"], t["outcome"]) for t in v["turns"]]
        yours = lambda v: rested(v) and (v["task"]["step"] in ("ready", "decide") or v["workflow"]["needs_person"])
        end = lambda task, secs=60: h.wait(task, yours, secs=secs)
        at_work = lambda task: h.wait(task, lambda v: v["task"]["step"] == "review" and (v["workflow"]["running"] or {}).get("action") == "start_agent"
                                      and v["check"] and v["check"]["state"] == "running", secs=60)

        # The check fails while the agent reads: its turn is ended, and the item goes back at once, twice (the page stays undated).
        undated = project("repo-sr-undated", "sleep 2; grep -q dated page.txt || { echo 'test page::has_a_date ... FAILED'; exit 1; }")
        a = start(undated, "Fails first", "slow")
        v = end(a, 38)
        cut = turns(v)[1]
        check(way(a) == ["build", "review", "build", "review", "decide"] and ran(a)[0] == "failed", "a check that failed ends the reader, and the item goes back without waiting for it", json.dumps([way(a), ran(a), turns(v)]))
        check(cut == ("stopped", "ended early: the project's check had failed already") and any("had failed already, so the agent's turn was ended" in n for n in notes(v)),
              "the item says why the turn was ended", json.dumps([cut, notes(v)])[:900])
        back = prompts(v)[2]
        check("page::has_a_date" in back and "did not read this commit to its end" in back and "reported" not in back, "the next agent is told what the check said, and that nobody read to the end", back)
        stops = [(e["actor"], e["detail"].get("program_was_running")) for e in h.entries("session.stop", task=a)]
        check(stops and all(who == "workroom" for who, _ in stops), "the record says that Workroom ended the turn, not the person", json.dumps(stops))

        # The second round changed nothing: the old failure does not end the reader's turn at its start, the check runs once more.
        unread = lambda: [e for e in h.entries("workflow.action", task=a) if e["detail"].get("result") == "not needed"]
        check(ran(a) == ["failed"] * 2 and len(v["turns"]) == 4 and turns(v)[3] == cut and not unread() and sum("so it runs once more" in n for n in notes(v)) == 1,
              "a failure that was followed is looked at once more beside the reader", json.dumps([ran(a), turns(v), notes(v)])[:1500])

        # The person sends the item there again: the old failure settles the step as before, and the item says what helps.
        helps = lambda v: [(e["data"]["text"], e["data"].get("warn")) for e in v["events"] if e["kind"] == "note" and "(Run the check)" in e["data"].get("text", "")]
        check(helps(v) == [], "a step an agent's outcome led to, settled by an old failure, says nothing new to the person", json.dumps(helps(v)))
        h.ok("POST", f"/api/tasks/{a}/outcome", {"word": "again"})
        v = h.wait(a, lambda v: len(way(a)) > 6 and yours(v), secs=60)
        check(helps(v) == [("The project's check failed on this version before, so this step's agent was not started. If that was not the work's doing, run the check again (Run the check), then choose this again.", True)],
              "a person's choice that an old failure settles says so once, with what helps", json.dumps([way(a), notes(v)])[:1500])
        check(way(a)[5:] == ["review", "build", "review", "build", "review", "decide"] and len(ran(a)) == 2 and len(v["turns"]) == 6 and len(unread()) == 3,
              "after two failures of one commit only the builder is called, and the check is not run again by itself", json.dumps([way(a), ran(a), turns(v)]))

        # A check that ended with no result is told as that, not as a failure.
        unsure = project("repo-sr-unsure", "true & echo began")
        u = start(unsure, "No result", "unsure")
        v = end(u)
        check(way(u) == ["build", "review", "decide"] and ran(u) == ["unsure"] and helps(v) == [], "a check without a result settles the step, and says nothing new where no person chose it", json.dumps([way(u), ran(u), notes(v)])[:900])
        # Looked at once more, and then known.
        for times in (1, 2):
            h.ok("POST", f"/api/tasks/{u}/outcome", {"word": "again"})
            v = h.wait(u, lambda v: len(way(u)) > 2 + 2 * times and yours(v), secs=60)
        check(way(u)[3:] == ["review", "decide"] * 2 and ran(u) == ["unsure"] * 2 and len(helps(v)) == 1 and helps(v)[0][0].startswith("The project's check gave no result on this version before, so"),
              "a person's choice that a check without a result settles says that", json.dumps([way(u), helps(v)]))

        # The agent wants changes while the check runs: the check is stopped and the item goes back.
        endless = project("repo-sr-endless", "sleep 60")
        b = start(endless, "Changes first", "changes")
        end(b, 45)
        # The item does not wait for the check it stopped, so it may rest a moment before that check has ended.
        v = h.wait(b, lambda v: v["check"]["state"] != "running" and ran(b), secs=20)
        check(way(b) == ["build", "review", "build", "review", "decide"] and set(ran(b)) == {"stopped"}, "an agent that wants changes ends the check", json.dumps([way(b), ran(b)]))
        back = prompts(v)[2]
        check("had not ended when the agent of the step" in back and "is not known" in back and "passed on" not in back, "the next agent is told that the check says nothing", back)
        stops = [e["actor"] for e in h.entries("check.stop", task=b)]
        check(stops and set(stops) == {"workroom"} and v["check"]["state"] == "stopped", "a stopped check is no failed one", json.dumps([stops, v["check"]]))

        # A stopped check answers nobody: the next step that asks for the check of the same commit runs it anew.
        short = project("repo-sr-short", GATE)  # held, so no agent has to be faster than a check
        c = start(short, "Asked again", "proof")
        h.wait(c, lambda v: v["task"]["step"] == "proof", secs=60)
        open_gates_until(h, lambda: "passed" in ran(c), "the check that was asked for again to pass")
        v = end(c)
        check(way(c) == ["build", "review", "proof", "ready"] and ran(c) == ["stopped", "passed"], "a stopped check is run anew where a later step needs it", json.dumps([way(c), ran(c), v["workflow"]["why"]]))

        # A word that is not listed waits for the other, as without the key.
        d = start(short, "Approved", "quick")
        h.wait(d, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "done", secs=60)
        open_gates_until(h, lambda: ran(d), "its check to pass")
        v = end(d)
        check(way(d) == ["build", "review", "ready"] and ran(d) == ["passed"], "a word that settles nothing waits for the check", json.dumps([way(d), ran(d)]))

        # The person's Stop goes before all of it: the check then moves nothing.
        late = project("repo-sr-late", "sleep 5; exit 1")
        e = start(late, "Stopped by hand", "slow")
        at_work(e)
        h.ok("POST", f"/api/tasks/{e}/stop")
        until(lambda: ran(e), "the check to end")
        v = end(e)
        check(way(e) == ["build", "review"] and "stopped by a person" in v["workflow"]["why"], "an item whose turn the person stopped stays, though the check fails", json.dumps([way(e), v["workflow"]["why"]]))

        # An agent that still waits in line for room is not started any more: another item has its account's only place meanwhile.
        other = h.new_task(late, "sleep 60", title="Has the place")
        h.ok("POST", f"/api/tasks/{other}/start")
        (root / "prompts" / "build.md").write_text("sleep 4\nmd I built it.\noutcome done\n")
        f = start(late, "Waits in line", "slow")
        for t in (other, f):
            h.wait(t, lambda v: v["task"]["state"] == "working", secs=30)
        cfg.write_text((cfg.read_text() if cfg.exists() else "") + '\n[agent]\nturns_at_once = "claude=1"\n')
        h.wait(f, lambda v: v["task"]["step"] == "review" and v["task"]["line"], secs=40)
        v = h.wait(f, lambda v: v["task"]["step"] == "build", secs=40)
        check(len(v["turns"]) == 1 and any("which waited in line, is not started" in n for n in notes(v)), "an agent that waits in line is not started once the check has failed", json.dumps([turns(v), notes(v)])[:900])
        h.ok("POST", f"/api/tasks/{other}/stop")
        v = end(f)
        check(way(f) == ["build", "review", "build", "review", "decide"] and len(v["turns"]) == 3, "and the item goes on as from any failed check", json.dumps([way(f), turns(v)]))
    except Exception:  # noqa: BLE001 -- a part that breaks is a failed check, with why
        import traceback
        check(False, "the stop_rest part ran to its end", traceback.format_exc())
