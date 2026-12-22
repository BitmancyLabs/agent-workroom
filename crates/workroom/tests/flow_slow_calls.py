"""The flow check's `slow_calls` part, in a Workroom of its own: `flow.py WORKROOM --only slow_calls` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, git, idle, new_repo, record_of, says, Workroom

# How long the slow check takes, and how soon what was asked for beside it is answered: well before the check is over.
SLOW, SOON = 14, 11


# seconds: 60
def slow_calls(base, others):
    """One slow thing an agent asks Workroom for holds up none of the quick things it asks for at the same time. The
    stand-in sends its calls as Claude Code does: a call of a tool that is not marked as only reading goes alone, and
    what comes after it is held back until it is answered. The sample is a project with no program in it: figures in a
    sheet, a summary, and a check that the two agree."""
    repo = new_repo(base / "repo-slow-calls")
    (repo / "sheet.csv").write_text("region,sales\nnorth,40\nsouth,2\n")
    (repo / "summary.txt").write_text("Total sales: 42\n")
    (repo / "agree.sh").write_text(
        "sum=$(awk -F, 'NR>1 {s+=$2} END {print s}' sheet.csv)\n"
        'grep -q "Total sales: $sum" summary.txt && echo "the summary matches the sheet: $sum" || { echo "the sheet says $sum"; exit 1; }\n')
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "figures")
    h = Workroom(base / "h-slow-calls").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh agree.sh"})
    t = h.new_task(project, "say ready", title="Quarter", start=True)
    h.wait(t, idle)

    def turn(*steps, task=t, secs=90):
        """One turn that asks for these calls, step by step; what came of each step's calls."""
        done = lambda v: [json.loads(x.removeprefix("step: ")) for x in says(v) if x.startswith("step: ")]
        n = len(done(h.wait(task, idle)))
        h.prompt(task, "\n".join(s if isinstance(s, str) else "wrs " + json.dumps(s) for s in steps))
        return done(h.wait(task, idle, secs=secs))[n:][:len(steps)]

    slow = f"sleep {SLOW}; sh agree.sh"
    notes = lambda: [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_try")]

    # A slow check, a note to keep and a look at the notes, all at once.
    first, wait = turn([["run_check", {"command": slow}], ["memory_write", {"name": "figures.md", "text": "The sheet is in euros."}],
                        ["memory_read", {"name": "figures.md"}]], 'wrs [["wait_for", {"run": 1, "seconds": 18}]]')
    run, note, read = first
    print(f"       measured: the check takes {SLOW} s; answered after: check {run['answered']} s, note {note['answered']} s, reading {read['answered']} s")
    check(note["answered"] < SOON and read["answered"] < SOON and not note["error"],
          "a quick call beside a slow one is answered while the slow one still goes on", json.dumps(first)[:900])
    check("Run 1 is not over yet" in run["text"] and note["text"].startswith("Saved figures.md") and read["text"] == "The sheet is in euros.",
          "each answer goes to the call it belongs to, and the slow one says how to get its result", json.dumps(first)[:900])
    check("passed (it ended with 0)" in wait[0]["text"] and "the summary matches the sheet: 42" in wait[0]["text"],
          "the slow check's result comes when the agent waits for it", json.dumps(wait)[:600])
    order = [e["action"] for e in h.entries(task=t) if e["action"] in ("memory.write", "check.tried")]
    wrote = [e["ts"] for e in h.entries("memory.write")]
    ended = [e["ts"] for e in h.entries("check.tried")]
    check(wrote and ended and wrote[0] < ended[0], "the record has the note before the check's end", json.dumps([order, wrote, ended]))

    # Two checks that arrive together: the second is not refused. It waits, and says so at once, and for what.
    both, one, two = turn([["run_check", {"command": f"echo first; sleep {SLOW - 6}"}], ["run_check", {"command": "echo second"}]],
                          'wrs [["wait_for", {"run": 2, "seconds": 18}]]', 'wrs [["wait_for", {"run": 3, "seconds": 18}]]')
    # In these the first is still going when the second comes, and the second says for which it waits.
    check(not both[1]["error"] and "Run 3 waits in line" in both[1]["text"] and "run 2 (`echo first" in both[1]["text"]
          and both[1]["answered"] - both[1]["sent"] < 2,
          "a second check waits in line, and the agent is told at once that it waits and for what", json.dumps(both)[:900])
    check("\nfirst" in one[0]["text"] and "second" not in one[0]["text"] and "\nsecond" in two[0]["text"],
          "each check's result is its own", json.dumps([one, two])[:900])
    line = [(n["run"], n["check_try"]) for n in notes() if n.get("run", 0) > 1]
    check(line == [(2, "running"), (3, "waiting"), (2, "passed"), (3, "running"), (3, "passed")],
          "the two went one after the other, and the conversation says so", json.dumps(line))

    # What must stay in order does: two notes of one name in one step, beside a slow check.
    saved, _ = turn([["run_check", {"command": f"sleep {SLOW - 6}"}]] + [["memory_write", {"name": "order.md", "text": f"version {n}"}] for n in range(5)]
                    + [["memory_read", {"name": "order.md"}]], 'wrs [["wait_for", {"run": 4, "seconds": 18}]]')
    check(saved[-1]["text"] == "version 4" and saved[-1]["answered"] < SLOW - 6,
          "notes of one name are saved in the order they were asked for, the last one stays, and none waits for the check", json.dumps(saved)[-500:])

    # A turn that ends while a check waits in line: it is not made on work that is handed over, and that is said. The
    # one that goes ends by itself, and the next turn still gets its result.
    turn([["run_check", {"command": f"sleep {SLOW - 4}; echo went on"}], ["run_check", {"command": "echo never"}]])
    late = turn('wrs [["wait_for", {"run": 5, "seconds": 18}], ["wait_for", {"run": 6, "seconds": 5}], ["wait_for", {"run": 99}]]')[0]
    check("went on" in late[0]["text"] and "was not made: your turn ended" in late[1]["text"] and late[2]["error"],
          "a check that still waits when the turn ends is not run, and one that goes is not lost", json.dumps(late)[:900])
    check([n["check_try"] for n in notes() if n.get("run") == 6] == ["waiting", "dropped"]
          and not [e for e in record_of(h, t, "check.tried") if e["command"] == "echo never"],
          "the person is told of the check that was not run", json.dumps(notes()[-4:])[:600])

    # The same rule for another agent's answer: asking for it, and waiting, holds up nothing.
    other = h.new_task(project, "say here", title="Budget", start=True)
    h.wait(other, idle)
    asked = turn([["send_message", {"to": other, "text": f"sleep {SLOW}\nanswer the budget is 50", "needs_reply": True, "wait_seconds": 60}],
                  ["memory_write", {"name": "asked.md", "text": "Asked for the budget."}]])[0]
    check(asked[1]["answered"] < SOON and "wait_for with" in asked[0]["text"],
          "a wait for another agent's answer holds up nothing asked for beside it", json.dumps(asked)[:900])
    message = json.loads(asked[0]["text"])["id"]
    # The turn that asked is over, so the answer starts one of its own.
    turns = len(h.task(t)["turns"])
    h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns, secs=60)
    refused = turn([["wait_for", {"message": message}], ["wait_for", {"message": 9999}], ["wait_for", {}]])[0]
    check("answered already" in refused[0]["text"] and refused[1]["error"] and refused[2]["error"],
          "an answer that came by itself is not waited for again", json.dumps(refused)[:600])
