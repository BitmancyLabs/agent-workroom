"""The flow check's `finish_check_follows` part, in a Workroom of its own: `flow.py WORKROOM --only finish_check_follows`
runs it alone. What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested,step_yaml, until, workflow_yaml, WORKROOM, Workroom

# The check of all the work fails where the page says "wrong", and prints how the stand-in agent puts it right.
ALL = """if grep -qx wrong page.txt; then echo "writenow page.txt right"; exit 1; fi"""


def wait(h, t):
    """`workroom task wait`, begun now. Called, it gives how that ended: its exit code and what it said."""
    ran = subprocess.Popen([WORKROOM, "task", "wait", str(t), "--timeout", "60", "--port", h.url.rsplit(":", 1)[1]], env=h.env,
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    return lambda: (ran.communicate(timeout=90)[0], ran.returncode)[::-1]


def owed(said, t, why):
    """Whether a wait ended as one of mended work whose Finish did not go in."""
    code, words = said
    return code == 3 and f"its Finish did not go in: {why}. It was mended since" in words and f"workroom task finish {t}\n" in words


# fits: crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/ended_early.rs
# seconds: 40
def finish_check_follows(base, others):
    """A check that fails at Finish, on workflows of the person's own with a step that reads the work. Where the last step
    says where `failed` leads, the item goes there, its agent gets the failure once, and what it mends is read again
    before Finish; so does work that was combined in the line, and in a paused project it waits. Where the step does not say, the failure goes to the agent and is mended in place, as ever."""
    cfg = base / "ff-settings" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
    (cfg.parent / "prompts" / "read.md").write_text("md I read it.\noutcome approve\n")
    h = Workroom(base / "h-finish-follows", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ff"))})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": "echo looked", "when": "finish"})

    way = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]
    ran = lambda t: [e["detail"]["state"] for e in h.entries("check.run", task=t)]
    notes = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note"]
    texts = lambda v: [n.get("text", "") for n in notes(v)]
    prompts = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
    told = lambda v: [t for t in prompts(v) if "writenow page.txt right" in t]
    fixes = lambda v: [(n["check_fix"], n["of"]) for n in notes(v) if n.get("check_fix")]
    listed = lambda t: next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)

    def finished(id, prompt="writenow page.txt wrong", **last):
        """An item that is built, read and approved on the workflow `id`, whose last step has `last`."""
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "read"}),
            step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished"}),
            step_yaml("finished", "Finished", "done", **last))})
        t = h.new_task(p, prompt, title=id.capitalize(), workflow=id, mode="accept-edits")
        h.move(t, "build")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
        return t

    # The last step says where a failed check leads.
    t = finished("follows", outcomes={"failed": "build"})
    before = way(t)
    code, said = h.finish(t)
    begun = wait(h, t)
    check(code == 200 and said.get("in_line") and before == ["build", "read", "finished"], "approved work waits for its check at Finish", json.dumps([before, said])[:500])
    until(lambda: len(way(t)) > 3, "the item to go where failed leads")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished" and len(way(t)) == 6)
    check(way(t)[3:] == ["build", "read", "finished"] and ran(t) == ["failed"], "it goes back to be built, and what is mended is read again before it is finished", json.dumps([way(t), ran(t)]))
    check(len(told(v)) == 1 and fixes(v) == [] and not any(n.get("check_held") for n in notes(v)) and len(v["turns"]) == 4,
          "its agent gets the failure once, from the workflow alone", json.dumps([told(v), fixes(v), len(v["turns"]), texts(v)])[:1500])
    why = "Moved from Finished to Building by the workflow (failed), because the project's check failed at Finish."
    left = "Left the line: its check did not pass. Nothing of it went in."
    check(texts(v).count(why) == 1 and texts(v).count(left) == 1 and texts(v).index(left) < texts(v).index(why), "its conversation says where it went, and why", json.dumps(texts(v)))
    row = listed(t)
    check(row["ended_in"]["step"] == "finished" and row["ended_in"]["changed"] and v["task"]["finish_line"] is None, "then it can be finished again, and has no place in the line", json.dumps([row["ended_in"], v["task"]["finish_line"]]))
    waits = [begun(), wait(h, t)()]
    check(all(owed(w, t, "its check did not pass") for w in waits), "a wait begun before the failure and one after the mend both say that the Finish did not go in", str(waits))
    h.kill(); h.start()
    said = wait(h, t)()
    check(owed(said, t, "its check did not pass") and len(way(t)) == 6 and len(told(h.task(t))) == 1, "a restart keeps that, and sends nothing back again", str(said))
    code, said = h.finish(t)
    ended = wait(h, t)()
    check(ended[0] == 0 and h.task(t)["task"]["state"] == "merged", "finished again, a wait ends well once the work is in", str(ended))
    check(code == 200 and ran(t) == ["failed", "passed"] and way(t)[6:] == [], "a second Finish takes the mended work in", json.dumps([said, ran(t)])[:500])

    # Work that clashes at Finish, where combined work goes in by itself: what its agent made of it fails the check.
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ff-clash"))})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": "echo looked", "when": "finish"})
    h.ok("POST", f"/api/projects/{p}/after-combine", {"goes_in": True})
    t = finished("clashes", prompt="onclash page.txt wrong\nwritenow page.txt second", outcomes={"failed": "build"})
    other = h.new_task(p, "writenow page.txt first", title="Other", mode="accept-edits", start=True)
    h.wait(other, lambda v: idle(v) and v["turns"])
    h.finish(other)
    h.wait(other, lambda v: v["task"]["state"] == "merged")
    h.finish(t)
    until(lambda: len(way(t)) > 3 or h.task(t)["task"]["state"] == "merged", "the item to go where failed leads")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    check(way(t)[3:] == ["build", "read", "finished"] and v["task"]["state"] == "idle" and fixes(v) == [] and len(told(v)) == 1 and v["task"]["finish_line"] is None,
          "combined work that fails its check goes back through the workflow too, and does not go in unread", json.dumps([way(t), v["task"]["state"], fixes(v), texts(v)])[:1500])

    # The project is paused while the check runs.
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ff-paused"))})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE + "\n" + ALL, "quick": "echo looked", "when": "finish"})
    t = finished("paused", outcomes={"failed": "build"})
    h.finish(t); at_gate(h, "c*")
    h.ok("POST", f"/api/projects/{p}/pause", {})
    open_gate(h, "c*")
    v = h.wait(t, lambda v: (v["workflow"]["running"] or {}).get("action") == "run_check")
    check(len(way(t)) == 3 and not v["workflow"]["needs_person"], "in a paused project the item stays where it is", json.dumps([way(t), v["workflow"]["running"]]))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    until(lambda: len(way(t)) > 3, "the item to go on with the project")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    check(way(t)[3:] == ["build", "read", "finished"] and len(told(v)) == 1 and why in texts(v), "and goes where failed leads once the project goes on", json.dumps([way(t), texts(v)])[:1500])

    # It does not say: Workroom sends the failure itself, and the item stays.
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ff-stays"))})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": "echo looked", "when": "finish"})
    t = finished("stays")
    h.finish(t)
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3 and (v["task"]["finish_line"] or {}).get("state") == "left")
    check(fixes(v) == [(1, 2)] and len(told(v)) == 1 and way(t) == ["build", "read", "finished"] and any("1 of 2 in a row" in s for s in texts(v)),
          "with no such outcome the failure goes to the agent, which mends it in place", json.dumps([fixes(v), way(t), texts(v)])[:1500])
    said = wait(h, t)()
    check(owed(said, t, "its check did not pass"), "and a wait says the same of it", str(said))
    h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(ran(t) == ["failed", "passed"], "and that goes in at the next Finish", json.dumps(ran(t)))
