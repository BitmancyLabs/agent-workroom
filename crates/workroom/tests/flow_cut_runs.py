"""The flow check's `cut_runs` part, in a Workroom of its own: `flow.py WORKROOM --only cut_runs` runs it alone.
What the parts share is in flowlib.py."""
import json, re
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, says, until, Workroom


# seconds: 25
def cut_runs(base, others):
    """An agent's own checks that a stop of Workroom ended: one that went and one that still waited behind it. After
    the start each is closed in the conversation, the turn that goes on is told of both before it asks, `wait_for`
    says what became of each, and a later start closes nothing twice. The same after a stop nobody asked for."""
    try:
        h = Workroom(base / "h-cr").start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cr"))})["id"]
        # An agent may run checks of its own where the project has a check; this one runs only when asked.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked", "when": "asked", "quick": "echo looked"})
        view = lambda: h.call("GET", "/api/restart")[1]
        runs = lambda v: [(e["data"]["run"], e["data"]["check_try"]) for e in v["events"] if e["kind"] == "note" and e["data"].get("check_try")]
        cut = lambda v: [(e["data"]["run"], e["data"]["began"]) for e in v["events"] if e["kind"] == "note" and e["data"].get("check_try") == "cut"]
        # However long the machine took: under a minute no time is said, from there the least it can have been.
        WENT = r"(had begun|had gone for at least (a minute|\d+ minutes)) and was ended with it"

        def back(before):
            def up():
                try:
                    return view()["run"] != before and not h.cut_work()
                except Exception:
                    return False
            until(up, "Workroom to be up again", 60)

        gate, second = f"{GATE}; echo first", "echo second"
        asks = "say on it\nwrs " + json.dumps([["run_check", {"command": gate}]]) + "\nwrs " + json.dumps([["run_check", {"command": second}]]) + "\nwaitfor go\nsay through"
        task = h.new_task(p, asks, title="Asks for two checks", start=True)
        at_gate(h)
        h.wait(task, lambda v: (2, "waiting") in runs(v))

        # ------------------------------------------------------------------ a restart that was asked for
        before = view()["run"]
        h.restart_now({"now": True})
        back(before)
        v = h.wait(task, lambda v: len(v["turns"]) == 2)
        told = v["turns"][1]["prompt"]
        check(cut(v) == [(1, True), (2, False)],
              "a check that went and one that waited when Workroom restarted are each closed in the conversation, the first as one that had begun",
              json.dumps(runs(v)))
        check("Of the checks you had asked for, run 1 (`" in told and re.search(WENT + r"; run 2 \(`echo second`\) had not begun and was not made", told)
              and "nothing you did caused it" in told and "Ask again with run_check" in told,
              "the turn that goes on is told which of its checks ended with the restart, before it asks for one", told[:900])

        # The turn does its request again: two new runs, whose numbers go on. Their end is theirs.
        at_gate(h)
        h.wait(task, lambda v: (4, "waiting") in runs(v))
        open_gate(h)
        h.wait(task, lambda v: (4, "passed") in runs(v))
        h.go(task)
        v = h.wait(task, lambda v: idle(v) and "through" in says(v))
        check((3, "passed") in runs(v) and (4, "passed") in runs(v) and not [r for r in runs(v) if r[0] > 4],
              "the checks it asks for again get new numbers and run to their end", json.dumps(runs(v)))

        h.prompt(task, 'wrs [["wait_for", {"run": 1, "seconds": 5}]]\nwrs [["wait_for", {"run": 2, "seconds": 5}]]\nsay read both')
        v = h.wait(task, lambda v: idle(v) and "read both" in says(v))
        said = str(says(v))
        check("Workroom was started again before this run ended: run 1 (`" in said and re.search(WENT, said)
              and "Workroom was started again before this run ended: run 2 (`echo second`) had not begun and was not made" in said
              and "there is no run" not in said,
              "asked for the result of a check a restart ended, the agent is told what became of it, not that there is no such run", said[-1200:])

        # ------------------------------------------------------------------ a start with nothing to close
        before = view()["run"]
        h.restart_now({"now": True})
        back(before)
        v = h.task(task)
        check(cut(v) == [(1, True), (2, False)] and len(v["turns"]) == 3, "a later start closes nothing a second time", json.dumps(runs(v)))

        # ------------------------------------------------------------------ a stop nobody asked for
        # A check that goes, and behind it the project's quick check, which the agent asked for too.
        quick = lambda v: [(e["data"]["run"], e["data"]["check_quick"], e["data"].get("began")) for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick")]
        ends = h.new_task(p, "say on it\nwrs " + json.dumps([["run_check", {"command": gate}]]) + '\nwrs [["run_check", {"quick": true}]]\nwaitfor go\nsay through', title="Stopped hard", start=True)
        at_gate(h)
        h.wait(ends, lambda v: (1, "running") in runs(v) and (2, "waiting", None) in quick(v))
        h.kill()
        h.start()
        v = h.wait(ends, lambda v: len(v["turns"]) == 2)
        told = v["turns"][1]["prompt"]
        check(cut(v) == [(1, True)] and (2, "cut", False) in quick(v)
              and re.search(r"run 1 \(`[^`]+`\) " + WENT + r"; run 2 \(the quick check\) had not begun and was not made", told),
              "after a stop nobody asked for, the check that went and the quick check behind it are closed and their agent told just the same",
              json.dumps([runs(v), quick(v)]) + told[:500])
        at_gate(h); open_gate(h)
        h.wait(ends, lambda v: (3, "passed") in runs(v) and [q for q in quick(v) if q[0] == 4 and q[1] not in ("waiting", "room", "running")])
        h.go(ends)
        h.wait(ends, lambda v: idle(v) and "through" in says(v))
    except Exception as e:
        check(False, "the cut_runs part ran to its end", repr(e)[:900])
