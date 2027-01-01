"""The flow check's `task_times` part, in a Workroom of its own: `flow.py WORKROOM --only task_times` runs it alone.
What the parts share is in flowlib.py."""
import http.client, json, subprocess, time
from flowlib import at_gate, check, GATE, new_repo, open_gate, until, Workroom, WORKROOM


# fits: crates/workroom/src/engine/task_times.rs crates/workroom/src/engine/times_tools.rs crates/workroom/src/task_cli/said.rs
# seconds: 15
def task_times(base, others):
    """`workroom task times` and `GET /api/tasks/N/times`: a task that waits for an answer, works, is checked and is cut
    by a restart is told line by line, each moment in one of them, while it goes on and after it has ended."""
    h = Workroom(base / "h-task-times").start(); others.append(h)
    repo = new_repo(base / "repo-task-times")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE, "fix_rounds": 0})

    def run(*args):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=repo,
                           capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=90)
        return r.returncode, r.stdout + r.stderr

    def times(t):
        """The route's answer, held to its promise: the lines follow each other and add up."""
        v = h.ok("GET", f"/api/tasks/{t}/times")
        ends = [v["from"]] + [l["to"] for l in v["lines"]]
        s = v["sums"]
        check(all(l["from"] == a for l, a in zip(v["lines"], ends)) and ends[-1] == v["to"]
              and s["all_seconds"] == v["to"] - v["from"] == s["agents_seconds"] + s["checks_seconds"] + s["waited_seconds"],
              "the lines follow each other and add up to the whole", json.dumps(v))
        return v

    def past(ts):
        """Times are whole seconds: the next thing happens in a later one, so it has a line with a length."""
        until(lambda: time.time() >= ts + 1, "the next second")

    # Never started: one open line.
    t = h.new_task(p, "ask Which colour?|Red|Blue\nwritenow a.txt one\nwaitfor go\nwr run_check " + json.dumps({"command": GATE}), title="Page", mode="accept-edits")
    past(time.time())
    v = times(t)
    check([(l["what"], l.get("for"), l["open"]) for l in v["lines"]] == [("wait", "start", True)] and not v["ended"],
          "a task that never started waits for its start, until now", json.dumps(v))

    # It asks, and is answered a second later at the soonest.
    h.ok("POST", f"/api/tasks/{t}/start")
    ask = until(lambda: next(iter(h.ok("GET", f"/api/tasks/{t}/status")["waiting"]), None), "the question")
    past(time.time())
    v = times(t)
    check((v["lines"][-1]["for"], v["lines"][-1]["open"]) == ("answer", True), "a turn that asks waits for a person's answer", json.dumps(v))
    code, said = run("answer", t, "Blue", "--request", ask["request"])
    check(code == 0, "the question is answered", said)
    past(time.time())
    v = times(t)
    last = v["lines"][-1]
    said = run("times", t)[1]
    check((last["what"], last["state"], last["open"], last["cost_usd"]) == ("turn", "running", True, None) and "(until now)" in said,
          "a turn that runs is the last line, open, and its cost is not said to be 0", json.dumps(v))
    check(v["sums"]["cost_usd"] is None and "Cost in all:   not known" in said, "nor is the cost in all", said)

    # It waits for a check of its own, which the test holds: told by the command, though the call that asked is over.
    h.go(t)
    at_gate(h, f"a{t}")

    def waits():
        v = times(t)
        return (v["lines"][-1].get("longest_tool") or {}).get("tool") == "wait_for" and v
    last = until(waits, "a wait for its own check to be the longest tool")["lines"][-1]
    said = run("times", t)[1]
    check(last["longest_tool"]["asked"] == GATE and last["tools_not_back"] == 1 and "; 1 tool still runs" in said,
          "a wait for a check of its own is told by the check's command, and still runs", said)
    open_gate(h, f"a{t}")

    # The check after it, which the test holds, and its end.
    at_gate(h, "c*")
    past(time.time())
    v = times(t)
    check((v["lines"][-1]["what"], v["lines"][-1]["quick"], v["lines"][-1]["state"]) == ("check", False, "running"), "a check that runs is the last line", json.dumps(v))
    open_gate(h, "c*")
    check(run("wait", t)[0] == 0, "the check passes")
    past(time.time())
    v = times(t)
    turns = [l for l in v["lines"] if l["what"] == "turn"]
    checks = [l for l in v["lines"] if l["what"] == "check"]
    started = sum(e["kind"] == "tool" for e in h.task(t)["events"])  # it asks `wait_for` again where the check takes long
    check(len({l["turn"] for l in turns}) == 1 and [bool(l.get("goes_on")) for l in turns][-1] is False and turns[-1]["state"] == "done"
          and turns[-1]["agent"] == "Claude Code" and turns[-1]["cost_usd"] is not None and turns[-1]["tokens"] is not None
          and [c["state"] for c in checks] == ["passed"] and v["sums"]["cost_usd"] == turns[-1]["cost_usd"],
          "the turn is told with its agent, cost and tokens, and the check with how it ended", json.dumps(v))
    check(all(l["tools_seconds"] + l["without_tools_seconds"] == l["seconds"] for l in turns) and sum(l["tools_used"] for l in turns) == started >= 4
          and turns[-1]["tools_not_back"] == 0 and v["sums"]["tools_seconds"] == sum(l["tools_seconds"] for l in turns) < v["sums"]["agents_seconds"],
          "each line of the turn says how long its tools ran, without the wait for the person", json.dumps(v))
    check(v["lines"][-1]["what"] == "wait" and v["lines"][-1]["for"] is None,
          "what the record does not explain is not known", json.dumps(v))
    code, said = run("times", t)
    check(code == 0 and "waited for a person's answer" in said and "by Claude Code" in said and f"the project's check {checks[0]['check']}, passed" in said
          and "512 tokens new, 2.2 thousand from the cache, 300 written" in said and "while no agent worked, 0 s beside a turn" in said and "why is not known" in said and "Agents worked:" in said and "In all:" in said and "Cost in all:   $" in said, "the command says it in words", said)
    code, said = run("times", t, "--json")
    check(code == 0 and json.loads(said)["lines"][:-1] == v["lines"][:-1], "--json is the route's answer", said)

    page, since = t, v["lines"][-1]["from"]
    # A restart cuts a turn that goes on after it: two turns with the restart between them.
    t = h.new_task(p, "sleepfirst 600\nsay slept", title="Cut", start=True)
    until(lambda: h.entries("prompt.send", task=t), "the turn to begin")
    past(time.time())
    before = h.ok("GET", "/api/restart")["run"]
    h.restart_now({"now": True})

    def up():
        try:
            return h.call("GET", "/api/restart")[1]["run"] != before and not h.cut_work()
        except (OSError, http.client.HTTPException):
            return False

    until(up, "Workroom to be back")
    check(run("wait", t)[0] == 0, "the cut turn goes on and ends")
    v = times(t)
    told = [(l["what"], l.get("state") or l.get("for")) for l in v["lines"]]
    first = told.index(("turn", "interrupted"))
    then = told.index(("turn", "done"))
    check(v["lines"][first]["tools_used"] == 0 and "    started no tool\n" in run("times", t)[1], "a turn that started no tool says so", run("times", t)[1])
    # In whole seconds a quick restart may have no length, and then no line: nothing else stands there.
    check(first < then and set(told[first + 1:then]) <= {("wait", "restart")}, "a turn that a restart cut and that went on is two, with the restart between", json.dumps(v))

    # The other task only waited meanwhile: its wait is one line still, from before the restart until now.
    v = times(page)
    last = v["lines"][-1]
    check((last["what"], last["for"], last["from"]) == ("wait", None, since) and last["to"] > h.entries("workroom.restart")[-1]["ts"]
          and "restart" not in [w["for"] for w in v["sums"]["waited_for"]],
          "a wait that a restart only interrupted is one line, and none of it is the restart's", json.dumps(v))

    # Ended, its lines stop: what comes after is no part of it.
    h.ok("POST", f"/api/tasks/{t}/discard")
    v = times(t)
    past(time.time())
    check(v["ended"] and not any(l["open"] for l in v["lines"]) and times(t) == v and "until it ended" in run("times", t)[1],
          "a discarded task is told until it ended, and nothing of it is open", json.dumps(v))
    check(run("times", 9999)[0] == 1 and h.call("GET", "/api/tasks/9999/times")[0] == 404, "a task that is not there is refused")
