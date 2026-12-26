"""The flow check's `stall` part, in a Workroom of its own: `flow.py WORKROOM --only stall` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import check, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom


# seconds: 26
def stall(base, others):
    """A step's time limit: an item that stays in a step with `stall_after` longer than it allows, with nothing
    running, is moved by the workflow to the step's `on_stall`. A running turn is never cut: the time counts from
    its end. The clock is moved by the test clock file, which the clock thread reads every second here."""
    try:
        cfg = base / "st-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "work.md").write_text("say working\noutcome done\n")
        (root / "prompts" / "slow.md").write_text("say slow-start\nsleep 120\noutcome done\n")
        clock = base / "st-clock"
        clock.write_text("0")
        # While this file is there no workflow takes up the end of a turn: it says `waits` once one would.
        ended = base / "st-ended"
        h = Workroom(base / "h-st", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_FOLLOW_HOLD": str(ended)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-st"))})["id"]
        add = lambda text: h.call("POST", "/api/orgs/default/workflows", {"text": text})
        step = lambda task: h.task(task)["task"]["step"]
        ahead = lambda secs: clock.write_text(str(secs))

        # What the file may say, and what it may not.
        for steps, said in [
            ([step_yaml("a", "A", "waiting", stall_after="1h"), step_yaml("b", "B", "done")], "stall_after and on_stall go together"),
            ([step_yaml("a", "A", "waiting", stall_after="2x", on_stall="b"), step_yaml("b", "B", "done")], 'stall_after "2x" must be a whole number of minutes, hours or days'),
            ([step_yaml("a", "A", "waiting", stall_after="31d", on_stall="b"), step_yaml("b", "B", "done")], 'stall_after "31d" must be'),
            ([step_yaml("a", "A", "waiting", stall_after="1h", on_stall="a"), step_yaml("b", "B", "done")], "on_stall names the step itself"),
            ([step_yaml("a", "A", "waiting"), step_yaml("b", "B", "done", stall_after="1h", on_stall="a")], "a final step has no time limit"),
            ([step_yaml("a", "A", "waiting", stall_after="1h", on_stall="gone"), step_yaml("b", "B", "done")], 'on_stall names the step "gone", which is not there'),
        ]:
            status, got = add(workflow_yaml("wrong", "a", *steps))
            check(status == 400 and said in got.get("error", ""), f"a time limit the file gets wrong is refused: {said}", json.dumps(got)[:400])

        status, got = add(workflow_yaml("timed", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("work", "Working", "active", agent="builder", prompt="prompts/work.md",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "wait"}),
            step_yaml("wait", "Waiting for my OK", "waiting", stall_after="1h", on_stall="late",
                      on={"enter": ["wait_for_person"]}, outcomes={"approve": "end"}),
            step_yaml("slow", "Slow", "active", agent="builder", prompt="prompts/slow.md", stall_after="1m", on_stall="late",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("brief", "Brief", "active", agent="builder", prompt="prompts/work.md", stall_after="1m", on_stall="late",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("late", "Too late", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"retry": "wait", "stop": "end"}),
            step_yaml("end", "End", "done")))
        wf = h.ok("GET", "/api/orgs/default/workflows/timed")
        steps = {s["id"]: s for s in wf["workflow"]["steps"]}
        check(status == 200 and steps["wait"].get("stall_after") == "1h" and steps["wait"].get("stall_secs") == 3600 and steps["wait"].get("on_stall") == "late"
              and {"from": "wait", "to": "late", "word": "", "kind": "on_stall", "back": False} in wf.get("edges", []),
              "a step says how long an item may stay in it and where it then goes, and the graph has that arrow", json.dumps({"wait": steps.get("wait"), "edges": wf.get("edges")})[:700])

        # A wait nobody answers: within the limit it stays, past it the workflow moves it on.
        t = h.new_task(pa, "Do the work.", title="Timed", workflow="timed")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "work"})
        h.wait(t, lambda v: v["task"]["step"] == "wait" and rested(v), secs=60)
        ahead(1800)
        time.sleep(4)
        check(step(t) == "wait", "an item within its step's time limit stays where it is", step(t))
        ahead(3700)
        v = h.wait(t, lambda v: v["task"]["step"] == "late" and rested(v), secs=30)
        stalled = [e["detail"] for e in h.entries("workflow.stalled", task=t)]
        moves = [(e["detail"]["from"], e["detail"]["to"], e["detail"].get("by")) for e in h.entries("task.move", task=t)]
        check(len(stalled) == 1 and stalled[0]["step"] == "wait" and stalled[0]["to"] == "late" and stalled[0]["stall_after"] == "1h"
              and stalled[0]["waiting"] == "asked" and moves[-1] == ("wait", "late", "stall_after")
              and any("stayed in Waiting for my OK for 1h with nothing running" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
              "an item that stayed past its step's time limit is moved to on_stall by the workflow, in the record first, and the item says why",
              json.dumps({"stalled": stalled, "moves": moves, "notes": [e["data"].get("text") for e in v["events"] if e["kind"] == "note"][-3:]})[:900])
        time.sleep(3)
        check(step(t) == "late" and len(h.entries("workflow.stalled", task=t)) == 1, "a step with no time limit keeps the item", step(t))

        # A running turn is not cut, however long it runs: the time counts from its end.
        s = h.new_task(pa, "Take your time.", title="Slow", workflow="timed")
        h.ok("POST", f"/api/tasks/{s}/move", {"step": "slow"})
        h.wait(s, lambda v: any(x["state"] == "running" for x in v["turns"]) and "slow-start" in says(v), secs=60)
        ahead(3700 + 600)
        time.sleep(4)
        v = h.task(s)
        check(v["task"]["step"] == "slow" and any(x["state"] == "running" for x in v["turns"]) and not h.entries("workflow.stalled", task=s),
              "a running turn is never cut by the time limit", json.dumps(v["turns"])[:400])
        h.ok("POST", f"/api/tasks/{s}/stop", {})
        v = h.wait(s, lambda v: v["task"]["step"] == "late" and rested(v), secs=30)
        stalled = [e["detail"] for e in h.entries("workflow.stalled", task=s)]
        check(len(stalled) == 1 and stalled[0]["step"] == "slow" and stalled[0]["last_turn_state"] in ("stopped", "interrupted", "cancelled", "error")
              and stalled[0]["since"] >= v["turns"][0]["ended_ts"] - 1,
              "once the turn has ended the time counts from its end, and the record says what the last turn came to",
              json.dumps({"stalled": stalled, "turns": v["turns"]})[:700])

        # A turn that is over, whose outcome the workflow has not taken up yet, while the clock is far past the limit (the
        # computer slept just then): the outcome comes first.
        b = h.new_task(pa, "Be brief.", title="Brief", workflow="timed")
        ended.write_text("")
        h.ok("POST", f"/api/tasks/{b}/move", {"step": "brief"})
        until(lambda: ended.read_text() == "waits", "the end of the turn to wait for its workflow", 60)
        time.sleep(3)
        held = step(b)
        ended.unlink()
        v = h.wait(b, lambda v: v["task"]["step"] != "brief" and rested(v), secs=30)
        check(held == "brief" and v["task"]["step"] == "end" and not h.entries("workflow.stalled", task=b),
              "an item whose agent has just finished is not called stalled: what its agent said is followed", json.dumps([held, v["task"]["step"]]))
        check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
    except Exception as e:
        check(False, "the stall part ran to its end", repr(e))
