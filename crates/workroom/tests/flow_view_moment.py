"""The flow check's `view_moment` part, in a Workroom of its own: `flow.py WORKROOM --only view_moment` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, shutil, threading, time
from flowlib import check, new_repo, Workroom

# A workflow's move is held this long between its write and what the new step does on entering, and a view this long
# between reading the task and saying what it read. With four readers one behind the other, a task is read inside
# every move.
MOVED_MS, VIEW_MS, READERS = 400, 300, 4


# fits: crates/workroom/src/engine/reading.rs crates/workroom/src/engine/actions/status.rs crates/workroom/src/engine/workflows.rs
# seconds: 6
def view_moment(base, others):
    """What a task's view and the board's card say of a task is one moment's: a task read between a workflow's move
    into a step and what that step does on entering is said to be acted on, not to be at rest in its new step
    without waiting for anyone, though the move has ended by the time the answer is put together."""
    try:
        example = pathlib.Path(__file__).resolve().parents[3] / "docs" / "examples" / "workflows"
        cfg = base / "vm-settings" / "config.toml"
        root = cfg.parent
        for folder, names in (("agents", ("builder.md", "reviewer.md")), ("prompts", ("build.md", "review.md"))):
            (root / folder).mkdir(parents=True)
            for name in names:
                shutil.copy(example / folder / name, root / folder / name)
        (root / "workflows").mkdir()
        shutil.copy(example / "build-and-review.yaml", root / "workflows" / "build-and-review.yaml")
        (root / "prompts" / "build.md").write_text("writenow work.txt built\nmd I built work.txt.\noutcome done\n")
        (root / "prompts" / "review.md").write_text("read work.txt\nsay the reviewer read it\noutcome approve\n")
        h = Workroom(base / "h-vm", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MOVED_PAUSE_MS": str(MOVED_MS),
                                     "WORKROOM_TEST_VIEW_PAUSE_MS": str(VIEW_MS)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-vm"))})["id"]
        a = h.new_task(pa, "Add the file.", title="Approved", workflow="build-and-review")

        # What each reader saw of the task: (where from, step, the workflow acts, the task works, it waits).
        seen, stop = [], threading.Event()

        def read(n, where):
            time.sleep(n * VIEW_MS / 1000 / READERS)
            while not stop.is_set():
                if where == "view":
                    v = h.task(a)
                    w, state, step = v["workflow"], v["task"]["state"], v["task"]["step"]
                else:
                    cards = [c for s in h.ok("GET", f"/api/board?project={pa}&workflow=build-and-review")["steps"] for c in s["tasks"] if c["id"] == a]
                    if not cards:
                        continue
                    w, state, step = cards[0]["status"], cards[0]["state"], cards[0]["step"]
                seen.append((where, step, bool(w["busy"]), state == "working", bool(w["waiting"])))

        readers = [threading.Thread(target=read, args=(n, where), daemon=True) for where in ("view", "board") for n in range(READERS)]
        for r in readers:
            r.start()
        h.ok("POST", f"/api/tasks/{a}/move", {"step": "build"})
        v = h.wait(a, lambda v: v["task"]["step"] == "approval" and v["workflow"]["waiting"] and not v["workflow"]["busy"], secs=120)
        time.sleep(2 * VIEW_MS / 1000)  # the readers that began before it rested come back
        stop.set()
        for r in readers:
            r.join(timeout=30)
        for where in ("view", "board"):
            mine = [s for s in seen if s[0] == where]
            # In the step that asks the person, at rest, and not waiting: a task read in the middle of its move.
            torn = [s for s in mine if s[1] == "approval" and not s[2] and not s[3] and not s[4]]
            inside = [s for s in mine if s[1] == "approval" and s[2] and not s[4]]
            check(not torn and inside,
                  f"the {where} never says of a task read in the middle of a workflow's move that it is at rest in its new step: it says the workflow is acting on it",
                  f"at rest and not waiting: {len(torn)}; read in the move and said so: {len(inside)}; reads: {len(mine)}; last {mine[-3:]}")
        check(v["workflow"]["waiting"] and [o["word"] for o in v["workflow"]["offered"]] == ["approve", "changes"],
              "and when the move has ended the item waits for the person with the step's words", str(v["workflow"]["offered"])[:300])
    except Exception as e:
        check(False, "the view_moment part ran to its end", repr(e)[:600])
