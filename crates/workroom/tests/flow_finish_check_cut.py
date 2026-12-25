"""The flow check's parts `finish_check_cut` and `finish_check_busy`, each in a Workroom of its own: `flow.py WORKROOM
--only finish_check_cut` runs one alone. What the parts share is in flowlib.py."""
import json
import threading
import time
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, Workroom

# The check of all the work fails where the page says "wrong". The first prints how the stand-in agent puts it right.
MENDS = """if grep -qx wrong page.txt; then echo "writenow page.txt right"; exit 1; fi"""
STAYS = """if grep -qx wrong page.txt; then echo "the page is wrong"; exit 1; fi"""
LEFT = "Left the line: its check did not pass. Nothing of it went in."
LEFT_COMBINED = "Left the line: combined, but its check did not pass then. Nothing of it went in."


class Room:
    """A Workroom whose projects are checked at Finish, with items on workflows of the person's own."""

    def __init__(self, base, others, name, hooks):
        self.base, self.name = base, name
        cfg = base / f"{name}-settings" / "config.toml"
        (cfg.parent / "prompts").mkdir(parents=True)
        (cfg.parent / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        (cfg.parent / "prompts" / "read.md").write_text("md I read it.\noutcome approve\n")
        self.h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), **hooks}).start(); others.append(self.h)

    def project(self, name, command):
        p = self.h.ok("POST", "/api/projects", {"path": str(new_repo(self.base / f"repo-{self.name}-{name}"))})["id"]
        self.h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "quick": "echo looked", "when": "finish"})
        return p

    def workflow(self, id, **last):
        """Built, read and finished; both last steps have `last`."""
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "read"}),
            step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished"}),
            step_yaml("finished", "Finished", "done", **last),
            step_yaml("other", "Finished too", "done", **last))})

    def begun(self, p, title, workflow, prompt="writenow page.txt wrong"):
        t = self.h.new_task(p, prompt, title=title, workflow=workflow, mode="accept-edits")
        self.h.move(t, "build")
        return t

    def approved(self, t):
        self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")

    def way(self, t):
        return [e["detail"]["to"] for e in self.h.entries("task.move", task=t)]


def texts(v):
    return [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]


# fits: crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 35
def finish_check_cut(base, others):
    """A check failed at Finish, and Workroom ends right after the check's end is written: the next start sends each item
    where its step's `failed` leads (in a paused project once that goes on), or the failure to its agent where the step
    names none, and the start after that does nothing again, also where it could not be sent. One the person wrote to or finished again is left alone."""
    held = base / "fc-ended"
    r = Room(base, others, "finish-cut", {"WORKROOM_TEST_CHECK_ENDED_HOLD": str(held)})
    h, way = r.h, r.way
    told = lambda v: [e for e in v["events"] if e["kind"] == "prompt" and ("writenow page.txt right" in e["data"]["text"] or "the page is wrong" in e["data"]["text"])]
    fixes = lambda v: [(e["data"]["check_fix"], e["data"]["of"]) for e in v["events"] if e["kind"] == "note" and e["data"].get("check_fix")]
    ended = lambda v: any(e["kind"] == "check" and e["data"]["state"] == "failed" for e in v["events"])

    r.workflow("follows", outcomes={"failed": "build"})
    r.workflow("stays")
    p, c = r.project("paused", GATE + "\n" + MENDS), r.project("clash", MENDS)
    h.ok("POST", f"/api/projects/{c}/after-combine", {"goes_in": True})
    follows = r.begun(r.project("follows", MENDS), "Follows", "follows")
    stays = r.begun(r.project("stays", STAYS), "Stays", "stays")
    paused = r.begun(p, "Paused", "follows")
    # Its work clashes at Finish with what went in before it, and what its agent makes of it fails the check.
    clashes = r.begun(c, "Clashes", "follows", "onclash page.txt wrong\nwritenow page.txt second")
    # The person sees to these two themselves before Workroom ends.
    wrote, again = (r.begun(r.project(name, STAYS), name.capitalize(), "stays") for name in ("wrote", "again"))
    # Its project is paused, and stays so: its agent cannot be sent the failure.
    q = r.project("refused", STAYS)
    refused = r.begun(q, "Refused", "stays")
    refusals = lambda: [s for s in texts(h.task(refused)) if "could not be sent to the agent" in s]
    every = (follows, stays, paused, clashes, wrote, again, refused)
    for t in every:
        r.approved(t)
    first = h.new_task(c, "writenow page.txt first", title="First", mode="accept-edits", start=True)
    h.wait(first, lambda v: idle(v) and v["turns"])
    h.finish(first)
    h.wait(first, lambda v: v["task"]["state"] == "merged")

    # Each check ends, and Workroom ends before anything has come of it.
    held.write_text("")
    for t in every:
        h.finish(t)
    gate = f"c{h.wait(paused, lambda v: v['check'])['check']['id']}"
    at_gate(h, gate)
    h.ok("POST", f"/api/projects/{p}/pause", {})
    open_gate(h, gate)
    h.wait(paused, ended)
    for t, left in ((follows, LEFT), (stays, LEFT), (clashes, LEFT_COMBINED), (wrote, LEFT), (again, LEFT), (refused, LEFT)):
        h.wait(t, lambda v: ended(v) and left in texts(v))
    h.ok("POST", f"/api/projects/{q}/pause", {})
    h.ok("POST", f"/api/tasks/{wrote}/prompt", {"text": "say I look at it"})
    h.wait(wrote, lambda v: idle(v) and len(v["turns"]) == 3)
    h.finish(again)
    h.wait(again, lambda v: v["task"]["state"] == "merged")
    before = {t: way(t) for t in (follows, stays, paused, clashes)}
    check(all(w == ["build", "read", "finished"] for w in before.values()) and not any(told(h.task(t)) for t in before),
          "the checks failed at Finish, and nothing has come of it when Workroom ends", json.dumps(before))
    h.kill()
    held.unlink()
    h.start()

    went = ["build", "read", "finished"] * 2
    for t, title in ((follows, "an item"), (clashes, "combined work")):
        until(lambda: len(way(t)) > 3, f"{title} to go where failed leads after the start")
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished" and len(way(t)) == 6)
        check(way(t) == went and len(told(v)) == 1 and fixes(v) == [] and v["task"]["finish_line"] is None,
              f"after the start {title} goes where failed leads, as if Workroom had not ended", json.dumps([way(t), fixes(v), texts(v)])[:1500])
    v = h.wait(stays, lambda v: idle(v) and len(v["turns"]) == 3 and fixes(v))
    check(fixes(v) == [(1, 2)] and len(told(v)) == 1 and way(stays) == before[stays], "where the step names no failed, its agent gets the failure", json.dumps([fixes(v), texts(v)])[:1500])
    v = h.wait(paused, lambda v: (v["workflow"]["running"] or {}).get("action") == "run_check")
    check(way(paused) == before[paused] and LEFT in texts(v), "in a paused project the item leaves the line and waits where it is", json.dumps([way(paused), texts(v)])[:1500])
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    until(lambda: len(way(paused)) > 3, "the item to go on with the project")
    h.wait(paused, lambda v: rested(v) and v["task"]["step"] == "finished" and len(way(paused)) == 6)

    until(refusals, "the conversation to say that the failure could not be sent")

    # Another start: all has been seen to. The agent of `stays` changed nothing, so its failure still stands.
    turns = lambda: {t: len(h.task(t)["turns"]) for t in every}
    was = turns()
    h.kill()
    h.start()
    time.sleep(2)  # what must not happen: a failure followed or sent once more
    v = h.task(stays)
    check(turns() == was and v["check"]["state"] == "failed" and v["check"]["current"] and fixes(v) == [(1, 2)] and all(way(t) == went for t in (follows, paused, clashes)),
          "a start after that follows and sends nothing again", json.dumps([was, turns(), fixes(v)]))
    check(len(refusals()) == 1 and "is paused: resume it" in refusals()[0], "a failure that could not be sent, as the project is paused, is said once and not at every start", json.dumps(refusals()))
    check(not told(h.task(wrote)) and not fixes(h.task(wrote)) and not told(h.task(again)), "what the person saw to is left alone", json.dumps(texts(h.task(wrote)))[:1500])


