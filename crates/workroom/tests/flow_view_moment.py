"""The flow check's `view_moment` part, in a Workroom of its own: `flow.py WORKROOM --only view_moment` runs it alone.
What the parts share is in flowlib.py."""
import threading
from flowlib import check, new_repo, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/mod.rs crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/reading.rs crates/workroom/src/engine/actions/status.rs crates/workroom/src/engine/workflows.rs crates/workroom/src/engine/standing.rs
# seconds: 6
def view_moment(base, others):
    """What a task's view, its card on the board and the answer to where it stands say of a task is one moment's: a task read between a workflow's
    move into a step and what that step does on entering is said to be acted on by its workflow, not to be at rest in
    its new step and waiting for nobody, though the move has ended by the time the answer is put together."""
    # While the first file is there a move stops after it has written the task's new step, and while the second is
    # there a view or a board stops after it has read its rows; each writes `waits` into its file when it stops.
    # While the third is there, the reader of where a task stands stops before it reads the task's row.
    moved, viewed, stood = base / "vm-moved", base / "vm-viewed", base / "vm-stood"
    try:
        cfg = base / "vm-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nbuild-rule\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("waitfor go\noutcome done\n")
        h = Workroom(base / "h-vm", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MOVED_HOLD": str(moved),
                                     "WORKROOM_TEST_VIEW_HOLD": str(viewed), "WORKROOM_TEST_STANDING_HOLD": str(stood)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-vm"))})["id"]
        # An agent's turn ends with a word, the workflow moves the item on by itself, and the new step asks the person.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("ask", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md",
                      on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "mine"}),
            step_yaml("mine", "Waiting for me", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"go": "finished"}),
            step_yaml("finished", "Finished", "done"))})
        # A request that is held is open meanwhile and is given 30 seconds: two stops in a row stay under that.
        stops = lambda file: until(lambda: file.read_text() == "waits", f"the Workroom to stop at {file.name}", secs=10, every=0.02)

        def read_in_the_move(task, read):
            """What `read` answers when it has read the task between the workflow's move to `mine` and that step's
            asking, and says what it read only after the run of actions that moved it has ended."""
            h.move(task, "build")
            h.wait(task, lambda v: v["task"]["state"] == "working")
            moved.write_text("")
            h.go(task)         # the agent's turn ends with its word, and the workflow moves the item
            stops(moved)       # the task is in its new step, and the step has asked nobody yet
            viewed.write_text("")
            got = []

            def reads():
                try:
                    got.append(read())
                except Exception as e:  # said in the check below, not lost with the thread
                    got.append(("", {"failed": repr(e)[:300]}))
            reader = threading.Thread(target=reads, daemon=True)
            reader.start()
            stops(viewed)      # the read has the task's rows and has said nothing of them yet
            moved.unlink()
            # Where the task stands is asked of another reader, which nothing holds: it needs the person once the
            # step has asked and the run of actions holds the task no longer.
            # The reader's request is open meanwhile and is given 30 seconds, so the move gets fewer.
            until(lambda: h.ok("GET", f"/api/tasks/{task}/status")["needs_you"], "the move to end", secs=20, every=0.05)
            viewed.unlink()
            reader.join(60)
            return got[0] if got else ("", {"failed": "the read did not come back"})

        card = lambda task: [c for s in h.ok("GET", f"/api/board?project={pa}&workflow=ask")["steps"] for c in s["tasks"] if c["id"] == task][0]
        for where, read in (("task's view", lambda t: (lambda v: (v["task"]["step"], {**v["workflow"], "move": v["task"]["move"]}))(h.task(t))),
                            ("board's card", lambda t: (lambda c: (c["step"], c["status"]))(card(t)))):
            t = h.new_task(pa, "say hi", title=f"Read in a move by the {where}", workflow="ask")
            step, w = read_in_the_move(t, lambda: read(t))
            check(step == "mine" and w.get("busy") is True and not w.get("waiting"),
                  f"the {where} of a task read in the middle of a workflow's move says the workflow is acting on it, not that it is at rest in its new step",
                  f"step {step!r}, busy {w.get('busy')}, waiting {w.get('waiting')} {w.get('failed', '')}")
            if where == "task's view":
                check(w.get("move", {}).get("who") == "", "and it says that nobody has the next move, though the item waits for the person by then", str(w.get("move")))
            step, w = read(t)
            if where == "task's view":
                check(w["move"]["who"] == "you" and w["move"]["level"] == "stops", "read once the move has ended, the next move is the person's", str(w["move"]))
            check(step == "mine" and w["busy"] is False and w["waiting"] and (where != "task's view" or [o["word"] for o in w["offered"]] == ["go"]),
                  f"and read once the move has ended, the {where} says the item waits for the person", str(w)[:300])

        # Where a task stands (`GET /api/tasks/N/status`, what `workroom task wait` asks) looks at the task before a
        # person's move begins and reads its row after the move has written it: the other way round in time.
        t = h.new_task(pa, "say hi", title="Asked where it stands during a move", workflow="ask")
        status = lambda: h.ok("GET", f"/api/tasks/{t}/status")
        stood.write_text("")
        got = []

        def asks():
            try:
                got.append(status())
            except Exception as e:  # said in the check below, not lost with the thread
                got.append({"failed": repr(e)[:300]})
        asker = threading.Thread(target=asks, daemon=True)
        asker.start()
        stops(stood)       # the task is at rest, and its row is not read yet
        moved.write_text("")
        moving = []

        def moves():
            try:
                moving.append(h.call("POST", f"/api/tasks/{t}/move", {"step": "mine"})[0])
            except Exception as e:
                moving.append(repr(e)[:300])
        mover = threading.Thread(target=moves, daemon=True)
        mover.start()
        stops(moved)       # the task is in its new step, and the step has asked nobody yet
        stood.unlink()
        asker.join(60)
        said = got[0] if got else {"failed": "the answer did not come back"}
        check(said.get("standing") == "working" and said.get("needs_you") is False,
              "a task asked where it stands just as a move begins is said to be worked on, not to be at rest in the step it was moved to",
              str({k: said.get(k) for k in ("standing", "needs_you", "failed")}))
        moved.unlink()
        mover.join(60)
        said = until(lambda: (lambda s: s["needs_you"] and s)(status()), "the task to need the person", secs=20, every=0.05)
        check(moving == [200] and said["standing"] == "decide", "and asked once the move has ended, it waits for the person's word",
              f"the move was answered {moving}; it stands as {said.get('standing')}")
    except Exception as e:
        check(False, "the view_moment part ran to its end", repr(e)[:600])
    finally:
        # Nothing of the Workroom stays stopped at a file, whatever went wrong above.
        moved.unlink(missing_ok=True)
        viewed.unlink(missing_ok=True)
        stood.unlink(missing_ok=True)
