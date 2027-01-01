"""The flow check's `check_builds` part, in a Workroom of its own: `flow.py WORKROOM --only check_builds` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import answer_all, check, git, idle, new_repo, record_of, says, until, Workroom

# The project's check: it fails where a file says so, unless a build left word that all is well. `steps.sh` is a part of
# the work that builds something more.
CHECK = "sh check.sh"
SCRIPT = """echo "kept: $(ls out 2>/dev/null)"
if [ -f steps.sh ]; then sh steps.sh; fi
mkdir -p out && touch out/built
if [ -f out/well ]; then exit 0; fi
if grep -qs wrong *.txt; then exit 1; fi
"""
STEPS = "mkdir -p out && touch out/well"


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/tasks.rs
# seconds: 40
def check_builds(base, others):
    """What a check builds is kept for the next one, within bounds. A new task's first check starts from what was built of
    work that went into the project, and of nothing else: not from what an earlier commit of a finished task had built and
    a later one took back. A check that work goes in by starts without what the task's other commits built. And the rule
    that lets agents run no commands holds for the commands they hand to `run_check`, while the project's own check runs."""
    h = Workroom(base / "h-check-builds").start(); others.append(h)
    copies = pathlib.Path(h.home) / "check-copies"

    def project(name, **more):
        repo = new_repo(base / name)
        (repo / ".gitignore").write_text("out/\n"); (repo / "check.sh").write_text(SCRIPT); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "check")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": CHECK, "fix_rounds": 0, **more})
        return p

    runs = lambda t: record_of(h, t, "check.run")

    def checked(t, n=1):
        """The task's view once its check has ended for the nth time."""
        return h.wait(t, lambda v: idle(v) and len(runs(t)) >= n and v["check"]["state"] != "running")

    new = lambda p, prompt, **more: h.new_task(p, prompt, title="Page", mode="accept-edits", start=True, **more)

    p = project("repo-builds")
    # Its second commit takes back what the first one built with.
    t = new(p, f"writenow note.txt fine\nwritenow steps.sh {STEPS}")
    first = checked(t)["check"]
    h.prompt(t, "writenow other.txt fine\nbash rm steps.sh")
    answer_all(h, t)
    v = checked(t, 2)
    check(first["state"] == v["check"]["state"] == "passed" and "built" in v["check"]["output"], "a task's next check goes on from what its last one built", json.dumps([first, v["check"]])[:900])
    status, said = h.finish(t)
    check(status == 200 and not list(copies.glob("*")), "what it built is not kept when it is finished, as some of it is of no work that went in", f"{status} {said} {list(copies.glob('*'))}"[:600])
    bad = new(p, "writenow page.txt wrong")
    v = checked(bad)
    check(v["check"]["state"] == "failed" and "kept: \n" in v["check"]["output"], "the next task's first check starts from nothing, and finds what is wrong", json.dumps(v["check"])[:600])
    # One whose every check ran on what went in leaves its build for the next, also over work that leaves none.
    good = new(p, "writenow good.txt fine")
    checked(good); h.finish(good)
    v = checked(new(p, "writenow next.txt fine"))
    kept = copies / f"k{p}" / "out" / "built"
    check(v["check"]["state"] == "passed" and "kept: built" in v["check"]["output"] and kept.is_file(),
          "a task that was checked as it went in leaves its build for the next task's first check", json.dumps(v["check"])[:600])

    # Where the check waits for Finish, it does not go on from what another commit of the task built.
    q = project("repo-builds-finish", quick="echo looked", when="finish")
    looked = lambda v: idle(v) and (v["quick_check"] or {}).get("state") == "nothing"
    t = new(q, f"writenow steps.sh {STEPS}")
    h.wait(t, looked)
    h.ok("POST", f"/api/tasks/{t}/check"); checked(t)
    h.prompt(t, "writenow page.txt wrong\nbash rm steps.sh")
    answer_all(h, t)
    h.wait(t, lambda v: looked(v) and len(v["turns"]) == 2)
    h.finish(t)
    v = checked(t, 2)
    check([r["detail"]["state"] if "detail" in r else r["state"] for r in runs(t)] == ["passed", "failed"] and v["task"]["state"] != "merged",
          "the check at Finish starts without what another commit of the task built, and keeps out what is wrong", json.dumps(v["check"])[:600])

    # In a plain folder kept work can be taken out again, and then nothing starts from what was built of it.
    folder = base / "builds-plain"; folder.mkdir()
    (folder / ".gitignore").write_text("out/\n"); (folder / "check.sh").write_text(SCRIPT)
    f = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    h.ok("POST", f"/api/projects/{f}/check-command", {"command": CHECK, "fix_rounds": 0})
    t = new(f, f"writenow steps.sh {STEPS}")
    checked(t); status, said = h.finish(t)
    was = (copies / f"k{f}" / "out" / "well").is_file()
    # A task whose check began with it while it was there does not hand it on either.
    began = new(f, "writenow began.txt fine")
    was = was and "kept: built\nwell" in checked(began)["check"]["output"]
    h.ok("POST", f"/api/tasks/{t}/unkeep")
    h.finish(began)
    v = checked(new(f, "writenow page.txt wrong"))
    check(status == 200 and was and v["check"]["state"] == "failed" and "kept: \n" in v["check"]["output"],
          "work that is taken out of a plain folder again takes what was built of it along", json.dumps([said, was, v["check"]])[:600])

    # Seeds that an earlier Workroom kept of any finished task are removed at the next start; the new ones stay.
    h.kill()
    (copies / f"s{p}" / "out").mkdir(parents=True); (copies / f"s{p}" / "out" / "well").write_text(""); (copies / f"s{p}.index").write_text("")
    h.start()
    check(not (copies / f"s{p}").exists() and not (copies / f"s{p}.index").exists() and kept.is_file(), "a build kept by an earlier Workroom is removed at a start", str(list(copies.glob("*"))))

    # No commands for agents: none through `run_check` either, and the project's own check still runs.
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "rules.commands", "value": "deny"})
    t = new(p, 'writenow ok.txt fine\nwr run_check {"command": "echo of its own"}\nwr run_check {}\nwr run_check ' + json.dumps({"command": CHECK}))
    v = checked(t)
    tried = record_of(h, t, "check.tried")
    check([r["command"] for r in tried] == [CHECK, CHECK] and all(r["state"] == "passed" for r in tried)
          and any("Nothing was run. The person's rules do not let an agent run commands." in s for s in says(v)) and not v["permissions"],
          "where agents may run no commands, run_check runs the project's check and no command of the agent's", json.dumps([tried, says(v)])[:1200])
    # A command that waits its turn is not run either once that is chosen.
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "rules.commands", "value": "ask"})
    at = copies.parent / "checks"
    # Both stand at the gate, as either may come first: that one runs, and the other waits.
    stands = "touch at-gate; while [ ! -e go ]; do sleep 0.1; done"
    t = new(p, "wrs " + json.dumps([["run_check", {"command": stands}], ["run_check", {"command": f"{stands} # the other"}]]))
    until(lambda: [*at.glob(f"a{t}/work/at-gate")], "one of the agent's two commands to run")
    h.wait(t, lambda v: any(e["data"].get("check_try") == "waiting" for e in v["events"]))
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "rules.commands", "value": "deny"})
    [gate] = at.glob(f"a{t}/work/at-gate"); (gate.parent / "go").write_text("")
    v = h.wait(t, lambda v: idle(v) and any(e["data"].get("check_try") == "error" for e in v["events"]))
    told = [e["data"] for e in v["events"] if e["data"].get("check_try") == "error"]
    check([r["command"][:5] for r in record_of(h, t, "check.tried")] == ["touch"] and "do not let an agent run commands any more" in told[0]["why"],
          "a command that waited is not run once the person's rules refuse it, and the conversation says so", json.dumps(told)[:600])
