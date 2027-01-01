"""The flow check's `changed_while_off` part, in a Workroom of its own: `flow.py WORKROOM --only changed_while_off` runs
it alone. What the parts share is in flowlib.py."""
import pathlib, signal, sqlite3, time
from flowlib import check, idle, new_repo, until, Workroom


# fits: crates/workroom/src/engine/taken_up.rs crates/workroom/src/engine/task_agent.rs crates/workroom/src/engine/placing.rs
# seconds: 15
def changed_while_off(base, others):
    """An "always allow" holds for the tool it was given for, also when the settings file is changed while Workroom is
    stopped. A start with the same tools takes nothing out."""
    server = pathlib.Path(__file__).resolve().parent / "fake_mcp.py"
    cfg = base / "off-settings" / "config.toml"
    clock = base / "off-clock"; clock.write_text("0")  # a clock of its own looks every second
    h = Workroom(base / "h-off", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    repo = new_repo(base / "repo-off")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/mcp", {"id": "notes", "command": str(server), "args": ["--as", "one"]})
    h.ok("POST", "/api/mcp/notes/users", {"every": True})
    accept()

    def begin(prompt):
        # A change counts by whole seconds: a request of the same second is taken for one from before it.
        time.sleep(1.05 - time.time() % 1)
        return h.new_task(project, prompt, title="Off", start=True)

    def asks(prompt):
        t = begin(prompt)
        v = h.wait(t, lambda v: v["permissions"] or idle(v) and v["turns"])
        asked = [p["tool"] for p in v["permissions"]]
        for p in v["permissions"]:
            h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "project"})
        h.wait(t, idle)
        return asked

    def over_a_stop(change):
        h.kill(signal.SIGTERM)
        change()
        h.start()
        accept()
    call, touch = "mcpcall notes echo hi", "bash touch one"
    first = asks(call), asks(touch)
    over_a_stop(lambda: cfg.write_text("# a comment\n" + cfg.read_text()))
    check(first == (["mcp__notes__echo"], ["Bash"]) and (asks(call), asks(touch)) == ([], []) and not h.entries("settings.mcp.grants_dropped"),
          "after a restart with the same tools, what was allowed always is not asked again", str(first))
    over_a_stop(lambda: cfg.write_text(cfg.read_text().replace('"one"', '"two"')))
    asked, said = (asks(call), asks(touch)), [e["detail"] for e in h.entries("settings.mcp.grants_dropped")]
    check(asked == (["mcp__notes__echo"], []), "a tool changed while Workroom was stopped is asked about again, and nothing else is", str(asked))
    # Changed while it runs, and the answer to a request from before is the first to come after that.
    t = begin("mcpcall notes sees /")
    p = h.wait(t, lambda v: v["permissions"])["permissions"][0]
    cfg.write_text(cfg.read_text().replace('"two"', '"three"'))
    status, why = h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "project"})
    check(status == 409 and "changed since" in why["error"], "a request from before a change cannot be allowed always, though nothing has read the file since", str(why))
    check([(d["id"], d["grants_dropped"]) for d in said] == [("notes", 1)] and "outside this page" in said[0]["why"], "and the record says why", str(said))
    h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "deny"}); h.wait(t, idle); accept()

    # A project moved by hand, and what it leaves behind fails at the last step: done again, the record has all of it, once.
    t = begin("mcpcall notes sees /")
    p = h.wait(t, lambda v: v["permissions"])["permissions"][0]
    h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "task"}); h.wait(t, idle)
    other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-off-other"))})["id"]
    h.ok("POST", f"/api/projects/{project}/together", {"projects": [other]})
    h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
    db = sqlite3.connect(h.home / "workroom.db", timeout=20)
    db.execute("CREATE TRIGGER no BEFORE DELETE ON project_links BEGIN SELECT RAISE(ABORT, 'full'); END"); db.commit()
    cfg.write_text(cfg.read_text() + f'\n[projects."{repo}"]\norg = "press"\n')
    until(lambda: h.call("GET", f"/api/tasks/{t}/shares")[0] == 409, "the change to be read, and its taking back to fail")
    check(not h.entries("project.left_behind"), "while taking back fails, the record does not say that it was done")
    db.execute("DROP TRIGGER no"); db.commit(); db.close()
    said = [e["detail"] for e in until(lambda: h.entries("project.left_behind"), "what it left behind to be taken back")]
    check([(d["grants_dropped"], d["together_dropped"]) for d in said] == [(2, 1)], "then the record says all that went, a task's answer too, once", str(said))
