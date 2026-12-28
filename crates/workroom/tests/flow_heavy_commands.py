"""The flow check's `heavy_commands` part, in a Workroom of its own: `flow.py WORKROOM --only heavy_commands` runs it alone.
What the parts share is in flowlib.py."""
import http.client, json, pathlib, subprocess, threading, time
from types import SimpleNamespace
import own_words_samples as samples
from flowlib import check, git, idle, new_repo, record_of, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM

GB = 1024 * 1024  # in the kB of /proc/meminfo


def bench(base, others, name, held="600000"):
    """A Workroom whose limits and free memory a part sets, with a project and two workflows that each run a command,
    and what a part needs to fill the machine's one place and to look at what waits for it."""
    cfg, memory = base / f"{name}-settings" / "config.toml", base / f"{name}-meminfo"
    cfg.parent.mkdir(parents=True)
    free = lambda gb: memory.write_text(f"MemTotal: {64 * GB} kB\nMemAvailable: {gb * GB} kB\n")
    free(60)
    cfg.write_text("")
    # Ten minutes instead of 3 seconds for a call of run_check to come back with its result: an answer that comes here
    # before the run is over came because the run waits for room, however slow this machine is.
    h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MEMINFO_FILE": str(memory), "WORKROOM_TEST_HELD_MS": held}).start()
    others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"]
    for flow, run in (("long", ["sleep", "300"]), ("short", ["echo", "worked"])):
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            flow, "one", step_yaml("one", "One", "active", on={"enter": [f"run_command: {{ run: {json.dumps(run)}, timeout: 400 }}"]}, outcomes={"ok": "end", "failed": "end"}),
            step_yaml("end", "End", "done"))})
    waits = lambda t: h.task(t)["task"]["command_waits"]
    stop = lambda t: h.ok("POST", f"/api/tasks/{t}/stop")
    state = lambda t: (h.task(t)["check"] or {}).get("state")
    started = lambda t: [e for e in h.task(t)["events"] if e["kind"] == "workflow" and e["data"].get("result") == "running"]
    tries = lambda t: [e["data"]["check_try"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_try")]

    def let_go(t):
        """Stop the command that has the place, once what waits for it has waited 2 seconds; gives a function that says
        how many milliseconds have passed since. A command that says it took longer has counted its wait."""
        time.sleep(2)
        since = time.time()
        stop(t)
        return lambda: (time.time() - since) * 1000

    def occupy():
        """A workflow's command that has a place on the machine until it is stopped."""
        t = h.new_task(p, "nothing", title="Long", workflow="long")
        until(lambda: started(t), "the long command to run")
        return t

    def written(title, prompt="writenow a.txt a\nsay wrote"):
        """A task whose turn commits work, so that the project's check follows it."""
        return h.new_task(p, prompt, title=title, mode="accept-edits", start=True)

    return SimpleNamespace(**locals())


# seconds: 25
def heavy_commands(base, others):
    """Heavy commands wait for each other, not the agents: a project's check, its setup, an agent's run_check and a
    workflow's command start one after another where the machine has room for no more, oldest first, and say so. A setup
    that took little the last time waits for little. A wait
    uses none of a command's time. A stop, the end of a turn and Discard leave nothing waiting."""
    w = bench(base, others, "hc")
    h, p, cfg, free, waits, stop, state, started, tries, let_go, occupy, written = (
        w.h, w.p, w.cfg, w.free, w.waits, w.stop, w.state, w.started, w.tries, w.let_go, w.occupy, w.written)

    # Nothing set, and much memory free: commands go side by side at once.
    long = occupy()
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked"})
    t = written("Beside")
    until(lambda: state(t) == "passed", "the check beside a long command")
    check(h.task(long)["workflow"]["busy"] and not waits(t) and not waits(long),
          "with nothing set and memory free, a small command does not wait for a long one")

    # Nothing set, and little free: the machine's own memory says how much must be (8 GB of its 64).
    free(5)
    t = written("Little memory")
    until(lambda: waits(t), "the check to wait")
    w = waits(t)
    check(w["words"] == "The project's check waits for room: it is next" and state(t) == "running"
          and w["why"] == "another heavy command is running, and 8 GB of memory must be free for one more: 5 GB is free now",
          "with little memory free the next waits, and says which command waits and what for", json.dumps(w))
    check({x["id"]: x["command_waits"] for x in h.ok("GET", "/api/state")["tasks"]}[t] is not None, "the lists are told too")
    free(40)
    until(lambda: state(t) == "passed", "the check to start by itself")
    check(not waits(t) and started(long) and h.task(long)["workflow"]["busy"], "it starts by itself when memory comes free, beside the one that goes on")

    # A setup is the same command each time. One nobody has seen waits as any other; once it was seen to take little it
    # goes with little free, past a check that waits for memory, and still not with less than is to stay free.
    h.ok("POST", f"/api/projects/{p}/setup", {"command": "echo set up"})
    begin = lambda title: h.new_task(p, "say begun", title=title, start=True)
    is_set_up = lambda t: record_of(h, t, "task.setup")
    free(5)
    t = begin("First setup")
    until(lambda: waits(t), "a setup nobody has seen to wait")
    first = waits(t)["why"]
    free(40)
    until(lambda: is_set_up(t), "the first setup to run")
    h.wait(t, idle)
    # One that really holds much is seen to, and waits as an unknown one the next time.
    much = "python3 -c 'import time; x = bytearray(1500 << 20); time.sleep(3)'"
    h.ok("POST", f"/api/projects/{p}/setup", {"command": much})
    t = begin("Much memory")
    until(lambda: is_set_up(t), "the setup that takes much to run", 60)
    h.wait(t, idle)
    free(5)
    t = begin("Much memory again")
    until(lambda: waits(t), "the setup that took much to wait")
    again = waits(t)["why"]
    stop(t)
    h.wait(t, idle)
    check("8 GB of memory must be free for one more" in again and not is_set_up(t), "a setup that held much memory the last time waits as a big command does", again)
    free(40)
    h.ok("POST", f"/api/projects/{p}/setup", {"command": "echo set up"})
    t = begin("Little again")
    until(lambda: is_set_up(t), "the small setup to run")
    h.wait(t, idle)
    big = written("Big")
    until(lambda: state(big) == "passed", "the check beside the long command")
    free(5)
    h.ok("POST", f"/api/tasks/{big}/check")
    until(lambda: waits(big), "the next check to wait")
    t = begin("Next setup")
    until(lambda: is_set_up(t), "the next setup to go past the check")
    check("8 GB of memory must be free for one more" in first and waits(big), "a setup that took little the last time does not wait for as much as a big command", json.dumps([first, waits(big)]))
    h.wait(t, idle)
    free(4)
    t = begin("Too little")
    until(lambda: waits(t), "the setup to wait")
    w = waits(t)
    check(w["why"] == "another heavy command is running, and 4.2 GB of memory must be free for this one, which takes little: 4 GB is free now"
          and w["words"] == "The project's setup waits for room: it is next", "with less free than is to stay free beside it, it waits and says so", json.dumps(w))
    # A person's own number holds for it as for any other.
    cfg.write_text('[machine]\ncommand_memory = "6"\n')
    free(5)
    until(lambda: "6 GB of memory must be free for one more" in (waits(t) or {}).get("why", ""), "the person's number to hold")
    check(not is_set_up(t), "the memory a person set holds for a small command too", json.dumps(waits(t)))
    free(40)
    until(lambda: is_set_up(t) and not waits(big), "all of them to go")
    h.wait(t, idle)
    h.ok("POST", f"/api/projects/{p}/setup", {"command": ""})

    # One at once from here on.
    cfg.write_text('[machine]\ncommands = "1"\n')

    # A setup known to be small takes no place of the big ones.
    h.ok("POST", f"/api/projects/{p}/setup", {"command": "echo set up"})
    t = begin("Small beside one")
    until(lambda: is_set_up(t), "the small setup to run beside the one big command")
    check(h.task(long)["workflow"]["busy"], "a setup that took little the last time does not count among the commands that go at once")
    h.wait(t, idle)

    # Another one waits, and a stop ends the wait: it was not run, and the next turn runs it.
    h.ok("POST", f"/api/projects/{p}/setup", {"command": "echo set up anew"})
    t = h.new_task(p, "say begun", title="Set up", start=True)
    until(lambda: waits(t), "the setup to wait")
    w = waits(t)
    stop(t)
    h.wait(t, idle)
    check(w["words"] == "The project's setup waits for room: it is next" and w["why"] == "this machine runs 1 heavy command at once"
          and not waits(t) and not record_of(h, t, "task.setup"), "a stop ends a setup's wait, and it is not run", json.dumps(w))
    h.ok("POST", f"/api/projects/{p}/setup", {"command": ""})

    # One that surely only reads needs no place, so it does not wait.
    looks = h.new_task(p, 'wr run_check {"command": "ls; df -h ."}', title="Looks", start=True)
    v = h.wait(looks, idle)
    check(tries(looks) == ["running", "passed"] and "passed" in says(v)[-1], "a command that only reads runs at once while another has the only place", json.dumps([tries(looks), says(v)[-1]]))

    # The agent's own: the call is answered at once, other work goes on, and a turn that ends takes the run with it.
    steps = [[["run_check", {"command": "test -e x || true"}], ["memory_write", {"name": "n.md", "text": "Kept meanwhile."}]],
             [["wait_for", {"run": 1, "seconds": 2}]]]
    t = h.new_task(p, "\n".join("wrs " + json.dumps(s) for s in steps), title="Asks", start=True)
    v = h.wait(t, idle)
    asked, later = [json.loads(x.removeprefix("step: ")) for x in says(v) if x.startswith("step: ")][:2]
    said = "Run 1 waits for room on this machine: this machine runs 1 heavy command at once."
    check(said in asked[0]["text"] and not asked[1]["error"] and said in later[0]["text"],
          "an agent whose check waits is told so at once, and goes on with other work", json.dumps([asked, later])[:900])
    until(lambda: not waits(t), "the dropped run to leave the line")
    check(tries(t) == ["room", "dropped"] and not record_of(h, t, "check.tried"), "a check that still waits when the turn ends is not run", str(tries(t)))

    # The project's quick check waits like any other run, and is never said as a check. A stop ends its wait; one that
    # gets its place runs, takes no second one (it would wait for itself), and its wait is not its time.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked", "quick": "echo looked"})
    quick = lambda t: [e["data"]["check_quick"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_quick")]
    asks = 'wrs [["run_check", {"quick": true}]]\nwrs [["wait_for", {"run": %d, "seconds": 18}]]'
    t = h.new_task(p, asks % 1, title="Quick", start=True)
    until(lambda: waits(t), "the quick check to wait")
    w = waits(t)
    until(lambda: any(said in x for x in says(h.task(t))), "the agent to be told that it waits")
    stop(t)
    h.wait(t, idle)
    until(lambda: not waits(t), "the stopped quick check to leave the line")
    check(w["words"] == "The agent's quick check waits for room: it is next" and quick(t) == ["room", "dropped"] and not tries(t)
          and not record_of(h, t, "check.quick"), "a quick check waits for room and says so, and a stop ends its wait", json.dumps([w, quick(t), tries(t)]))
    # A check of the agent's own that waits for room is ended by a stop as well.
    own = h.new_task(p, 'wrs [["run_check", {"command": "test -e x || true"}]]\nwrs [["wait_for", {"run": 1, "seconds": 18}]]', title="Own", start=True)
    until(lambda: any(said in x for x in says(h.task(own))), "the agent to be told that its check waits")
    stop(own)
    h.wait(own, idle)
    until(lambda: not waits(own), "the stopped check to leave the line")
    check(tries(own) == ["room", "dropped"] and not record_of(h, own, "check.tried"), "a stop ends the wait of an agent's own check, and it is not run", str(tries(own)))
    h.prompt(t, asks % 2)
    until(lambda: waits(t), "the second quick check to wait")
    since = let_go(long)
    until(lambda: record_of(h, t, "check.quick"), "the quick check to have run", 60, 0.05)
    at_most = since()
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2, secs=60)
    ran = record_of(h, t, "check.quick")
    check(quick(t)[2:] == ["room", "running", "nothing"] and len(ran) == 1 and ran[0]["duration_ms"] <= at_most and "found nothing" in says(v)[-1] and not waits(t),
          "it runs by itself when there is room, and its wait is not its time", json.dumps([quick(t), ran, says(v)[-1]])[:900])
    long = occupy()

    # Oldest first. One stopped and one whose task is discarded leave the line; those behind them move up.
    a = written("A")
    until(lambda: waits(a), "A's check to wait")
    b = h.new_task(p, "nothing", title="B", workflow="short")
    until(lambda: waits(b), "B's command to wait")
    c = written("C", "writenow c.txt c\nsay wrote")  # a file of its own: it is finished below, and the later tasks write a.txt
    until(lambda: waits(c), "C's check to wait")
    d = written("D")
    until(lambda: waits(d), "D's check to wait")
    ahead = [waits(x)["ahead"] for x in (a, b, c, d)]
    words = waits(b)["words"]
    stop(b)
    h.ok("POST", f"/api/tasks/{a}/discard")
    until(lambda: (waits(c) or {}).get("ahead") == 0 and (waits(d) or {}).get("ahead") == 1, "those behind to move up")
    check(ahead == [0, 1, 2, 3] and words == "The workflow's command waits for room: 1 ahead of it" and not waits(a) and not waits(b) and not started(b),
          "they wait in their order; a stop and Discard each take one out, and it is not run", json.dumps([ahead, words]))
    until(lambda: record_of(h, a, "check.run"), "the discarded task's check to be over")
    check(record_of(h, a, "check.run")[0]["state"] == "error" and "waited for room" in record_of(h, a, "check.run")[0]["why"], "the discarded task's check says why it was not run")
    since, at_most = let_go(long), {}
    for x in (c, d):
        until(lambda: state(x) == "passed", "both checks to run", 40, 0.05)
        at_most[x] = since()
    until(lambda: all(record_of(h, x, "check.run") for x in (c, d)), "both checks to stand in the record")
    runs = [e["task"] if "task" in e else e["subject"] for e in h.entries("check.run")][-2:]
    check(all(record_of(h, x, "check.run")[0]["duration_ms"] <= at_most[x] for x in (c, d)) and str(c) in str(runs[0]) and str(d) in str(runs[1]),
          "a stop gives the place back, the next go in their order, and the wait is not counted as their time", str(runs))

    # A task that was finished before its check was asked for (its work folder stays for a file that is not committed):
    # the check waits like any other, and runs.
    (pathlib.Path(h.task(c)["task"]["worktree"]) / "by-hand.txt").write_text("mine\n")
    status, said = h.finish(c)
    long = occupy()
    h.ok("POST", f"/api/tasks/{c}/check")
    until(lambda: waits(c), "the finished task's check to wait")
    stop(long)
    until(lambda: len(record_of(h, c, "check.run")) == 2, "the finished task's check to run")
    ran = record_of(h, c, "check.run")[-1]
    check(status == 200 and h.task(c)["task"]["state"] == "merged" and ran["state"] == "passed" and not waits(c),
          "a check asked for on a finished task waits and then runs", json.dumps([said, ran])[:600])

    # A line that moved is told to every page, and kept in no task's events.
    check(not [e for x in (c, d, t) for e in h.task(x)["events"] if e["data"].get("line")], "that the line moved is not among a task's events")


# Put before rules: reading them takes more memory than the reader of a quick check in a person's own words is held to,
# but not while the agent's letter says that it is short. It takes it after the agent was told that its run goes on.
HUNGRY = """import pathlib, time
letter = pathlib.Path("l1.md")
if not letter.exists() or "short" not in letter.read_text():
    time.sleep(2)
    held = b"x" * (900 << 20)
    time.sleep(2)
"""


# fits: crates/workroom/src/engine/own_words.rs crates/workroom/src/engine/own_words/first.rs crates/workroom/src/engine/command_memory.rs crates/workroom/src/engine/quick_check.rs
# seconds: 45
def heavy_commands_look(base, others):
    """A quick check in a person's own words is read by a program of Workroom's own that needs little. From its first run
    on it waits behind no big command, however little memory is free; and one that takes more after all is ended and made
    again as a big command, which nobody is told of as a fault."""
    w = bench(base, others, "hl", held="1000")
    h, p, free, waits, stop, state, occupy, written = w.h, w.p, w.free, w.waits, w.stop, w.state, w.occupy, w.written
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked"})
    occupy()
    free(4)
    theirs = written("Its check")
    until(lambda: waits(theirs), "the project's own check to wait")
    much = "8 GB of memory must be free for one more"
    still = lambda: much in (waits(theirs) or {}).get("why", "") and state(theirs) == "running"
    own = lambda pid: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == pid)["own_words"])
    faults = lambda t: [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and (e["data"].get("error") or e["data"].get("warn"))]

    def button(name, rules):
        samples.lay_out(base / name, {**samples.TEXTS, **samples.turns([samples.put(rules)])})
        pid = h.ok("POST", "/api/projects", {"path": str(base / name), "keep_history": True})["id"]
        return pid, h.ok("POST", f"/api/projects/{pid}/own-words", {"text": "\n".join(samples.TEXT_SENTENCES)})["task"]

    def in_use(pid, making, shown):
        h.wait(making, idle)
        h.ok("POST", f"/api/projects/{pid}/own-words/yes", {"tree": shown["tree"]})
        h.finish(making)
        until(lambda: own(pid)["used"], "the check to be in use")

    def asks(pid, letter="The cheapest tin."):
        """A task whose agent asks for the quick check on a letter with a word that is never wanted."""
        return h.new_task(pid, f'writenow l1.md {letter}\nwr run_check {{"quick": true}}', title="Work", mode="accept-edits", start=True)

    quick = lambda t: [e["data"]["check_quick"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("check_quick")]

    clock = time.time()
    pid, making = button("Brand", samples.TEXT_RULES)
    shown = until(lambda: own(pid)["shown"], "the card, with little memory free")
    print(f"note    from the button to the card beside a big command, with little memory free: {time.time() - clock:.1f} s", flush=True)
    looked = record_of(h, making, "check.described")
    check(shown["state"] == "ready" and looked and looked[0]["ok"] and still(),
          "the look at the files and the trial start with little memory free, and a project's own check waits on", json.dumps([shown["state"], shown["why"], looked, waits(theirs)])[:800])
    in_use(pid, making, shown)
    t = asks(pid)
    ran = until(lambda: record_of(h, t, "check.quick"), "the quick check with little memory free")
    check(ran[0]["state"] == "found" and still(), "and so does each later run that an agent asks for", json.dumps([ran, waits(theirs)]))

    # One that takes more than it is held to.
    pid, making = button("Hungry", HUNGRY + samples.TEXT_RULES)
    # Its wait as a big command: a look can also find it in the line for a moment before it starts as a small one.
    as_big = lambda wait: wait if wait and much in wait["why"] else None
    wait = until(lambda: as_big(waits(making)), "the trial that went past what it is held to")
    check(wait["words"].startswith("The trial of the quick check waits for room") and much in wait["why"] and own(pid)["shown"] is None,
          "one that takes more memory than it is held to waits as a big command, and its card says so", json.dumps(wait))
    free(40)
    shown = until(lambda: own(pid)["shown"], "the trial as a big command")
    check(shown["state"] == "ready" and not faults(making), "it ends well then, and nobody reads of a fault", json.dumps([shown["state"], shown["why"], faults(making)]))
    in_use(pid, making, shown)
    until(lambda: not waits(theirs), "the project's own check to go")
    free(4)
    stopped = asks(pid)
    until(lambda: "room" in quick(stopped) and waits(stopped), "the agent's quick check that went past it")
    stop(stopped)
    h.wait(stopped, idle)

    # One run that needed much makes the next one wait, and no more than that one.
    t = asks(pid, "The cheapest tin, short.")
    until(lambda: waits(t), "the next one, as a big command")
    free(40)
    until(lambda: record_of(h, t, "check.quick"), "it to run")
    h.wait(t, idle)
    # Looked at only now: a second word of its end would have come after the stop was answered.
    check(quick(stopped) == ["running", "room", "dropped"] and not waits(stopped) and not record_of(h, stopped, "check.quick"),
          "a stop ends one that waits to begin again, and says so once", json.dumps([quick(stopped), waits(stopped)]))
    free(4)
    t = asks(pid)
    wait = until(lambda: "room" in quick(t) and waits(t), "one that was small again and went past it")
    told = lambda: json.dumps(h.task(t)["events"])
    anew = "It will read your work copy as it is when it begins"
    until(lambda: anew in told(), "its agent to be told that it waits")
    goes_on = "nothing you do now changes it" in told()
    free(40)
    ran = until(lambda: record_of(h, t, "check.quick"), "that quick check as a big command")
    v = h.wait(t, idle)
    check(goes_on and wait["words"].startswith("The agent's quick check waits for room") and "it began again when this machine had room" in says(v)[-1],
          "an agent whose quick check has to begin again is told that it will read its work then", json.dumps([goes_on, wait, says(v)[-1]])[:900])
    check([r["state"] for r in ran] == ["found"] and quick(t) == ["running", "room", "running", "found"], "and hears one result", json.dumps([ran, quick(t)])[:800])


# fits: crates/workroom/src/engine/check_line.rs crates/workroom/src/engine/made.rs
# seconds: 22
def heavy_commands_made(base, others):
    """The command that writes files again waits for room as the rest do, at Finish, at an update and at the end of a
    turn, and says so in a terminal too. Both kinds of restart leave nothing waiting."""
    w = bench(base, others, "hm")
    h, p, waits, stop, state, let_go, occupy, written = w.h, w.p, w.waits, w.stop, w.state, w.let_go, w.occupy, w.written
    w.cfg.write_text('[machine]\ncommands = "1"\n')
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked"})

    # The command that writes files again, with the project's setup before it, has one place for both: at Finish, and
    # at the end of the turn in which the agent combined the rest. A stop ends the wait, and nothing has changed.
    repo = new_repo(base / "repo-hc-made")
    (repo / "both.txt").write_text("both\n"); (repo / "out.txt").write_text("\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "files")
    m = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{m}/made-files", {"files": "out.txt", "command": "cat a[0-9].txt b[0-9].txt > out.txt"})

    def pair(n, one="", two=""):
        ts = [h.new_task(m, f"writenow {x}{n}.txt {x}{n}\nwritenow out.txt only {x}{n}{more}", title=f"{x}{n}", mode="accept-edits", start=True)
              for x, more in (("a", one), ("b", two))]
        for x in ts:
            h.wait(x, lambda v: idle(v) and v["turns"])
        return ts

    one, two = pair(1)
    other = h.new_task(m, "writenow other.txt other", title="Other", mode="accept-edits", start=True)
    h.wait(other, lambda v: idle(v) and v["turns"])
    h.finish(one)
    tip = lambda: git(repo, "rev-parse", "main").strip()
    was, long, answer = tip(), occupy(), {}
    h.ok("POST", f"/api/projects/{m}/setup", {"command": "echo set up"})

    def finishing(key):
        thread = threading.Thread(target=lambda: answer.update({key: h.finish(two)}), daemon=True)
        thread.start()
        until(lambda: waits(two), "the command that writes files to wait")
        return thread

    thread = finishing("stopped")
    w = waits(two)
    stop(two)
    thread.join(20)
    check(w["words"] == "The command that writes files again waits for room: it is next" and answer["stopped"][0] == 409 and tip() == was
          and not waits(two), "a stop ends the wait of the command that writes files, and nothing changed", json.dumps([w, answer])[:900])

    # From a terminal, Finish and Update say what they wait for. Another task's Finish stands behind it: one goes in at a time.
    def in_terminal(what):
        p = subprocess.Popen([WORKROOM, "task", what, str(two)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]},
                             text=True, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        until(lambda: waits(two), f"the {what} from a terminal to wait")
        return p, p.stderr.readline()  # what it says of the wait, while it waits

    told = "The command that writes files again waits for room: it is next (this machine runs 1 heavy command at once). It starts by itself.\n"
    terminal, line = in_terminal("finish")
    beside = h.finish(other)  # nothing gives the place back before `let_go`: an answer now did not wait for it
    check(beside[0] == 200 and beside[1].get("in_line") and waits(two) and terminal.poll() is None and tip() == was,
          "another task of the project is answered at once while a Finish waits for room, and stands behind it", str(beside))
    since = let_go(long)
    out, err = terminal.communicate(timeout=60)
    at_most, err = since(), line + err
    ran = record_of(h, two, "task.made_files")[-1]
    check(terminal.returncode == 0 and (repo / "out.txt").read_text() == "a1\nb1\n" and ran["ok"] and ran["duration_ms"] <= at_most and not waits(two),
          "it goes by itself when there is room, and its wait is not its time", json.dumps([out, err, ran])[:900])
    check(err == told, "`workroom task finish` says what it waits for", err)
    h.wait(other, lambda v: v["task"]["state"] == "merged")
    order = [s.split(":")[0] for s in git(repo, "log", "--first-parent", "--format=%s", "-2", "main").splitlines()]
    check(order == [f"Merge task T{other}", f"Merge task T{two}"], "and the one behind it goes in after it, by itself", str(order))
    h.ok("POST", f"/api/projects/{m}/setup", {"command": ""})
    one, two = pair(3)
    h.finish(one)
    long = occupy()
    terminal, line = in_terminal("update")
    stop(long)
    out, err = terminal.communicate(timeout=60)
    err = line + err
    check(terminal.returncode == 0 and err == told and "wrote it again with" in out, "`workroom task update` says it too", json.dumps([out, err]))
    h.finish(two)
    one, two = pair(2, "\nwritenow both.txt a-side", "\nwritenow both.txt b-side\nonclash both.txt both-sides")
    h.finish(one)
    long = occupy()
    h.ok("POST", f"/api/tasks/{two}/update")
    until(lambda: waits(two), "the command after the agent's turn to wait")
    w = waits(two)
    stop(long)
    v = h.wait(two, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
    out = (pathlib.Path(v["task"]["worktree"]) / "out.txt").read_text()
    check(w["what"] == "The command that writes files again" and out == "a1\na2\na3\nb1\nb2\nb3\n" and v["task"]["made_due"] == "" and not waits(two),
          "at the end of a turn it waits too, and then writes them", json.dumps([w, out]))

    # A restart that waits lets what waits have its turn; one that cuts leaves nothing waiting either.
    run_of = lambda: h.ok("GET", "/api/restart")["run"]

    def again(before):
        def up():
            try:
                return run_of() != before
            except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
                return False
        until(up, "Workroom to have started again", 60)

    long, t = occupy(), written("Over a restart")
    until(lambda: waits(t), "the check to wait")
    before, first = run_of(), h.task(t)["check"]["id"]
    at_work = h.ok("POST", "/api/restart")["restart"]["waiting"]["at_work"]
    held = waits(t)
    stop(long)
    again(before)
    # The check that stood in line never began: the one that passes is another, begun after the restart.
    until(lambda: state(t) == "passed" and record_of(h, t, "check.run"), "the check to run after the restart")
    check({x["task"]: x["waited"] for x in at_work} == {long: True, t: False} and held["words"].startswith("The project's check does not start now: Workroom is about to restart")
          and h.task(t)["check"]["id"] != first and len(record_of(h, t, "check.run")) == 1,
          "a restart that waits starts no command that stands in line, and says so: it runs once, after the restart", json.dumps([at_work, held, h.task(t)["check"]]))
    long, t = occupy(), written("Cut")
    until(lambda: waits(t), "the check to wait")
    before = run_of()
    h.restart_now({"now": True})
    again(before)
    until(lambda: state(t) == "passed", "the check to run after the restart")
    check(not [x["id"] for x in h.ok("GET", "/api/state")["tasks"] if x["command_waits"]] and not h.task(long)["workflow"]["busy"],
          "after a restart that cuts, the check that waited runs, and nothing waits")
