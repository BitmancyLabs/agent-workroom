"""The flow check's `beside` part, in a Workroom of its own: `flow.py WORKROOM --only beside` runs it alone.
What the parts share is in flowlib.py."""
import json, signal
from flowlib import check, GATE, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, Workroom


# seconds: 90
def beside(base, others):
    """`beside: [run_check]`: the project's check runs while the step's agent reads the same commit. The item moves once,
    when both have ended, by the check where it did not pass and by the agent's word where it did, whichever ended first;
    the next agent is told both; and each side is stopped alone."""
    try:
        cfg = base / "be-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        for name in ("builder", "reviewer"):
            (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h = Workroom(base / "h-be", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

        def project(name, command):
            p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
            if command:
                h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "when": "asked"})
            return p

        def flow(id, reads, **ways):
            """The reader takes `reads`, and the item goes back to the builder once."""
            (root / "prompts" / f"{id}.md").write_text(reads)
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=2, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "review"}),
                step_yaml("review", "In review", "active", agent="reviewer", prompt=f"prompts/{id}.md", access="read", beside="[run_check]",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                          outcomes={"approve": "ready", "changes": "build", "failed": "build", **ways}),
                step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
                step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"build": "build"}),
                step_yaml("finished", "Finished", "done"))})
        flow("quick", "md Read.\noutcome approve\n")
        flow("slow", "sleep 5\nmd I read it all.\noutcome approve\n")
        flow("held", "waitfor go\nmd I read it all.\noutcome approve\n")
        flow("changes", "md The end is weak.\noutcome changes\n")
        flow("wrong-word", "md Read.\noutcome failed\n")

        def start(p, title, workflow, prompt="writenow page.txt draft"):
            task = h.new_task(p, prompt, title=title, workflow=workflow)
            h.move(task, "build")
            return task
        way = lambda task: [e["detail"]["to"] for e in h.entries("task.move", task=task)]
        ran = lambda task: [(e["detail"]["by"], e["detail"]["state"]) for e in h.entries("check.run", task=task)]
        prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        yours = lambda v: rested(v) and (v["task"]["step"] in ("ready", "decide") or v["workflow"]["needs_person"])
        end = lambda task: h.wait(task, yours, secs=90)
        now = lambda v: v["workflow"]["running"] or {}
        checks = lambda v: bool(v["check"]) and v["check"]["state"] == "running"
        both = lambda task: h.wait(task, lambda v: v["task"]["step"] == "review" and now(v).get("action") == "start_agent" and checks(v), secs=60)

        # The agent is done first: its word waits for the check, and is followed once that has passed.
        longer, gated = project("repo-be-longer", "sleep 5"), project("repo-be-gated", GATE)
        a = start(gated, "Check is slower", "quick")
        v = h.wait(a, lambda v: now(v).get("said"), secs=60)
        check(now(v)["action"] == "run_check" and now(v)["said"]["word"] == "approve" and v["task"]["step"] == "review" and checks(v) and v["workflow"]["offered"],
              "the agent's word waits for the check that still runs", json.dumps(v["workflow"])[:700])
        open_gate(h)
        v = end(a)
        check(way(a) == ["build", "review", "ready"] and ran(a) == [("workflow", "passed")], "the check passed, so the item goes where the agent's word leads, once", json.dumps([way(a), ran(a)]))
        told = prompts(v)[1]
        check("looks at this same commit beside you" in told and told.rstrip().endswith("one of: approve, changes."), "the agent is told of the check beside it, and offered only its own words", told)

        # The check is done first, and failed: nothing moves until the agent has ended, then the check goes before its word.
        dated = project("repo-be-dated", "grep -q dated page.txt || { echo 'test page::has_a_date ... FAILED'; echo 'writenow page.txt dated'; exit 1; }")
        b = start(dated, "Check fails first", "held")
        v = h.wait(b, lambda v: v["check"] and v["check"]["state"] == "failed", secs=60)
        early = (v["task"]["step"], v["task"]["state"], way(b))
        h.go(b)
        h.wait(b, lambda v: len(v["turns"]) == 4 and v["turns"][-1]["state"] == "running", secs=60)
        h.go(b)
        v = end(b)
        check(early == ("review", "working", ["build", "review"]), "a check that failed leaves the agent to its end", str(early))
        check(way(b) == ["build", "review", "build", "review", "ready"] and [s for _, s in ran(b)] == ["failed", "passed"],
              "then the item goes where failed leads, though the agent approved; mended, both pass", json.dumps([way(b), ran(b)]))
        back = prompts(v)[2]
        check("failed on the item's last commit" in back and "page::has_a_date" in back and "read the same commit and reported `approve`" in back,
              "the builder is told in one go what the check said and what the agent said", back)
        events = [e["data"] for e in v["events"]]
        check(not any("check_held" in d for d in events) and [d.get("workflow") for d in events if d.get("state") == "failed" and "check" in d] == [True],
              "nothing else acts on the failed check", json.dumps([d for d in events if "check_held" in d])[:600])

        # The check passes and the agent wants changes, twice: the limit on tries counts each step once a round.
        fine = project("repo-be-fine", "true")
        c = start(fine, "Changes", "changes")
        v = end(c)
        check(way(c) == ["build", "review", "build", "review", "decide"] and "passed on the item's last commit" in prompts(v)[2] and "reported `changes`" in prompts(v)[2],
              "where the check passed the agent's word leads, and one round is one visit", json.dumps([way(c), prompts(v)[2:3]]))

        # A word of the check's is none of the agent's: it is asked once more, then the item waits for the person.
        d = start(fine, "The check's word", "wrong-word")
        v = end(d)
        asked = prompts(v)
        check(v["task"]["step"] == "review" and v["workflow"]["needs_person"] and len(asked) == 3 and "is what the project's check says here" in asked[2]
              and asked[2].rstrip().endswith("one of: approve, changes."), "the agent cannot speak for the check", json.dumps([v["workflow"]["why"], asked[2:]])[:900])

        # It could not run: the person is told so, and what the agent said.
        broken = project("repo-be-broken", "no-such-program-at-all")
        e = start(broken, "Broken", "quick")
        v = end(e)
        why = v["workflow"]["why"]
        check(v["task"]["step"] == "review" and v["workflow"]["needs_person"] and "could not run" in why and "reported approve" in why, "a check that could not run is not taken as passed because the agent approved", why)

        # The person stops the check alone: the agent works on, and the item then waits for the person.
        endless = project("repo-be-stop", "sleep 60")
        g = start(endless, "Check stopped", "held")
        both(g)
        h.ok("POST", f"/api/tasks/{g}/check/stop")
        v = h.wait(g, lambda v: not checks(v), secs=20)
        still = (v["task"]["state"], v["task"]["step"], v["check"]["state"], v["check"]["why"])
        h.go(g)
        v = end(g)
        check(still == ("working", "review", "error", "a person stopped it"), "a stopped check leaves the agent at work", str(still))
        check(v["workflow"]["why"].startswith("you stopped the project's check (") and "reported approve" in v["workflow"]["why"] and len(ran(g)) == 1, "then the item waits for the person with both, and no other check starts", json.dumps([v["workflow"]["why"], ran(g)]))
        again = h.call("POST", f"/api/tasks/{g}/check/stop")
        check(again[0] == 409, "with no check that runs there is nothing to stop", str(again))

        # The same once the agent has said its word and only the check still runs.
        o = start(endless, "Check stopped late", "quick")
        v = h.wait(o, lambda v: now(v).get("said") and checks(v), secs=60)
        offered = v["workflow"]["can_stop_check"]
        h.ok("POST", f"/api/tasks/{o}/check/stop")
        v = end(o)
        check(offered and "you stopped the project's check (" in v["workflow"]["why"] and "reported approve" in v["workflow"]["why"], "the check can be stopped after the agent's word too", json.dumps([offered, v["workflow"]["why"]]))

        # The person stops the agent alone: the check runs to its end and moves nothing. Run again, the step begins both anew.
        i = start(gated, "Agent stopped", "held")
        both(i)
        h.ok("POST", f"/api/tasks/{i}/stop")
        v = h.wait(i, lambda v: v["task"]["state"] != "working", secs=20)
        goes = checks(v)
        open_gate(h)
        until(lambda: ran(i), "the check to end")
        v = end(i)
        check(goes and ran(i) == [("workflow", "passed")] and v["task"]["step"] == "review" and "did not finish" in v["workflow"]["why"], "a stopped agent leaves the check to its end, which moves nothing", json.dumps([goes, ran(i), v["workflow"]["why"]]))
        h.move(i, "review", again=True)
        both(i); h.go(i); open_gate(h)
        v = end(i)
        check(v["task"]["step"] == "ready" and len(ran(i)) == 2, "run again, the step begins both anew", json.dumps([way(i), ran(i)]))

        # A restart in the middle of both.
        j = start(longer, "Restarted", "slow")
        both(j)
        h.kill(signal.SIGTERM); h.start()
        v = end(j)
        check(way(j) == ["build", "review", "ready"] and ran(j)[-1] == ("workflow", "passed"), "both go on after a restart", json.dumps([way(j), ran(j), v["workflow"]["why"]]))

        # A message of the person's while the agent's word waits: its answer is no word, so the one before stands.
        m = start(gated, "Written to", "quick")
        h.wait(m, lambda v: now(v).get("said"), secs=60)
        h.prompt(m, "say it was read too")
        h.wait(m, lambda v: len(v["turns"]) == 3 and v["turns"][-1]["state"] == "done", secs=60)
        open_gate(h)
        v = h.wait(m, lambda v: len(v["turns"]) == 3 and yours(v), secs=60)
        check(way(m) == ["build", "review", "ready"] and [s for _, s in ran(m)] == ["passed"], "a message meanwhile does not take the agent's word back", json.dumps([way(m), ran(m), v["workflow"]["why"]]))

        # The person stopped the check, and a restart cuts the agent: the stop still holds.
        n = start(longer, "Check stopped, restarted", "slow")
        both(n)
        h.ok("POST", f"/api/tasks/{n}/check/stop")
        h.wait(n, lambda v: not checks(v), secs=20)
        until(lambda: ran(n), "the stopped check to be in the record")
        h.kill(signal.SIGTERM); h.start()
        v = end(n)
        check(v["workflow"]["needs_person"] and v["workflow"]["why"].startswith("you stopped the project's check (") and len(ran(n)) == 1, "a check the person stopped is not run again after a restart", json.dumps([way(n), ran(n), v["workflow"]["why"]]))

        # One heavy command at once here: a check that still waits for its place is stopped as one that runs, and starts no more.
        text = cfg.read_text() if cfg.exists() else ""
        cfg.write_text(text + '\n[machine]\ncommands = "1"\n')
        first = start(endless, "Has the place", "slow")
        both(first)
        r = start(endless, "Waits for the place", "slow")
        v = h.wait(r, lambda v: v["task"]["step"] == "review" and v["task"]["command_waits"], secs=60)
        waited = v["workflow"]["can_stop_check"]
        h.ok("POST", f"/api/tasks/{r}/check/stop")
        v = end(r)
        ends = (v["check"]["state"], v["check"]["why"], v["task"]["command_waits"])
        h.ok("POST", f"/api/tasks/{first}/check/stop")
        end(first)
        check(waited and ends == ("error", "a person stopped it", None) and "you stopped the project's check (" in v["workflow"]["why"] and len(ran(r)) == 1, "a check that waits for its place can be stopped too", json.dumps([waited, ends, v["workflow"]["why"], ran(r)]))

        # No check to run: said before the agent takes a turn.
        k = start(project("repo-be-bare", ""), "No check", "quick")
        v = end(k)
        said = [w["text"] for w in h.ok("GET", "/api/orgs/default/workflows/quick")["warnings"]]
        check(v["task"]["step"] == "review" and "repo-be-bare has none" in v["workflow"]["why"] and len(prompts(v)) == 1 and said == [], "a project with no check is said before the agent begins", json.dumps([v["workflow"]["why"], said]))
    except Exception:  # noqa: BLE001 -- a part that breaks is a failed check, with why
        import traceback
        check(False, "the beside part ran to its end", traceback.format_exc())
