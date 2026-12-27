"""The flow check's parts `finish_combined_leads` and `finish_combined_ways`, each in a Workroom of its own: `flow.py
WORKROOM --only finish_combined_leads` runs one alone. What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, Workroom

# The check of all the work fails where the page says "wrong", and prints how the stand-in agent puts it right.
ALL = """if grep -qx wrong page.txt; then echo "writenow page.txt right"; exit 1; fi"""
MOVED = "Moved from Finished to Being read by the workflow (combined), because its work was combined with newer work at Finish."
ONCE = ["build", "read", "finished"]


class Room:
    """A Workroom with items on workflows of the person's own, whose work clashes at Finish with what went in before."""

    def __init__(self, base, others, name):
        self.base, self.name = base, name
        cfg = base / f"{name}-settings" / "config.toml"
        (cfg.parent / "prompts").mkdir(parents=True)
        (cfg.parent / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        (cfg.parent / "prompts" / "read.md").write_text("md I read it.\noutcome approve\n")
        self.h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(self.h)

    def project(self, name, command="", plain=False):
        """Combined work goes in by itself there. With `command` the work is checked at Finish."""
        folder = self.base / f"{self.name}-{name}"
        if plain:
            folder.mkdir(); (folder / "page.txt").write_text("start\n")
        else:
            new_repo(folder); (folder / "page.txt").write_text("start\n")
            git(folder, "add", "-A"); git(folder, "commit", "-q", "-m", "a page")
        p = self.h.ok("POST", "/api/projects", {"path": str(folder), "name": name, **({"keep_history": True} if plain else {})})["id"]
        if command:
            self.h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "quick": "echo looked", "when": "finish"})
        self.h.ok("POST", f"/api/projects/{p}/after-combine", {"goes_in": True})
        return p, folder

    def workflow(self, id, read={}, **last):
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "read"}),
            step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished"}, **read),
            step_yaml("finished", "Finished", "done", **last))})

    def approved(self, p, workflow, prompt="onclash page.txt both\nwritenow page.txt second", **more):
        """An item that is built, read and approved."""
        t = self.h.new_task(p, prompt, title="Second", workflow=workflow, mode="accept-edits", **more)
        self.h.move(t, "build")
        self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
        return t

    def newer(self, p, line="writenow page.txt first"):
        """Another task's work goes in."""
        t = self.h.new_task(p, line, title="Newer", mode="accept-edits", start=True)
        self.h.wait(t, lambda v: idle(v) and v["turns"])
        self.h.goes_in(t)

    def way(self, t):
        return [e["detail"]["to"] for e in self.h.entries("task.move", task=t)]

    def read_again(self, t, way, what):
        """Wait until the item went `way` and stands at its end, or its work went in."""
        until(lambda: self.way(t) == way or self.h.task(t)["task"]["state"] == "merged", what)
        return self.h.wait(t, lambda v: rested(v) and v["task"]["step"] in ("finished", None) or v["task"]["state"] == "merged")


texts = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
told = lambda v: [s for s in prompts(v) if "Nobody has read the combined work yet" in s]
fixes = lambda v: [e for e in v["events"] if e["kind"] == "note" and e["data"].get("check_fix")]


