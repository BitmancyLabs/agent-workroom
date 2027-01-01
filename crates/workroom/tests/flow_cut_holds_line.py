"""The flow check's `cut_holds_line` part, in a Workroom of its own: `flow.py WORKROOM --only cut_holds_line` runs it alone."""
import json, signal
from flow_turn_line import Bench, running, said
from flowlib import check, new_repo


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/copy_unread.rs
# seconds: 20
def cut_holds_line(base, others):
    """A restart cuts a turn, and its project's folder is not there when Workroom is back (a drive not mounted): the turn waits
    for the folder, and takes no room from other projects' tasks meanwhile. Once the folder is back it goes on, before newer
    work, and no sooner than there is room."""
    w = Bench(base, others, "chl")
    h, a = w.h, w.a
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-chl-b"))})["id"]
    w.limits(turns=1)
    h.prompt(a, "sleep 60")
    h.wait(a, running)
    h.kill(signal.SIGTERM)
    away = w.repo.with_name("away")
    w.repo.rename(away)
    h.start()
    h.wait(a, lambda v: any("can't be read" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"))
    other = h.new_task(pb, "waitfor go\nsay other-ran", title="Other", start=True)
    h.wait(other, running, secs=30)
    check(not running(h.task(a)), "a task of another project runs while the cut turn waits for its folder")
    newer = h.new_task(pb, "say newer-ran", title="Newer", start=True)
    away.rename(w.repo)
    v = h.wait(a, lambda v: v["task"]["line"])
    check(not running(v) and v["task"]["line"]["for"] == "turns" and w.ahead(a, newer) == [0, 1],
          "its folder is back while the only place is taken: the cut turn waits for room, before newer work", json.dumps([v["task"]["line"], w.line(newer)]))
    h.go(other)
    h.wait(other, said("other-ran"))
    h.wait(a, running)
    check(not h.task(newer)["turns"], "and it goes on first once there is room")
    w.stop(a)
    h.wait(newer, said("newer-ran"))
    h.kill(signal.SIGTERM)
