"""The flow check's `task_check` part, in a Workroom of its own: `flow.py WORKROOM --only task_check` runs it alone.
What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import at_gate, check, new_repo, until, Workroom, WORKROOM

# A check that ends as the test says, on the same work: it stands in for one that fails for a reason outside the work.
TOLD = 'touch at-gate; until test -s go; do sleep 0.05; done; said=$(cat go); rm at-gate go; test "$said" = pass'


# fits: crates/workroom/src/task_cli/mod.rs docs/task-command.md
# seconds: 10
def task_check(base, others):
    """`workroom task check`: after a check that failed, `finish` names it, and it runs the check again on the same work.
    Only what the check then finds counts: one that was stopped has not passed, and `finish` goes through after one that
    passed. A refusal is Workroom's own."""
    h = Workroom(base / "h-task-check").start(); others.append(h)
    repo = new_repo(base / "repo-task-check")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": TOLD, "fix_rounds": 0})

    def run(*args):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=repo,
                           capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=90)
        return r.returncode, r.stdout + r.stderr

    t = h.new_task(p, "writenow a.txt one", title="Page", mode="accept-edits", start=True)
    ran = lambda: [e["detail"]["state"] for e in h.entries("check.run", task=t)]

    def begun(after=0):
        """The check that comes after check `after`, once its command runs."""
        now = until(lambda: next((c for c in [h.task(t)["check"] or {}] if c.get("id", 0) > after and c["state"] == "running"), None), "the check to begin")
        at_gate(h, f"c{now['id']}")
        return now["id"]

    def ends(cid, word):
        (at_gate(h, f"c{cid}") / "go").write_text(word)

    first = begun()
    ends(first, "fail")
    waited, (code, said) = run("wait", t)[0], run("finish", t)
    head = h.task(t)["check"]["head"]
    check(waited == 1 and code == 1 and "its check did not pass" in said and 0 < said.find(f"`workroom task check {t}` runs the check again") < said.find("--anyway"),
          "finish refuses work whose check failed, and names the check before --anyway", said)

    # Asked for again, and once more while that one runs: both run, one after the other.
    code, said = run("check", t)
    second = begun(first)
    check(code == 0 and "Only what the check then finds counts" in said and f"workroom task wait {t}" in said and h.task(t)["check"]["head"] == head,
          "the check runs again on the same work, and the command does not wait for it", said)
    code, said = run("check", t)
    check(code == 0 and "runs already" in said and "begins when that one has ended, unless the work has gone in by then: what the one that runs now finds still counts" in said, "asked for while one runs, it says that it comes after that one", said)
    ends(second, "pass")
    third = begun(second)
    code, said = run("check", t, "--stop")
    waited, refused = run("wait", t)[0], run("finish", t)
    check(code == 0 and "has not passed" in said and waited == 1 and refused[0] == 1 and "its check did not pass" in refused[1] and ran() == ["failed", "passed", "error"],
          "--stop stops the check that runs, and one that was stopped does not count as passed", json.dumps([said, waited, refused, ran()]))
    code, said = run("check", t, "--stop")
    check(code == 1 and "no check runs on this task now" in said, "with none that runs, --stop says so in Workroom's words", said)

    code, said = run("check", t, "--json")
    asked = json.loads(said)
    ends(begun(third), "pass")
    waited, (code, said) = run("wait", t)[0], run("finish", t)
    check(asked["id"] == t and asked["standing"] == "working" and waited == 0 and code == 0 and (repo / "a.txt").exists() and "although" not in said,
          "once it has passed, finish goes through without --anyway", json.dumps([asked["standing"], waited, said]))

    # What has nothing to check is refused as on the page.
    over = run("check", t)
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
    none = h.new_task(p, "say hi", title="None", start=True)
    without = run("check", none, "--json")
    check(over[0] == 1 and "no worktree to check" in over[1] and without[0] == 1 and "no check command" in json.loads(without[1])["error"],
          "a finished task, and a project without a check, are refused in Workroom's words", json.dumps([over, without]))
