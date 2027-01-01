"""The flow check's `wait_comes_back` part, in a Workroom of its own: `flow.py WORKROOM --only wait_comes_back` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, GATE, git, idle, new_repo, open_gate, says, until, Workroom


# fits: crates/workroom/src/engine/wait_for.rs crates/workroom/src/engine/check_line.rs crates/workroom/src/engine/check_fix.rs
# seconds: 8
def wait_comes_back(base, others):
    """An agent waits for two runs in one step, and its program gives it the answers only when the last is back. When the
    short run fails, both waits come back while the long one goes on; when it passes, the wait for the long one sleeps.
    Every run stands at a gate that this part opens, so what is answered before that was not held up by it."""
    repo = new_repo(base / "repo-wait-back")
    (repo / "menu.txt").write_text("soup\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "menu")
    h = Workroom(base / "h-wait-back", {"WORKROOM_TEST_HELD_MS": "300"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true"})
    run = lambda end: [["run_check", {"command": f"{GATE}; {end}"}]]
    # The long one's wait is sent first: whenever the short one ends, neither wait can have told of it before the other began.
    wait = lambda *runs: [["wait_for", {"run": n, "seconds": 18}] for n in runs]
    steps = [run("exit 1"), run("echo the long one"), wait(2, 1), wait(2), run("echo short"), run("echo the last one"), wait(4, 3)]
    t = h.new_task(project, "\n".join("wrs " + json.dumps(s) for s in steps), title="Menu", start=True)

    done = lambda v: [json.loads(x.removeprefix("step: ")) for x in says(v) if x.startswith("step: ")]
    stands = lambda n: [e["data"]["check_try"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_try")
                        and e["data"].get("run") == n][-1:]
    let_go = lambda: open_gate(h, f"a{t}")
    until(lambda: stands(2) == ["waiting"], "the second run to stand in line")
    let_go()
    both = done(h.wait(t, lambda v: len(done(v)) > 2))[2]
    going = stands(2)
    # A wait that nothing brings back is over only after its 18 s.
    of_long, of_short = both[0]["text"], both[1]["text"]
    check(going in (["waiting"], ["running"]) and both[0]["answered"] < 18 and "failed: " in of_short and "Run 1 has ended" not in of_short,
          "two waits sent together both come back when the short run fails, and its own has the result", json.dumps([going, both])[:900])
    check(of_long.startswith('Run 1 has ended: it failed. Its result: wait_for with {"run": 1}.\nRun 2 is not over yet')
          and "`" + GATE not in of_long, "the wait for the long run says which one ended, and how its own stands", of_long[:900])

    let_go()
    until(lambda: stands(4) == ["waiting"], "the fourth run to stand in line")
    alone = done(h.task(t))[3][0]["text"]
    check("passed (it ended with 0)" in alone and "the long one" in alone and "Run 1 has ended" not in alone,
          "a wait for the long run alone then sleeps until that one ends", alone[:900])

    let_go()
    until(lambda: stands(3) == ["passed"] and stands(4) == ["running"], "the short run to pass and the last one to go")
    let_go()
    last = done(h.wait(t, lambda v: idle(v) and len(done(v)) > 6))[6]
    check("passed (it ended with 0)" in last[0]["text"] and "the last one" in last[0]["text"] and "Run 3 has ended" not in last[0]["text"]
          and "short" in last[1]["text"], "a run that passed brings no other wait back", json.dumps(last)[:900])
