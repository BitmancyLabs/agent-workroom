"""The flow check's `finish_before_check` part, in a Workroom of its own: `flow.py WORKROOM --only finish_before_check`
runs it alone. What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, git, new_repo, open_gate, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/finished.rs crates/workroom/src/engine/actions/project_check.rs
# seconds: 25
def finish_before_check(base, others):
    """The person presses Finish while the step's check still runs. When it passes, the work goes in and no reviewer is
    started on it; where the work does not go in, the workflow takes the item on from there."""
    cfg = base / "fb-settings" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "make.md").write_text("outcome done\n")
    (cfg.parent / "prompts" / "review.md").write_text("md I read it.\noutcome approve\n")
    h = Workroom(base / "h-finish-before", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    repo = new_repo(base / "repo-fb")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("finished", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("make", "Making", "active", prompt="prompts/make.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "check"}),
        step_yaml("check", "Checking", "active", on={"enter": ["run_check"]}, outcomes={"ok": "review", "failed": "make"}),
        step_yaml("review", "Reviewing", "active", prompt="prompts/review.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "end"}),
        step_yaml("end", "End", "done"))})

    def finished(name):
        """An item that is finished while its step's check runs, and waits in line for it."""
        t = h.new_task(p, f"writenow {name}.txt made", title=name.capitalize(), workflow="finished", mode="accept-edits")
        h.move(t, "make")
        v = h.wait(t, lambda v: v["task"]["step"] == "check" and (v["workflow"]["running"] or {}).get("action") == "run_check")
        at_gate(h)
        said = h.ok("POST", f"/api/tasks/{t}/merge", {"head": git(v["task"]["worktree"], "rev-parse", "HEAD").strip()})
        check(said.get("in_line") is True, f"{name}: it waits in line for its check", json.dumps(said)[:500])
        return t

    way = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]
    t = finished("wanted")
    open_gate(h)
    v = h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(len(v["turns"]) == 1 and "review" not in way(t), "no reviewer is started on finished work", json.dumps(way(t)))

    # Its check passes too, and a file of the person's own is in the way of the work: the line stands still for it.
    t = finished("held")
    (repo / "held.txt").write_text("mine\n")
    open_gate(h)
    until(lambda: (h.task(t)["check"] or {}).get("state") == "passed", "the check to pass")
    until(lambda: any("The line stands still" in e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"), "the line to stand still")
    check(h.task(t)["task"]["step"] == "check", "an item whose check passed stays where it is while it is in line", json.dumps(way(t)))
    h.ok("POST", f"/api/tasks/{t}/finish-line/out")
    v = h.wait(t, lambda v: v["task"]["step"] == "end")
    check(way(t)[-2:] == ["review", "end"] and len(v["turns"]) == 2, "taken out of the line, it goes on from its check", json.dumps(way(t)))
