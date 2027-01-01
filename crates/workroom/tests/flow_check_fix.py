"""The flow check's `check_fix` part, in a Workroom of its own: `flow.py WORKROOM --only check_fix` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib
from flowlib import check, git, idle, new_repo, record_of, says, Workroom


# seconds: 65
def check_fix(base, others):
    """A failed check goes back to the agent by itself, with the tests it named as failed and the end of its output:
    the agent fixes the work, the check runs again on its new commit, and passes, with no step of the person's. It
    goes back so many times in a row and no more (the project's `fix_rounds`, 2 when it says nothing, 0 never), and
    the person can send one on with a button. The line of the check names the failed tests. What else the check may use
    (`needs`: sandboxes of its own, the machine's Playwright browsers) is the person's choice, kept and recorded. The
    sample is a project of no particular kind: a text file and a shell script for its tests."""
    browsers = base / "pw-browsers"
    browsers.mkdir()
    (browsers / "marker").write_text("playwright-folder\n")
    chrome = browsers / "chromium-1243" / "chrome-linux64" / "chrome"
    chrome.parent.mkdir(parents=True)
    chrome.write_text("#!/bin/sh\necho playwright-chromium-ran\n"); chrome.chmod(0o755)
    home, repo = base / "h-check-fix", new_repo(base / "repo-check-fix")
    # The project's tests: they fail while calc.txt says "bug", in pytest's words, and print a line the stand-in agent
    # reads as a step (it writes calc.txt fixed): the agent "fixes" the work from what the check printed.
    (repo / "check.sh").write_text(
        'if grep -q bug calc.txt 2>/dev/null; then\n'
        '  echo "tests/test_calc.py::test_add FAILED"\n'
        '  echo "FAILED tests/test_calc.py::test_add - assert add(1, 2) == 4"\n'
        '  echo "writenow calc.txt fixed"\n'
        '  exit 1\n'
        'fi\n'
        'echo "1 passed"\n')
    # Tests that always fail, each time with a new step for the agent, so that each round commits work again.
    (repo / "never.sh").write_text('echo "--- FAIL: TestNever (0.00s)"\necho "writenow n.txt $(date +%s%N)"\nexit 1\n')
    (repo / ".gitignore").write_text("out/\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "tests")
    # Named with a / at its end, as a person may write it: a sandbox binds it whole, so it is read so first.
    h = Workroom(home, extra_env={"PLAYWRIGHT_BROWSERS_PATH": str(browsers) + "/", "WORKROOM_TEST_SILENT_MS": "12000"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    sent = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_fix")]
    prompts = lambda v: [e["data"] for e in v["events"] if e["kind"] == "prompt"]

    bad = [h.call("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", **b})[0]
           for b in ({"fix_rounds": 6}, {"fix_rounds": "2"}, {"needs": ["docker"]}, {"needs": "nested"})]
    check(bad == [400, 400, 400, 400], "rounds are 0 to 5 and the check's needs are of a known list; anything else is refused", str(bad))
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh"})
    check(got["check_command"] == "sh check.sh" and got.get("check_fix", "") == "" and got.get("check_needs", "") == "",
          "a project's check sends a failure back by default, and uses nothing more", json.dumps({k: got.get(k) for k in ("check_fix", "check_needs")}))

    # The loop: the agent's work fails the check; Workroom sends it what failed; it fixes it; the check passes.
    t = h.new_task(project, "writenow calc.txt bug", title="Calc", mode="accept-edits", start=True)
    v = h.wait(t, lambda v: idle(v) and len(checks(v)) >= 2 and checks(v)[-1]["state"] == "passed", secs=90)
    first, last = checks(v)[0], checks(v)[-1]
    check(first["state"] == "failed" and first["failing"] == ["tests/test_calc.py::test_add"]
          and "1 test failed: tests/test_calc.py::test_add" in first["why"] and first["by"] == "workroom",
          "the check's line names the test it failed on, in the words of the program that ran it", json.dumps(first)[:600])
    fix = [p for p in prompts(v) if p.get("by") == "workroom"]
    check(len(sent(v)) == 1 and sent(v)[0]["check_fix"] == 1 and sent(v)[0]["of"] == 2 and len(fix) == 1
          and "- tests/test_calc.py::test_add" in fix[0]["text"] and "Do not ask the person" in fix[0]["text"]
          and "`sh check.sh`" in fix[0]["text"] and "run_check" in fix[0]["text"],
          "Workroom sent the failure to the agent by itself: the command, the test that failed, and not to ask the person",
          json.dumps([sent(v), fix])[:900])
    check(last["state"] == "passed" and "1 passed" in last.get("output", "") and len(v["turns"]) == 2
          and (git(repo, "show", f"{v['task']['branch']}:calc.txt").strip() == "fixed"),
          "the agent fixed the work in a turn of its own, and the check passed on its commit: no step of the person's",
          json.dumps([len(v["turns"]), last])[:600])

    # The agent runs only what failed itself, on its work copy as it is now (not committed), in the check's sandbox:
    # the tool says how it ended and names the failed tests, and the conversation and the record say it ran.
    # Its command needs bash (pipefail): dash would end at its first words.
    one = 'set -o pipefail; grep -q bug calc.txt && { echo "FAILED tests/test_calc.py::test_add - assert 3 == 4"; exit 1; } || echo "1 passed"'
    h.prompt(t, "writenow calc.txt bug again\nwr run_check " + json.dumps({"command": one}) + "\nwritenow calc.txt fixed\nwr run_check {}")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 3 and checks(v)[-1]["state"] == "passed", secs=90)
    said = [x for x in says(v) if "run_check" in x or "passed" in x or "failed" in x]
    tried = record_of(h, t, "check.tried")
    check(len(tried) == 2 and tried[0]["state"] == "failed" and tried[0]["command"] == one and tried[0]["whole"] is False
          and tried[1]["state"] == "passed" and tried[1]["whole"] is True and tried[1]["command"] == "sh check.sh",
          "the agent's run_check runs its own command, or the whole check, and the record says how each ended", json.dumps(tried)[:800])
    told = json.dumps(says(v))
    check("1 test failed: tests/test_calc.py::test_add" in told and "- tests/test_calc.py::test_add" in told and "passed (it ended with 0)" in told,
          "the tool tells the agent how it ended and which test failed, on the work copy before it was committed", told[-900:])
    notes = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_try")]
    check([n["check_try"] for n in notes] == ["running", "failed", "running", "passed"] and notes[1]["failing"] == ["tests/test_calc.py::test_add"],
          "the conversation says each run of the agent's, and the tests it failed on", json.dumps(notes)[:600])
    check(not [x for x in sent(v) if x["check_fix"] > 1], "a turn whose own runs passed ends with a check that passes: nothing more is sent", json.dumps(sent(v)))
    # What one of the agent's runs built (a folder the project ignores) is there for its next run, at the same place,
    # so nothing is built again; a folder a run made that the project does not ignore is not kept.
    build = ('if [ -f out/built ]; then echo "build reused"; else mkdir -p out gen && echo x > out/built && echo x > gen/made '
             '&& echo "built anew"; fi; test -e gen/made && echo "gen there" || echo "no gen"; pwd')
    ran = len(record_of(h, t, "check.tried"))
    h.prompt(t, "wr run_check " + json.dumps({"command": build}) + "\nwr run_check " + json.dumps({"command": build}))
    v = h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.tried")) >= ran + 2, secs=90)
    runs = [x for x in says(v) if "built anew" in x or "build reused" in x][-2:]
    check(len(runs) == 2 and "built anew" in runs[0] and "gen there" in runs[0] and "build reused" in runs[1] and "no gen" in runs[1],
          "what the agent's run built, where the project ignores it, is there at its next run; nothing else is kept", json.dumps(runs)[:900])
    # A run that Workroom's end cut off (a restart mid-run) leaves its sandbox's folder behind, under the same name the
    # task's next run takes: the next run clears it first instead of being refused for a folder that is not empty.
    left = pathlib.Path(h.home) / "checks" / f"a{t}"
    (left / "work" / "deep").mkdir(parents=True, exist_ok=True)
    (left / "work" / "deep" / "stale").write_text("cut off\n")
    left.chmod(0o700)
    ran = len(record_of(h, t, "check.tried"))
    h.prompt(t, "wr run_check " + json.dumps({"command": "echo after the cut"}))
    v = h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.tried")) >= ran + 1, secs=90)
    after = record_of(h, t, "check.tried")[-1]
    check(after["state"] == "passed" and not left.exists(),
          "a run_check after one a restart cut off is not refused for the folder it left behind", json.dumps([after, says(v)[-1:]])[:900])
    # Bash ends with 127 for an unset variable as for a program that is not there: each is said as what it is.
    ran = len(record_of(h, t, "check.tried"))
    h.prompt(t, "wr run_check " + json.dumps({"command": "set -u; echo $not_set"}) + "\nwr run_check " + json.dumps({"command": "no-such-program"}))
    v = h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.tried")) >= ran + 2, secs=90)
    unset, missing = record_of(h, t, "check.tried")[-2:]
    told = json.dumps(says(v)[-4:])
    check(unset["state"] == "failed" and "the shell stopped at `not_set: unbound variable`" in told
          and missing["state"] == "error" and told.count("a program it names is not there") == 1,
          "a command an unset variable ended is not said to lack a program; one that lacks a program is", json.dumps([unset, missing, told])[:1200])
    # A run of the agent's that writes nothing any more is stuck, and is ended long before its time is over; one that goes
    # on writing is not, however long it takes.
    ran = len(record_of(h, t, "check.tried"))
    slow = "for i in 1 2 3 4 5 6 7; do echo step $i; sleep 2; done"
    h.prompt(t, "wr run_check " + json.dumps({"command": slow}) + "\nwr run_check " + json.dumps({"command": "echo begun; while true; do sleep 1; done"}))
    v = h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.tried")) >= ran + 2, secs=90)
    long, stuck = record_of(h, t, "check.tried")[-2:]
    check(long["state"] == "passed" and long["duration_ms"] > 13000 and stuck["state"] == "failed"
          and "it wrote nothing for 12 seconds and was ended as stuck" in stuck["why"] and stuck["duration_ms"] < 60000,
          "a run of the agent's that writes nothing is ended as stuck, and one that goes on writing is not", json.dumps([long, stuck])[:900])

    # A person's Stop ends the run that goes with the turn: nobody waits for what it says.
    ran = len(record_of(h, t, "check.tried"))
    h.prompt(t, "wr run_check " + json.dumps({"command": "for i in $(seq 200); do echo $i; sleep 1; done"}))
    h.wait(t, lambda v: any(e["kind"] == "note" and e["data"].get("check_try") == "running" and "seq 200" in e["data"].get("command", "") for e in v["events"]))
    h.ok("POST", f"/api/tasks/{t}/stop")
    h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.tried")) > ran, secs=30)
    ended = record_of(h, t, "check.tried")[-1]
    check(ended["state"] == "error" and "the agent's work was stopped" in ended["why"], "a person's Stop ends the agent's run that goes, and says so", json.dumps(ended)[:600])
    # Discard and Finish end one that goes on after its turn.
    for ends, how in (("Discard", "discard"), ("Finish", "merge")):
        run = "wrs " + json.dumps([["run_check", {"command": "for i in $(seq 200); do echo $i; sleep 1; done"}]])
        left = h.new_task(project, f"writenow {how}.txt x\n{run}", title=f"Left by {ends}", mode="accept-edits", start=True)
        h.wait(left, idle, secs=60)
        going = not record_of(h, left, "check.tried")
        h.ok("POST", f"/api/tasks/{left}/{how}", {"anyway": True, "head": h.ok("GET", f"/api/tasks/{left}/diff")["head"]} if how == "merge" else {})
        h.wait(left, lambda v: record_of(h, left, "check.tried"), secs=30)
        ended = record_of(h, left, "check.tried")[-1]
        check(going and ended["state"] == "error" and "its task is over" in ended["why"], f"{ends} ends a run of the agent's that went on after its turn", json.dumps([going, ended])[:600])

    # So many rounds in a row, and no more: here 1.
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh never.sh", "fix_rounds": 1})
    check(any(e["detail"].get("rounds") == "1" for e in h.entries("project.check_fix")), "the rounds are kept, and the record says so")
    t2 = h.new_task(project, "writenow n.txt start", title="Never", mode="accept-edits", start=True)
    stopped = lambda v: any(e["kind"] == "note" and e["data"].get("check_fix_done") for e in v["events"])
    v2 = h.wait(t2, lambda v: idle(v) and stopped(v), secs=90)
    check(len(sent(v2)) == 1 and len(checks(v2)) == 2 and all(c["state"] == "failed" for c in checks(v2))
          and checks(v2)[0]["failing"] == ["TestNever"],
          "a check that keeps failing goes back once, as the project says, and then Workroom stops and says so",
          json.dumps([sent(v2), [c["state"] for c in checks(v2)]]))
    # The person's own message starts the count again: after it, a failure goes back once more.
    h.prompt(t2, "writenow n.txt again")
    v2 = h.wait(t2, lambda v: idle(v) and len(sent(v)) == 2 and len([e for e in v["events"] if e["kind"] == "note" and e["data"].get("check_fix_done")]) == 2, secs=90)
    check(len(sent(v2)) == 2, "a message of the person's starts the count again", json.dumps(sent(v2)))

    # Never: nothing goes back by itself; the person's button sends it, as their own message.
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh never.sh", "fix_rounds": 0})
    t3 = h.new_task(project, "writenow n.txt start", title="Asked", mode="accept-edits", start=True)
    held_of = lambda v: [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_held")]
    # The check's row says it ended a moment before the note that it was not sent is written.
    v3 = h.wait(t3, lambda v: idle(v) and checks(v) and held_of(v), secs=60)
    held = held_of(v3)
    check(not sent(v3) and len(v3["turns"]) == 1 and [(x["check_held"], x["send"]) for x in held] == [("never", True)]
          and held[0]["text"].startswith("Not sent to the agent:"),
          "with 0 rounds a failed check goes back to no one by itself, and the task says it was not sent and why", json.dumps([sent(v3), held]))
    h.ok("POST", f"/api/tasks/{t3}/check-fix")
    v3 = h.wait(t3, lambda v: idle(v) and len(v["turns"]) >= 2, secs=60)
    asked = [p for p in prompts(v3) if p.get("by") == "person"]
    check(len(asked) == 2 and "- TestNever" in asked[-1]["text"] and "this is time" not in asked[-1]["text"],
          "the button sends the agent the failed check as the person's message", json.dumps(asked[-1])[:600])
    status, said = h.call("POST", f"/api/tasks/{t}/check-fix")
    check(status == 409, "a task whose last check passed has nothing to send", str(said))

    # A restart while a check runs: the check runs again by itself once Workroom is up, for whoever asked for it, so
    # what follows a check still follows and nobody has to notice. Here the check waits while fast.txt is missing; the
    # person commits it while Workroom is stopped, so the run again ends at once.
    slow = "test -e fast.txt || sleep 120; echo slow-check-ended"
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": slow, "fix_rounds": 0})
    h.ok("POST", f"/api/tasks/{t3}/check")
    h.wait(t3, lambda v: any(e["kind"] == "check" and e["data"]["state"] == "running" and e["data"].get("command") == slow for e in v["events"]), secs=60)
    h.kill()
    wt3 = v3["task"]["worktree"]
    with open(os.path.join(wt3, "fast.txt"), "w") as f:
        f.write("fast\n")
    git(wt3, "add", "fast.txt"); git(wt3, "commit", "-q", "-m", "fast")
    h.start()
    again = h.wait(t3, lambda v: idle(v) and checks(v) and checks(v)[-1]["command"] == slow, secs=60)
    last = checks(again)[-1]
    notes = [e["data"].get("text", "") for e in again["events"] if e["kind"] == "note"]
    check(last["state"] == "passed" and last["by"] == "person" and "slow-check-ended" in last.get("output", "")
          and "Workroom was restarted before the check had ended: it runs again." in notes,
          "a check a restart cut runs again by itself, as the check of whoever asked for it", json.dumps([last, notes[-3:]])[:700])

    # What the check may use: the machine's Playwright browsers and its own sandboxes, only when the person says so.
    # The folder by its own path as well as by the variable: without the choice it is not in the sandbox at all.
    look = (f'cat "$PLAYWRIGHT_BROWSERS_PATH/marker" 2>/dev/null || echo no-browsers; cat {browsers}/marker 2>/dev/null || echo no-folder;'
            ' (test -d /etc/fonts && echo fonts-there) || echo no-fonts;'
            ' (chromium-browser 2>/dev/null || echo no-chromium-of-playwright)')
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": look, "fix_rounds": 0})
    h.ok("POST", f"/api/tasks/{t3}/check")
    plain = h.wait(t3, lambda v: idle(v) and checks(v)[-1]["command"] == look, secs=60)
    out = checks(plain)[-1].get("output", "")
    check("no-browsers" in out and "no-folder" in out and "playwright-folder" not in out,
          "without the choice the check sees no browsers: the folder is not in its sandbox", out[-300:])
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": look, "needs": ["browsers", "nested"]})
    check(got["check_needs"] == "nested,browsers" and any(e["detail"].get("needs") == "nested,browsers" for e in h.entries("project.check_needs")),
          "the check's needs are kept on the project, and the record says the person chose them", str(got.get("check_needs")))
    n = len(checks(plain))
    h.ok("POST", f"/api/tasks/{t3}/check")
    shown = h.wait(t3, lambda v: idle(v) and len(checks(v)) > n, secs=60)
    out = checks(shown)[-1].get("output", "")
    check("playwright-folder" in out and "fonts-there" in out and "playwright-chromium-ran" in out and checks(shown)[-1]["state"] == "passed",
          "with it, the check reads the machine's Playwright browsers folder and the fonts, and its Chromium is first on the PATH", out[-300:])
    # The agent's own sandbox gets the same browsers, so it can drive a page itself, and the sandbox's description
    # names them and run_check.
    seen = len([e for e in shown["events"] if e["kind"] == "say"])
    h.prompt(t3, "env PLAYWRIGHT_BROWSERS_PATH")
    agent = h.wait(t3, lambda v: idle(v) and len([e for e in v["events"] if e["kind"] == "say"]) > seen, secs=60)
    said = [e["data"].get("text", "") for e in agent["events"] if e["kind"] == "say"][seen:]
    lines = [l for e in agent["events"] if e["kind"] == "note" for l in e["data"].get("lines", [])]
    real = os.path.realpath(browsers)
    check(any(x.strip().endswith(f"PLAYWRIGHT_BROWSERS_PATH={real}") for x in said)
          and any(l.startswith(f"browsers: this machine's Playwright browsers, read-only at {real} ") for l in lines)
          and any("Chromium first on the PATH" in l for l in lines)
          and any(l.startswith("check: Workroom's own tool run_check") for l in lines)
          and not any("run-check" in l for l in lines) and not any("/opt/workroom/bin" in x for x in said),
          "the agent's sandbox has the browsers the check has, and its description names them and run_check (and, Claude "
          "Code having the tool, not the run-check command)",
          f"{said[-3:]} | {[l for l in lines if l.startswith(('browsers', 'check'))]}")
    port = h.url.rsplit(":", 1)[1]
    net = f"(python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", {port}), 2)' 2>/dev/null && echo NET-REACHED || echo no-net)"
    nested = f'bwrap --unshare-all --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp true && echo nested-sandbox-started; {net}'
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": nested})
    n = len(checks(shown))
    h.ok("POST", f"/api/tasks/{t3}/check")
    inner = h.wait(t3, lambda v: idle(v) and len(checks(v)) > n, secs=60)
    check("nested-sandbox-started" in checks(inner)[-1].get("output", "") and "no-net" in checks(inner)[-1].get("output", "")
          and "NET-REACHED" not in checks(inner)[-1].get("output", ""),
          "with it, a check may start a sandbox of its own (and still has no network)", json.dumps(checks(inner)[-1])[:500])
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": nested, "needs": []})
    p = next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == project)
    check(p["check_needs"] == "" and record_of(h, t3, "check.run"), "taken back, it is empty again", str(p.get("check_needs")))
