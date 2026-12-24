"""The flow check's `command_cut` part, in a Workroom of its own: `flow.py WORKROOM --only command_cut` runs it alone.
What the parts share is in flowlib.py, and what this shares with command_waits is in flow_command_waits.py."""
import json, signal, time
from flow_command_waits import bench, shell
from flowlib import at_gate, check, GATE, open_gate, rested, step_yaml, until


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/status.rs crates/workroom/src/engine/cuts.rs crates/workroom/src/engine/told.rs
# seconds: 55
def command_cut(base, others):
    """A workflow's command that a restart cut in the middle runs again from the start only where its step says that it
    may, at most until the third stop in a row that nobody asked for. Else the item waits for the person, who is told."""
    w = bench(base, others, "cc", one=False)
    h, flow, new, began, ended, results, piece, restart, bell, notes = w.h, w.flow, w.new, w.began, w.ended, w.results, w.piece, w.restart, w.bell, w.notes
    AGAIN = "run_again_after_restart: true"

    def one(id, words, *more, timeout=300):
        flow(id, w.todo, step_yaml("go", "Testing", "active", on={"enter": [f"run_command: {{ {', '.join([f'run: {shell(words)}', f'timeout: {timeout}', *more])} }}"]},
                                   outcomes={"ok": "end", "failed": "bad"}), w.bad, w.end)
    gate = lambda t: f"t{t}"

    def runs(t, times):
        """The command has begun so many times, and stands at its gate."""
        until(lambda: len(began(t)) == times, f"the command of item {t} to begin {times} times", 60, 0.05)
        at_gate(h, gate(t), "commands")
    flow_of = lambda t: h.task(t)["workflow"]

    def asked_restart():
        """A restart that is asked for and waits for nothing. Gives what it says it cuts."""
        before = h.ok("GET", "/api/restart")["run"]
        h.restart_now({"now": True})

        def up():
            try:
                return h.ok("GET", "/api/restart")["run"] != before and not h.cut_work()
            except Exception:
                return False
        until(up, "Workroom to have started again", 60, 0.1)

    def cut():
        one("safe", GATE + "; echo whole", AGAIN); one("plain", GATE)
        safe, plain = new("Safe to run again", "safe"), new("Sends something", "plain")
        runs(safe, 1); runs(plain, 1)
        waiting = h.ok("POST", "/api/restart", {"wait_minutes": 30})["restart"]["waiting"]
        work = {x["task"]: x["again"] for x in waiting["at_work"]}
        check(work == {safe: True, plain: False}, "what a restart would cut says which goes on by itself", json.dumps(work))
        asked_restart()
        runs(safe, 2)
        heads = [e["head"] for e in began(safe)]
        said = [n for n in notes(safe) if "run again from the start" in n or "runs again from the start" in n]
        check(len(heads) == 2 and heads[0] == heads[1] and heads[0] and len(said) == 1, "a cut command whose step allows it runs again from the start, on the same commit, and the conversation says so in one line", json.dumps([heads, notes(safe)]))
        open_gate(h, gate(safe), "commands")
        h.wait(safe, lambda v: v["task"]["step"] == "end" and rested(v), secs=60)
        check(results(safe) == ["ok"], "and the item follows its result", json.dumps(results(safe)))
        f = flow_of(plain)
        check(f["needs_person"] and len(began(plain)) == 1 and "cut in the middle" in f["why"] and "nobody can tell how much" in f["why"],
              "one whose step does not is not run again, and the item says that it was cut in the middle and that nobody can tell how much was done", json.dumps(f)[:600])
        rung = bell(plain)
        check(len(rung) == 1 and "Sends something" in rung[0]["title"] and f["can_run_again"] and not bell(safe), "one notification names it, and its step can be run again", json.dumps([rung, bell(safe)]))
    piece("a cut command", cut)

    def three_times():
        one("fragile", GATE, AGAIN)
        t = new("Cut again and again", "fragile")
        runs(t, 1)
        restart(signal.SIGKILL); runs(t, 2)
        restart(signal.SIGTERM); runs(t, 3)
        asked_restart(); runs(t, 4)
        restart(signal.SIGKILL); runs(t, 5)
        check(not flow_of(t)["needs_person"], "two cuts that nobody asked for, and two that somebody did, leave it going on by itself", flow_of(t)["why"])
        restart(signal.SIGKILL)
        f = flow_of(t)
        check(f["needs_person"] and len(began(t)) == 5 and "3 times" in f["why"] and len(bell(t)) == 1, "the third cut in a row that nobody asked for leaves it to the person, with why", json.dumps([f["why"], len(began(t)), bell(t)]))
        # Run by hand it has all its tries again.
        h.move(t, "go", again=True); runs(t, 6)
        restart(signal.SIGKILL); runs(t, 7)
        open_gate(h, gate(t), "commands")
        h.wait(t, lambda v: v["task"]["step"] == "end" and rested(v), secs=60)
    piece("a command that is cut three times", three_times)

    def not_repeated():
        one("fails", "exit 3", AGAIN); one("slow", "sleep 60", AGAIN, timeout=1); one("stops", GATE, AGAIN)
        fails, slow, stops = new("Fails", "fails"), new("Too long", "slow"), new("Stopped", "stops")
        for t in (fails, slow):
            h.wait(t, lambda v: v["task"]["step"] == "bad" and rested(v), secs=60)
        runs(stops, 1)
        h.ok("POST", f"/api/tasks/{stops}/stop")
        h.wait(stops, lambda v: v["workflow"]["needs_person"])
        restart(signal.SIGKILL)
        time.sleep(1.5)
        check([results(t) for t in (fails, slow, stops)] == [["failed"], ["failed"], ["stopped"]] and [len(began(t)) for t in (fails, slow, stops)] == [1, 1, 1],
              "a command that failed, ran too long or was stopped is not repeated, also after a later restart", json.dumps([results(t) for t in (fails, slow, stops)]))
    piece("a command that ended is not repeated", not_repeated)
