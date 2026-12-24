"""The flow check's `cut_between` part, in a Workroom of its own: `flow.py WORKROOM --only cut_between` runs it alone.
What the parts share is in flowlib.py."""
import signal, time
from flowlib import check, new_repo, rested, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/between.rs crates/workroom/src/engine/stopping.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/turn/after.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 25
def cut_between(base, others):
    """Workroom ends in the moment between two things of a workflow: an agent's turn has ended and the workflow has not
    taken it up, or it has moved the item and not begun on what the new step does. Ended hard, it says so on the item at
    the next start and waits for the person. Told to stop, it lets the workflow come to rest first, but not for long."""
    # While the first file is there a turn that has ended goes no further, and while the second is there a move does not:
    # each writes `waits` into its file when it stops.
    ended, moved = base / "cb-ended", base / "cb-moved"
    try:
        cfg = base / "cb-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nbuild-rule\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("waitfor go\noutcome done\n")
        (root / "prompts" / "next.md").write_text("md I read it.\noutcome done\n")
        h = Workroom(base / "h-cb", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_ENDED_HOLD": str(ended), "WORKROOM_TEST_MOVED_HOLD": str(moved)}).start()
        others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cb"))})["id"]
        works = {"on": {"enter": ["start_agent"], "turn_end": ["use_outcome"]}, "agent": "builder"}
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("cut", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", prompt="prompts/build.md", outcomes={"done": "mine"}, **works),
            step_yaml("first", "Read twice", "active", prompt="prompts/build.md", outcomes={"done": "second"}, **works),
            step_yaml("second", "Read again", "active", prompt="prompts/next.md", outcomes={"done": "mine"}, **works),
            step_yaml("talk", "Talking", "active", agent="builder", on={"turn_end": ["use_outcome"]}, outcomes={"done": "mine"}),
            step_yaml("plain", "Nothing follows", "active", agent="builder", outcomes={"done": "mine"}),
            step_yaml("mine", "Waiting for me", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"go": "finished"}),
            step_yaml("finished", "Finished", "done"))})

        def item(title, step):
            t = h.new_task(p, "say hi" if step in ("first", "build") else "waitfor go\noutcome done", title=title, workflow="cut")
            h.move(t, step)
            return t
        stops = lambda file: until(lambda: file.read_text() == "waits", f"the Workroom to stop at {file.name}", secs=20, every=0.02)
        turn_over = lambda t: h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "done")
        said = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note" and "Workroom ended" in e["data"].get("text", "")]
        cut = lambda t: h.entries("workflow.interrupted", task=t)

        def in_the_middle(what):
            """Four items: one whose turn, started by its step, has just ended, one the same for a turn the person
            started, one the workflow has just moved, and one whose turn nothing follows."""
            quick, asked, goes, plain = (item(f"{what} {n}", s) for n, s in (("a", "first"), ("b", "talk"), ("c", "build"), ("d", "plain")))
            for t in (asked, plain):
                h.ok("POST", f"/api/tasks/{t}/start")
            for t in (quick, asked, plain):
                h.wait(t, lambda v: v["task"]["state"] == "working")
            # No turn starts while a move is held, so each of theirs has begun by now.
            moved.write_text("")
            h.go(goes)
            stops(moved)
            ended.write_text("")
            for t in (quick, asked, plain):
                h.go(t)
                turn_over(t)
            stops(ended)
            return quick, asked, goes, plain

        rests = item("At rest", "mine")
        h.wait(rests, lambda v: v["workflow"]["waiting"])
        quick, asked, goes, plain = in_the_middle("Ended hard")
        h.kill(signal.SIGKILL)
        ended.unlink(); moved.unlink()
        h.start()
        views = {t: h.task(t) for t in (quick, asked, goes, plain, rests)}
        for t, step, words in ((quick, "first", "right after its agent's turn had ended"), (asked, "talk", "right after its agent's turn had ended"),
                               (goes, "mine", "while the workflow was at work on this item")):
            v = views[t]
            w = v["workflow"]
            check(v["task"]["step"] == step and w["needs_person"] and not w["busy"] and words in w["why"] and len(said(v)) == 1 and len(cut(t)) == 1,
                  f"an item in {step!r} that a hard end of Workroom caught between two things waits for the person after the start, with why",
                  (v["task"]["step"], w, said(v)))
        check(all(views[t]["task"]["state"] == "idle" for t in (quick, asked, plain)), "and none of them says that its agent works still",
              [views[t]["task"]["state"] for t in (quick, asked, plain)])
        check(all(not views[t]["workflow"]["needs_person"] and not said(views[t]) and not cut(t) for t in (plain, rests)),
              "one whose turn nothing follows, and one that waits for the person already, are left as they were",
              [(views[t]["workflow"], said(views[t])) for t in (plain, rests)])
        h.ok("POST", f"/api/tasks/{asked}/outcome", {"word": "done"})
        v = h.wait(asked, lambda v: v["task"]["step"] == "mine" and rested(v) and v["workflow"]["waiting"])
        check(not v["workflow"]["needs_person"], "and it goes on by the person's word, as ever", v["workflow"])

        quick, asked, goes, plain = in_the_middle("Told to stop")
        h.proc.send_signal(signal.SIGTERM)
        time.sleep(0.5)
        waited = h.proc.poll() is None
        ended.unlink(); moved.unlink()
        h.proc.wait(timeout=10)
        h.start()
        views = {t: h.wait(t, lambda v: rested(v) and v["workflow"]["waiting"], secs=30) for t in (quick, asked, goes)}
        check(waited and all(v["task"]["step"] == "mine" and not v["workflow"]["needs_person"] and not said(v) and not cut(t) for t, v in views.items()),
              "a Workroom that is told to stop lets the workflow come to rest first: each item goes on to where it asks the person",
              (waited, [(v["task"]["step"], v["workflow"], said(v)) for v in views.values()]))

        # One that does not come to rest holds the end up for a few seconds only, and is said as after a hard end.
        quick, asked, goes, plain = in_the_middle("Never rests")
        began = time.time()
        h.proc.send_signal(signal.SIGTERM)
        h.proc.wait(timeout=20)
        took = time.time() - began
        ended.unlink(); moved.unlink()
        h.start()
        views = [h.task(t) for t in (quick, asked, goes)]
        check(took < 12 and all(v["workflow"]["needs_person"] and len(said(v)) == 1 for v in views),
              "one that hangs in the middle keeps Workroom from its end for a few seconds only, and its item says what was cut",
              (took, [v["workflow"] for v in views]))
    finally:
        for file in (ended, moved):
            file.unlink(missing_ok=True)
