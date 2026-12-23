"""The flow check's `track_record` part, in a Workroom of its own: `flow.py WORKROOM --only track_record` runs it alone.
What the parts share is in flowlib.py."""
import signal, sqlite3
from urllib.parse import urlencode
from flowlib import check, git, idle, new_repo, rested, step_yaml, until, workflow_yaml, Workroom

near = lambda a, b: a is not None and abs(a - b) < 0.006


# fits: crates/workroom/src/track/* crates/workroom/src/engine/track.rs crates/workroom/src/engine/who_runs.rs
# seconds: 30
def track_record(base, others):
    """How each agent has done: a workflow in which one builds, another returns it and the first mends it; a failed
    check; a task reopened after it was finished; a stopped and a cut turn; an agent changed, removed and made again; and
    turns from before any of it was kept, which get an agent only where what is stored says it."""
    cfg = base / "tr-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True)
    (root / "prompts").mkdir()
    for name in ("builder", "reviewer"):
        (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\nmode: accept-edits\n---\nDo the {name}'s work.\n")
    (root / "prompts" / "build.md").write_text("cost 1.5\nsay built\noutcome done\n")
    (root / "prompts" / "review.md").write_text("cost 0.25\nsay no date\noutcome changes\n")
    h = Workroom(base / "h-tr", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tr"))})["id"]
    checked = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tr-checked"))})["id"]
    h.ok("POST", f"/api/projects/{checked}/check-command", {"command": "test ! -f bad.txt"})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("ship", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=9,
                  on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "review"}),
        step_yaml("review", "In review", "active", agent="reviewer", prompt="prompts/review.md", access="read", max_visits=1, on_cap="decide",
                  on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished", "changes": "build"}),
        step_yaml("decide", "Your word", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"approve": "finished", "changes": "build"}),
        step_yaml("finished", "Finished", "done"))})

    def record(**who):
        got = h.ok("GET", "/api/track-record?" + urlencode(who))
        return got if not got["counting"] else until(lambda: (lambda g: None if g["counting"] else g)(h.ok("GET", "/api/track-record?" + urlencode(who))), "the counting to end")

    def numbers(**who):
        n = record(**who)["numbers"]
        b = n["sent_back"]
        return {**b, **{k: n[k] for k in ("tasks", "finished", "dropped", "open", "follow_ups", "turns_cut")}, "usd": n["cost"]["usd"], "each": n["cost"]["each_finished"]}

    has = lambda got, **want: all((near(got[k], v) if isinstance(v, float) else got[k] == v) for k, v in want.items())

    # All at once: each is a task of its own.
    ship = h.new_task(p, "Write the page.", title="Ship", workflow="ship")
    h.move(ship, "build")
    failing = h.new_task(checked, "writenow bad.txt x\ncost 0.5", title="Failing", agent="builder", start=True)
    stopped = h.new_task(p, "call 0.4\nsleepfirst 120\nsay {}", title="Stopped", agent="builder", start=True)
    plain = h.new_task(p, "say hi\ncost 2.0", title="Plain", start=True)
    until(lambda: near(h.task(stopped)["turns"][0]["cost_usd"], 0.4), "the running turn's use to be counted")
    h.ok("POST", f"/api/tasks/{stopped}/stop")
    v = h.wait(ship, lambda v: v["task"]["step"] == "decide" and rested(v), secs=90)
    h.wait(failing, lambda v: idle(v) and any(e["kind"] == "check" and e["data"]["state"] == "failed" for e in v["events"]), secs=60)
    h.wait(plain, idle); h.wait(stopped, idle)
    until(lambda: numbers(agent="builder")["check"] == 1, "the failed check to be counted")
    b, r = numbers(agent="builder"), numbers(agent="reviewer")
    check(has(b, tasks=3, finished=0, by_agent=1, by_person=0, check=1, reopened=0, times=2, turns_cut=1),
          "the builder's work was returned once by an agent and failed its check once; the turn that was stopped is held against nobody", str(b))
    check(has(r, tasks=1, times=0, usd=0.25), "the reviewer that returned it has the task too, and nothing sent back", str(r))
    h.ok("POST", f"/api/tasks/{ship}/outcome", {"word": "changes"})
    h.wait(ship, lambda v: len(v["turns"]) >= 4 and v["task"]["step"] == "decide" and rested(v), secs=60)
    b = numbers(agent="builder")
    # The person's word begins a fresh round, in which the reviewer returns it once more.
    check(has(b, by_agent=2, by_person=1, follow_ups=0), "returned by the person is a number of its own", str(b))
    h.ok("POST", f"/api/tasks/{ship}/outcome", {"word": "approve"})
    h.wait(ship, lambda v: v["task"]["step"] == "finished" and rested(v))
    b = numbers(agent="builder")
    check(has(b, finished=1, each=6.0), "in its workflow's last step the task is finished, and four builds are its cost", str(b))
    steps = record(by="step")["steps"]
    check({s["step"]: s["sent_back"] for s in steps if s["workflow"] == "ship"} == {"build": 1, "review": 0}
          and [w["workflow"] for w in record(by="workflow")["workflows"]] == ["ship", "simple"], "the same rows answer by step and by workflow", str(steps)[:500])

    # Work with no named agent: finished, reopened with a change, and once more with nothing changed.
    login = record()["logins"][0]["login"]
    h.prompt(plain, "writenow a.txt a"); h.wait(plain, lambda v: len(v["turns"]) == 2 and idle(v))
    check(h.finish(plain)[0] == 200, "a task with no named agent is finished")
    h.prompt(plain, "say just a question")
    h.wait(plain, lambda v: len(v["turns"]) == 3 and v["task"]["state"] == "merged")
    n = numbers(login=login)
    check(has(n, tasks=1, finished=1, reopened=0, follow_ups=2), "a question on finished work that changes nothing did not reopen it", str(n))
    h.prompt(plain, "writenow b.txt b"); h.wait(plain, lambda v: len(v["turns"]) == 4 and idle(v))
    n = numbers(login=login)
    check(has(n, tasks=1, finished=0, open=1, reopened=1, times=1, follow_ups=3), "taken up again with a change, it is one reopened, and the messages stay apart", str(n))

    # The agent is changed: its work before and after.
    file = h.ok("GET", "/api/orgs/default/agents")["agents"][0]
    h.ok("POST", "/api/orgs/default/agents/builder", {**file, "model": "opus"})
    after = h.new_task(p, "say hi\ncost 1.0", title="After", agent="builder", start=True)
    h.wait(after, idle)
    # A turn a restart cuts, on the page's own count of what is held against someone: nobody.
    cut = h.new_task(p, "call 0.4\nsleepfirst 120\nsay {}", title="Cut", agent="builder", start=True)
    until(lambda: near(h.task(cut)["turns"][0]["cost_usd"], 0.4), "the running turn's use to be counted")
    h.kill(signal.SIGTERM); h.start()
    h.wait(cut, lambda v: idle(v) and len(v["turns"]) >= 2 and v["turns"][-1]["state"] == "done", secs=60)
    got = record(agent="builder")
    ch = got["changes"]
    check([[w["what"] for w in d["what"]] for d in ch["dates"]] == [["model"]] and ch["latest"]["before"]["tasks"] == 3 and ch["latest"]["after"]["tasks"] == 2,
          "the change of its model has its date, with the work before and after it", str({**ch, "latest": {k: (v["tasks"] if isinstance(v, dict) else v) for k, v in ch["latest"].items()}}))
    b = numbers(agent="builder")
    check(has(b, tasks=5, times=4, turns_cut=2, follow_ups=0), "a cut turn, and its start again, count against nobody and are no message of the person's", str(b))

    # Rows from before any of it was kept: the same numbers again, from what is stored, and no guess where it says none.
    before = {k: numbers(**who) for k, who in {"builder": {"agent": "builder"}, "reviewer": {"agent": "reviewer"}, "login": {"login": login}}.items()}
    h.kill(signal.SIGTERM)
    db = sqlite3.connect(h.home / "workroom.db")
    db.execute("UPDATE meter SET agent = NULL, agent_life = 0, agent_version = 0, whole = 0")
    db.execute("DELETE FROM work_marks"); db.execute("DELETE FROM upkeep WHERE name LIKE 'track%'")
    db.execute("DELETE FROM frames WHERE turn_id = (SELECT MIN(turn_id) FROM meter WHERE task_id = ?)", (plain,))
    # What started the last two builds is gone. One has its agent's name with its prompt, the other not even that.
    *_, by_name, nameless = [t for t, in db.execute("SELECT turn_id FROM meter WHERE task_id = ? AND step = 'build' ORDER BY turn_id", (ship,))]
    for turn in (by_name, nameless):
        db.execute("DELETE FROM events WHERE kind = 'workflow' AND task_id = ? AND json_extract(data, '$.turn') = ?", (ship, turn))
    db.execute("UPDATE events SET data = json_remove(data, '$.agent') WHERE kind = 'prompt' AND task_id = ? AND json_extract(data, '$.turn') = ?", (ship, nameless))
    db.commit(); db.close()
    h.start()
    b, r = numbers(agent="builder"), numbers(agent="reviewer")
    check(r == before["reviewer"] and has(b, tasks=5, by_agent=2, by_person=1, check=1, turns_cut=2) and near(b["usd"], before["builder"]["usd"] - 1.5),
          "older turns get their agent, and their cost, where what is stored says it", f"{b} {before['builder']}")
    check(has(record()["unknown"], tasks=1), "and a turn nothing says it of is not known, never guessed", str(record()["unknown"]))
    n = record(login=login)["numbers"]
    check(n["cost"]["usd"] is None and n["cost"]["each_finished"] is None and n["cost"]["earlier"]["tasks"] == 1 and n["cost"]["earlier"]["usd"] > 1.9,
          "a task with one turn that was not counted whole is in no cost but the one apart", str(n["cost"]))

    # The newest version is brought in, and is broken itself: the check fails on what the agent did not make.
    clean = h.new_task(checked, "writenow good.txt x\ncost 0.5", title="Clean", agent="reviewer", start=True)
    ended = lambda state: lambda v: idle(v) and [e for e in v["events"] if e["kind"] == "check" and e["data"]["state"] == state]
    h.wait(clean, ended("passed"), secs=60)
    main = base / "repo-tr-checked"
    (main / "bad.txt").write_text("x\n")
    git(main, "add", "-A"); git(main, "commit", "-q", "-m", "broken")
    was = numbers(agent="reviewer")
    h.ok("POST", f"/api/tasks/{clean}/update")
    h.wait(clean, ended("failed"), secs=60)
    r = numbers(agent="reviewer")
    check(was["check"] == r["check"] == 0 and r["times"] == was["times"], "a check that fails on the newest version brought in is held against nobody", str(r))

    # Moved to another login "and go on": the same request again, which the person did not write twice.
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b"})
    h.ok("POST", "/api/accounts/b/offer", {"offer": True})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    spent = h.new_task(p, "say one\ncost 0.5\nfail", title="Spent", start=True)
    h.wait(spent, lambda v: idle(v) and v["turns"][-1]["state"] == "failed")
    h.ok("POST", f"/api/tasks/{spent}/runs-as", {"runs_as": "b", "go_on": True})
    h.wait(spent, lambda v: idle(v) and len(v["turns"]) == 2)
    row = lambda **who: next(t for t in record(**who)["tasks"] if t["id"] == spent)
    check(row(login=login)["follow_ups"] == 0 and row(login="b")["turns"] == 1, "what is sent again after a move to another login is no follow-up", str(row(login=login)))
    h.prompt(spent, "say two\ncost 0.75"); h.wait(spent, lambda v: idle(v) and len(v["turns"]) == 3)
    check(row(login="b")["follow_ups"] == 1, "and the person's next message is one", str(row(login="b")))

    # Back to an earlier Workroom, which keeps none of it, and updated again: what it left out is filled in.
    was, was_clean = row(login="b"), numbers(agent="reviewer")
    h.kill(signal.SIGTERM)
    db = sqlite3.connect(h.home / "workroom.db")
    file_of = "SELECT agent_file FROM tasks WHERE id = ?"
    named = db.execute(file_of, (clean,)).fetchone()[0]
    db.execute("UPDATE meter SET agent = NULL, agent_life = 0, agent_version = 0, whole = 0 WHERE turn_id = (SELECT MAX(turn_id) FROM meter) OR task_id = ?", (clean,))
    db.execute("UPDATE upkeep SET lines = (SELECT MIN(turn_id) - 1 FROM meter WHERE agent IS NULL AND task_id = ?) WHERE name = 'track_older'", (clean,))
    db.commit(); db.close()
    h.start()
    check(row(login="b") == was and was["cost_whole"] and numbers(agent="reviewer") == was_clean,
          "turns an earlier Workroom took since are filled in at the next start", f"{row(login='b')} {was}")
    db = sqlite3.connect(h.home / "workroom.db")
    now_named = db.execute(file_of, (clean,)).fetchone()[0]; db.close()
    check(named and now_named == "", "and a task it had a turn of names no version of its agent's file, which may be an older one", f"{named} {now_named}")

    # Removed, and made again under the same name.
    h.ok("POST", "/api/orgs/default/agents/builder/remove")
    gone = [a for a in record()["agents"] if a["agent"] == "builder"]
    made = h.ok("POST", "/api/orgs/default/agents", {**file, "id": None})["agent"]["id"]
    new = record(agent="builder")
    check(len(gone) == 1 and not gone[0]["current"] and gone[0]["tasks"] == 5 and made == "builder" and new["numbers"]["tasks"] == 0 and new["changes"]["dates"] == [],
          "a removed agent keeps its numbers, and a new one of the same id has none of them", f"{gone} {new['numbers']['tasks']} {made}")
    check(numbers(agent="builder", life=gone[0]["life"])["tasks"] == 5 and h.call("GET", "/api/track-record?agent=nobody")[0] == 404
          and h.call("GET", "/api/track-record?days=x")[0] == 400, "the removed one's record is still read, and an agent there never was is not found")
    # A plain project has no check and no steps to speak of.
    n = record(login=login)["numbers"]
    check(not n["has_check"] and not n["has_steps"], "work in a project with no check and no workflow says that neither can send it back", str(n))
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record still verifies after all of it")
