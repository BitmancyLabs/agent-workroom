"""The flow check's `lead_wakes` part, in a Workroom of its own: `flow.py WORKROOM --only lead_wakes` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, signal, sqlite3, subprocess, time
from flowlib import answer_all, check, idle, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# fits: crates/workroom/src/engine/lead_stands.rs crates/workroom/src/engine/leads.rs
# seconds: 40
def lead_wakes(base, others):
    """Tasks that other people and scripts run do not start a project's coordinator. Their news is kept, also across a
    restart, and goes along once with the next turn it has, which says where each of them stands by then: whose it is, its
    check, its Finish, that it was sent back and read again. A task nobody looks after starts it once it needs the person.
    All of it in a plain folder: no git of the person's, and nothing online."""
    config = base / "lead-wakes-settings" / "config.toml"
    (config.parent / "prompts").mkdir(parents=True)
    (config.parent / "prompts" / "read.md").write_text("say I read it.\noutcome approve\n")
    (config.parent / "prompts" / "write.md").write_text("writenow read.txt 1\noutcome done\n")
    folder = base / "lead-wakes-folder"
    folder.mkdir(); (folder / "page.txt").write_text("start\n")
    home = base / "h-lead-wakes"
    h = Workroom(home, {"WORKROOM_TEST_LEAD_SETTLE_MS": "200", "WORKROOM_CONFIG": str(config)}).start(); others.append(h)
    steps = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("reads", "build",
        step_yaml("build", "Building", "active", prompt="prompts/write.md", on=steps, outcomes={"done": "read"}),
        step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", on=steps, outcomes={"approve": "finished"}),
        step_yaml("finished", "Finished", "done"))})
    p = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def news():
        return [m for m in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if m["from_actor"].startswith("lead:")]

    def run(*args):
        """`workroom task` as a script that says its name runs it."""
        env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "WORKROOM_DRIVER": "nightly",
               "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=folder, text=True, capture_output=True, input="", timeout=120)
        return r.returncode, r.stdout, r.stderr

    def sql(text, *values):
        with sqlite3.connect(home / "workroom.db", timeout=30) as db:
            return db.execute(text, values).fetchall()

    def told():
        """All that was sent to agents and says where tasks stand now."""
        return "\n".join(r[0] for r in sql("SELECT body FROM frames WHERE body LIKE '%Where these tasks stand now%' ORDER BY id"))

    wakes = lambda: len(h.entries("lead.wake"))

    # A person's task fails, and a script starts, and finishes, one of its own.
    mine = h.new_task(p, "fail", title="Mine fails", start=True)
    h.wait(mine, lambda v: idle(v) and v["turns"])
    code, out, err = run("start", "writenow data.txt 1", "--title", "Script data", "--json")
    check(code == 0, "a script starts a task", err)
    theirs = json.loads(out)["id"]
    h.wait(theirs, lambda v: idle(v) and v["turns"])
    code, out, err = run("finish", theirs)
    h.wait(theirs, lambda v: v["task"]["state"] == "merged")
    until(lambda: "Script data" in "".join(m["text"] for m in news()), "the news of the script's task")
    # Another person's task goes through its reading, is sent back, and is read again.
    read = h.new_task(p, "Write read.txt", title="Read twice", workflow="reads", mode="accept-edits")
    at_end = lambda n: h.wait(read, lambda v: idle(v) and v["task"]["step"] == "finished" and len(v["turns"]) >= n, secs=60)
    at_end(2)
    h.move(read, "build")
    at_end(4)
    h.kill(signal.SIGTERM)
    h.start()
    time.sleep(7)  # the clock looks every few seconds: a start that must NOT come has the time to
    kept = news()
    check(wakes() == 0 and len(h.task(lead)["turns"]) == 1 and [(m["from_actor"], m["state"]) for m in kept] == [("lead:kept", "waiting")],
          "tasks that a person and a script run start no coordinator, and their news is kept across a restart", json.dumps(kept)[:900])
    check(all(t in kept[0]["text"] for t in ("Mine fails", "Script data", "Read twice")), "what is kept names each of them", kept[0]["text"][:900])

    def ask(text):
        had = len(says(h.task(lead)))
        h.prompt(lead, text)
        return " ".join(says(answer_all(h, lead))[had:])

    status = ask("wr project_status {}")
    given = told()
    check(news()[-1]["state"] == "delivered" and given.count("Where these tasks stand now") == 1
          and "once, last from the step" in given and "and was read again after that" in given,
          "its next turn is given the news, and that a task was sent back and read again since", given[-3000:])
    line = lambda title: next((x for x in status.split("\n- ") if title in x), "")
    check("the person's" in line("Mine fails") and "its last turn failed" in line("Mine fails"), "a person's task is said to be theirs", line("Mine fails"))
    check('driven by "nightly" with the task command' in line("Script data") and "finished: its work is in the project on this machine" in line("Script data")
          and "only there" in line("Script data") and "no check has run on it" in line("Script data"),
          "a script's finished task is said to be the script's, in the project here and not online", line("Script data"))
    check("nobody has finished yet" in line("Read twice") and "in the final step" in line("Read twice"), "one at its final step that nobody finished says so", line("Read twice"))
    summary = ask("wr task_summary " + json.dumps({"task": theirs}))
    check("Where it stands now: finished" in summary and "nightly" in summary, "a task's summary begins with where it stands", summary[:600])
    again = ask("wr project_status {}")
    check("sent back" not in again and told().count("Where these tasks stand now") == 1 and len(news()) == 1,
          "nothing of it is told a second time", again[:1500])

    # What a schedule made, and nobody looks after, fails: that needs the person.
    alone = h.new_task(p, "fail", title="Alone at night")
    sql("UPDATE tasks SET source = 'schedule:default/reads/daily', driver = '' WHERE id = ?", alone)
    h.ok("POST", f"/api/tasks/{alone}/start")
    until(lambda: wakes() == 1, "a task nobody looks after to start it", secs=40)
    h.wait(lead, idle)
    check("Alone at night" in news()[-1]["text"] and news()[-1]["state"] == "delivered", "a failed task that nobody looks after starts it once", json.dumps(news()[-1])[:600])