# fits: crates/workroom/src/engine/actions/combined.rs crates/workroom/src/engine/finish_combine.rs
# seconds: 30
def finish_combined_leads(base, others):
    """Work that clashes at Finish and is combined, where the last step says where `combined` leads: the item goes there,
    its reader is told what was combined, and nothing is in the project before it is approved and finished again. With no
    such outcome it goes as ever. Where the combined work fails its check, `failed` goes first; without it the reader is
    told of the failure."""
    r = Room(base, others, "fl")
    h, way = r.h, r.way
    r.workflow("reads", outcomes={"combined": "read"})
    r.workflow("plain")
    r.workflow("both", outcomes={"combined": "read", "failed": "build"})

    # Nobody ahead and nothing to check, so Finish itself finds the clash.
    p, folder = r.project("now")
    t = r.approved(p, "reads")
    r.newer(p)
    code, said = h.finish(t)
    check(code == 200 and said.get("in_line") and said["finish_line"]["state"] == "combines", "a Finish that clashes asks nothing first: its workflow says what follows", json.dumps(said)[:500])
    v = r.read_again(t, ONCE + ["read", "finished"], "the item to go where combined leads")
    check(v["task"]["state"] == "idle" and way(t) == ONCE + ["read", "finished"] and (folder / "page.txt").read_text() == "first\n" and v["task"]["finish_line"] is None,
          "combined work goes back to be read, and nothing of it is in the project", json.dumps([v["task"]["state"], way(t), texts(v)])[:1500])
    check(len(told(v)) == 1 and "newer work in main changed the same file: page.txt." in told(v)[0] and "The item came to the step" in told(v)[0] and texts(v).count(MOVED) == 1,
          "its reader is told what was combined, and its conversation why it moved", json.dumps([told(v), texts(v)])[:2500])
    said = h.ok("GET", f"/api/tasks/{t}/status")
    check(said["standing"] == "sent_back" and "combined with newer work" in said["kept_out"]["why"], "read, it is told as one whose Finish did not go in", json.dumps([said["standing"], said["kept_out"]]))
    # The project moves on again before the second Finish.
    r.newer(p, "writenow page.txt third")
    h.finish(t)
    v = r.read_again(t, ONCE + ["read", "finished"] * 2, "the item to go round again")
    check(v["task"]["state"] == "idle" and way(t) == ONCE + ["read", "finished"] * 2 and (folder / "page.txt").read_text() == "third\n" and len(told(v)) == 2, "newer work once more: it goes round again", json.dumps([way(t), texts(v)])[:1500])
    code, said = h.goes_in(t)
    check(code == 200 and h.task(t)["task"]["state"] == "merged" and (folder / "page.txt").read_text() == "both\n" and len(way(t)) == 7, "approved and finished again, it goes in", json.dumps(said)[:500])

    # Newer work that does not clash is no matter for the reader.
    t = r.approved(p, "reads", "writenow other.txt second")
    r.newer(p, "writenow page.txt fourth")
    h.goes_in(t)
    check(way(t) == ONCE and h.task(t)["task"]["state"] == "merged", "newer work that does not clash moves nothing", json.dumps(way(t)))

    # The control: with no such outcome.
    p, folder = r.project("control")
    t = r.approved(p, "plain")
    r.newer(p)
    code, said = h.finish(t)
    check(code == 409 and said["api"]["combine"]["files"] == ["page.txt"] and way(t) == ONCE, "with no such outcome a Finish that clashes asks, as ever", json.dumps(said)[:500])
    p, folder = r.project("control-checked", ALL)
    t = r.approved(p, "plain")
    r.newer(p)
    h.goes_in(t)
    check(way(t) == ONCE and (folder / "page.txt").read_text() == "both\n", "and in line its combined work goes in by itself, where the project says so", json.dumps(way(t)))

    # What its agent made of the two fails the check.
    wrong = "onclash page.txt wrong\nwritenow page.txt second"
    p, folder = r.project("both", ALL)
    t = r.approved(p, "both", wrong)
    r.newer(p)
    h.finish(t)
    v = r.read_again(t, ONCE * 2, "the item to go where failed leads")
    check(way(t) == ONCE * 2 and v["task"]["state"] == "idle" and not told(v) and not fixes(v) and sum("writenow page.txt right" in s for s in prompts(v)) == 1,
          "with both outcomes named, a failed check of the combined work moves it once, where failed leads", json.dumps([way(t), texts(v)])[:1500])
    p, folder = r.project("unnamed", ALL)
    t = r.approved(p, "reads", wrong)
    r.newer(p)
    h.finish(t)
    v = r.read_again(t, ONCE + ["read", "finished"], "the item to go where combined leads")
    check(way(t) == ONCE + ["read", "finished"] and len(told(v)) == 1 and "failed on the item's last commit" in told(v)[0] and not fixes(v) and v["task"]["state"] == "idle",
          "with only combined named, the reader gets it with the failure, and Workroom sends nothing beside that", json.dumps([way(t), told(v), texts(v)])[:2500])


