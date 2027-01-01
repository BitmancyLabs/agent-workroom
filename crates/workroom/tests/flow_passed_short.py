"""The flow check's `passed_short` part, in a Workroom of its own: `flow.py WORKROOM --only passed_short` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, FAKE_ACP, GATE, git, idle, new_repo, open_gate, says, until, Workroom

MORE = '"output": "long"}.'


# fits: crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/quick_check.rs crates/workroom/src/run_check_cli.rs
# seconds: 15
def passed_short(base, others):
    """An agent is told only the last 2,000 bytes of what a run that passed printed, and how to have more. Whatever it may
    want to look into comes as long as ever: a run that failed, one that names a failure, one of a command that only reads."""
    repo = new_repo(base / "repo-passed-short")
    # 9,000 bytes in lines of 10, and the same as a page of 40,000.
    (repo / "list.txt").write_text("".join(f"row {n:05}\n" for n in range(900)))
    (repo / "page.txt").write_text("".join(f"row {n:05}\n" for n in range(4000)))
    (repo / ".gitignore").write_text("list/\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "lists")
    clock = base / "passed-short-clock"
    clock.write_text("0")  # a look at the projects each second, for the ready-made build
    h = Workroom(base / "h-passed-short", {"WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    # `test -f` is no command that surely only reads, so these are as any command that does something.
    prints = "test -f list.txt && cat list.txt"
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true", "quick": prints})
    wants = [{"command": "test -f page.txt && cat page.txt"}, {"command": "test -f page.txt && cat page.txt", "output": "long"},
             {"command": "test -f list.txt && head -n 50 list.txt"}, {"command": f"{prints}; exit 3"},
             {"command": f"echo 'test a::b ... FAILED'; {prints}; false || true"}, {"command": "cat list.txt"},
             {"quick": True}, {"command": "true", "output": "all"}]
    steps = [[["run_check", w]] for w in wants]
    # A wait goes by its own word, whatever the call that asked for the run said.
    steps += [[["wait_for", {"run": 1, "output": "long"}]], [["wait_for", {"run": 2}]]]
    t = h.new_task(project, "\n".join("wrs " + json.dumps(s) for s in steps), title="Lists", start=True)
    got = [json.loads(x.removeprefix("step: "))[0]["text"] for x in says(answer_all(h, t)) if x.startswith("step: ")]
    passed, asked_long, little, failed, named, reads, quick, refused, waited_long, waited = got
    rows = lambda text: text.count("\nrow ")
    check("passed (it ended with 0)" in passed and rows(passed) == 200 and "not shown)\nrow 03800\n" in passed and passed.endswith('wait_for with {"run": 1, ' + MORE),
          "a run that passed brings back the last 2,000 bytes, from the start of a line, and says how to get more", passed[-600:])
    check(rows(asked_long) > 1190 and MORE not in asked_long and waited_long.split("s.\n")[1] == asked_long.split("s.\n")[1],
          "asked for its long end, at once or in a wait, it gives the 12,000 and no such sentence", str([rows(asked_long), rows(waited_long)]))
    check(waited.endswith('wait_for with {"run": 2, ' + MORE) and rows(waited) == 200, "a wait that does not ask for it gets the short one", waited[-300:])
    check(rows(little) == 50 and MORE not in little, "little output comes whole", little[-300:])
    check([rows(x) for x in (failed, named, reads)] == [900, 900, 900] and not any(MORE in x for x in (failed, named, reads))
          and "failed: " in failed and "- a::b" in named and "passed" in named and "passed" in reads,
          "one that failed, one that names a failure and one that only reads come as long as ever", json.dumps([x[:300] for x in (failed, named, reads)]))
    check("found nothing" in quick and rows(quick) == 200 and "It found nothing, so this is only the end." in quick and quick.endswith(MORE),
          "a quick check that found nothing is short too", quick[-400:])
    check('output may only be "long"' in refused, "another word is refused, and told which it may be", refused)
    kept = [e["data"]["output"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_try") == "passed"]
    check(rows(kept[0]) > 390, "the person sees as much of it as before", str(rows(kept[0])))
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true", "quick": f"{prints}; exit 1"})
    # Not with `wr`, which goes on to any wait_for it is told of, and would have the long end either way.
    h.prompt(t, 'wrs [["run_check", {"quick": true}]]')
    found = json.loads(says(h.wait(t, lambda v: idle(v) and len(v["turns"]) > 1))[-1].removeprefix("step: "))[0]["text"]
    check("found something" in found and rows(found) == 900 and MORE not in found, "a quick check that found something is as long as ever", found[-300:])

    # So is one that only reads and names a folder of the project's ready-made build, in a task that has no build yet.
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true", "ready": "mkdir -p list && echo built > list/it"})
    until(lambda: [e for e in h.entries("project.ready_made") if e["detail"]["state"] == "made"], "the ready-made build")
    first = h.new_task(project, 'wrs [["run_check", {"command": "cat list.txt"}]]', title="First look", start=True)
    look = json.loads(says(answer_all(h, first))[-1].removeprefix("step: "))[0]["text"]
    check("passed" in look and rows(look) == 900 and MORE not in look, "one that only reads is as long where it names a built folder", look[-300:])

    # The same as a command of the shell, which has no wait_for to ask for more with.
    w = Workroom(base / "h-passed-short-acp", {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp",
                 "WORKROOM_AGENT_EGRESS": "", "WORKROOM_TEST_HELD_MS": "300", "WORKROOM_CONFIG": str(base / "passed-short-acp" / "config.toml")}).start()
    others.append(w)
    project = w.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    w.ok("POST", f"/api/projects/{project}/check-command", {"command": "true"})
    for how, command in (("ends at once", prints), ("is waited for", f"{GATE}; {prints}")):
        t = w.new_task(project, f"bash run-check '{command}' > said.txt; echo ended=$? rows=$(grep -c ^row said.txt) short=$(grep -c 'only the end' said.txt)", title=how, start=True)
        for p in w.wait(t, lambda v: v["permissions"] or idle(v))["permissions"]:
            w.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        if GATE in command:
            open_gate(w, f"a{t}")
        out = [e["data"].get("text", "") for e in w.wait(t, idle)["events"] if e["kind"] == "tool_result"][-1]
        check("ended=0 rows=900 short=0" in out, f"run-check gives the long end of a run that passed and {how}", out)
