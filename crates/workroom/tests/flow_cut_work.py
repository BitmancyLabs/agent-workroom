"""The flow check's `cut_work` part, in a Workroom of its own: `flow.py WORKROOM --only cut_work` runs it alone.
What the parts share is in flowlib.py."""
import signal, time
from flowlib import check, idle, new_repo, says, until, Workroom


# seconds: 20
def cut_work(base, others):
    """The page opens before the work of turns the last stop cut is brought back, and a task whose work takes long
    to bring back holds up no other: seen with one task's made slow on purpose. Meanwhile that task counts as working:
    a message to it waits in line, it cannot be finished, and a stop keeps it from going on by itself."""
    try:
        h = Workroom(base / "h-cw").start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cw"))})["id"]

        def cut(title):
            name = title.lower()
            return h.new_task(p, f"writenow {name}.txt {name}\nsleepfirst 120\nsay {name} is done", title=title, mode="accept-edits", start=True)
        slow, stopped, quick = cut("Slow"), cut("Stopped"), cut("Quick")
        for t in (slow, stopped, quick):
            until(lambda: list((h.home / "sessions").glob(f"s*/work/{h.task(t)['task']['title'].lower()}.txt")), "each agent to have written its file", 30, 0.1)
            # And Workroom to have heard it: one cut before its conversation is known starts it anew, and sleeps again.
            h.wait(t, says)
        h.kill(signal.SIGTERM)
        # What a copy that a stop cut had staged, beside the worktrees.
        staged = h.home / "worktrees" / ".workroom-incoming-1-1"
        staged.mkdir(); (staged / "0").write_text("half")

        # Held until the files here are taken away, however long the start and the quick one's turn take.
        held = [base / f"cw-hold-{t}" for t in (slow, stopped)]
        for hold in held:
            hold.write_text("")
        h.env["WORKROOM_TEST_SLOW_BRING_BACK"] = f"{slow}:{held[0]},{stopped}:{held[1]}"
        began = time.time()
        h.start(back=False)
        took = time.time() - began
        left = h.cut_work()
        check(left >= 2, "the page answers while the work of cut turns is still being brought back, and health says of how many tasks",
              f"{took:.1f} s, {left} left")
        v = h.wait(quick, lambda v: idle(v) and len(v["turns"]) == 2)
        check([t["state"] for t in v["turns"]] == ["interrupted", "done"] and "quick is done" in says(v) and h.cut_work() == 2,
              "a task whose work is back goes on at once: it does not wait for the others", str([t["state"] for t in v["turns"]]))
        v = h.task(slow)
        check(v["task"]["state"] == "working" and [t["state"] for t in v["turns"]] == ["running"],
              "a task whose work is not back yet still counts as working", v["task"]["state"])
        h.prompt(slow, "say asked meanwhile")
        v = h.task(slow)
        status, said = h.finish(slow)
        check(len(v["queued"]) == 1 and len(v["turns"]) == 1 and status == 409, "a message to it waits in line, and it cannot be finished",
              f"{status} {said} {v['queued']}")
        answer = h.ok("POST", f"/api/tasks/{stopped}/stop")
        check(answer == {"ok": True, "stopped": ["cut_turn"]}, "a stop says that it stopped a cut turn whose work is on the way back", str(answer))
        check(h.cut_work() == 2, "both were asked while their work was on the way back", str(h.cut_work()))
        for hold in held:
            hold.unlink()

        until(lambda: h.cut_work() == 0, "all work to be back", 30, 0.1)
        v = h.wait(slow, lambda v: idle(v) and says(v)[-1:] == ["asked meanwhile"], secs=40)
        back = [e["detail"] for e in h.entries("workroom.recover", task=slow)]
        said = says(v)
        check([t["state"] for t in v["turns"]][:2] == ["interrupted", "done"] and not v["queued"] and said.index("slow is done") < said.index("asked meanwhile")
              and len(back) == 1 and back[0]["recovered_commit"] and back[0]["starts_again"],
              "its work comes back and is committed, the cut turn goes on, and the message goes after it", str(says(v)) + str(back))
        time.sleep(3)  # long enough for a look at the clock, which starts cut turns again
        v = h.task(stopped)
        back = [e["detail"] for e in h.entries("workroom.recover", task=stopped)]
        check(idle(v) and [t["state"] for t in v["turns"]] == ["interrupted"] and back[0]["recovered_commit"] and not back[0]["starts_again"],
              "one the person stopped meanwhile has its work back and does not go on by itself", str(v["turns"])[:300] + str(back))
        v = (h.prompt(stopped, "say on again"), h.wait(stopped, lambda v: idle(v) and len(v["turns"]) == 2))[1]
        check("on again" in says(v), "and it goes on when it is written to", str(says(v)))
        check(not staged.exists(), "what a copy that a stop cut had staged is removed", str(staged))
    except Exception as e:
        check(False, "the cut_work part ran to its end", repr(e))
