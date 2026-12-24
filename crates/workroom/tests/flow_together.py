"""The flow check's `together` part, in a Workroom of its own: `flow.py WORKROOM --only together` runs it alone.
What the parts share is in flowlib.py."""
from flowlib import check, idle, new_repo, Workroom


# fits: crates/workroom/src/engine/together.rs crates/workroom/src/engine/task_parts.rs crates/workroom/src/db/together.rs
# seconds: 5
def together(base, others):
    """A task that changes another project too: only where the person chose that before, and its part there is a task to
    nobody. What would take one of them alone is refused."""
    h = Workroom(base / "h-together", {"WORKROOM_TEST_TOGETHER": "1"}).start(); others.append(h)
    app, login, docs = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"together-{n}")), "name": n})["id"] for n in ("app", "login", "docs"))
    ask = lambda *also, project=app: h.call("POST", "/api/tasks", {"project_id": project, "title": "Sign in", "prompt": "writenow a.txt one",
                                                                  "mode": "accept-edits", "also": list(also)})
    tasks = lambda: [t["id"] for t in h.ok("GET", "/api/state")["tasks"]]
    s, said = ask(login)
    check(s == 409 and "may not change" in said["error"] and tasks() == [], "a task changes no other project before the person chose that, and none is made", str(said))
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
    chosen = h.entries("project.together")
    check([e["detail"]["projects"] for e in chosen] == [[login]], "the choice is in the record", str(chosen))
    check([ask(docs)[0], ask(login, docs)[0], ask(app, project=login)[0]] == [409, 409, 409] and tasks() == [], "nor any but the one that was chosen, nor the other way round")
    s, made = ask(login)
    t = made["id"]
    seen = h.task(t)["task"]["also"]
    check(s == 200 and tasks() == [t] and [x["project_id"] for x in seen] == [login], "then it is one task, which says which other project it changes", str(seen))
    entry = h.entries("task.create", task=t)[-1]["detail"]
    check(entry["also"] == [login], "and so does the record", str(entry))
    # The part has the next number. It is there for nobody.
    part = [h.call("GET", f"/api/tasks/{t + 1}")[0], h.call("POST", f"/api/tasks/{t + 1}/start")[0], h.call("POST", f"/api/tasks/{t + 1}/discard")[0]]
    check(part == [404, 404, 404], "its part in the other project is no task to ask for, start or discard", str(part))
    h.ok("POST", f"/api/tasks/{t}/start"); h.wait(t, idle)
    s, said = h.call("POST", f"/api/tasks/{t}/publish", {})
    check(s == 409 and "changes other projects too" in said["error"] and h.task(t)["task"]["state"] == "idle", "it is not pushed by halves", str(said))
    h.kill(); h.start(); h.wait(t, idle)
    check(tasks() == [t] and h.task(t)["task"]["also"] == seen, "after a restart it is as it was")
    h.ok("POST", f"/api/tasks/{t}/discard")
    check(h.task(t)["task"]["also"] == [] and h.call("GET", f"/api/tasks/{t + 1}")[0] == 404, "discarded, its part goes with it")