# fits: crates/workroom/src/engine/actions/project_check.rs
# seconds: 22
def finish_check_busy(base, others):
    """The workflow holds two items when their checks fail at Finish, as the person has put them into another step, which
    goes on only later. Neither is moved, and the conversation says what to do. Doing that takes the one through the
    steps of its workflow; the other, left as it is, is followed at the next start."""
    moved = base / "fb-moved"
    r = Room(base, others, "finish-busy", {"WORKROOM_TEST_MOVED_HOLD": str(moved), "WORKROOM_TEST_CLAIM_WAIT_MS": "300"})
    h = r.h
    r.workflow("follows", outcomes={"failed": "build"})
    t, left = both = [r.begun(r.project(name, GATE + "\n" + STAYS), name.capitalize(), "follows") for name in ("busy", "left")]
    for x in both:
        r.approved(x)
        h.finish(x)
    gates = [f"c{h.wait(x, lambda v: v['check'])['check']['id']}" for x in both]
    for gate in gates:
        at_gate(h, gate)
    moved.write_text("")
    puts = [threading.Thread(target=h.move, args=(x, "other"), daemon=True) for x in both]
    for put in puts:
        put.start()
    for x, gate in zip(both, gates):
        h.wait(x, lambda v: v["task"]["step"] == "other")  # its workflow holds it from before this until the file is gone
        open_gate(h, gate)
    held = ["build", "read", "finished", "other"]
    for x in both:
        v = h.wait(x, lambda v: any("busy with it" in s for s in texts(v)))
        said = next(s for s in texts(v) if "busy with it" in s)
        check("check failed at Finish" in said and "move it to the step “Building”" in said and "write in the note" in said
              and "follows the failure by itself the next time it starts" in said and "Press Finish" not in said and r.way(x) == held,
              "an item its workflow was busy with is not moved, and its conversation names the step to move it to", json.dumps([said, r.way(x)]))
    moved.unlink()
    for put in puts:
        put.join()
    for x in both:
        h.wait(x, lambda v: rested(v) and LEFT in texts(v))

    # As the Board's Move it does, with a note.
    h.move(t, "build", message="The project's check failed.\nwritenow page.txt right")
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    check(r.way(t) == held + ["build", "read", "finished"], "moved there with a note, it goes past the reader again", json.dumps(r.way(t)))
    h.finish(t)
    open_gate(h, f"c{h.wait(t, lambda v: v['check']['state'] == 'running')['check']['id']}")
    v = h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(v["check"]["state"] == "passed", "and what its agent mended for that note goes in", json.dumps(v["check"])[:500])

    h.kill()
    h.start()
    until(lambda: len(r.way(left)) > 4, "the item that was left as it is to be followed at the next start")
    v = h.wait(left, lambda v: rested(v) and v["task"]["step"] == "finished")
    sent = [e for e in v["events"] if e["kind"] == "prompt" and "the page is wrong" in e["data"]["text"]]
    check(r.way(left) == held + ["build", "read", "finished"] and len(sent) == 1, "left as it is, the other is followed at the next start, once", json.dumps([r.way(left), len(sent)]))
