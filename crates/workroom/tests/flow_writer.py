"""The flow check's `writer` part, in a Workroom of its own: `flow.py WORKROOM --only writer` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import check, git, idle, new_repo, record_of, rested, says, step_yaml, workflow_yaml, Workroom


# seconds: 55
def writer(base, others):
    """An item that goes through several agents: what Workroom asks about the work (combine it with newer work, mend what
    the check found) goes to the agent that wrote it, in the conversation it wrote it in, and the item stays in its step.
    Where that agent cannot run, another one that may write takes it, and that is said. An agent that only reads is
    never asked, and an item with one agent is as it was."""
    me = base / "wr-home"
    for file, words in ((me / ".claude", "default sign-in"), (me / "logins" / "b", "sign-in of b")):
        file.mkdir(parents=True); (file / ".credentials.json").write_text(words + "\n")
    cfg = base / "wr-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True); (root / "prompts").mkdir()
    agent = lambda name, runs: (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n{runs}---\nDo the {name}'s work.\n")
    for name, text in (("plan", "md Here is the plan.\noutcome done\n"), ("review", "md Read.\noutcome approve\n"),
                       ("build", "onclash both.txt both-sides\nwritenow both.txt task-side\nsay It is written.\nwaitfor go\noutcome done\n"),
                       ("slow", "md Read.\nlimit 25 sign-in of b\noutcome approve\n")):
        (root / "prompts" / f"{name}.md").write_text(text)
    h = Workroom(base / "h-wr", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
    h.start(); others.append(h)
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    # The planner is the item's own agent, on the default account; the builder and the reviewer run on another one.
    agent("builder", "account: b\n"); agent("reviewer", "account: b\n"); agent("helper", "")
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

    def flow(id, review="review", ready=None):
        works = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "plan",
            step_yaml("plan", "Planning", "active", access="read", prompt="prompts/plan.md", on=works, outcomes={"done": "build"}),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", on=works, outcomes={"done": "review"}),
            step_yaml("review", "In review", "active", agent="reviewer", prompt=f"prompts/{review}.md", access="read", on=works, outcomes={"approve": "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}, **(ready or {})),
            step_yaml("finished", "Finished", "done"))})
    flow("team"); flow("team-limit", review="slow"); flow("team-help", ready={"agent": "helper"})

    def project(name, command=None):
        repo = new_repo(base / name)
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        if command:
            h.ok("POST", f"/api/projects/{p}/check-command", {"command": command, "when": "asked"})
        return p, repo

    def newer(repo, text):
        (repo / "both.txt").write_text(text + "\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", f"main: {text}")

    ready = lambda v: rested(v) and v["task"]["step"] == "ready"
    file = lambda v, name="both.txt": (pathlib.Path(v["task"]["worktree"]) / name).read_text()
    who = lambda v: v["workflow"]["combines"]
    by = lambda v: [e["data"]["agent"] for e in v["events"] if e["kind"] == "prompt"]
    talk = lambda v: v["sessions"][0]["agent_session"]
    after = lambda t, n: h.wait(t, lambda v: rested(v) and len(v["turns"]) > n, secs=60)

    def built(p, title, workflow="team"):
        """An item that was planned, built and reviewed, and rests at the person's step. Also the builder's conversation."""
        t = h.new_task(p, "Change the page.", title=title, workflow=workflow)
        wrote_in = written(t)
        return t, h.wait(t, ready, secs=60), wrote_in

    def written(t):
        """Wait until the builder has written its work and stands still, see its conversation, and let it go on."""
        seen = talk(h.wait(t, lambda v: "It is written." in says(v), secs=60))
        h.go(t)
        return seen

    p, repo = project("repo-wr")
    t, v, wrote_in = built(p, "Three agents")
    names, waited = by(v), v["workflow"].get("waiting")
    check(len(v["turns"]) == 3 and who(v)["name"] == "Builder" and who(v)["of"] == "writer" and who(v)["instead_of"] is None,
          "before Update is pressed, the item says that the agent that wrote the work will combine it", json.dumps([names, who(v)]))
    newer(repo, "main-side")
    h.ok("POST", f"/api/tasks/{t}/update")
    v = after(t, 3)
    check(by(v)[-1] == by(v)[1] != by(v)[0] and v["turns"][-1]["state"] == "done" and file(v) == "both-sides\n"
          and wrote_in and talk(v) == wrote_in and v["task"]["kind"] == "b",
          "the work is combined by the agent that wrote it, on its own account and in the conversation it wrote it in",
          json.dumps([by(v), v["turns"][-1]["outcome"], file(v), wrote_in, talk(v)]))
    check(v["task"]["step"] == "ready" and v["workflow"]["waiting"] is waited is True and len(record_of(h, t, "task.move")) == 3
          and any("Builder is combining the two versions." in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
          "the item stays in the step it was in, still the person's, and the conversation says who combines", json.dumps([v["task"]["step"], waited, v["workflow"].get("waiting"), [m["from"] + m["to"] for m in record_of(h, t, "task.move")], [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"][-5:]]))
    h.prompt(t, "say and now")
    v = after(t, 4)
    check(by(v)[-1] == by(v)[0] and who(v)["name"] == "Builder",
          "a message of the person's goes to the step's agent as before, and does not make it the one who wrote the work", json.dumps([by(v), who(v)]))

    # Its file is gone: the item's own agent takes it, though the step's agent and it are not the ones that wrote it.
    (root / "agents" / "builder.md").rename(base / "builder.md")
    v = h.task(t)
    check(who(v)["of"] == "item" and who(v)["instead_of"] == "Builder" and "not one of the organization's agents" in who(v)["why"],
          "where that agent is gone, the item says who does it instead, and why", json.dumps(who(v)))
    newer(repo, "main again")
    n = len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    v = after(t, n)
    line = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note" and "Builder wrote this work and cannot take this turn" in e["data"].get("text", "")]
    check(by(v)[-1] == by(v)[0] and len(line) == 1 and v["task"]["step"] == "ready",
          "it is asked, and one line says that it stands in and why", json.dumps([by(v), line]))
    # It left the two uncombined (this stand-in does). The builder is back, and is asked when Update is pressed again.
    (base / "builder.md").rename(root / "agents" / "builder.md")
    n = len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    v = after(t, n)
    check(by(v)[-1] == by(v)[1] and file(v) == "both-sides\n" and talk(v) == wrote_in,
          "the agent that stood in did not become the one who wrote it: the builder is asked again once it is back", json.dumps([by(v), file(v), talk(v)]))

    # Its conversation is gone from the disk: it is asked again at once, in a new one.
    newer(repo, "main thrice")
    gone = [f for f in (base / "h-wr").rglob(f"{wrote_in}.json")] + [f for f in me.rglob(f"{wrote_in}.json")]
    for f in gone:
        f.unlink()
    n = len(v["turns"])
    h.prompt(t, "say in between")
    after(t, n)
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: rested(v) and len(v["turns"]) >= n + 3, secs=60)
    check(gone and v["turns"][-2]["state"] == "failed" and "No conversation found" in v["turns"][-2]["outcome"] and by(v)[-2:] == [by(v)[1]] * 2
          and talk(v) not in ("", wrote_in) and "You wrote this item's work" in json.dumps(record_of(h, t, "task.agent")),
          "a conversation that is not there any more is followed by one new turn of the same agent", json.dumps([len(gone), by(v), [x["outcome"][:80] for x in v["turns"][-3:]]]))

    # Its turn in the line of finished work comes and it clashes: the same agent is asked, with no press of anybody's.
    l, lrepo = project("repo-wr-line")
    t, _, wrote_in = built(l, "In line")
    first = h.new_task(l, "writenow both.txt main-side", title="Ahead", mode="accept-edits", start=True)
    h.wait(first, lambda v: idle(v) and v["turns"])
    h.ok("POST", f"/api/projects/{l}/check-command", {"command": "if grep -qsx main-side both.txt; then sleep 4; fi", "when": "asked"})
    h.ok("POST", f"/api/tasks/{first}/check")
    h.wait(first, lambda v: (v["check"] or {}).get("state") == "running")
    h.finish(first)
    h.ok("POST", f"/api/projects/{l}/pause", {})
    h.wait(first, lambda v: v["check"]["state"] == "passed")
    status, said = h.finish(t)
    h.ok("POST", f"/api/projects/{l}/pause", {"paused": False})
    v = h.wait(t, lambda v: rested(v) and (v["task"]["finish_line"] or {}).get("state") == "left", secs=60)
    check(said.get("in_line") and by(v)[-1] == by(v)[1] and talk(v) == wrote_in and v["task"]["finish_line"]["kind"] == "combined"
          and v["task"]["step"] == "ready" and v["workflow"]["waiting"] is True,
          "in the line of finished work too it is combined by the agent that wrote it, and the item stays in its step",
          json.dumps([status, said, by(v), v["task"]["finish_line"], v["task"]["step"]]))
    status, said = h.goes_in(t)
    check(status == 200 and (lrepo / "both.txt").read_text() == "both-sides\n", "finished again, both are in", json.dumps([status, said])[:300])

    # The step the item rests in has an agent of its own that may write. It is not the writer, and stands in for it.
    q, qrepo = project("repo-wr-help")
    t, v, _ = built(q, "Helped", "team-help")
    (root / "agents" / "builder.md").rename(base / "builder.md")
    v = h.task(t)
    check(who(v)["name"] == "Helper" and who(v)["of"] == "step", "an agent of the step that may write stands in before the item's own", json.dumps(who(v)))
    (base / "builder.md").rename(root / "agents" / "builder.md")
    check(who(h.task(t))["name"] == "Builder", "and not while the one that wrote it can run")

    # A restart cuts it in the middle: the same agent goes on with it, in the same conversation.
    c, crepo = project("repo-wr-cut")
    t = h.new_task(c, "sleepfirst 4", title="Cut in the middle", workflow="team")
    written(t)
    v = h.wait(t, ready, secs=60)
    newer(crepo, "main-side")
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: v["task"]["state"] == "working" and len(v["turns"]) == 4)
    h.kill(); h.start()
    v = h.wait(t, lambda v: rested(v) and len(v["turns"]) >= 5 and v["turns"][-1]["state"] == "done", secs=60)
    check(v["turns"][3]["state"] == "interrupted" and by(v)[-1] == by(v)[1] and file(v) == "both-sides\n" and v["task"]["step"] == "ready",
          "a restart in the middle: the agent that wrote the work goes on combining it, and the item stays in its step",
          json.dumps([[x["state"] for x in v["turns"]], by(v), file(v), v["task"]["step"]]))

    # A failed check the person sends back goes to the writer too.
    k, _ = project("repo-wr-check", "! grep -q task-side both.txt || { echo 'writenow both.txt mended'; exit 1; }")
    t, v, wrote_in = built(k, "Check")
    h.ok("POST", f"/api/tasks/{t}/check")
    v = h.wait(t, lambda v: (v.get("check") or {}).get("state") == "failed")
    h.ok("POST", f"/api/tasks/{t}/check-fix")
    v = after(t, 3)
    check(by(v)[-1] == by(v)[1] and file(v) == "mended\n" and talk(v) == wrote_in and v["task"]["step"] == "ready",
          "a failed check sent back goes to the agent that wrote the work, and the item stays in its step", json.dumps([by(v), file(v), v["task"]["step"]]))

    # An item with one agent: nothing is said of who, and it combines as ever.
    one, orepo = project("repo-wr-one")
    t = h.new_task(one, "onclash both.txt both-sides\nwritenow both.txt task-side", title="One agent", start=True)
    h.wait(t, lambda v: idle(v) and v["turns"])
    newer(orepo, "main-side")
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    check(who(v) is None and file(v) == "both-sides\n" and any(e["data"].get("text", "").endswith("The agent is combining the two versions.") for e in v["events"] if e["kind"] == "note"),
          "an item without a workflow of the person's own combines as before", json.dumps([who(v), file(v)]))

    # The reviewer, which only reads, reached its account's limit, which is the builder's too: the item rests in the
    # review, and neither is asked. The item's own agent combines it at once.
    r, rrepo = project("repo-wr-rest")
    t = h.new_task(r, "Change the page.", title="Resting", workflow="team-limit")
    written(t)
    v = h.wait(t, lambda v: idle(v) and v["task"]["step"] == "review" and v["turns"][-1]["state"] == "failed", secs=60)
    check(who(v)["of"] == "item" and who(v)["instead_of"] == "Builder" and "Second plan rests until" in who(v)["why"],
          "an agent whose account rests is passed over, and so is one that only reads", json.dumps(who(v)))
    # By the time it resets, its limit lets turns through again.
    (me / "logins" / "b" / ".credentials.json").write_text("renewed\n")
    newer(rrepo, "main-side")
    n = len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    check(by(v)[-1] == by(v)[0] and v["task"]["step"] == "review", "the item's own agent is asked at once, and the item stays in the review", json.dumps([by(v), v["task"]["step"]]))
    v = h.wait(t, ready, secs=90)
    check(by(v)[-1] == by(v)[2] and [m["from"] + m["to"] for m in record_of(h, t, "task.move")][-1] == "reviewready",
          "once its account's limit has reset, the reviewer's cut turn still starts again, and the item goes on by what it said", json.dumps([by(v), v["turns"][-1]["outcome"]]))
