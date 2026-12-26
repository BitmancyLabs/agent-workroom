"""The flow check's `finish_combined_unread` part, in a Workroom of its own: `flow.py WORKROOM --only
finish_combined_unread` runs it alone. What the parts share is in flowlib.py."""
import contextlib, json, sqlite3
from flow_finish_combined_leads import ONCE, Room, told
from flowlib import at_gate, check, GATE, open_gate, until


def unread(h, workflow, parsed=""):
    """No version of the workflow can be read from now on. With `parsed`, what was there before is back."""
    with contextlib.closing(sqlite3.connect(h.home / "workroom.db", timeout=20, isolation_level=None)) as db:
        was = db.execute("SELECT parsed FROM workflow_versions WHERE workflow = ?", (workflow,)).fetchone()[0]
        db.execute("UPDATE workflow_versions SET parsed = ? WHERE workflow = ?", (parsed, workflow))
    return was


# fits: crates/workroom/src/engine/finish_combine.rs crates/workroom/src/engine/finish_line.rs crates/workroom/src/engine/check_fix.rs
# seconds: 30
def finish_combined_unread(base, others):
    """Where Workroom cannot read whether the item's step names `combined`, combined work stays out, also in a project that
    lets it in by itself. Read again, the item goes to its reader, once. Meanwhile the person can take it out."""
    r = Room(base, others, "fu")
    h, way = r.h, r.way
    r.workflow("reads", outcomes={"combined": "read"})
    r.workflow("plain")
    place = lambda t: h.task(t)["task"]["finish_line"] or {}

    def taken_out(t, folder):
        h.ok("POST", f"/api/tasks/{t}/finish-line/out")
        said = [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]
        check(place(t) == {} and "Left the line: you took it out. Nothing of it went in." in said and (folder / "page.txt").read_text() == "first\n",
              "the person can take it out, and is not told to finish what nobody has read", json.dumps([place(t), said])[:1500])

    def held(name, workflow="reads", **more):
        """An item that was finished with nobody ahead, and combined, while its workflow cannot be read."""
        p, folder = r.project(name, **more)
        t = r.approved(p, workflow)
        r.newer(p)
        was = unread(h, workflow)
        code, said = h.finish(t)
        check(code == 200 and said["finish_line"]["state"] == "combines", "a Finish that clashes asks nothing while its workflow cannot be read", json.dumps(said)[:500])
        until(lambda: "combined with newer work in" in place(t).get("words", "") or h.task(t)["task"]["state"] == "merged", "the line to say that it is combined")
        check(place(t).get("state") == "combines" and "cannot read whether its workflow" in place(t)["why"] and way(t) == ONCE and (folder / "page.txt").read_text() == "first\n",
              "combined, it stays out and says why", json.dumps([place(t), way(t)]))
        return t, folder, was

    t, folder, was = held("again")
    unread(h, "reads", was)
    v = r.read_again(t, ONCE + ["read", "finished"], "the item to go to its reader")
    check(way(t) == ONCE + ["read", "finished"] and len(told(v)) == 1 and v["task"]["state"] == "idle" and v["task"]["finish_line"] is None and (folder / "page.txt").read_text() == "first\n",
          "read again, it goes to its reader once, who is told once", json.dumps([way(t), told(v)])[:1500])

    t, folder, was = held("out")
    taken_out(t, folder)
    unread(h, "reads", was)

    # The same where its step is known to name `combined`, while the check of the combined work runs.
    p, folder = r.project("checked", f"if grep -qx both page.txt; then {GATE}; fi")
    t = r.approved(p, "reads")
    r.newer(p)
    h.finish(t); at_gate(h, "c*")
    taken_out(t, folder)
    open_gate(h, "c*")

    # Read again, the step names no `combined`: a Finish with nobody ahead asks then, so nothing goes in unseen. In the
    # folder with a check the clash is a choice between two versions, found before that check begins.
    for name, more in (("unnamed", {}), ("unnamed-choice", {"command": "true", "plain": True})):
        t, folder, was = held(name, "plain", **more)
        unread(h, "plain", was)
        until(lambda: place(t).get("state") == "left" or h.task(t)["task"]["state"] == "merged", "the person to be shown the combined work")
        check(place(t).get("kind") == "combined" and way(t) == ONCE and (folder / "page.txt").read_text() == "first\n",
              "where its step names no such outcome the person sees the work first", json.dumps([name, place(t), way(t)]))
