"""The flow check's `restart_words` part, in a Workroom of its own: `flow.py WORKROOM --only restart_words` runs it alone.
What the parts share is in flowlib.py."""
import http.client, pathlib, signal, sqlite3, subprocess, time
from flowlib import at_gate, check, GATE, idle, new_repo, says, until, Workroom, WORKROOM

# fits: crates/workroom/src/engine/waits.rs crates/workroom/src/engine/waits/* crates/workroom/src/task_cli/said.rs


# seconds: 20
def restart_words(base, others):
    """`workroom task` says of a turn that a restart holds back or has cut that it is the restart, and that the task goes
    on by itself, and never speaks of a usage limit; and names "Before you start" where that is what is missing."""
    try:
        h = Workroom(base / "h-rwords").start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rwords"))})["id"]

        def run(*args):
            env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
            r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, text=True, capture_output=True, timeout=60)
            return r.returncode, r.stdout + r.stderr

        def in_db(step):
            con = sqlite3.connect(h.home / "workroom.db", timeout=20)
            con.execute(step); con.commit(); con.close()

        def says_restart(t, words, what):
            shown, listed = run("show", t)[1], run("list", "--project", p)[1]
            # An empty line stands between the list's groups.
            row = next((l for l in listed.splitlines() if l.split()[:1] == [str(t)]), "")
            check(all(words in x and "goes on by itself" in x and "limit" not in x and "resting" not in x for x in (shown.splitlines()[0], row)),
                  what, shown[:400] + row)

        slow = h.new_task(p, "sleepfirst 120\nsay went on", title="Slow", start=True)
        talks = h.new_task(p, "say ready", title="Talks", start=True)
        kept = h.new_task(p, "say the first turn", title="Kept")
        h.wait(talks, lambda v: idle(v) and v["turns"])
        h.wait(slow, lambda v: v["turns"] and v["turns"][-1]["state"] == "running" and says(v))
        # A check that runs, which the restart waits for: with turns alone it would happen at once.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked = h.new_task(p, "writenow c.txt c\nsay wrote", title="Checked", mode="accept-edits", start=True)
        h.wait(checked, lambda v: idle(v) and v["turns"])
        until(lambda: (h.task(checked)["check"] or {}).get("state") == "running", "the check to run after the turn", 60, 0.05)
        at_gate(h, f"c{h.task(checked)['check']['id']}")
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
        run_before = h.ok("POST", "/api/restart")["restart"]["run"]
        h.ok("POST", f"/api/tasks/{kept}/start")
        h.prompt(talks, "say sent meanwhile")
        says_restart(kept, "Workroom is restarting", "a task whose first turn is held back for a restart says so")
        says_restart(talks, "Workroom is restarting", "and one with only a message that waits for it")
        got = [run("wait", t, "--timeout", 1)[0] for t in (kept, talks)]
        check(got == [4, 4], "a wait for either goes on through it", str(got))

        # The cut turn's start is put off, so that what is said until then can be read.
        in_db("CREATE TRIGGER put_off AFTER INSERT ON resume_after_limit BEGIN "
              "UPDATE resume_after_limit SET at = at + 100000 WHERE session_id = NEW.session_id; END")
        h.restart_now({"now": True})

        def up():
            try:
                return h.call("GET", "/api/restart")[1]["run"] != run_before and not h.cut_work()
            except (OSError, http.client.HTTPException):
                return False
        until(up, "Workroom to have started again", 40, 0.1)
        h.wait(slow, idle)
        says_restart(slow, "Workroom was restarted", "a turn the restart cut says so until it goes on")

        # Started again with settings that reach further than what was accepted.
        h.kill(signal.SIGTERM)
        h.accept, h.env["WORKROOM_AGENT_EGRESS"] = False, "example.com:443"
        h.start()
        code, said = run("wait", slow, "--timeout", 5)
        check(code == 3 and "Before you start" in said and "limit" not in said and " room" not in said,
              "with \"Before you start\" to be accepted, the task says that, and a wait ends with 3", f"{code} {said}")
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        in_db("DROP TRIGGER put_off")
        in_db("UPDATE resume_after_limit SET at = 0")
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        # The turn's end is there a moment before the task counts as ready.
        end = time.time() + 20
        while "its answer is ready to read" not in (shown := run("show", slow)[1]) and time.time() < end:
            time.sleep(0.2)
        check("went on" in says(v) and "its answer is ready to read" in shown, "then it goes on by itself", f"{says(v)} {shown[:400]}")
    except Exception as e:
        check(False, "the restart_words part ran to its end", repr(e)[:600])
