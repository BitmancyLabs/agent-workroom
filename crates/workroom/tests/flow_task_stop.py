"""The flow check's `task_stop` part, in a Workroom of its own: `flow.py WORKROOM --only task_stop` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, subprocess, threading
from flowlib import at_gate, check, GATE, new_repo, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# fits: crates/workroom/src/task_cli/stop.rs docs/task-command.md
# seconds: 15
def task_stop(base, others):
    """`workroom task stop`: it says what it stopped, from Workroom's own answer, and how to see the end of it. A check
    that runs with no turn is not stopped by it, and it names the command that does that."""
    # While this file is there, the files of a task with "slow start" in its title are not done being copied.
    held = base / "stop-held"
    h = Workroom(base / "h-task-stop", {"WORKROOM_TEST_SLOW_START": str(held), "WORKROOM_MACHINE_COMMAND_MEMORY": "0"}).start(); others.append(h)
    repo = new_repo(base / "repo-task-stop")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def run(*args):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=repo,
                           capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=90)
        return r.returncode, r.stdout, r.stderr

    # A turn that runs, whose agent has written a file.
    t = h.new_task(p, "writenow a.txt one\nsay here\nwaitfor go", title="Page", mode="accept-edits", start=True)
    h.wait(t, lambda v: "here" in says(v))
    code, out, err = run("stop", t)
    asked = "Asked the turn that runs to stop. What its agent changed until then is kept with the task.\n"
    check(code == 0 and out.startswith(f"{asked}Task {t} (Page): ") and out.endswith((f"workroom task wait {t}\n", f"workroom task show {t}\n")), "stop says that the turn was asked to stop", out + err)
    code, out, err = run("wait", t)
    kept = pathlib.Path(h.task(t)["task"]["worktree"]) / "a.txt"
    check(code == 1 and "stopped" in out and kept.exists(), "a wait then ends with 1, and what the agent wrote is there", out + err)
    code, out, err = run("stop", t)
    check((code, out, err) == (1, "", "workroom task stop: nothing is running for this task\n"), "with nothing to stop it ends with 1 and Workroom's refusal", out + err)

    # One whose agent only reads, and a workflow's command.
    flow = lambda id, *steps: h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo", step_yaml("todo", "To do", "backlog"), *steps)})
    end = step_yaml("end", "End", "done")
    flow("reads", step_yaml("go", "Reads", "active", access="read", on={"enter": ["start_agent"]}), end)
    r = h.new_task(p, "say here\nwaitfor go", title="Read", workflow="reads")
    h.move(r, "go")
    h.wait(r, lambda v: "here" in says(v))
    code, out, err = run("stop", r, "--json")
    said = json.loads(out or "{}")
    check(code == 0 and said.get("stopped") == ["turn_keeps_nothing"] and said["id"] == r and "standing" in said, "with --json the status names what was stopped", out + err)
    command = json.dumps(["bash", "-c", GATE])
    flow("runs", step_yaml("go", "Runs", "active", on={"enter": [f"run_command: {{ run: {command}, timeout: 300 }}"]}), end)
    c = h.new_task(p, "nothing", title="Command", workflow="runs")
    h.move(c, "go")
    at_gate(h, f"t{c}", "commands")
    code, out, err = run("stop", c, "--json")
    check(code == 0 and json.loads(out)["stopped"] == ["command"], "a workflow's command that runs is named", out + err)

    # A turn whose files are still being copied.
    s = h.new_task(p, "say never said", title="A slow start")
    held.write_text("")
    start = threading.Thread(target=lambda: h.call("POST", f"/api/tasks/{s}/start")); start.start()
    until(lambda: held.read_text() == "waits", "the task's files to be on their way", every=0.05)
    code, out, err = run("stop", s, "--json")
    held.unlink(); start.join()
    check(code == 0 and json.loads(out)["stopped"] == ["starting"] and run("wait", s)[0] == 1 and "never said" not in says(h.task(s)),
          "a turn that is starting is named, and its agent does not run", out + err)

    # A check alone is not what Stop stops.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE, "fix_rounds": 0})
    k = h.new_task(p, "writenow b.txt two", title="Checked", mode="accept-edits", start=True)
    cid = until(lambda: next((c["id"] for c in [h.task(k)["check"] or {}] if c.get("state") == "running"), None), "the check to begin")
    at_gate(h, f"c{cid}")
    code, out, err = run("stop", k)
    check(code == 1 and out == "" and err.startswith("workroom task stop: nothing is running for this task\n") and err.endswith(f"workroom task check {k} --stop\n")
          and h.task(k)["check"]["state"] == "running", "a check that runs alone goes on, and the refusal names what stops it", out + err)
    check(run("check", k, "--stop")[0] == 0 and until(lambda: h.task(k)["check"]["state"] != "running", "the check to end"), "and that stops it")
