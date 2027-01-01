"""The flow check's `task_command` part, in a Workroom of its own: `flow.py WORKROOM --only task_command` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, subprocess, time, urllib.error, urllib.request
from flowlib import check, git, new_repo, step_yaml, workflow_yaml, Workroom, WORKROOM

DOCS = pathlib.Path(__file__).resolve().parents[3] / "docs"


# fits: docs/task-command.md docs/examples/run-task.sh
# seconds: 25
def task_command(base, others):
    """`workroom task`, as a script calls it: start a task, wait for it, answer what it asks, send it a message, bring
    in newer work, finish it. A wait ends when the task is at rest and says how by its exit code: not between a turn
    and its check, and not because Workroom started again meanwhile. With --json every answer and every refusal is JSON.
    A change sent to the API without its type is told what to send, and the answer to making a task says what runs it."""
    repo = new_repo(base / "repo-command")
    (repo / "check.sh").write_text("sleep 2\n! grep -q bug calc.txt 2>/dev/null\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "check")
    cfg = base / "command-settings" / "config.toml"
    cfg.parent.mkdir()
    h = Workroom(base / "h-command", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})
    port = h.url.rsplit(":", 1)[1]
    env = {**h.env, "WORKROOM_PORT": port, "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}

    def begin(*args, cwd=repo, **more):
        return subprocess.Popen([WORKROOM, "task", *map(str, args)], env=env, cwd=cwd, text=True,
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **more)

    def run(*args, cwd=repo, text=None):
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=cwd, text=True, capture_output=True,
                           input=text or "", timeout=120)
        return r.returncode, r.stdout, r.stderr

    def js(*args, **more):
        code, out, err = run(*args, "--json", **more)
        return code, json.loads(out or err)

    # The API's two: what runs a task made for the project's own agent, and a change with no body and no type.
    made = h.ok("POST", "/api/tasks", {"project_id": project["id"], "title": "By hand", "prompt": "say hi", "kind": "claude"})
    check((made["runs_as"], made["runs_as_name"]) == ("claude", "Claude Code"), "the answer to making a task says what runs it",
          json.dumps({k: made.get(k) for k in ("kind", "runs_as", "runs_as_name")}))
    bare = urllib.request.Request(f"{h.url}/api/tasks/{made['id']}/start", method="POST")
    try:
        with urllib.request.urlopen(bare, timeout=30) as r:
            refused, why = r.status, ""
    except urllib.error.HTTPError as e:
        refused, why = e.code, json.loads(e.read())["error"]
    check(refused == 415 and "-H 'content-type: application/json' -d '{}'" in why and run("wait", made["id"])[0] == 3,
          "a start with no body and no type is refused, and told what to send", f"{refused} {why}")
    # What it says to send is what works.
    bare.data = b"{}"
    bare.add_header("content-type", "application/json")
    with urllib.request.urlopen(bare, timeout=30) as r:
        started = r.status
    code, out, _ = run("wait", made["id"])
    check(started == 200 and code == 0 and "its answer is ready to read" in out and "finish" not in out, "a start sent as it says is carried out", out)

    # A request to allow: the wait ends with 3 and says what would run and how to answer it.
    code, one = js("start", "writenow a.txt one\nbash echo ran > ran.txt\nsay all done", "--agent", "Claude Code", "--model", "opus")
    t = one["id"]
    check(code == 0 and one["project_id"] == project["id"] and one["title"].startswith("writenow a.txt") and one["model"] == "opus"
          and one["runs_as"] == "claude" and one["page"] == f"{h.url}/#task-{t}",
          "a task starts in the project of the folder the command runs in, with the agent and model named", json.dumps(one)[:500])
    code, out, _ = run("wait", t)
    check(code == 3 and "It wants to use Bash:\n  echo ran > ran.txt" in out and re.search(rf"workroom task answer {t} --request \d+ --allow", out),
          "a wait on a task that asks ends with 3 and says what it asks", out)
    check(run("answer", t, "yes")[0] == 2 and run("finish", t)[0] == 1 and js("show", t)[1]["standing"] == "asks",
          "a permission is not answered with words, and a task that asks is not finished")
    ask = js("show", t)[1]["waiting"][0]["request"]
    code, _ = js("answer", t, "--allow", "--request", ask)
    again = js("answer", t, "--allow", "--request", ask)
    check(code == 0 and again[0] == 1 and "error" in again[1], "an answer goes to the request it names, once", str(again))
    code, out, _ = run("wait", t)
    code2, out2, _ = run("show", t)
    check(code == 0 and code2 == 0 and "Its last reply:" in out2 and "all done" in out2 and "Agent:   Claude Code, model opus" in out2,
          "a wait on work that is done ends with 0, and show has the last reply", out + out2)
    head = h.ok("GET", f"/api/tasks/{t}/diff")["head"]
    check(f"\n  Commit:  --head {head}\n" in out2 and "Commit:" not in run("show", made["id"])[1],
          "show has the commit for --head where a task has work, and none where it changed nothing", out2)
    saved = run("finish", t, "--save-draft", base / "draft.md")
    check(saved[0] == 1 and "no draft" in saved[2] and not (base / "draft.md").exists() and js("show", t)[1]["standing"] == "ready",
          "where no pull request is opened there is no draft to save, and the task is not finished", str(saved))
    code, done = js("finish", t, "--head", head)
    check(code == 0 and done["standing"] == "finished" and done["merge_commit"] and (repo / "a.txt").exists() and (repo / "ran.txt").exists(),
          "finish merges it", json.dumps(done)[:400])

    # A question, a refusal with a reason, a message, and the text from standard input and from a file.
    code, q = js("start", "-", "--title", "Asks", "--project", project["name"], cwd=base, text="ask Which colour?|Red|Blue\nsay thanks\n")
    code, out, _ = run("wait", q["id"])
    check(code == 3 and "Which colour?" in out and "- Red" in out and "- Blue" in out, "a question is told with its options", out)
    wrong, given = run("answer", q["id"], "--allow"), run("answer", q["id"], "Blue")
    check(wrong[0] == 2 and given[0] == 0 and run("wait", q["id"])[0] == 0, "a question is answered in words")
    check(given[1].startswith(f"Task {q['id']} has your answer:\n  Which colour?\n    Blue\n"), "an answer says which question it was given to", given[1])
    stored = [e["detail"]["answers"] for e in h.entries("permission.answer", task=q["id"])]
    check(stored == [{"Which colour?": "Blue"}], "the answer is in the record as the person's", str(stored))
    (base / "more.txt").write_text("bash echo no > no.txt\n")
    code, _ = js("send", q["id"], "--file", base / "more.txt")
    asks, no = run("wait", q["id"])[0], run("answer", q["id"], "--deny", "--message", "not that")
    check(code == 0 and asks == 3 and no[0] == 0 and run("wait", q["id"])[0] == 0, "a message starts its next turn, and what it asks can be refused")
    check(no[1].startswith(f"Refused for task {q['id']}, Bash:\n  echo no > no.txt\n"), "a refusal says what it refused", no[1])
    js("send", q["id"], "waitfor go"); h.wait(q["id"], lambda v: v["task"]["state"] == "working")
    code, out, _ = run("send", q["id"], "say and this")
    h.go(q["id"])
    check(code == 0 and out == f"Task {q['id']} has your message: its agent reads it in this turn, or when the turn is over. "
          "If the turn fails or is stopped, or the project is paused, it waits with the task until a turn takes it.\n" and run("wait", q["id"])[0] == 0,
          "a message sent while a turn runs is said to be read in it or after it, and what holds it", out)
    long = 'It is "blue",\nand not \'red\'.\n'
    (base / "answer.txt").write_text(long)
    for way, text in ((("--file", base / "answer.txt"), None), (("-",), long)):
        js("send", q["id"], "ask Which colour now?|Red|Blue")
        asks, both = run("wait", q["id"])[0], run("answer", q["id"], "Blue", *way, text=text)
        still, given = js("show", q["id"])[1]["standing"], run("answer", q["id"], *way, text=text)
        stored = h.entries("permission.answer", task=q["id"])[-1]["detail"].get("answers")
        check(asks == 3 and both[0] == 2 and still == "asks" and given[0] == 0 and stored == {"Which colour now?": long} and run("wait", q["id"])[0] == 0,
              "a long answer is given from a file or from standard input, and with a word beside it nothing is sent", str((both, still, given, stored)))

    # Called wrongly, or for what is not there: 2 or 1, words or JSON, and nothing is made.
    before = len(h.ok("GET", "/api/tasks?all=1")["tasks"])
    wrong = [run("start")[0], run("start", "two", "words")[0], run("show", "x")[0], run("nothing")[0], run("wait", t, "--timeout", "soon")[0]]
    code, said = js("start", "say x", "--agent", "nobody")
    gone = js("show", 9999)
    lost = subprocess.run([WORKROOM, "task", "list", "--port", "1"], env=env, capture_output=True, text=True)
    check(wrong == [2] * 5 and code == 1 and "claude" in said["error"] and gone == (1, {"error": "there is no task 9999"})
          and lost.returncode == 1 and "workroom start" in lost.stderr and len(h.ok("GET", "/api/tasks?all=1")["tasks"]) == before,
          "a wrong call ends with 2, a refusal with 1 and its reason, and neither makes a task", str([wrong, said, gone, lost.stderr]))

    # The list: open tasks, all tasks, and quick chats in neither.
    h.ok("POST", "/api/chats", {"prompt": "say hi"})
    opened, everything = js("list")[1], js("list", "--all", "--project", project["name"])[1]
    check([x["id"] for x in opened] == [q["id"], made["id"]] and [x["id"] for x in everything] == [q["id"], t, made["id"]]
          and "finished" in run("list", "--all")[1], "list shows the open tasks, and with --all the finished ones", json.dumps(opened)[:400])

    # Newer work on the base branch.
    (repo / "newer.txt").write_text("newer\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer")
    code, out, err = run("update", q["id"])
    worktree = pathlib.Path(h.task(q["id"])["task"]["worktree"])
    check(code == 0 and "Merged main into the task's branch" in out and (worktree / "newer.txt").exists(), "update brings newer work in", out + err)

    # A turn's end is not the end: the check runs after it, and a failed one is what the wait tells.
    h.ok("POST", f"/api/projects/{project['id']}/check-command", {"command": "sh check.sh", "fix_rounds": 0})
    good = js("start", "writenow calc.txt fine", "--title", "Good")[1]["id"]
    bad = js("start", "writenow calc.txt bug", "--title", "Bad")[1]["id"]
    waits = [begin("wait", good, "--json"), begin("wait", bad, "--json")]
    ends = [(json.loads(w.communicate(timeout=90)[0]), w.returncode) for w in waits]
    check([(v["standing"], v["check"]["state"], v["check"]["current"], c) for v, c in ends]
          == [("ready", "passed", True, 0), ("check_failed", "failed", True, 1)],
          "a wait goes on until the check has ended, and a failed check ends it with 1", json.dumps([(v["standing"], v["check"], c) for v, c in ends])[:600])
    code, _, err = run("finish", bad)
    anyway = js("finish", bad, "--anyway")
    check(code == 1 and "its check did not pass" in err and anyway[0] == 0 and anyway[1]["standing"] == "finished",
          "work whose check failed is finished only when the caller says so", err + json.dumps(anyway)[:300])
    h.ok("POST", f"/api/projects/{project['id']}/check-command", {"command": ""})

    # A failed turn, and a wait whose time is up.
    code, f = js("start", "fail")
    code, out, _ = run("wait", f["id"])
    shown = js("show", f["id"])[1]
    check(code == 1 and shown["standing"] == "failed" and shown["move"]["who"] == "maker" and not shown["needs_you"] and "code 3" in shown["errors"][-1]["text"],
          "a failed turn ends a wait with 1, and show has the error", out + json.dumps(shown["errors"]))
    slow = js("start", "sleepfirst 60\nsay slept")[1]["id"]
    began = time.time()
    code, still = js("wait", slow, "--timeout", 1)
    check(code == 4 and still["standing"] == "working" and time.time() - began < 50, "a wait whose time is up ends with 4", str(still["standing"]))

    # Workroom starts again while the wait is on: the cut turn goes on, and so does the wait.
    waiting = begin("wait", slow, "--json")
    time.sleep(1)
    run_before = h.ok("GET", "/api/restart")["run"]
    h.restart_now({"now": True})
    out, err = waiting.communicate(timeout=90)
    check(waiting.returncode == 0 and "slept" in json.loads(out)["last_reply"]["text"]
          and h.ok("GET", "/api/restart")["run"] != run_before, "a wait outlives a restart of Workroom", out[:300] + err)

    # A workflow whose first step starts its agent itself: the command does not start it a second time.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("own", "work", step_yaml("work", "Work", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: end"]}),
                                                                          step_yaml("end", "End", "done"))})
    h.ok("POST", f"/api/projects/{project['id']}/settings", {"key": "workflow", "value": "own"})
    code, own = js("start", "writenow own.txt x")
    code2, end = js("wait", own["id"])
    check(code == 0 and code2 == 0 and end["standing"] == "ready" and len(h.task(own["id"])["turns"]) == 1,
          "a task on a workflow that starts its agent is started once, and waited for to its end", json.dumps([own, end])[:600])

    # The example of the documentation, as it stands there.
    script = DOCS / "examples" / "run-task.sh"
    check(script.read_text().strip() in (DOCS / "task-command.md").read_text(), "docs/task-command.md shows the example as its file is")
    r = subprocess.run(["sh", str(script), project["name"], "writenow example.txt x"], env=env, cwd=base, capture_output=True, text=True, timeout=90)
    asks = subprocess.run(["sh", str(script), project["name"], "bash true"], env=env, cwd=base, capture_output=True, text=True, timeout=90)
    check(r.returncode == 0 and (repo / "example.txt").exists() and asks.returncode == 3 and "needs you" in asks.stderr,
          "the example starts a task, waits and finishes it, and says when it needs an answer", r.stdout + r.stderr + asks.stderr)
