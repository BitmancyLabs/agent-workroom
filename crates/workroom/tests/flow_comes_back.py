"""The flow check's `comes_back` part, in a Workroom of its own: `flow.py WORKROOM --only comes_back` runs it alone.
What the parts share is in flowlib.py."""
import json
from flow_account_fallback import two_accounts
from flowlib import check, idle, new_repo, record_of, rested, step_yaml, workflow_yaml, Workroom


def on_the_next_account(base, others):
    """The writer's account reached its usage limit, and the item went on with the next one of `agent.fallback`: what was
    written there is gone on with there, and the item is not said to move again. What was written on the account that
    rests now is not, and the item is not said to go on in it."""
    h, p = two_accounts(base, "cb-next", others)
    root = base / "cb-next-settings"
    (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nBuild.\n")
    works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("next", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("build", "Building", "active", agent="builder", on=works, outcomes={"done": "review"}),
        step_yaml("review", "In review", "active", agent="helper", access="read", on=works, outcomes={"done": "ready"}),
        step_yaml("ready", "Ready", "waiting", agent="builder", on={"enter": ["wait_for_person"]}, outcomes={"changes": "build", "done": "finished"}),
        step_yaml("finished", "Finished", "done"))})
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    there = lambda t, turns: h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready" and len(v["turns"]) == turns, secs=60)
    new = lambda t: [d["new_conversation"] for d in record_of(h, t, "workflow.action") if d.get("action") == "start_agent" and d.get("result") == "started"]
    sent = lambda t: record_of(h, t, "prompt.send")
    moves = lambda t: len(record_of(h, t, "task.account_fallback"))

    def written(title):
        t = h.new_task(p, "say Written\noutcome done\nwritenow page.txt words", title=title, workflow="next")
        h.move(t, "build"); there(t, 2)
        return t

    before = written("Written before")
    limited = h.new_task(p, "limit 600 default sign-in", title="At its limit", start=True)
    h.wait(limited, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
    after = written("Written after")
    for t in (before, after):
        h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "The end is weak."}); there(t, 4)
    check(new(before) == [True] * 4 and not sent(before)[2]["resumes"] and "You wrote" not in sent(before)[2]["text"],
          "work written on an account that rests now is gone on with on the next one, in a new conversation, and is said to be", json.dumps([new(before), sent(before)[2]])[:900])
    check(new(after) == [True, True, False, True] and sent(after)[2]["resumes"] and "You wrote this item's work" in sent(after)[2]["text"]
          and h.task(after)["task"]["kind"] == "b" and moves(after) == 3,
          "work written on the next account is gone on with there, in the conversation it was written in", json.dumps([new(after), sent(after)[2], moves(after)])[:900])

    h.prompt(after, "say Shorter")
    v = h.wait(after, lambda v: idle(v) and len(v["turns"]) == 5)
    took = record_of(h, after, "task.agent")[-1]
    check(sent(after)[4]["resumes"] == sent(after)[2]["resumes"] and took["runs"] == "b" and took["new_conversation"] is False and moves(after) == 3
          and "this is a new one" not in json.dumps([e["data"] for e in v["events"]][-12:]),
          "a person's message goes on there too, and nobody is told of a new conversation", json.dumps([sent(after)[4], took, moves(after)])[:900])


# seconds: 35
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
    build = root / "prompts" / "build.md"; plain = build.read_text(); build.write_text("ask Which oven?|Small|Big\n" + plain)
    h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "Once more."})
    card = h.wait(t, lambda v: v["permissions"], secs=60)["permissions"][0]
    h.ok("POST", f"/api/permissions/{card['id']}/answer", {"decision": "allow", "answers": {"Which oven?": "The big one"}})
    build.write_text(plain); there(t, 6)
    new, told = [s["new_conversation"] for s in starts(t)], prompts(t)
    check(new[4:] == [True, True] and not told[4][0] and "You wrote" not in told[4][1] and "Write the page about bread." in told[4][1]
          and 0 < told[4][1].find("The person's earlier words") < told[4][1].find("The end is weak.") < told[4][1].find("Once more.")
          and told[4][1].count("Once more.") == 1 and "The person's earlier words" not in told[5][1],
          "after an hour it starts a new conversation, and is told the item and the person's earlier words", json.dumps([new, told[4:]])[:900])

    # The person writes to it where it is the agent of the step the item rests in: after the reader's turn, the same.
    h.prompt(t, "say Shorter now")
    v = there(t, 7)
    took = record_of(h, t, "task.agent")[-1]
    check(prompts(t)[6][0] and took["new_conversation"] is False and "You wrote this item's work" in took["told"]
          and any("Builder takes this turn, in the conversation it wrote the work in" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
          "a person's message to it goes on there as well, and the item says so", json.dumps([prompts(t)[6], took])[:900])

    # The item waited for the person after the builder's own turn, and goes back to it: nobody else worked in between.
    h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "A last time."})
    v = there(t, 9)
    new, told = starts(t)[-2]["new_conversation"], prompts(t)[7]
    check(new is True and not told[0] and "You wrote this item's work, in an earlier conversation" in told[1]
          and "Write the page about bread." in told[1] and 0 < told[1].find("The person's earlier words") < told[1].find("The end is weak.") < told[1].find("Once more.")
          < told[1].find('Asked "Which oven?", the person answered: The big one') < told[1].find("What you said yourself") < told[1].rfind("Shorter now") < told[1].find("A last time.")
          and any("its last one ended more than an hour ago" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
          "the same agent, started again by its step after an hour, starts a new conversation too, and the item says why", json.dumps([new, told])[:900])

    t, told, new = twice("Starts anew", "anew")
    check(new == [True] * 4 and "You wrote" not in told[2][1], "a step that wants a new conversation gets one each time", json.dumps([new, told])[:900])

    on_the_next_account(base, others)