# fits: crates/workroom/src/engine/actions/combined.rs crates/workroom/src/engine/versions.rs
# seconds: 30
def finish_combined_ways(base, others):
    """The same where something is in the way: the project is paused, Workroom ends before the item is moved, the person
    chooses between versions, only one of the item's projects clashed, or the step has taken the item often enough."""
    r = Room(base, others, "fw")
    h, way = r.h, r.way
    again = ONCE + ["read", "finished"]
    r.workflow("reads", outcomes={"combined": "read"})
    r.workflow("once", read={"max_visits": 1}, outcomes={"combined": "read"})

    # Paused while the check of the combined work runs, and Workroom ends before it goes on.
    p, folder = r.project("paused", f"if grep -qx both page.txt; then {GATE}; fi")
    t = r.approved(p, "reads")
    r.newer(p)
    h.finish(t); at_gate(h, "c*")
    h.ok("POST", f"/api/projects/{p}/pause", {})
    open_gate(h, "c*")
    place = lambda: h.task(t)["task"]["finish_line"] or {}
    until(lambda: place().get("kind") == "followed", "the line to say that it is combined")
    check(way(t) == ONCE and "once the project goes on" in place()["why"] and place()["words"].startswith("Combined with newer work in main"), "in a paused project it stays where it is, and says so", json.dumps([way(t), place()]))
    h.kill()
    h.start()
    check(way(t) == ONCE and place().get("kind") == "followed", "a restart keeps that", json.dumps([way(t), place()]))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    v = r.read_again(t, again, "the item to go on with the project")
    check(way(t) == again and len(told(v)) == 1 and v["task"]["state"] == "idle" and v["task"]["finish_line"] is None, "and it is read once the project goes on", json.dumps([way(t), texts(v)])[:1500])

    # Paused while its agent combines, which ends that turn: the person has it combined later.
    p, folder = r.project("cut")
    # It waits before it writes the two together: a pause that comes after that finds them combined.
    t = r.approved(p, "reads", "oncombine waitfor go\noncombine writenow page.txt both\nwritenow page.txt second")
    r.newer(p)
    h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "working")
    h.ok("POST", f"/api/projects/{p}/pause", {})
    v = h.wait(t, lambda v: (v["task"]["finish_line"] or {}).get("state") == "left")
    check(way(t) == ONCE and "did not combine" in v["task"]["finish_line"]["words"], "a pause that ends the combining sends it out of the line, as ever", json.dumps(v["task"]["finish_line"]))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    h.ok("POST", f"/api/tasks/{t}/update")
    h.go(t)
    v = r.read_again(t, again, "the item to be read once it is combined")
    check(way(t) == again and len(told(v)) == 1 and "did not combine" not in told(v)[0], "combined after that, it is read too", json.dumps([way(t), told(v), texts(v)])[:2500])

    # The person took the file away meanwhile, so the two are theirs to settle.
    p, folder = r.project("choice", plain=True)
    t = r.approved(p, "reads", "writenow page.txt second")
    (folder / "page.txt").unlink()
    h.finish(t)
    v = h.wait(t, lambda v: (v["task"]["finish_line"] or {}).get("state") == "left")
    check(way(t) == ONCE and v["task"]["finish_line"]["kind"] == "choose","a choice between two versions is still the person's", json.dumps(v["task"]["finish_line"]))
    code, said = h.call("POST", f"/api/tasks/{t}/versions", {"choices": {"page.txt": "agent"}})
    v = r.read_again(t, again, "the item to be read after the choice")
    check(code == 200 and way(t) == again and len(told(v)) == 1 and "page.txt" in told(v)[0] and "your choice" not in told(v)[0] and not (folder / "page.txt").exists(),
          "what they chose is new to the reader, so it is read, and is not in the folder yet", json.dumps([said, way(t), told(v), texts(v)])[:2500])
    h.goes_in(t)
    check((folder / "page.txt").read_text() == "second\n", "and goes in as chosen")

    # Two projects, and only the other one clashed.
    p, folder = r.project("app")
    q, there = r.project("login")
    h.ok("POST", f"/api/projects/{p}/together", {"projects": [q]})
    t = r.approved(p, "reads", "onclash ../more/login/page.txt both\nwritenow page.txt app\nwritenow ../more/login/page.txt second", also=[q])
    r.newer(q)
    h.finish(t)
    v = r.read_again(t, again, "the item to be read after the clash in its other project")
    check(way(t) == again and len(told(v)) == 1 and "the project login" in told(v)[0] and (folder / "page.txt").read_text() == "start\n" and (there / "page.txt").read_text() == "first\n",
          "a clash in one of its projects is enough, and nothing is in either", json.dumps([way(t), told(v), texts(v)])[:2500])

    # The step has had all its tries.
    p, folder = r.project("limit")
    t = r.approved(p, "once")
    r.newer(p)
    h.finish(t)
    # The reason is written first and the item leaves the line after it, so that an end in between loses neither.
    v = h.wait(t, lambda v: rested(v) and v["workflow"]["needs_person"] and v["task"]["finish_line"] is None)
    check(way(t) == ONCE and v["task"]["state"] == "idle" and any("The workflow stopped in the step Finished and waits for you" in s and "Being read" in s for s in texts(v)) and (folder / "page.txt").read_text() == "first\n",
          "a limit of its workflow stops it where it is, with the reason, and nothing went in", json.dumps([way(t), v["workflow"], texts(v)])[:2500])
