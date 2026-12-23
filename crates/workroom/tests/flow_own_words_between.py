"""The flow check's `own_words_between` part, in a Workroom of its own: `flow.py WORKROOM --only own_words_between` runs it
alone. What comes between the agent's turn and the end of Workroom's trial of a quick check in the person's own words: a
restart, a message of the person's, newer rules, a file that is too big. What the parts share is in flowlib.py."""
import json, time
from concurrent.futures import ThreadPoolExecutor
from flowlib import at_gate, check, idle, open_gate, until, Workroom
import own_words_samples as samples

OPENING = "Workroom tried the quick check, and it is not ready yet."
GOOD = samples.TEXT_RULES
BAD = GOOD.replace("(cheap|", "(cheep|")
GATED = samples.GATED


# fits: crates/workroom/src/engine/own_words.rs crates/workroom/src/engine/own_words/mend.rs
# seconds: 30
def own_words_between(base, others):
    """Nothing that comes between a turn and the end of the trial after it loses what follows, or tells it too early."""

    def workroom(name, env=None):
        h = Workroom(base / name, env).start()
        others.append(h)
        return h

    def button(h, name, *turns, files=None):
        samples.lay_out(base / name, {**samples.TEXTS, **(files or {}), **samples.turns(*turns)})
        pid = h.ok("POST", "/api/projects", {"path": str(base / name), "keep_history": True})["id"]
        return pid, h.ok("POST", f"/api/projects/{pid}/own-words", {"text": "\n".join(samples.TEXT_SENTENCES)})["task"]

    own = lambda h, pid: json.loads(next(p for p in h.ok("GET", "/api/state")["projects"] if p["id"] == pid)["own_words"])
    rounds = lambda h, task: [e["data"]["text"] for e in h.task(task)["events"] if e["kind"] == "prompt" and e["data"]["text"].startswith(OPENING)]
    bells = lambda h, task: [n["body"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == task]
    ended = lambda v, turns: len(v["turns"]) == turns and v["turns"][-1]["state"] == "done"
    # Nothing is owed any more a moment before the person has their notice, so that is waited for too.
    settled = lambda h, pid: until(lambda: (lambda o: o["shown"] if o["shown"] and not o.get("owed") and bells(h, o["task"]) else None)(own(h, pid)), "the end of what follows the trial")

    def restarted():
        """A restart of Workroom in the middle of a trial, and while another waits behind it."""
        # The look at the second project's files is a heavy command: short of memory, it would wait for the trial at the gate.
        h = workroom("h-between-restart", {"WORKROOM_MACHINE_COMMAND_MEMORY": "0"})
        good, t_good = button(h, "Good", [samples.put(GATED + GOOD)])
        at_gate(h, f"w{t_good}")
        bad, t_bad = button(h, "Bad", [samples.put(BAD)], [samples.put(GOOD)])
        h.wait(t_bad, lambda v: ended(v, 1) and idle(v))
        until(lambda: own(h, bad).get("owed"), "the second trial to stand in line")
        view = h.task(t_good)["task"]
        check(view.get("own_words_tries") and own(h, good)["shown"] is None and not bells(h, t_good) + bells(h, t_bad), "while it is tried, the task says so and nobody is told", json.dumps(bells(h, t_good)))
        h.kill()
        h.start()
        open_gate(h, f"w{t_good}")
        check(settled(h, good)["state"] == "ready" and ["say yes or no" in b for b in bells(h, t_good)] == [True], "after a restart in the middle of a trial it is made again, and the person is told, once", json.dumps(bells(h, t_good)))
        shown = settled(h, bad)
        check(shown["state"] == "ready" and len(rounds(h, t_bad)) == 1 and len(bells(h, t_bad)) == 1, "and rules with a problem go back to the agent as without one", json.dumps([shown["state"], len(rounds(h, t_bad)), bells(h, t_bad)]))
        h.kill()
        h.start()
        time.sleep(1.5)
        check(len(bells(h, t_good)) == 1 and len(rounds(h, t_bad)) == 1 and len(h.task(t_bad)["turns"]) == 2, "and a restart with nothing left to do does nothing")

    def cut():
        """A restart in the agent's first turn, which the person stops before it goes on: no trial is said to run."""
        h = workroom("h-between-cut")
        pid, task = button(h, "Cut", ["waitfor never"])
        h.wait(task, lambda v: v["turns"] and v["turns"][-1]["state"] == "running" and any(e["kind"] == "note" for e in v["events"]))
        h.kill()
        h.env["WORKROOM_TEST_SLOW_BRING_BACK"] = f"{task}:3000"
        h.start(back=False)
        h.ok("POST", f"/api/tasks/{task}/stop")
        h.wait(task, idle)
        shown = until(lambda: own(h, pid)["shown"], "what the card says of a turn that does not go on")
        check("has not written" in shown["why"] and not h.task(task)["task"].get("own_words_tries"), "a turn that was cut and does not go on leaves no card that waits for a trial", json.dumps(shown))

    def written(h, name, rules, *turns):
        """The person writes while the trial runs, and their turn outlasts it."""
        pid, task = button(h, name, [samples.put(GATED + rules)], *turns)
        at_gate(h, f"w{task}")
        h.prompt(task, "waitfor go\nsay I only looked")
        h.wait(task, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
        open_gate(h, f"w{task}")
        until(lambda: own(h, pid)["shown"], "the end of the trial")
        time.sleep(1.5)
        check(not bells(h, task) and not rounds(h, task) and own(h, pid).get("owed"), f"{name}: while the person's own turn runs, they are told nothing and nothing is sent back", json.dumps(bells(h, task)))
        h.go(task)
        return pid, task

    def written_good(h):
        """A message of the person's during the trial of rules that work."""
        pid, task = written(h, "Fine", GOOD)
        shown = settled(h, pid)
        check(shown["state"] == "ready" and [("say yes or no" in b) for b in bells(h, task)] == [True], "after their turn, which changed no file, they hear that it waits for their yes", json.dumps(bells(h, task)))

    def written_bad(h):
        """A message of the person's during the trial of rules that do not."""
        pid, task = written(h, "Faulty", BAD, ["say never reached"], [samples.put(GOOD)])
        shown = settled(h, pid)
        check(shown["state"] == "ready" and len(rounds(h, task)) == 1 and len(bells(h, task)) == 1, "or the rules go back to the agent", json.dumps([shown["state"], len(rounds(h, task)), bells(h, task)]))

    def replaced(h):
        """The person's turn brings better rules while the first ones are tried."""
        pid, task = button(h, "Replaced", [samples.put(GATED + BAD)])
        at_gate(h, f"w{task}")
        h.prompt(task, samples.put(GOOD))
        h.wait(task, lambda v: ended(v, 2) and idle(v))
        open_gate(h, f"w{task}")
        shown = settled(h, pid)
        v = h.task(task)
        check(shown["state"] == "ready" and not rounds(h, task) and len(v["turns"]) == 2, "rules that were replaced while they were tried are not sent back for mending", json.dumps([shown["state"], rounds(h, task)])[:600])
        check(not any("not ready" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note") and len(bells(h, task)) == 1, "and nobody reads of their faults", json.dumps(bells(h, task)))

    def slow(h):
        """A file that is too big to try it on. The reader's clocks are made short: they give such a file half a minute."""
        busy = "import look\nlook.allowed = lambda file: 0.4\nlook.SHORT = 0.4\n" + GOOD.replace("    for place, text in file.lines:\n        for m in NEVER", "    for place, text in file.lines:\n        sum(range(30000))\n        for m in NEVER")
        pid, task = button(h, "Big", [samples.put(busy)], files={"offer.md": samples.TEXTS["offer.md"] + "A line.\n" * 4000})
        shown = settled(h, pid)
        check(shown["state"] == "not_ready" and shown.get("slow") and shown["why"].startswith("“The words cheap, guarantee and world-class are never used”: offer.md is too big to try it on (4,0"),
              "a file that is too big to try it on is named", shown["why"])
        check(not rounds(h, task) and bells(h, task) == ["Your quick check could not be tried to its end: see which file is too big."], "it is no fault of the rules, and the person is told", json.dumps([rounds(h, task), bells(h, task)])[:600])

    # One trial is made at a time in a Workroom, so those that hold one at a gate stand in line in theirs.
    def writes():
        """What the person writes."""
        h = workroom("h-between-writes")
        written_good(h), written_bad(h)

    def others_of():
        """Newer rules, and a big file."""
        h = workroom("h-between-others")
        replaced(h), slow(h)

    def told_once():
        """The trial tells the person before the end of their turn would: one notice, in whichever order the two come."""
        h = workroom("h-between-once", {f"WORKROOM_TEST_{w}_HOLD": str(base / f"hold-{w}") for w in ("TRIAL", "NOTICE")})
        for name, where, what in (("After", "NOTICE", "when the trial that follows their turn ends before the turn's own notice is due"),
                                  ("Before", "TRIAL", "when the trial that ran meanwhile ends just after their turn")):
            hold = base / f"hold-{where}"
            pid, task = button(h, name, [samples.put(GATED + GOOD)])
            at_gate(h, f"w{task}")
            # What follows the first turn is over: the next to come to the hold is the person's.
            until(lambda: h.ok("GET", f"/api/tasks/{task}/status")["standing"] != "working", "the end of what follows the first turn")
            hold.write_text("")
            h.prompt(task, "waitfor go\nsay I only looked")
            h.wait(task, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
            if where == "NOTICE":
                open_gate(h, f"w{task}")
                until(lambda: own(h, pid)["shown"] and not h.task(task)["task"].get("own_words_tries"), "the end of the trial")
            h.go(task)
            until(lambda: hold.read_text() == "waits", "the person's turn to come to the hold")
            if where == "TRIAL":
                open_gate(h, f"w{task}")
            until(lambda: bells(h, task), "the trial's notice")
            hold.unlink()
            h.ok("GET", f"/api/tasks/{task}/status?wait=30")
            check(["say yes or no" in b for b in bells(h, task)] == [True], f"they hear one thing {what}", json.dumps(bells(h, task)))

    with ThreadPoolExecutor(5) as pool:
        for way, done in [(way, pool.submit(way)) for way in (restarted, cut, writes, others_of, told_once)]:
            try:
                done.result()
            except Exception as e:
                check(False, f"a part could not run to its end: {way.__doc__}", f"{type(e).__name__}: {str(e)[:600]}")
