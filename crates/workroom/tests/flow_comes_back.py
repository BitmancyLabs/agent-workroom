"""The flow check's `comes_back` part, in a Workroom of its own: `flow.py WORKROOM --only comes_back` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, new_repo, record_of, rested, step_yaml, workflow_yaml, Workroom


# seconds: 25
def comes_back(base, others):
    """An item that comes back to the agent that wrote its work, after another agent read it: that agent goes on in the
    conversation it wrote it in, and is told that the work may have changed. After an hour, and in a step that wants a
    new conversation (`conversation: new`), it starts anew. The one that only reads starts anew each time."""
    cfg, ahead = base / "cb-settings" / "config.toml", base / "cb-clock"
    root = cfg.parent
    (root / "agents").mkdir(parents=True); (root / "prompts").mkdir()
    for name in ("builder", "reviewer"):
        (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
    (root / "prompts" / "build.md").write_text("writenow page.txt words\noutcome done\n")
    (root / "prompts" / "review.md").write_text("md Read.\noutcome approve\n")
    ahead.write_text("0")
    h = Workroom(base / "h-cb", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(ahead)}).start(); others.append(h)
    works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    for id, more, last in (("back", {}, {"agent": "builder"}), ("anew", {"conversation": "new"}, {})):
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", on=works, outcomes={"done": "review"}, **more),
            step_yaml("review", "In review", "active", agent="reviewer", prompt="prompts/review.md", access="read", on=works, outcomes={"approve": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"changes": "build", "done": "finished"}, **last),
            step_yaml("finished", "Finished", "done"))})
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cb"))})["id"]
    starts = lambda t: [d for d in record_of(h, t, "workflow.action") if d.get("action") == "start_agent" and d.get("result") == "started"]
    prompts = lambda t: [(d["resumes"], d["text"]) for d in record_of(h, t, "prompt.send")]

    def there(t, turns):
        return h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready" and len(v["turns"]) == turns, secs=60)

    def twice(title, workflow):
        t = h.new_task(p, "Write the page about bread.", title=title, workflow=workflow)
        h.move(t, "build"); there(t, 2)
        h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "The end is weak."})
        there(t, 4)
        return t, prompts(t), [s["new_conversation"] for s in starts(t)]

    t, told, new = twice("Comes back", "back")
    check(new == [True, True, False, True] and told[2][0] and not any(told[i][0] for i in (0, 1, 3)),
          "the agent that wrote the work goes on in its own conversation when the item comes back, and the one that reads starts anew",
          json.dumps([new, told])[:900])
    check("You wrote this item's work" in told[2][1] and "The end is weak." in told[2][1] and "read a file again" in told[2][1]
          and "Write the page about bread." in told[2][1] and "You wrote" not in told[0][1] + told[1][1] + told[3][1],
          "it is told that it wrote the work, that it may have changed, and what is wrong with it", told[2][1])

    # More than an hour later the model service has let go of what it read: all of it would be read and paid again.
    ahead.write_text("3700")
    h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "Once more."})
    there(t, 6)
    new, told = [s["new_conversation"] for s in starts(t)], prompts(t)
    check(new[4:] == [True, True] and not told[4][0] and "You wrote" not in told[4][1] and "Write the page about bread." in told[4][1],
          "after an hour it starts a new conversation, and is told the item", json.dumps([new, told[4:]])[:900])

    # The person writes to it where it is the agent of the step the item rests in: after the reader's turn, the same.
    h.prompt(t, "say Shorter now")
    v = there(t, 7)
    took = record_of(h, t, "task.agent")[-1]
    check(prompts(t)[6][0] and took["new_conversation"] is False and "You wrote this item's work" in took["told"]
          and any("Builder takes this turn, in the conversation it wrote the work in" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
          "a person's message to it goes on there as well, and the item says so", json.dumps([prompts(t)[6], took])[:900])

    t, told, new = twice("Starts anew", "anew")
    check(new == [True] * 4 and "You wrote" not in told[2][1], "a step that wants a new conversation gets one each time", json.dumps([new, told])[:900])
