"""The flow check's `quick_after_ways` part, in a Workroom of its own: `flow.py WORKROOM --only quick_after_ways` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/quick_after.rs crates/workroom/src/engine/check.rs crates/workroom/src/engine/actions/project_check.rs
# seconds: 25
def quick_after_ways(base, others):
    """What stands beside the quick check after each turn. The two older choices are as they were, a quick check or not. A
    step of a workflow that waits for the project's check is not content with a quick one. A turn, the project's check
    and a restart each end one that runs, and only the newest work is looked at."""
    cfg = base / "qw-settings" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
    h = Workroom(base / "h-quick-ways", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)

    def project(name, **check_body):
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", check_body)
        return p

    new = lambda p, prompt="writenow page.txt a page", **more: h.new_task(p, prompt, title="Page", mode="accept-edits", start=True, **more)
    ran = lambda t: [e["detail"]["state"] for e in h.entries("check.run", task=t)]
    quick = lambda t: [e["data"]["check_quick"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_quick") not in (None, "room")]
    status = lambda t: h.ok("GET", f"/api/tasks/{t}/status?wait=20")

    # The two older choices, each in a project with a quick check: after each turn the check, or nothing.
    t = new(project("repo-qw-turn", command="true", quick="echo looked"))
    s = status(t)
    check(ran(t) == ["passed"] and quick(t) == [] and s["standing"] == "ready" and s["quick_check"] is None,
          "a project that chooses nothing has its check after each turn, and its quick check only when the agent asks", json.dumps([ran(t), quick(t), s["quick_check"]]))
    t = new(project("repo-qw-asked", command="true", quick="echo looked", when="asked"))
    s = status(t)
    code, done = h.finish(t)
    check(quick(t) == [] and s["quick_check"] is None and code == 200 and "in_line" not in done and h.task(t)["task"]["state"] == "merged" and ran(t) == [],
          "with the check only when asked, neither runs by itself, and Finish asks for none", json.dumps([quick(t), ran(t), done])[:400])

    # A step that wants the project's check: the quick one found nothing, and the item does not go on by that.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("checked", "build",
        step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "look"}),
        step_yaml("look", "Looked over", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"test": "test"}),
        step_yaml("test", "Testing", "active", on={"enter": ["run_check"]}, outcomes={"ok": "ready", "failed": "decide"}),
        step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
        step_yaml("decide", "Needs a decision", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"build": "build"}),
        step_yaml("finished", "Finished", "done"))})
    p = project("repo-qw-step", command="echo no; exit 1", quick="echo looked", when="finish")
    t = h.new_task(p, "writenow page.txt a page", title="Step", workflow="checked", mode="accept-edits")
    if not h.task(t)["workflow"]["busy"]:
        h.move(t, "build", again=True)
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "look" and (v["quick_check"] or {}).get("state") == "nothing")
    check(ran(t) == [], "after the builder's turn only the quick check ran, and it found nothing", json.dumps(ran(t)))
    h.move(t, "test")
    h.wait(t, lambda v: rested(v) and v["task"]["step"] in ("ready", "decide"))
    check(h.task(t)["task"]["step"] == "decide" and ran(t) == ["failed"], "the step that waits for the check had it run, and went by what that said",
          json.dumps([h.task(t)["task"]["step"], ran(t)]))

    # One at work: the task is not at rest. A new turn, the whole check and a restart each end it.
    p = project("repo-qw-over", command="true", quick=GATE, when="finish")
    t = new(p)
    h.wait(t, lambda v: idle(v) and (v["quick_check"] or {}).get("state") == "running")
    at_gate(h, "a*")
    s = h.ok("GET", f"/api/tasks/{t}/status")
    check(s["standing"] == "working" and s["quick_check"]["words"].startswith("quick check runs now"), "while it runs the task is at work", json.dumps(s)[:500])
    h.prompt(t, "writenow page.txt a better page")
    h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v) and quick(t).count("running") == 2)
    check(quick(t) == ["running", "dropped", "running"], "newer work ends the look at the older", json.dumps(quick(t)))
    at_gate(h, "a*")
    h.kill(); h.start()
    h.wait(t, lambda v: quick(t).count("running") == 3)
    open_gate(h, "a*")
    # The note that says how it ended comes a moment after its state.
    h.wait(t, lambda v: (v["quick_check"] or {}).get("state") == "nothing" and quick(t)[-1:] == ["nothing"])
    check(quick(t) == ["running", "dropped", "running", "dropped", "running", "nothing"] and ran(t) == [], "one that a restart cut runs again, once", json.dumps(quick(t)))
    h.prompt(t, "writenow page.txt the best page")
    h.wait(t, lambda v: idle(v) and quick(t).count("running") == 4)
    code, done = h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(code == 200 and quick(t)[-1] == "dropped" and ran(t) == ["passed"], "Finish does not wait for a quick check that runs: the check of all the work takes its place", json.dumps([quick(t), ran(t)]))
