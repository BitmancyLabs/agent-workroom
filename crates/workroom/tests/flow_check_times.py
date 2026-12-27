"""The flow check's `check_times` part, in a Workroom of its own: `flow.py WORKROOM --only check_times` runs it alone.
What the parts share is in flowlib.py."""
import contextlib, json, sqlite3, subprocess
from flowlib import check, idle, new_repo, Workroom, WORKROOM

SAID = "This check took 6 minutes; the last time it passed it took 2"


# fits: crates/workroom/src/engine/check_times.rs crates/workroom/src/engine/check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 15
def check_times(base, others):
    """A check that fails after much longer than the last run that passed took says so in the task's words, in
    `workroom task show` and to the agent. One that fails as fast as it passed says nothing of its time."""
    # Every check here counts as six minutes longer than it is.
    h = Workroom(base / "h-check-times", {"WORKROOM_TEST_CHECK_MORE_MS": "360000"}).start(); others.append(h)

    def shown(t):
        ran = subprocess.run([WORKROOM, "task", "show", str(t), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=base,
                             capture_output=True, text=True, timeout=60)
        return ran.stdout + ran.stderr

    def failed_after(name, passed_ms):
        """A task whose check failed, in a project where another task's passed before, in `passed_ms` where that is
        given: its view once its agent was sent the failure, and the event of the check's end."""
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "! grep -rqs --include='*.txt' wrong .", "fix_rounds": 1})
        made = lambda words: h.new_task(p, f"writenow a.txt {words}", title="Page", mode="accept-edits", start=True)
        first = made("right")
        h.wait(first, lambda v: idle(v) and (v["check"] or {}).get("state") == "passed")
        if passed_ms:
            with contextlib.closing(sqlite3.connect(h.home / "workroom.db", timeout=20)) as con, con:
                con.execute("UPDATE checks SET duration_ms = ? WHERE task_id = ?", (passed_ms, first))
        t = made("wrong")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2 and (v["check"] or {}).get("state") == "failed")
        return t, v, [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] == "failed"][0]

    t, v, ended = failed_after("repo-slower", 120000)
    check(v["check"]["why"] == ended["why"] and ended["why"].startswith(f"{SAID}. It ended with 1"), "a check that failed after much longer says so where the task says how it ended", json.dumps([v["check"], ended])[:900])
    check(SAID in shown(t), "and so does `workroom task show`", shown(t))
    told = v["turns"][1]["prompt"]
    check(f"wrong .`. {SAID}. It ended with 1" in told, "and what its agent is told of it, first of all", told[:600])

    t, v, ended = failed_after("repo-as-fast", None)
    told = v["turns"][1]["prompt"]
    check(v["check"]["why"] == ended["why"] and ended["why"].startswith("it ended with 1") and "wrong .` it ended with 1" in told
          and not any("last time it passed" in x for x in (shown(t), told)),
          "one that failed as fast as it passed says nothing of its time", json.dumps([ended, told[:600]]))
