"""The flow check's `trials_refused` part, in a Workroom of its own: `flow.py WORKROOM --only trials_refused` runs it alone.
What the parts share is in flowlib.py."""
import json, sqlite3, subprocess
from pathlib import Path
from flow_agent_notes import suggest
from flow_trials import agents_in, WORDS
from flowlib import check, new_repo, step_yaml, until, workflow_yaml, WORKROOM


# fits: crates/workroom/src/engine/trials.rs crates/workroom/src/engine/tries.rs crates/workroom/src/engine/attempts.rs crates/workroom/src/api/routes.rs
# seconds: 20
def trials_refused(base, others):
    """Only the person starts a trial, and of nothing in it is anything kept: no attempt is finished, sent on, written to or
    kept, by the page, a request or the task command, also after the decision. A task that cannot be done again says why."""
    a, agents, _ = agents_in(base, "tr")
    h = a.h; others.append(h)
    first, _ = a.run("ada", "writenow stock.txt counted", title="Count the stock")
    a.more(first, suggest(text=WORDS))
    s = a.waiting()[0]

    # No tool, no command, no advice.
    _, said = a.run("ada", "wr list", *(f"wr {tool} " + json.dumps({"suggestion": s["id"], "task": first}) for tool in ("start_trial", "try_suggestion")))
    offered = said.split("tools: ")[1].splitlines()[0]
    check("trial" not in offered and "try_" not in offered and said.count("there is no tool") == 2 and "trial" not in a.waiting()[0], "an agent has no tool that starts a trial", said[-700:])
    refused = [a.ask(s, first, {"Workroom-Driver": who}) for who in ("", "person", "script", "ada")]
    check(all(code in (400, 409) for code, _ in refused) and refused[2][0] == 409 and "only a person" in refused[2][1]["error"] and h.entries("suggestion.try") == [],
          "nor does the task command, whoever drives it", json.dumps(refused))

    # Which task: another agent's, one that changed two projects, one whose version is gone, one of another organization.
    bens, _ = a.run("ben", "say hello")
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tr2"))})["id"]
    h.ok("POST", f"/api/projects/{a.project}/together", {"projects": [p2]})
    two, _ = a.run("ada", "say both", also=[p2])
    h.ok("POST", f"/api/projects/{a.project}/together", {"projects": []})
    gone, _ = a.run("ada", "say gone")
    moved = h.new_task(p2, "say moved", title="Moved", start=True, agent="ada")
    h.wait(moved, lambda v: v["task"]["state"] == "idle")
    steps = [step_yaml("todo", "To do", "backlog"), step_yaml("work", "Working", "active", on={"enter": ["start_agent"]}), step_yaml("end", "End", "done")]
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("mine", "work", *steps)})
    stepped = h.new_task(a.project, "say stepped", title="Stepped", agent="ada", workflow="mine")
    h.wait(stepped, lambda v: v["turns"] and v["task"]["state"] == "idle")
    h.ok("POST", "/api/orgs", {"id": "desk", "name": "Desk"})
    h.ok("POST", f"/api/projects/{p2}/settings", {"key": "org", "value": "desk"})
    h.kill()
    with sqlite3.connect(Path(h.home) / "workroom.db") as c:
        c.execute("UPDATE turns SET head_start = ? WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?)", ("1" * 40, gone))
        # And many newer tasks of the agent's that never began, so have no version to start from.
        for n in range(40):
            new = c.execute("INSERT INTO tasks (project_id, title, prompt, state, org, named_agent, created_ts) SELECT project_id, 'Never began', prompt, 'discarded', org, named_agent, created_ts FROM tasks WHERE id = ?", (first,)).lastrowid
            c.execute("INSERT INTO meter (turn_id, started_ts, ended_ts, state, task_id, project_id, org, agent, agent_life) SELECT ?, started_ts, ended_ts, state, ?, project_id, org, agent, agent_life FROM meter WHERE task_id = ? LIMIT 1", (10**7 + n, new, first))
    c.close()
    h.start()
    why = {name: a.ask(s, t) for name, t in (("bens", bens), ("two", two), ("gone", gone), ("moved", moved), ("none", 9999))}
    check(all(code == 409 for code, _ in why.values()) and "another agent did it" in why["bens"][1]["error"] and "several projects" in why["two"][1]["error"]
          and "version it started from" in why["gone"][1]["error"] and "another organization" in why["moved"][1]["error"] and "not there any more" in why["none"][1]["error"],
          "a task that cannot be done again is refused in plain words", json.dumps(why))
    offer = a.offer(s)["tasks"]
    check({x["id"] for x in offer} & {bens, two, gone, moved} == set() and offer[0]["id"] == first and [x["stepless"] for x in offer if x["id"] == stepped] == [True],
          "nor is it offered; one behind many that can't be is, and says that the steps of its workflow are left out", json.dumps(offer))
    a.more(gone, suggest(text="From the one that is gone."))
    late = [x for x in a.waiting() if x["from_task"] == gone][0]
    offer = a.offer(late)
    check("version it started from" in offer["why"] and offer["tasks"], "where the one it came from cannot be, the others are offered", json.dumps(offer))
    a.dismiss(late)

    # A budget that lets one start: the other says why, and the first goes on.
    used = h.ok("GET", "/api/usage?by=org&since=2020-01-01")["usage"][0]["turns"]
    h.ok("POST", "/api/budgets", {"id": "one-more", "scope": "org:default", "measure": "turns", "limit": used + 1, "period": "total"})
    made, t = a.start(s, stepped)
    a.h.wait(t[0], lambda v: v["turns"] and v["task"]["state"] == "idle")
    view = a.page(made)
    check(made["attempts"][1]["refused"] and "budget" in view["attempts"][1]["note"] and view["attempts"][1]["says"] == "could not start" and view["attempts"][0]["says"] == "done"
          and view["trial"]["stepless"] and h.task(t[0])["task"]["workflow"] == "simple" and not a.waiting()[0]["trial"]["runs"],
          "one that a budget stops says why, and the other is done, on the built-in workflow", json.dumps(view)[:900])
    h.ok("POST", "/api/budgets/one-more/remove")

    # Nothing of it is kept, while it is open and after it.
    made, t = a.start(s, first)
    a.ended(t)

    def tries_all(x):
        head = h.task(x)["task"].get("head") or h.task(x)["task"]["base_sha"]
        said = [h.finish(x)] if a.state(x) == "idle" else []
        said += [h.call("POST", f"/api/tasks/{x}/{what}", body) for what, body in (
            ("merge", {"head": head}), ("prompt", {"text": "go on"}), ("publish", {}), ("update", {}), ("done", {}), ("move", {"step": "done"}), ("sides", {"text": "what were you told?"}))]
        said.append(h.call("POST", f"/api/projects/{a.project}/tries/{made['id']}/keep", {"task": x}))
        ran = subprocess.run([WORKROOM, "task", "finish", str(x), "--port", h.url.rsplit(":", 1)[1]], env=h.env, capture_output=True, text=True, timeout=30)
        return [code for code, _ in said if code < 400], ran.returncode, said
    during = [tries_all(x) for x in t]
    check(all(ok == [] and ran != 0 for ok, ran, _ in during), "no attempt of a trial is finished, kept, sent on or written to", json.dumps(during)[:1500])
    a.dismiss(s); a.discarded(t)
    after = [tries_all(x) for x in t]
    check(all(ok == [] and ran != 0 for ok, ran, _ in after), "nor after the decision", json.dumps(after)[:1500])
    # An earlier Workroom, which knows nothing of trials, is held by the database itself.
    with sqlite3.connect(Path(h.home) / "workroom.db", timeout=10) as c:
        try: c.execute("UPDATE tries SET state = 'kept', kept_task = ? WHERE id = ?", (t[1], made["id"])); held = ""
        except sqlite3.IntegrityError as e: held = str(e)
    c.close()
    check("try a suggestion" in held and not (agents / "ada").exists(), "and the database itself refuses it, for an earlier Workroom", held)

    # Its project goes to another organization: the trial is over, and the card says nothing of it.
    a.more(first, suggest(text="Another lesson."))
    s = a.waiting()[0]
    made, t = a.start(s, first)
    a.ended(t)
    h.ok("POST", f"/api/projects/{a.project}/settings", {"key": "org", "value": "desk"})
    a.discarded(t)
    view = a.page(made)
    until(lambda: [e for e in h.entries("suggestion.try_end") if e["detail"]["try"] == made["id"]], "the end in the record")
    check(a.waiting()[0]["trial"] == {"moved": True} and "Another lesson." not in json.dumps(view) and view["title"] == "Trial of a note",
          "in another organization the page says nothing of the words, and the card nothing of the work", json.dumps(view)[:900])
