"""The flow check's `stopped_writer` part, in a Workroom of its own: `flow.py WORKROOM --only stopped_writer` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, signal
from flowlib import check, git, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/recover.rs
# seconds: 40
def stopped_writer(base, others):
    """`independent_of: [make]`: an agent whose work in `make` is on the branch, or could not be committed, does not check
    that work, also when its turn there was stopped by the person, or cut for good as Workroom was killed."""
    cfg = base / "sw-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True)
    (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
    (root / "prompts").mkdir()
    (root / "prompts" / "made.md").write_text("writenow made.txt made\nsay written\nsleep 60\noutcome done\n")
    (root / "prompts" / "checked.md").write_text("outcome approve\n")
    h = Workroom(base / "h-sw", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_RULES_READ_COMMANDS": "allow"}).start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-sw"))})["id"]
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("eyes", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("make", "Making", "active", agent="builder", prompt="prompts/made.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "check"}),
        step_yaml("check", "Checking", "active", agent="builder", prompt="prompts/checked.md", independent_of="[make]",
                  on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "end"}),
        step_yaml("end", "End", "done"))})
    written = lambda v: "written" in says(v)
    for how, saved in (("stopped", True), ("interrupted", True), ("stopped", False), ("interrupted", False)):
        t = h.new_task(pa, "say hi", title=f"Eyes {how} {saved}", workflow="eyes")
        h.move(t, "make")
        wt = h.wait(t, written, secs=60)["task"]["worktree"]
        lock = pathlib.Path(wt, git(wt, "rev-parse", "--git-path", "index.lock").strip())
        if not saved:
            lock.write_text("")  # as another git leaves it: no commit can be made
        if how == "interrupted":
            h.kill(signal.SIGKILL)
            h.start()
            h.wait(t, lambda v: len(v["turns"]) == 2 and v["turns"][1]["state"] == "running", secs=60)
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, lambda v: rested(v) and v["turns"][-1]["state"] != "running", secs=60)
        lock.unlink(missing_ok=True)
        files = git(wt, "log", "--name-only", "--format=", f"{v['task']['base_sha']}..HEAD").split()
        left = git(wt, "status", "--porcelain").split()
        turns = len(v["turns"])
        check(v["turns"][0]["state"] == how and (files, left) == ((["made.txt"], []) if saved else ([], ["??", "made.txt"])),
              f"the work of a turn that was {how} is {'on the branch' if saved else 'in its copy, not committed'}", json.dumps([v["turns"][0], files, left])[:900])
        h.move(t, "check")
        v = h.wait(t, lambda v: rested(v) and (v["task"]["step"] == "end" or (v["workflow"].get("why") or "")), secs=60)
        check(len(v["turns"]) == turns and "must be done by another agent than Making" in (v["workflow"].get("why") or ""),
              "the agent that wrote it is not started to check it, and the item says why",
              json.dumps({"step": v["task"]["step"], "why": v["workflow"].get("why"), "turns": [[x["state"], x["by"], x["prompt"][:30]] for x in v["turns"]]})[:900])
    h.kill(signal.SIGTERM)
