"""The flow check's `writer_cut` part, in a Workroom of its own: `flow.py WORKROOM --only writer_cut` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import check, git, idle, new_repo, rested, step_yaml, workflow_yaml, Workroom


# seconds: 95
def writer_cut(base, others):
    """The turn in which the agent that wrote the work combines it is cut, by a restart or by its account's limit: it is
    combined once more and no oftener, by whoever can. A turn of the item's step that waited to start again meanwhile
    still does."""
    me = base / "wc-home"
    for file, words in ((me / ".claude", "default sign-in"), (me / "logins" / "b", "sign-in of b"), (me / "logins" / "c", "sign-in of c")):
        file.mkdir(parents=True); (file / ".credentials.json").write_text(words + "\n")
    cfg = base / "wc-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True); (root / "prompts").mkdir()
    writes = "onclash both.txt both-sides\nwritenow both.txt task-side\noutcome done\n"
    for name, text in (("plan", "md Here is the plan.\nonclash both.txt planner-side\noutcome done\n"), ("review", "md Read.\noutcome approve\n"),
                       ("build", writes), ("build-slow", "oncombine sleep 5\n" + writes),
                       ("build-limit", "oncombine limit 60 sign-in of b\n" + writes),
                       ("review-limit", "md Read.\nlimit 25 sign-in of c\noutcome approve\n")):
        (root / "prompts" / f"{name}.md").write_text(text)
    h = Workroom(base / "h-wc", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
    h.start(); others.append(h)
    for x, name in (("b", "builder"), ("c", "reviewer")):
        h.ok("POST", "/api/accounts", {"id": x, "kind": "claude", "label": f"Plan {x}", "login_dir": f"~/logins/{x}", "offer": True})
        (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\naccount: {x}\n---\nDo the work.\n")
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    for id, build, review in (("slow", "build-slow", "review"), ("limit", "build-limit", "review"), ("both", "build-slow", "review-limit")):
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "plan",
            step_yaml("plan", "Planning", "active", access="read", prompt="prompts/plan.md", on=works, outcomes={"done": "build"}),
            step_yaml("build", "Building", "active", agent="builder", prompt=f"prompts/{build}.md", on=works, outcomes={"done": "review"}),
            step_yaml("review", "In review", "active", agent="reviewer", prompt=f"prompts/{review}.md", access="read", on=works, outcomes={"approve": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
            step_yaml("finished", "Finished", "done"))})

    def item(workflow, there, name=None):
        """An item at rest where `there` says, and newer work of the project that changed the same file."""
        repo = new_repo(base / f"repo-wc-{name or workflow}")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = h.new_task(p, "Change the page.", title=workflow, workflow=workflow)
        v = h.wait(t, there, secs=60)
        (repo / "both.txt").write_text("main-side\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "main-side")
        return t, v
    ready = lambda v: rested(v) and v["task"]["step"] == "ready"
    by = lambda v: [e["data"]["agent"] for e in v["events"] if e["kind"] == "prompt"]
    states = lambda v: [x["state"] for x in v["turns"]]
    said = lambda v: json.dumps([v["task"]["step"], v["task"].get("resumes_at"), by(v), states(v)])

    def cut_by_a_restart(t, n):
        h.ok("POST", f"/api/tasks/{t}/update")
        h.wait(t, lambda v: v["task"]["state"] == "working" and len(v["turns"]) == n)
        h.kill(); h.start()

    t, _ = item("slow", ready)
    cut_by_a_restart(t, 4)
    h.wait(t, lambda v: rested(v) and states(v)[3:] and states(v)[-1] == "done", secs=60)
    # Longer than Workroom takes to look again for what is to start by itself, twice.
    time.sleep(5)
    v = h.task(t)
    check(states(v) == ["done"] * 3 + ["interrupted", "done"] and by(v)[-1] == by(v)[1] and not v["task"].get("resumes_at"),
          "a combining turn that a restart cut is started again once", said(v))

    t, v = item("both", lambda v: idle(v) and v["task"]["step"] == "review" and v["turns"][-1]["state"] == "failed")
    (me / "logins" / "c" / ".credentials.json").write_text("renewed\n")
    cut_by_a_restart(t, len(v["turns"]) + 1)
    v = h.wait(t, ready, secs=90)
    check(states(v)[2:] == ["failed", "interrupted", "done", "done"] and by(v)[-2:] == by(v)[1:3],
          "the reviewer's own turn, cut before, still starts after its reset where a restart cut the combining in between", said(v))

    # The machine has no room at first, and the reviewer's account rests: the writer waits for the room alone.
    (me / "logins" / "c" / ".credentials.json").write_text("sign-in of c\n")
    other = h.new_task(1, "say here", title="Takes the room", start=True)
    h.wait(other, idle)
    t, v = item("both", lambda v: idle(v) and v["task"]["step"] == "review" and v["turns"][-1]["state"] == "failed", "line")
    (me / "logins" / "c" / ".credentials.json").write_text("renewed\n")
    settings = cfg.read_text()
    cfg.write_text(settings + '\n[machine]\nturns = "1"\n')
    h.prompt(other, "waitfor go"); h.wait(other, lambda v: v["task"]["state"] == "working")
    resets, n = v["task"]["resumes_at"], len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: v["task"].get("line"))
    h.go(other)
    # The turn is there a moment before the line of the conversation that names its agent.
    v = h.wait(t, lambda v: len(v["turns"]) > n and len(by(v)) > n)
    check(v["turns"][-1]["started_ts"] < resets and by(v)[-1] == by(v)[1], "in line for room, the writer waits for room and not for the reviewer's account", said(v))
    v = h.wait(t, ready, secs=90)
    check(states(v)[2:] == ["failed", "done", "done"] and by(v)[-1] == by(v)[2], "and the review follows after its own reset", said(v))
    cfg.write_text(settings)

    # Last, since the builder's account rests from here on.
    t, _ = item("limit", ready)
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: rested(v) and len(v["turns"]) >= 5, secs=60)
    check(states(v)[3:] == ["failed", "done"] and by(v)[-1] == by(v)[0] and not v["task"].get("resumes_at"),
          "one that its account's limit cut is taken by another agent at once, and nothing waits for the reset", said(v))
