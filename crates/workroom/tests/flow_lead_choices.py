"""The flow check's `lead_choices` part, in a Workroom of its own: `flow.py WORKROOM --only lead_choices` runs it alone.
What the parts share is in flowlib.py."""
import json, re, time
from flowlib import answer_all, check, GATE, idle, new_repo, open_gate, record_of, says, step_yaml, until, workflow_yaml, Workroom


# seconds: 26
def lead_choices(base, others):
    """What a project's coordinator (`leads`) may choose for a task, and what it hears of checks. project_status lists
    the named agents, workflows and goals, a line each, and says why one cannot be used; start_task takes them, and hands
    other tasks' summaries on whole; a long summary can be read on. When it only proposes, the proposal keeps all of it
    for the person's Start. A check is in project_status; one that failed and that the agent was not sent starts it,
    one that passed does not."""
    root = base / "lead-settings"
    (root / "agents").mkdir(parents=True)
    # An agent whose tool the settings do not have, as a file edited by hand can be.
    (root / "agents" / "helper.md").write_text("---\nname: Helper\nkind: claude\ntools: nowhere\n---\nhelp\n")
    # A home with the sign-in of a second account.
    me = base / "lead-home"
    (me / "logins" / "b").mkdir(parents=True)
    (me / "logins" / "b" / ".credentials.json").write_text("sign-in of b\n")
    h = Workroom(base / "h-lead-choices", {"WORKROOM_TEST_LEAD_SETTLE_MS": "200", "WORKROOM_CONFIG": str(root / "config.toml"), "HOME": str(me)})
    h.start(); others.append(h)
    h.ok("POST", "/api/orgs/default/agents", {"name": "Code builder", "about": "Builds what the scout found", "kind": "claude", "mode": "accept-edits"})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("ship", "build", step_yaml("build", "Build it", "active"), step_yaml("done", "Done", "done"))})
    (root / "workflows" / "broken.yaml").write_text("schema: 1\nid: broken\nname: Broken\nstart: nowhere\nsteps: []\n")
    (root / "workflows" / "helped.yaml").write_text(workflow_yaml("helped", "ask", step_yaml("ask", "Ask", "active", agent="helper"), step_yaml("done", "Done", "done")))
    h.ok("POST", "/api/orgs/default/goals", {"name": "Launch"})
    h.ok("POST", "/api/orgs/default/goals", {"name": "Later", "status": "paused"})
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-lead-choices"))})["id"]
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def wr(name, args=None):
        before = len(says(h.task(lead)))
        h.wait(lead, idle)
        h.prompt(lead, f"wr {name} " + json.dumps(args or {}))
        while True:  # news may start a turn before this one: go on until the call has its answer
            said = " ".join(says(answer_all(h, lead))[before:])
            if "workroom said: " in said or "workroom refused: " in said:
                return said
            h.wait(lead, lambda v: v["turns"][-1]["state"] == "running" or "workroom " in " ".join(says(v)[before:]))

    def task_named(title):
        return until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == title), None), f"the task {title}")

    status = wr("project_status")
    line = lambda id: next((x for x in status.split("\n") if x.startswith(f"- {id}")), "")
    check("Code builder" in line("code-builder") and "Builds what the scout found" in line("code-builder")
          and "steps Build it, Done" in line("ship") and "cannot be used" not in line("code-builder") + line("ship") + line("launch")
          and "Launch" in line("launch"),
          "project_status lists the agents, workflows and goals a task can be given, a line each", status[-1500:])
    check("cannot be used now: its tool" in line("helper") and "cannot be used now" in line("broken")
          and 'cannot be used now: its step "ask" runs as "helper"' in line("helped") and "cannot be used now: it is paused" in line("later"),
          "one that cannot be used now says why", status[-1500:])
    refused = [wr("start_task", {"title": "No", "prompt": "say no", **more}) for more in
               ({"agent": "builder"}, {"agent": "helper"}, {"workflow": "helped"}, {"workflow": "nope"}, {"goal": "later"}, {"summaries": [lead]}, {"summaries": 1})]
    check(all("Made task" not in x for x in refused) and not any(t["title"] == "No" for t in h.ok("GET", "/api/state")["tasks"]),
          "a choice that cannot be used is refused, and no task is made", json.dumps(refused)[:1500])

    # A long report: read in parts to its end, and handed on whole to the next task without reading it.
    scout = h.new_task(p, "md " + "finding " * 1800 + "LAST-FINDING", start=True, title="Scout")
    h.wait(scout, idle)
    whole = h.ok("GET", f"/api/tasks/{scout}/summary")
    first = wr("task_summary", {"task": scout})
    more = re.search(r'"from": (\d+)', first)
    ends = []
    while more and len(ends) < 9:
        ends.append(wr("task_summary", {"task": scout, "from": int(more.group(1))}))
        more = re.search(r'"from": (\d+)', ends[-1])
    check(ends and f"of {whole['size']}" in first and "this is its end" in ends[-1] and "LAST-FINDING" in ends[-1],
          "a summary that is cut says where to read on, to its end", json.dumps([first[-200:], [e[-200:] for e in ends]]))
    made = wr("start_task", {"title": "Build", "prompt": "say building\nargv", "agent": "code-builder", "workflow": "ship",
                             "goal": "launch", "summaries": [scout]})
    b = task_named("Build")
    v = h.wait(b["id"], idle)
    given = [e["data"] for e in v["events"] if e["kind"] == "prompt"][0].get("attachments", [])
    ref = record_of(h, b["id"], "task.referred")
    check("and started it" in made and (b["named_agent"], b["workflow"], b["goal"]) == ("code-builder", "ship", "launch"),
          "start_task puts the task on the agent, workflow and goal it names", json.dumps([made, b])[:900])
    check([(g["name"], g["size"]) for g in given] == [(whole["name"], whole["size"])] and any("LAST-FINDING" in x for x in says(v))
          and [r["from_task"] for r in ref] == [scout]
          and h.entries("task.referred", task=b["id"])[0]["actor"].startswith("agent:"),
          "the other task's summary goes with it whole, and the record says the coordinator handed it on", json.dumps([given, ref])[:900])

    # Checks: a failed one that its agent is not sent is news; project_status says how each stands; a green one is not news.
    news = lambda: [m for m in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if m["from_actor"] in ("lead:news", "lead:note")]
    checked = lambda t, state: h.wait(t, lambda v: idle(v) and any(e["kind"] == "check" and e["data"]["state"] == state for e in v["events"]), secs=60)
    # The check ends once the coordinator has heard of the turn's end, so its result comes as news of its own.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; grep -q good work.txt", "fix_rounds": 0})
    wr("start_task", {"title": "Fails", "prompt": "writenow work.txt bad", "agent": "code-builder"})
    bad = task_named("Fails")["id"]
    checked(bad, "running")
    during = wr("project_status")
    open_gate(h)
    checked(bad, "failed")
    told = until(lambda: next((m for m in news() if "its check failed" in m["text"] and m["state"] == "delivered"), None),
                 "the coordinator to be told of the failed check", secs=40)
    after = wr("project_status")
    check("its check is running" in during and "Fails" in told["text"] and "its check failed (" in after,
          "a failed check its agent is not sent starts the coordinator, and project_status says how a check stands",
          json.dumps([during[:600], told, after[:600]]))
    wr("start_task", {"title": "Passes", "prompt": "writenow work.txt good", "agent": "code-builder"})
    good = task_named("Passes")["id"]
    checked(good, "running")
    # It looks while the check runs, so the turn's end is no news to it any more: only the check could be.
    wr("project_status")
    wakes = len(h.entries("lead.wake"))
    open_gate(h)
    checked(good, "passed")
    time.sleep(2)  # far longer than news waits for more here: a wake that must NOT come has the time to
    now = h.entries("lead.wake")[wakes:]
    check(now == [] and not any("check passed" in m["text"] for m in news()) and "its check passed" in wr("project_status"),
          "a check that passes starts nothing; project_status says it passed", json.dumps([now, news()[-2:]])[:900])

    # An agent whose account rests after its usage limit: the list says so, and start_task makes no task on it.
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    h.ok("POST", "/api/orgs/default/agents", {"name": "Tired", "about": "Rests", "kind": "claude", "account": "b"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    h.wait(h.new_task(p, "limit 600", title="Uses it up", agent="tired", start=True), lambda v: idle(v) and v["turns"])
    status = wr("project_status")
    said = wr("start_task", {"title": "Rested", "prompt": "say no", "agent": "tired"})
    check("reached its usage limit" in line("tired") and "reached its usage limit" in said
          and not any(t["title"] == "Rested" for t in h.ok("GET", "/api/state")["tasks"]),
          "an agent whose account rests is refused as project_status says", json.dumps([line("tired"), said])[:900])

    # It only proposes: the proposal keeps what it chose, for the person's card, and their Start makes the task so.
    h.ok("POST", f"/api/projects/{p}/coordinator", {"may": "propose"})
    wr("start_task", {"title": "Proposed", "prompt": "say proposed", "agent": "code-builder", "workflow": "ship", "goal": "launch", "summaries": [scout]})
    wr("start_task", {"title": "Only a summary", "prompt": "say proposed", "summaries": [scout]})
    proposed = lambda title: next((x for x in h.ok("GET", "/api/state")["proposals"] if x["title"] == title), None)
    prop = proposed("Proposed")
    # Another project of the same organization: a summary stays in the project it is of.
    other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-lead-other"))})["id"]
    crossed = [h.call("POST", f"/api/proposals/{proposed(x)['id']}/accept", {"project_id": other}) for x in ("Proposed", "Only a summary")]
    check(all(status == 409 and "stay in that project" in said.get("error", "") for status, said in crossed)
          and proposed("Proposed") and proposed("Only a summary")
          and not any(t["project_id"] == other for t in h.ok("GET", "/api/state")["tasks"]),
          "a proposal with summaries does not start in another project, and waits on", json.dumps(crossed)[:900])
    took = h.ok("POST", f"/api/proposals/{prop['id']}/accept", {})
    v = h.wait(took["task"], idle)
    t = v["task"]
    check(prop["chosen"]["agent_name"] == "Code builder" and prop["chosen"]["summaries"] == [scout] and prop["project_id"] == p
          and (t["named_agent"], t["workflow"], t["goal"]) == ("code-builder", "ship", "launch") and any("LAST-FINDING" in x for x in says(v))
          and h.entries("task.referred", task=took["task"])[0]["actor"] == "person",
          "a proposal keeps the agent, workflow, goal and summaries, and the person's Start makes the task with them",
          json.dumps([prop, t["named_agent"], t["workflow"], t["goal"]])[:900])
