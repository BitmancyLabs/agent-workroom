"""The flow check's `starts_in_workflow` part, in a Workroom of its own: `flow.py WORKROOM --only starts_in_workflow`
runs it alone. What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import answer_all, check, idle, new_repo, record_of, rested, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# seconds: 40
def starts_in_workflow(base, others):
    """A task on a workflow that begins in a step where nothing happens (a To do column) is started by a person's Start,
    by `workroom task start`, by the project's coordinator, by a proposal's Start, and by the end of a task it waited
    for: each time its workflow begins, in the first step that starts its agent, and the steps after it follow."""
    cfg = base / "starts-in-settings" / "config.toml"
    cfg.parent.mkdir()
    h = Workroom(base / "h-starts-in", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_LEAD_SETTLE_MS": "200"})
    h.start(); others.append(h)
    for name in ("Builder", "Reader"):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "about": "", "kind": "claude", "mode": "accept-edits"})
    works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    rest = (step_yaml("build", "Building", "active", agent="builder", on=works, outcomes={"done": "read"}),
            step_yaml("read", "Reading", "active", agent="reader", access="read", on=works, outcomes={"done": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"))
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("later", "todo", step_yaml("todo", "To do", "backlog"), *rest)})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("atonce", "build", *rest)})
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-starts-in"))})["id"]
    n = iter(range(1, 99))
    text = lambda: f"say Written\noutcome done\nwritenow page{next(n)}.txt words"
    way = lambda t: [m["to"] for m in record_of(h, t, "task.move")]
    done = lambda t: h.wait(t, lambda v: rested(v) and len(v["turns"]) >= 1 and v["task"]["step"] in ("ready", "todo"), secs=60)

    def went(t, what):
        v = done(t)
        check(way(t) == ["build", "read", "ready"] and len(v["turns"]) == 2, what, json.dumps([way(t), v["task"]["step"], len(v["turns"])]))

    t = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "By Start", "workflow": "later"})["id"]
    h.ok("POST", f"/api/tasks/{t}/start")
    went(t, "Start begins the workflow in its first step that starts an agent, and the reading follows")

    after = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "After it", "workflow": "later", "after": [t]})["id"]
    h.finish(t)
    went(after, "one that waited for another task begins its workflow the same way")

    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def wr(name, args):
        h.wait(lead, idle)
        before = len(says(h.task(lead)))
        h.prompt(lead, f"wr {name} " + json.dumps(args))
        while True:
            said = " ".join(says(answer_all(h, lead))[before:])
            if "workroom said: " in said or "workroom refused: " in said:
                return said
            h.wait(lead, lambda v: v["turns"][-1]["state"] == "running" or "workroom " in " ".join(says(v)[before:]))

    named = lambda title: until(lambda: next((x["id"] for x in h.ok("GET", "/api/state")["tasks"] if x["title"] == title), None), f"the task {title}")
    said = wr("start_task", {"title": "By the coordinator", "prompt": text(), "workflow": "later"})
    went(named("By the coordinator"), "a coordinator's task goes through its workflow")
    check("and started it" in said, "and the coordinator hears that it started", said[:600])
    said = wr("start_task", {"title": "At once", "prompt": text(), "workflow": "atonce"})
    t = named("At once")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready", secs=60)
    check("and started it" in said and "could not" not in said and len(v["turns"]) == 2,
          "where the first step starts its agent by itself, the coordinator hears that it started, not that it could not", said[:600])

    # When it only proposes, the person's Start does the same.
    h.ok("POST", f"/api/projects/{p}/coordinator", {"may": "propose"})
    for workflow, title in (("later", "Proposed"), ("atonce", "Proposed at once")):
        wr("start_task", {"title": title, "prompt": text(), "workflow": workflow})
        prop = until(lambda: next((x for x in h.ok("GET", "/api/state")["proposals"] if x["title"] == title), None), f"the proposal {title}")
        got = h.ok("POST", f"/api/proposals/{prop['id']}/accept", {})
        v = h.wait(got["task"], lambda v: rested(v) and v["task"]["step"] in ("ready", "todo"), secs=60)
        check(got["started"] is True and v["task"]["step"] == "ready" and len(v["turns"]) == 2, f"a proposal's Start begins its workflow ({title})",
              json.dumps([got, way(got["task"])]))

    # From a terminal, on a workflow it names.
    env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]}
    run = lambda *args: subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=base, text=True, capture_output=True, timeout=120)
    made = run("start", text(), "--project", p, "--workflow", "Later", "--json")
    check(made.returncode == 0, "`workroom task start --workflow` takes a workflow by its name", made.stdout + made.stderr)
    went(json.loads(made.stdout)["id"], "and the task goes through it")
    wrong = run("start", text(), "--project", p, "--workflow", "nope")
    check(wrong.returncode == 1 and "later" in wrong.stderr and "atonce" in wrong.stderr, "a workflow that is not there is refused, with those that are", wrong.stderr)

    # The person can still run the agent on the text where the item is, beside the workflow.
    t = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "Here", "workflow": "later"})["id"]
    h.ok("POST", f"/api/tasks/{t}/start", {"here": True})
    v = h.wait(t, lambda v: idle(v) and v["turns"], secs=60)
    check(way(t) == [] and v["task"]["step"] == "todo" and len(v["turns"]) == 1, "\"here\" runs the agent where the item is, and moves nothing", json.dumps(way(t)))

    # A first step for work that starts nothing by itself: a start is its agent's turn, and the review after it has work to read.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("byhand", "work", step_yaml("work", "Working", "active", agent="builder", on={"turn_end": ["use_outcome"]}, outcomes={"done": "read"}), *rest[1:])})
    t = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "By hand", "workflow": "byhand"})["id"]
    h.ok("POST", f"/api/tasks/{t}/start")
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready", secs=60)
    check(way(t) == ["read", "ready"] and len(h.task(t)["turns"]) == 2, "a first step for work is not skipped for the next one that starts an agent", json.dumps(way(t)))

    # Also where it waited for another task: the workflow does not take it along.
    open_one = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "Not done yet", "workflow": "later"})["id"]
    t = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "Here, before the other", "workflow": "later", "after": [open_one]})["id"]
    h.ok("POST", f"/api/tasks/{t}/start", {"here": True})
    v = h.wait(t, lambda v: idle(v) and v["turns"], secs=60)
    check(way(t) == [] and v["task"]["step"] == "todo" and len(v["turns"]) == 1, "and so for one that waited for another task", json.dumps(way(t)))

    # A start that is refused leaves the item where it was.
    h.ok("POST", f"/api/projects/{p}/pause", {})
    status, said = h.call("POST", f"/api/tasks/{open_one}/start")
    check(status == 409 and "is paused" in said["error"] and way(open_one) == [], "in a paused project Start is refused, and the item stays in its step", json.dumps([status, way(open_one)]))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    h.ok("POST", f"/api/tasks/{open_one}/start")
    went(open_one, "and begins its workflow once it goes on")

    # The step's agent can't start (it reads beside the project's check, and there is none): Start runs the step again, with
    # the step's prompt.
    (cfg.parent / "prompts").mkdir()
    (cfg.parent / "prompts" / "look.md").write_text("say By the step's prompt")
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("beside", "todo", step_yaml("todo", "To do", "backlog"),
        step_yaml("look", "Looking", "active", agent="reader", prompt="prompts/look.md", access="read", beside="[run_check]", on=works, outcomes={"done": "end", "failed": "end"}),
        step_yaml("end", "End", "done"))})
    h.ok("POST", f"/api/projects/{p}/coordinator", {"may": "make"})
    wr("start_task", {"title": "No check yet", "prompt": "outcome done", "workflow": "beside"})
    t = named("No check yet")
    h.wait(t, lambda v: rested(v) and v["workflow"]["needs_person"], secs=60)
    until(lambda: any("it has not started, and waits for the person" in m["text"] for m in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"]), "the coordinator to hear that it has not started")
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "true", "when": "asked"})
    h.ok("POST", f"/api/tasks/{t}/start")
    v = h.wait(t, lambda v: rested(v) and v["turns"], secs=60)
    told = record_of(h, t, "prompt.send")[0]["text"]
    check(way(t) == ["look", "look", "end"] and "say By the step's prompt" in told,
          "after a start that failed the coordinator is told, and Start runs the step again as the workflow would", json.dumps([way(t), told])[:600])

    # A workflow that asks the person first: the coordinator is not told that an agent has started.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("asks", "ask", step_yaml("ask", "Approve", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"yes": "build"}), *rest)})
    said = wr("start_task", {"title": "Asks first", "prompt": text(), "workflow": "asks"})
    t = named("Asks first")
    check("begun in the step “Approve”, which starts no agent" in said and "and started it" not in said and not h.task(t)["turns"], "a workflow that asks first is not said to have started its agent", said[:600])

    # A step that is full: the person's start goes in all the same, a coordinator's waits for room and goes on by itself.
    full = (step_yaml("build", "Building", "active", max_items=1, on={"enter": ["start_agent"], "turn_end": ["wait_for_person"]}, outcomes={"done": "end"}), step_yaml("end", "End", "done"))
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("narrow", "todo", step_yaml("todo", "To do", "backlog"), *full)})
    h.ok("POST", f"/api/projects/{p}/coordinator", {"may": "make"})
    first = h.ok("POST", "/api/tasks", {"project_id": p, "prompt": text(), "title": "First in", "workflow": "narrow"})["id"]
    h.ok("POST", f"/api/tasks/{first}/start")
    h.wait(first, lambda v: rested(v) and v["workflow"]["waiting"], secs=60)
    said = wr("start_task", {"title": "Second in", "prompt": text(), "workflow": "narrow"})
    second = named("Second in")
    check(way(second) == [] and not h.task(second)["turns"] and "It starts by itself when its workflow has room" in " ".join(e["data"].get("text", "") for e in h.task(lead)["events"] if e["kind"] == "note"),
          "a coordinator's task waits for room in a full step, and the coordinator's conversation says so", said[-500:])
    h.ok("POST", f"/api/tasks/{first}/outcome", {"word": "done"})
    h.wait(second, lambda v: v["task"]["step"] == "build" and len(v["turns"]) == 1 and rested(v), secs=60)
    check(way(second) == ["build"], "and begins by itself once there is room", json.dumps(way(second)))
