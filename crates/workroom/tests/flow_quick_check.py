"""The flow check's `quick_check` part, in a Workroom of its own: `flow.py WORKROOM --only quick_check` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, signal, subprocess, time
from flowlib import answer_all, check, GATE, git, idle, new_repo, open_gate, record_of, says, Workroom, WORKROOM

QUICK = '{"quick": true}'
# A person's quick check of their letters: a word they never want in one, looked for in the files the task changed.
WORDS = """bad=0
while IFS= read -r -d '' file; do
  grep -Hn "guarantee" -- "$file" && bad=1
done < "$WORKROOM_CHANGED_FILES"
while IFS= read -r -d '' file; do echo "gone: $file"; done < "$WORKROOM_REMOVED_FILES"
echo run >> "$WORKROOM_KEPT_DIR/runs"
echo "looked $(wc -l < "$WORKROOM_KEPT_DIR/runs") times"
exit $bad
"""


# seconds: 9
def quick_check(base, others):
    """A project's quick check, asked for by the agent through run_check while it works. First in a plain folder of
    letters with no code in it and no other check: the agent hears which file and which line, and Finish works as it
    does without a check. Then beside a check that fails: a quick check that finds nothing changes nothing about how
    the task stands."""
    home, letters = base / "h-quick-check", base / "Letters"
    letters.mkdir()
    (letters / "look for words.sh").write_text(WORDS)
    (letters / "offer.txt").write_text("Dear customer,\n\nwe guarantee nothing here.\n")
    (letters / "old name.txt").write_text("Dear all,\n\na letter that gets a new name.\n")
    h = Workroom(home).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(letters), "keep_history": True})["id"]
    url = f"/api/projects/{project}/check-command"
    bad = [h.call("POST", url, {"command": "", "quick": q})[0] for q in (3, "x" * 2001, ["sh", "a.sh"])]
    check(bad == [400, 400, 400], "a quick check is one command; anything else is refused", str(bad))
    got = h.ok("POST", url, {"command": "", "quick": "bash 'look for words.sh'"})
    check(got["quick_check"] == "bash 'look for words.sh'" and not got["check_command"]
          and [e["detail"]["command"] for e in h.entries("project.quick_check")] == ["bash 'look for words.sh'"],
          "a project can have a quick check and no other check, and the record says it was set", json.dumps(got)[:400])

    # The offer already there holds the word, but this task did not change it, so it is not looked at.
    task = h.new_task(project, f"bash echo 'Dear customer, we guarantee it.' > 'spring letter.txt'\nwr run_check {QUICK}", title="Spring letter", mode="accept-edits", start=True)
    v = answer_all(h, task)
    told = [x for x in says(v) if "quick check" in x]
    check(len(told) == 1 and "spring letter.txt:1:Dear customer, we guarantee it." in told[0] and "found something (it ended with 1)" in told[0]
          and "1 changed file." in told[0] and "offer.txt" not in told[0],
          "the agent hears which file and which line, of the files it changed only, a space in the name and all", json.dumps(told)[:900])
    check("test" not in told[0].lower() and "passed (" not in told[0], "nothing it hears speaks of tests", told[0][:600])

    # The word is gone from the letter; one file has a new name in letters of another language. The kept folder is
    # there again, and with no other check run_check with nothing given is the quick check too.
    h.prompt(task, "bash echo 'Dear customer, we hope so.' > 'spring letter.txt'; mv 'old name.txt' 'Grüße an alle.txt'\nwr run_check {}")
    v = answer_all(h, task)
    told = [x for x in says(v) if "quick check" in x]
    check(len(told) == 2 and "found nothing in what it looked at (it ended with 0)" in told[1] and "gone: old name.txt" in told[1]
          and "2 changed and 1 removed files" in told[1] and "looked 2 times" in told[1],
          "a renamed file is given by both its names, and the command's own folder is kept from run to run", json.dumps(told[1:])[:900])
    ran = record_of(h, task, "check.quick")
    check([(r["state"], r["changed"], r["removed"]) for r in ran] == [("found", 1, 0), ("nothing", 2, 1)]
          and all(r["head"] and r["base"] and r["command"] == "bash 'look for words.sh'" for r in ran),
          "the record keeps each run: how it ended, on which commit, and how many files it was given", json.dumps(ran)[:900])
    notes = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick")]
    check([n["check_quick"] for n in notes] == ["running", "found", "running", "nothing"] and not any(e["kind"] == "check" for e in v["events"])
          and "spring letter.txt:1:" in notes[1]["output"],
          "the conversation says each run and what it printed, and none of them as a check", json.dumps(notes)[:900])
    # A socket the command makes in the folder it keeps would join its sandbox to any other that is shown the folder.
    runs = pathlib.Path(h.home).resolve() / "quick-checks" / f"t{task}" / "kept" / "runs"
    h.prompt(task, f"cat {runs}")
    v = answer_all(h, task)
    # By its whole path: run by a quick check, the program that is tested lies in such a folder itself, and is named.
    shown, own = json.dumps(record_of(h, task, "session.sandbox"), ensure_ascii=False), str(runs.parents[2])
    check(runs.read_text() == "run\nrun\n" and "No such file" in says(v)[-1] and own not in shown and str(runs.parent) not in told[1],
          "the agent's sandbox does not show the folder its quick checks keep, and nothing names it", json.dumps([says(v)[-1], own in shown])[:600])
    refused = h.prompt(task, 'wr run_check {"quick": true, "command": "ls"}') and h.wait(task, lambda v: idle(v) and len(v["turns"]) >= 4)
    check("workroom refused: " in says(refused)[-1] and "give no command with it" in says(refused)[-1], "the quick check is never mixed with a command of the agent's", says(refused)[-1])
    kept = pathlib.Path(h.home) / "quick-checks" / f"t{task}"
    before = kept.is_dir()
    status, said = h.finish(task)
    check(status == 200 and (letters / "spring letter.txt").read_text().strip() == "Dear customer, we hope so."
          and (letters / "Grüße an alle.txt").is_file() and not (letters / "old name.txt").exists() and not (letters / ".git").exists(),
          "Finish brings the letters back as in any project without a check", f"{status} {said} {sorted(os.listdir(letters))}")
    check(before and not kept.exists(), "the folder kept between the runs goes with the task")

    # Beside a check, in a project of git's: the check fails, a quick check finds nothing, and the task is no readier.
    repo = new_repo(base / "repo-quick-check")
    # A name with a line break goes into no sandbox: that the file is missing there is not the task's doing.
    (repo / "two\nlines.txt").write_text("x")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "an odd name")
    both = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo looked"})
    failed = h.new_task(both, "writenow a.txt a", title="Both", mode="accept-edits", start=True)
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    h.wait(failed, lambda v: idle(v) and checks(v))
    # With `wait`: the task says it is idle a moment before what follows its turn has begun, and is at work until then.
    standing = lambda: {k: v for k, v in h.ok("GET", f"/api/tasks/{failed}/status?wait=20").items() if k in ("standing", "check")}
    before = standing()
    # Nothing changes in this turn, so no check runs after it, and only the quick check could change how it stands.
    h.prompt(failed, f"wr run_check {QUICK}")
    v = h.wait(failed, lambda v: idle(v) and len(v["turns"]) >= 2)
    after = standing()
    check("found nothing in what it looked at" in says(v)[-1] and "looked" in says(v)[-1], "the quick check found nothing", says(v)[-1][:600])
    check("It was given 1 changed file." in says(v)[-1], "a file whose name no sandbox takes is not listed as removed", says(v)[-1][:300])
    check(before == after and after["standing"] == "check_failed" and after["check"]["state"] == "failed" and len(checks(v)) == 1,
          "a quick check that finds nothing makes no task ready: its check failed, and still stands so", json.dumps([before, after])[:900])
    ended = subprocess.run([WORKROOM, "task", "finish", str(failed)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]},
                           cwd=repo, capture_output=True, text=True, timeout=60)
    check(ended.returncode == 1 and "its check did not pass" in ended.stderr and not (repo / "a.txt").exists(),
          "and `workroom task finish` still refuses it for its failed check", ended.stderr[-400:])

    # A command the system killed did not look at everything, so it has not "found something".
    ends = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick") not in (None, "running")]
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo began; bash -c 'kill -9 $$'"})
    h.prompt(failed, f"wr run_check {QUICK}")
    v = h.wait(failed, lambda v: idle(v) and len(v["turns"]) >= 3)
    check(ends(v)[-1]["check_quick"] == "error" and "could not run to its end: it was killed" in says(v)[-1] and "found something" not in says(v)[-1],
          "a quick check the system killed could not run to its end", says(v)[-1][:400])

    # Stop ends the run with the turn: it does not go on for minutes, and holds up no later one.
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo began; sleep 300"})
    h.prompt(failed, f"wr run_check {QUICK}")
    running = lambda v: len([e for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick") == "running"])
    h.wait(failed, lambda v: running(v) == 3)
    time.sleep(2)  # past the copy, into the command
    asked = time.time()
    h.ok("POST", f"/api/tasks/{failed}/stop")
    v = h.wait(failed, lambda v: idle(v) and len(ends(v)) == 3, secs=20)
    check(time.time() - asked < 15 and ends(v)[-1]["check_quick"] == "error" and "ended with the agent's turn" in ends(v)[-1]["text"],
          "stopping the turn ends its quick check", f"{time.time() - asked:.1f} s {ends(v)[-1]}")

    # It stands in the one line of the agent's runs. Asked for while a slow one goes it waits, and is made after it; one
    # that still waits when the turn ends is not made. Neither is ever said as a check. The slow one is asked for in a
    # step of its own, whose answer (after 3 s) says that it goes: of two calls sent at once, a busy machine may take
    # the second first.
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo looked"})
    slow = {"command": f"{GATE}; echo went on"}
    noted = lambda v, n: [(k, e["data"][k]) for e in v["events"] if e["kind"] == "note" and e["data"].get("run") == n for k in ("check_quick", "check_try") if k in e["data"]]
    made = len(record_of(h, failed, "check.quick"))
    steps = lambda n: "wrs " + json.dumps([["run_check", slow]]) + "\nwrs " + json.dumps([["run_check", {"quick": True}]]) + (f'\nwrs [["wait_for", {{"run": {n}, "seconds": 18}}]]' if n else "")
    h.prompt(failed, steps(5))
    h.wait(failed, lambda v: noted(v, 5) == [("check_quick", "waiting")])
    open_gate(h, "a*")
    v = h.wait(failed, lambda v: idle(v) and len(v["turns"]) >= 5, secs=60)
    check(noted(v, 5) == [("check_quick", x) for x in ("waiting", "running", "nothing")] and "found nothing in what it looked at" in says(v)[-1],
          "a quick check waits for the run before it, and wait_for gives its result", json.dumps([noted(v, 5), says(v)[-2:]])[:900])
    h.prompt(failed, steps(None))
    v = h.wait(failed, lambda v: idle(v) and len(v["turns"]) >= 6, secs=60)
    check(noted(v, 7) == [("check_quick", "waiting"), ("check_quick", "dropped")] and len(record_of(h, failed, "check.quick")) == made + 1,
          "one that still waits when the turn ends is not made, and that is said", json.dumps(noted(v, 7)))

    # A stop ends the quick check that goes, and what the agent asked for behind it does not begin in its place.
    open_gate(h, "a*")
    h.wait(failed, lambda v: noted(v, 6)[-1:] == [("check_try", "passed")])
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo began; sleep 300"})
    # Each in a step of its own here too: the first answer (after 3 s) says that the quick check goes.
    h.prompt(failed, "\n".join("wrs " + json.dumps([step]) for step in (
        ["run_check", {"quick": True}], ["run_check", {"command": "echo behind"}], ["wait_for", {"run": 8, "seconds": 60}])))
    h.wait(failed, lambda v: noted(v, 8)[-1:] == [("check_quick", "running")] and noted(v, 9) == [("check_try", "waiting")])
    h.ok("POST", f"/api/tasks/{failed}/stop")
    v = h.wait(failed, lambda v: idle(v) and noted(v, 8)[-1][1] == "error", secs=20)
    time.sleep(1)
    v = h.task(failed)
    check(noted(v, 9) == [("check_try", "waiting"), ("check_try", "dropped")] and not [e for e in record_of(h, failed, "check.tried") if e["command"] == "echo behind"],
          "a stop drops the run that waits behind a quick check", json.dumps([noted(v, 8), noted(v, 9)]))

    # A restart that cuts a run leaves its line unfinished. The next run has a number of its own, so its end is not put there.
    h.prompt(failed, f"wr run_check {QUICK}")
    h.wait(failed, lambda v: noted(v, 10) == [("check_quick", "running")])
    # For what the turn asks for when it goes on by itself after the restart, too.
    h.ok("POST", f"/api/projects/{both}/check-command", {"command": "echo no; exit 1", "fix_rounds": 0, "quick": "echo looked"})
    h.kill(signal.SIGKILL)
    h.start()
    h.wait(failed, idle, secs=60)
    before = noted(h.task(failed), 10)
    h.prompt(failed, f"wr run_check {QUICK}")
    v = h.wait(failed, lambda v: idle(v) and noted(v, 11)[-1:] == [("check_quick", "nothing")], secs=60)
    check(noted(v, 10) == before and noted(v, 1).count(("check_quick", "running")) == 1, "after a restart the numbers of the runs go on", json.dumps([noted(v, n) for n in (1, 10, 11)]))
