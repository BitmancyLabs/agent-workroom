"""The flow check's `quick_after_flow` part, in a Workroom of its own: `flow.py WORKROOM --only quick_after_flow` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, Workroom

# It finds a word in the files the task changed, and prints how the stand-in agent puts it right.
LOOK = """if xargs -0 grep -qn wrong -- < "$WORKROOM_CHANGED_FILES"; then echo "writenow page.txt right"; exit 1; fi"""
# The check of all the work wants another word there.
ALL = """if grep -qx right page.txt; then echo "writenow page.txt best"; exit 1; fi"""


# fits: crates/workroom/src/engine/quick_after.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/setup.rs
# seconds: 25
def quick_after_flow(base, others):
    """The quick check after a turn, beside a workflow of the project's own and beside a run of the agent's. While the
    workflow goes on nothing a check found is sent to the agent, and what it is told says so; once it is over, what
    either check finds goes to it. A quick check behind a run that goes on after its turn says that it waits, and for
    what."""
    cfg = base / "qf-settings" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "build.md").write_text("writenow page.txt wrong\noutcome done\n")
    h = Workroom(base / "h-quick-flow", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("own", "build",
        step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "look"}),
        step_yaml("look", "Looked over", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
        step_yaml("finished", "Finished", "done"))})
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-qf"))})["id"]
    url = f"/api/projects/{p}/check-command"
    h.ok("POST", url, {"command": ALL, "quick": LOOK, "when": "finish"})
    notes = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note"]
    sent = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom" and "Workroom ran the project's" in e["data"]["text"]]
    held = lambda v: [n["text"] for n in notes(v) if n.get("quick_held") or n.get("check_held")]
    ran = lambda t: [e["detail"]["state"] for e in h.entries("check.run", task=t)]

    # In a step of the workflow: the find is the person's to see.
    t = h.new_task(p, "make a page", title="Page", workflow="own", mode="accept-edits")
    if not h.task(t)["workflow"]["busy"]:
        h.move(t, "build", again=True)
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "look" and held(v))
    check(held(v) == ["Not sent to the agent: the item's workflow is not over, and says what comes next."] and sent(v) == [],
          "while the workflow goes on, what the quick check found is not sent, and the reason is so", json.dumps([held(v), sent(v)]))

    # Over: a follow-up of the person's, and what each of the two checks finds, as in every other task.
    h.move(t, "finished")
    h.wait(t, rested)
    h.prompt(t, "writenow page.txt still wrong")
    v = h.wait(t, lambda v: idle(v) and len(sent(v)) == 1 and (v["quick_check"] or {}).get("state") == "nothing" and v["quick_check"]["current"])
    check("quick check" in sent(v)[0] and len(held(v)) == 1, "once it is over, what the quick check finds goes to the agent", json.dumps([held(v), sent(v)])[:900])
    code, said = h.finish(t)
    v = h.wait(t, lambda v: idle(v) and len(sent(v)) == 2 and (v["quick_check"] or {}).get("state") == "nothing" and v["quick_check"]["current"])
    check(code == 200 and said.get("in_line") and "whole check" in sent(v)[1] and ran(t) == ["failed"], "and so does a full check that fails at Finish", json.dumps([ran(t), sent(v)])[:900])
    until(lambda: (h.task(t)["task"]["finish_line"] or {}).get("state") == "left", "the task to have left the line")
    h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "merged")

    # In a project whose check runs after each turn, the last working step brings the item to its end while that check
    # still runs. It fails then, and nothing starts by itself on an item that is called ended.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("short", "build",
        step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "finished"}),
        step_yaml("finished", "Finished", "done"))})
    old = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-qf-old"))})["id"]
    h.ok("POST", f"/api/projects/{old}/check-command", {"command": GATE + "\nexit 1", "quick": LOOK, "when": "turn"})
    t = h.new_task(old, "make a page", title="Ended", workflow="short", mode="accept-edits")
    if not h.task(t)["workflow"]["busy"]:
        h.move(t, "build", again=True)
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished" and (v["check"] or {}).get("state") == "running")
    open_gate(h, "c*")
    v = h.wait(t, lambda v: held(v) or sent(v))
    check(held(v) == ["Not sent to the agent: the item's workflow says what comes next."] and sent(v) == [] and len(v["turns"]) == 1 and v["check"]["state"] == "failed",
          "with the check after each turn, one that fails after the item ended is held as ever, and starts no turn", json.dumps([held(v), sent(v), len(v["turns"])]))

    # The agent asked for a run that goes on after its turn: the quick check stands behind it.
    h.ok("POST", url, {"command": "true", "quick": "echo looked"})
    t = h.new_task(p, "writenow other.txt x\nwrs " + json.dumps([["run_check", {"command": GATE}]]), title="Slow", mode="accept-edits", start=True)
    quick = lambda v: [n["check_quick"] for n in notes(v) if n.get("check_quick")]
    v = h.wait(t, lambda v: idle(v) and v["quick_check"])
    at_gate(h, "a*")
    v = h.task(t)
    words = "quick check waits until a run of its agent's is done; the full check runs when you press Finish"
    row = next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)["quick_check"]
    check(v["quick_check"]["state"] == "waiting" and v["quick_check"]["words"] == words and quick(v) == ["waiting"],
          "behind a run of the agent's it says that it waits, and for what, in the conversation too", json.dumps([v["quick_check"], quick(v)])[:600])
    check(row == {"state": "waiting", "current": True, "words": words}, "so does the list", json.dumps(row))
    open_gate(h, "a*")
    v = h.wait(t, lambda v: (v["quick_check"] or {}).get("state") == "nothing" and quick(v)[-1] == "nothing")
    check(quick(v)[0] == "waiting" and quick(v)[-2:] == ["running", "nothing"], "it begins once that is done", json.dumps(quick(v)))
