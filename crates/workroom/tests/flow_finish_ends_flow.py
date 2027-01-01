"""The flow check's `finish_ends_flow` part, in a Workroom of its own: `flow.py WORKROOM --only finish_ends_flow` runs it alone.
What the parts share is in flowlib.py."""
import http.client, json, urllib.error
from flowlib import check, new_repo, rested, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/workflows.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/track/marks.rs
# seconds: 30
def finish_ends_flow(base, others):
    """Finishing an item that waits in a step whose outcomes lead to one final `done` step moves it there, once, with no
    step run and even after a stop at `recorded`. With none or two different done steps it stays; one approved first gets
    no second move; and a later message that changes something reopens the step where work is done."""
    try:
        cut = base / "fef-cut"
        cfg = base / "fef-settings" / "config.toml"
        cfg.parent.mkdir()
        h = Workroom(base / "h-fef", {"WORKROOM_CONFIG": str(cfg),
                                      "WORKROOM_TEST_FINISH_CUT_FILE": str(cut)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-fef"))})["id"]
        waiting = lambda v: v["task"]["step"] == "wait" and v["task"]["state"] == "idle" and rested(v)
        moves = lambda t: h.entries("task.move", task=t)
        by = lambda t, who: [e for e in moves(t) if e["detail"].get("by") == who]
        new = lambda title, wf, file: h.new_task(pa, f"writenow {file} ok\nsay OUTCOME: done", title=title, workflow=wf)
        wait_in = lambda t: h.wait(t, waiting, secs=60)

        def flow(id, wait_outcomes, *done_steps):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "build",
                step_yaml("build", "Building", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "wait"}),
                step_yaml("wait", "Waiting for my OK", "waiting", on={"enter": ["wait_for_person"]}, outcomes=wait_outcomes),
                *done_steps)})

        flow("one-done", {"approve": "approved", "changes": "build"}, step_yaml("approved", "Approved", "done"))
        flow("two-done", {"good": "done-a", "great": "done-b", "changes": "build"},
             step_yaml("done-a", "Done A", "done"), step_yaml("done-b", "Done B", "done"))
        flow("no-done", {"failed": "build"})

        # 1. One final done step: finishing moves it there, once, and starts no agent.
        one = new("One done", "one-done", "one.txt")
        v1 = wait_in(one)
        turns_before = len(v1["turns"])
        starts_before = len(h.acted(one, "start_agent"))
        status, done = h.finish(one)
        v = h.task(one)
        note = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("moved", {}).get("by") == "finish"]
        check(status == 200 and done["ok"] and v["task"]["state"] == "merged" and v["task"]["step"] == "approved"
              and len(by(one, "finish")) == 1 and by(one, "finish")[0]["detail"]["category"] == "done"
              and len(v["turns"]) == turns_before and len(h.acted(one, "start_agent")) == starts_before
              and note == [{"text": "Moved from Waiting for my OK to Approved: its work is in.",
                            "moved": {"from": "wait", "to": "approved", "by": "finish"}}],
              "finishing while waiting with one done step moves the item there, records it once, and starts no agent",
              json.dumps([status, v["task"]["state"], v["task"]["step"], by(one, "finish"), note])[:500])

        # 2. Two different final done steps: merged, and it stays where it waits.
        two = new("Two done", "two-done", "two.txt")
        wait_in(two)
        status, _ = h.finish(two)
        v = h.task(two)
        check(status == 200 and v["task"]["state"] == "merged" and v["task"]["step"] == "wait" and not by(two, "finish"),
              "with two different done steps the finished item stays in its waiting step",
              json.dumps([status, v["task"]["state"], v["task"]["step"], by(two, "finish")]))

        # 3. No final done step (only failed -> build): merged, and it stays.
        none = new("No done", "no-done", "none.txt")
        wait_in(none)
        status, _ = h.finish(none)
        v = h.task(none)
        check(status == 200 and v["task"]["state"] == "merged" and v["task"]["step"] == "wait" and not by(none, "finish"),
              "with no done step the finished item stays in its waiting step",
              json.dumps([status, v["task"]["state"], v["task"]["step"], by(none, "finish")]))

        # 4. Approved first, then finished: one move by outcome, none by finish.
        four = new("Approved first", "one-done", "four.txt")
        wait_in(four)
        h.ok("POST", f"/api/tasks/{four}/outcome", {"word": "approve"})
        h.wait(four, lambda v: v["task"]["step"] == "approved" and rested(v))
        status, _ = h.finish(four)
        v = h.task(four)
        check(status == 200 and v["task"]["state"] == "merged" and v["task"]["step"] == "approved"
              and len(by(four, "outcome")) == 1 and not by(four, "finish"),
              "an item approved first and finished after has one move by outcome and none by finish",
              json.dumps([status, v["task"]["state"], v["task"]["step"], moves(four)]))

        # 5. Item 1 gets a message that changes something: reopened in build, not wait.
        h.prompt(one, "writenow extra.txt more\nsay OUTCOME: done")
        v = h.wait(one, lambda v: len(by(one, "reopen")) == 1 and rested(v), secs=60)
        reopen = by(one, "reopen")[0]["detail"]
        check(reopen["from"] == "approved" and reopen["to"] == "build",
              "a message that changes something reopens item 1 in the step where its work is done, not the waiting step",
              json.dumps(reopen))

        # 6. Stop at `recorded`, then start: merged, in the done step, one move by finish.
        six = new("Cut at recorded", "one-done", "six.txt")
        wait_in(six)
        cut.write_text("recorded")
        try:
            h.finish(six)
        except (urllib.error.URLError, OSError, http.client.HTTPException):
            pass
        h.proc.wait(timeout=30)
        h.start()
        v = h.wait(six, lambda v: v["task"]["state"] == "merged", secs=60)
        check(v["task"]["step"] == "approved" and len(by(six, "finish")) == 1,
              "after a stop at recorded and a restart, the item is merged in its done step with one move by finish",
              json.dumps([v["task"]["state"], v["task"]["step"], by(six, "finish")]))
        h.kill()
    except (AssertionError, KeyError, TypeError) as err:
        check(False, "the finish_ends_flow flow goes through", f"{type(err).__name__}: {err}")
