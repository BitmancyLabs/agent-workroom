"""The flow check's `put_aside` part, in a Workroom of its own: `flow.py WORKROOM --only put_aside` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, signal, subprocess, time
from flowlib import answer_all, check, idle, new_repo, until, Workroom, WORKROOM

HOUR = 3600


# fits: crates/workroom/src/engine/later.rs crates/workroom/src/engine/whose_move.rs crates/workroom/src/engine/at_once.rs crates/workroom/src/engine/notices.rs crates/workroom/src/engine/archive.rs crates/workroom/src/task_cli/said.rs
# seconds: 25
def put_aside(base, others):
    """What the person puts aside until later leaves what waits for them, in the state the page reads, in the bell and in
    `workroom task list` alike, while its work goes on. It comes back at its time, told once, also when Workroom was
    stopped at that time; earlier when something new needs the person, never for what it waited for already; and archiving,
    writing to it and finishing it end it. What holds others up is not put aside."""
    clock, ahead = base / "aside-clock", 0
    clock.write_text("0")
    h = Workroom(base / "h-aside", {"WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    repo = new_repo(base / "repo-aside")
    pid = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def on(secs):
        """The clock the times go by moves on that much."""
        nonlocal ahead
        ahead += secs
        new = clock.with_suffix(".new")
        new.write_text(str(ahead)); new.replace(clock)

    now = lambda: int(time.time()) + ahead
    later = lambda tid, **body: h.call("POST", f"/api/tasks/{tid}/later", body)
    bell = lambda tid: [n["title"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == tid and not n["read"]]

    # How often the bell told that a task is back.
    back = lambda tid: [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == tid and n["title"].endswith(" is back")]

    def listed():
        env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
        return subprocess.run([WORKROOM, "task", "list"], env=env, cwd=repo, text=True, capture_output=True, input="", timeout=120).stdout

    def counted():
        """The tasks that wait for the person, as the state the page reads has them; none while the list says others."""
        st = h.ok("GET", "/api/state")
        needs, mine = st["needs_you"], listed().partition("Waiting for you")[2].partition("\n\n")[0]
        said = [t["id"] for t in st["tasks"] if t["title"] in mine]
        return (sorted(needs["tasks"]),) if needs["count"] == len(needs["tasks"]) and sorted(said) == sorted(needs["tasks"]) else None

    # What changes between the two reads is read again.
    waits = lambda: until(counted, "the state and `workroom task list` to count the same")[0]
    comes = lambda want, what: until(lambda: waits() == sorted(want), what)
    line = lambda title: next(x for x in listed().splitlines() if title in x)

    ready = h.new_task(pid, "writenow price.txt 1", start=True, title="Price list")
    answer = h.new_task(pid, "say It is the disk.", start=True, title="Why so slow")
    asks = h.new_task(pid, "write a.txt 1\nwrite b.txt 1\nsay Both are written.", start=True, title="Two files")
    all_three = [ready, answer, asks]
    comes(all_three, "three tasks to wait for the person")
    until(lambda: all(bell(t) for t in all_three), "the bell to tell of them")

    # ------------------------------------------------------------------------------------------------- put aside
    until_ = now() + 3 * HOUR
    code, done = later(ready, until=until_)
    check(code == 200 and done["later"]["until"] == until_ and waits() == [answer, asks] and not bell(ready),
          "a task put aside until a time leaves what waits for the person, wherever that is counted", json.dumps(done))
    check("put aside until" in line("Price list") and h.task(ready)["task"]["state"] == "idle" and h.entries("task.later", task=ready)[-1]["detail"]["until"] == until_,
          "`workroom task list` says until when, the task itself stands as it did, and the record has it", line("Price list"))
    check([later(answer, until=now() - 60)[0], later(answer, until=now() + 400 * 24 * HOUR)[0]] == [400, 400] and answer in waits(),
          "a time that is over, or more than a year away, is refused", json.dumps(later(answer, until=now() - 60)))
    check(later(answer)[0] == 200 and "until something happens" in line("Why so slow") and waits() == [asks], "one is put aside with no time too", line("Why so slow"))
    check(later(answer, later=False)[0] == 200 and waits() == [answer, asks], "and brought back by hand", str(waits()))

    # -------------------------------------------------------------------- what it waited for already, and what is new
    question = h.task(asks)["permissions"][0]["id"]
    check(later(asks, until=now() + 3 * HOUR)[0] == 200 and waits() == [answer], "a task whose agent asks is put aside with its question", str(waits()))
    on(120)
    time.sleep(2.5)
    check(waits() == [answer] and [p["id"] for p in h.task(asks)["permissions"]] == [question], "the question it had already does not bring it back, and it still asks", str(waits()))
    h.ok("POST", f"/api/permissions/{question}/answer", {"decision": "allow"})
    comes([answer, asks], "the agent's next question")
    check(not h.task(asks)["task"]["move"].get("later"), "answering it ends that: its next question waits for the person")
    h.ok("POST", f"/api/projects/{pid}/check-command", {"command": "exit 1", "fix_rounds": 0})
    h.ok("POST", f"/api/tasks/{ready}/check")
    comes(all_three, "the check that failed to bring its task back")
    check(not back(ready), "a check that fails brings its task back before its time, and the bell does not say that its time came")
    h.ok("POST", f"/api/projects/{pid}/check-command", {"command": ""})
    later(ready, until=now() + 3 * HOUR)

    # ------------------------------------------------------------------------------------------------- at its time
    on(3 * HOUR)
    comes(all_three, "the task to come back at its time")
    until(lambda: back(ready), "the bell to tell that it is back")
    move = next(t for t in h.ok("GET", "/api/state")["tasks"] if t["id"] == ready)["move"]
    check(len(back(ready)) == 1 and move.get("put_aside") and not move.get("later"), "at its time it comes back, the bell tells it once, and it says when it was put aside", json.dumps(move))
    later(ready, until=now() + HOUR)
    h.kill(signal.SIGTERM); on(2 * HOUR); h.start()
    comes(all_three, "the task whose time came while Workroom was stopped")
    until(lambda: len(back(ready)) == 2, "the bell to tell of the second time")
    h.kill(signal.SIGTERM); h.start()
    comes(all_three, "the same after another start")
    time.sleep(2.5)
    check(len(back(ready)) == 2, "one whose time came while Workroom was stopped is back after its start, told once, also after one more", json.dumps(back(ready))[:400])

    # ------------------------------------------------------------------------------------- what else ends it
    later(answer, until=now() + HOUR); later(ready, until=now() + HOUR)
    check(waits() == [asks], "two are put aside", str(waits()))
    h.prompt(answer, "say It is the fan.")
    h.wait(answer, idle)
    comes([answer, asks], "the answer to what the person wrote")
    check(not h.task(answer)["task"]["move"].get("later"), "writing to a task ends it: its answer waits for the person")
    h.ok("POST", f"/api/tasks/{ready}/archive", {})
    on(2 * HOUR)
    time.sleep(2.5)
    check(ready not in waits() and len(back(ready)) == 2, "archiving a task ends it too: it does not come back at the time it had", str(waits()))
    h.ok("POST", f"/api/tasks/{ready}/archive", {"archived": False})
    comes(all_three, "the task out of the archive")
    later(ready, until=now() + HOUR)
    h.finish(ready)
    on(2 * HOUR)
    time.sleep(2.5)
    done = h.task(ready)["task"]
    no = later(ready, until=now() + HOUR)
    check(done["state"] == "merged" and not done["move"].get("later") and len(back(ready)) == 2 and no[0] == 409,
          "so does finishing it, and a finished task is not put aside", json.dumps([done["state"], done["move"], len(back(ready)), no]))
    later(asks, until=now() + HOUR)
    answer_all(h, asks)
    comes([answer, asks], "the turn that ended to bring its task back")
    check(True, "a turn that ends brings its task back")
