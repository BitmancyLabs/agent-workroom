"""The flow check's `every_part` part, in a Workroom of its own: `flow.py WORKROOM --only every_part` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, git, idle, new_repo, record_of, rested, says, step_yaml, until, workflow_yaml, Workroom


# seconds: 14
def every_part(base, others):
    """"Passed" is said only when nothing in a command failed: each program of a pipe and each command of a row counts,
    wherever Workroom runs a command of the person's or the agent's (`run_check`, the project's check, the setup, the
    step after Finish, a workflow's command). Where it cannot be known, that is said, with a mark of its own. The
    command runs as it was written, and nothing of Workroom's shows in what it prints."""
    cfg = base / "ep-settings" / "config.toml"
    cfg.parent.mkdir()
    repo = new_repo(base / "repo-every-part")
    (repo / "suite.sh").write_text('echo "running 2 tests"\necho "test sums::adds ... ok"\necho "test sums::takes ... FAILED"\nexit 101\n')
    (repo / "bad.sh").write_text('echo "row 3 does not add up"\nexit 4\n')
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "scripts")
    h = Workroom(base / "h-every-part", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_RULES_EDITS": "allow"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    own_check = lambda command, **more: h.ok("POST", f"/api/projects/{project}/check-command", {"command": command, **more})
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    own_check("true")

    # What the agent runs, each with the mark it gets and words of the reason.
    runs = [
        ("check sh suite.sh", "failed", "`sh suite.sh 2>&1` ended with 101"),
        ("sh bad.sh; echo done", "failed", "`sh bad.sh` ended with 4"),
        ("printf 'ok 1\\nok 2\\n' | grep -v '^ok'", "passed", "nothing failed"),
        ("seq 100000 | head -1", "passed", ""),
        ("false || echo went on", "passed", ""),
        ("printf 'a\\n' > a; printf 'b\\n' > b; diff a b; echo compared", "passed", ""),
        ("cat suite.sh | grep -c FAILED", "passed", ""),
        ("sh suite.sh || true", "unsure", "1 test failed: sums::takes"),
        ("python3 -c 'import sys; print(\"ERROR: file or directory not found: tests/gone.py\"); sys.exit(4)' | tail -3", "failed", "the test file tests/gone.py is not there"),
        ("echo 'running 0 tests'", "unsure", "nothing was tested"),
        ("sh bad.sh & echo began", "unsure", "in the background"),
    ]
    steps = [c if c.startswith("check ") else "wr run_check " + json.dumps({"command": c}) for c, _, _ in runs]
    t = h.new_task(project, "\n".join(steps), title="Runs", mode="accept-edits", start=True)
    v = h.wait(t, idle, secs=150)
    tried = record_of(h, t, "check.tried")
    wrong = [(r[0], r[1], x["state"], x["why"]) for r, x in zip(runs, tried) if x["state"] != r[1] or r[2] not in x["why"]]
    check(len(tried) == len(runs) and not wrong, "each run of the agent's has the mark its parts give it, and says why", json.dumps([len(tried), wrong])[:1500])
    told = "\n".join(says(v))
    check("is not known to have passed: " in told and "What its output names as failed" not in told and "\x1e" not in told and "_workroom" not in told,
          "the agent is told of a run that is neither, and reads nothing of Workroom's own in the output", told[-1500:])
    plain = [x["why"] for r, x in zip(runs, tried) if "bad.sh;" in r[0] or "diff a b" in r[0]]
    check(not any("test" in w for w in plain), "a command with no tests in it is not said to have any", str(plain))

    # The project's own check, whose tests fail before `tee`: it passed until now. It says what is different and how to
    # put it right, the agent is sent it, and the task is not ready.
    own_check("sh suite.sh | tee log", fix_rounds=1)
    t = h.new_task(project, "writenow a.txt x", title="Piped check", start=True)
    v = h.wait(t, lambda v: idle(v) and checks(v) and any(e["data"].get("by") == "workroom" for e in v["events"] if e["kind"] == "prompt"), secs=60)
    first = checks(v)[0]
    check(first["state"] == "failed" and "`sh suite.sh` ended with 101" in first["why"] and "looked only at the last part before" in first["why"]
          and "|| true" in first["why"] and first["exit_code"] == 0,
          "a check whose tests fail before a pipe's end has failed, in plain words on what is new and how to put it right", json.dumps(first)[:900])
    sent = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom"][0]
    check("you cannot change it" in sent and "looked only at the last part before" not in sent and "`sh suite.sh` ended with 101" in sent,
          "the agent is sent the part that failed, and told that the command is the person's", sent[:900])

    # The project's check gets one mark, whether Workroom runs it or the agent does; and it goes by how its parts ended.
    for command, state, words in [("printf 'ok a\\nok b\\n' | grep -v ok", "failed", "found no line"),
                                  ("echo 'ERROR: logged on purpose'; true", "passed", "its output also names a failure: logged on purpose"),
                                  ("echo 'running 0 tests'; true", "passed", "nothing was tested"),
                                  ("echo 'FAIL: 0'; true", "passed", "")]:
        own_check(command, fix_rounds=0)
        t = h.new_task(project, "writenow m.txt x\nwr run_check {}", title="One mark", mode="accept-edits", start=True)
        v = h.wait(t, lambda v: idle(v) and checks(v), secs=60)
        by_agent, by_workroom = record_of(h, t, "check.tried")[0], checks(v)[0]
        check(by_agent["state"] == by_workroom["state"] == state and words in by_agent["why"] and by_agent["why"] == by_workroom["why"] and bool(words) == bool(by_agent["why"]),
              f"`{command}` gets the same mark from the agent's run and from Workroom's: {state}", json.dumps([by_agent, by_workroom])[:900])
        if state == "passed" and words:
            check(f"passed; " in "\n".join(says(v)) and words in "\n".join(says(v)), "the agent is told of it beside the pass", "\n".join(says(v))[-900:])
    own_check("(sh bad.sh || true) | tee log")
    t = h.new_task(project, "writenow b.txt x", title="Put right", start=True)
    v = h.wait(t, lambda v: idle(v) and checks(v), secs=60)
    check(checks(v)[0]["state"] == "passed", "what it says to write puts it right", json.dumps(checks(v))[:500])

    # One that cannot be judged whole: neither, not sent to the agent, and the task is not said to be ready.
    own_check("sh bad.sh & echo began")
    t = h.new_task(project, "writenow c.txt x", title="Not known", start=True)
    v = h.wait(t, lambda v: idle(v) and checks(v), secs=60)
    status = h.ok("GET", f"/api/tasks/{t}/status?wait=20")
    sent = [e for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom"]
    check(checks(v)[0]["state"] == "unsure" and "not known" in checks(v)[0]["why"] and status["standing"] == "check_unsure" and status["needs_you"] and not sent,
          "a check that cannot be judged whole is not a pass: the task waits for a look, and the agent is not sent it", json.dumps([checks(v)[0], status["standing"]])[:800])
    own_check("")

    # The setup.
    set_up = lambda command: h.ok("POST", f"/api/projects/{project}/setup", {"command": command})
    ended = lambda t: [(x["ok"], x["why"]) for x in record_of(h, t, "task.setup")]
    marks = lambda v: [e["data"]["setup"] for e in v["events"] if e["kind"] == "note" and e["data"].get("setup")]
    set_up("sh bad.sh | tail -1")
    t = h.new_task(project, "say hi", title="Setup's part fails", start=True); v = h.wait(t, idle)
    check(marks(v) == ["started", "failed"] and "ended with 4" in ended(t)[0][1] and "|| true" in ended(t)[0][1],
          "a setup whose install fails before a pipe's end did not go well", json.dumps([marks(v), ended(t)]))
    set_up("sh bad.sh & echo began")
    t = h.new_task(project, "say hi", title="Setup not known", start=True); v = h.wait(t, idle)
    check(marks(v) == ["started", "unsure"] and ended(t)[0][0] is True and "not known" in ended(t)[0][1],
          "one that cannot be judged whole is said to be that, and the agent starts with it", json.dumps([marks(v), ended(t)]))
    set_up("")

    # The step after Finish.
    def after(command, file):
        # The next goes in without waiting: the ones that fail here would keep the line.
        h.ok("POST", f"/api/projects/{project}/after-finish", {"command": command, "next_waits": False})
        t = h.new_task(project, f"writenow {file} x", title=file, start=True)
        h.wait(t, idle); h.finish(t)
        # The record has its end a moment before the conversation says it, or after, when the record was not free.
        said = lambda: [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("after_finish") not in (None, "started")]
        note = until(said, "the step after Finish to end", secs=30)[0]
        return until(lambda: record_of(h, t, "task.after_finish"), "its end in the record", secs=20)[0], note
    kept, note = after("sh bad.sh | tail -1", "d.txt")
    check(kept["result"] == "failed" and kept["exit_code"] == 0 and "ended with 4" in kept["why"] and "|| true" in note["summary"] and kept["output"] == "row 3 does not add up",
          "a step after Finish whose first part fails has failed, and what it printed is its own", json.dumps(kept)[:600])
    kept, note = after("sh bad.sh & echo began; sleep 1", "e.txt")
    check(kept["result"] == note["after_finish"] == "unsure" and "not known to have gone well" in note["summary"],
          "one that cannot be judged whole is not said to have ended well", json.dumps(note)[:600])
    kept, note = after("echo a | cat; )", "g.txt")
    check(kept["result"] == "failed" and "syntax error" in kept["output"] and "`echo a | cat; )'" in kept["output"]
          and not any(w in json.dumps([kept["output"], note]) for w in ("_workroom", "shopt", "trap")),
          "a command bash cannot read shows bash's words about it, and nothing of Workroom's", json.dumps([kept, note])[:900])
    kept, _ = after("echo sent | cat; [ -f nowhere ] || echo none", "f.txt")
    check(kept["result"] == "done" and kept["output"] == "sent\nnone", "one where nothing failed ended well", json.dumps(kept)[:400])
    h.ok("POST", f"/api/projects/{project}/after-finish", {"command": ""})

    # A workflow's command: bash's own words are followed; another shell's cannot be, and it is said.
    def runs_in_a_step(name, shell, line):
        made = h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(name, "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", on={"enter": ["run_command: " + json.dumps({"run": [shell, "-c", line]}), "use_outcome"]}, outcomes={"ok": "good", "failed": "bad"}),
            step_yaml("good", "Good", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"on": "over"}),
            step_yaml("bad", "Bad", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"on": "over"}),
            step_yaml("over", "Over", "done"))})
        t = h.new_task(project, "say hi", title=name, workflow=made["id"])
        h.move(t, "look")
        v = h.wait(t, lambda v: v["task"]["step"] in ("good", "bad") and rested(v), secs=60)
        return v["task"]["step"], h.acted(t, "run_command")[0]["detail"]
    step, detail = runs_in_a_step("hidden", "bash", "sh bad.sh | tail -1")
    check(step == "bad" and detail["result"] == "failed" and "ended with 4" in detail["why"],
          "a workflow's command whose first part fails takes the way of `failed`", json.dumps([step, detail])[:600])
    step, detail = runs_in_a_step("other-shell", "sh", "sh bad.sh | tail -1")
    check(step == "good" and detail["result"] == "ok" and "only its last part" in detail["why"],
          "one of another shell's goes on by its end, and says that only its last part decided", json.dumps([step, detail])[:600])
