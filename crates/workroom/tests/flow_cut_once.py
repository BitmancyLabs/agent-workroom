"""The flow check's `cut_once` part, in a Workroom of its own: `flow.py WORKROOM --only cut_once` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, says, until, Workroom

# Seconds each minute of the settings lasts in this part's Workroom, and the minutes a restart waits for commands.
MINUTE, WAIT = 2, 3


# fits: crates/workroom/src/engine/restart.rs crates/workroom/src/engine/check_line.rs crates/workroom/src/engine/kept_places.rs
# seconds: 75
def cut_once(base, others):
    """A command that a restart cut is waited for by the next restart. An agent's check takes longer than a restart
    waits: the first restart cuts it when its time is up. The second waits past its time, until the check has ended by
    itself, though a short check of the agent's ended in between. The third finds that a check as long as the cut one
    has ended since, and cuts at its time again. A cap set for one restart holds whatever was cut before, and a stop
    nobody asked for remembers nothing."""
    try:
        cfg = base / "co-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        cfg.write_text(f"[restart]\nwait_minutes = {WAIT}\n")
        h = Workroom(base / "h-co", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MINUTE_SECS": str(MINUTE)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-co"))})["id"]
        # An agent may run checks of its own where the project has a check; this one runs only when asked.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked", "when": "asked"})
        view = lambda: h.call("GET", "/api/restart")[1]
        tries = lambda v: [e["data"]["check_try"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_try")]
        last = lambda: h.entries("workroom.restart")[-1]["detail"]
        # In each turn the agent first runs a short check ("quick"), as agents do before the long one, then asks for
        # its long check when it is let ("ask"): that one runs until its gate is opened.
        # (The short one writes a file: a command that only reads takes no place in the line, and would show nothing.)
        asks = ("waitfor quick\nwrs " + json.dumps([["run_check", {"command": "touch quick-ran; echo quick"}]])
                + "\nwaitfor ask\nwrs " + json.dumps([["run_check", {"command": f"{GATE}; echo ran"}]]) + "\nwaitfor go\nsay through")
        a = h.new_task(p, asks, title="Asks a", start=True)
        turns = 1

        def checks(began):
            """The agent's short check runs to its end, then it asks for its long check, and that runs: the `began`th
            of its long checks that began."""
            h.wait(a, lambda v: len(v["turns"]) == turns and v["turns"][-1]["state"] == "running")
            passed = tries(h.task(a)).count("passed")
            h.go(a, "quick")
            h.wait(a, lambda v: tries(v).count("passed") == passed + 1)
            h.go(a, "ask")
            h.wait(a, lambda v: tries(v).count("running") == 2 * began)
            at_gate(h, f"a{a}")

        def asked(body=None):
            """A restart is asked for: the run that is asked, the restart as it waits, and the task's line in it."""
            run = view()["run"]
            w = h.ok("POST", "/api/restart", body or {})["restart"]["waiting"]
            return run, w, next(x for x in w["at_work"] if x["task"] == a)

        def back(run):
            nonlocal turns

            def up():
                try:
                    return view()["run"] != run and not h.cut_work()
                except Exception:
                    return False
            until(up, "Workroom to be up again", 60)
            turns += 1

        # ------------------------------------------------------------------ the first restart cuts the check at its time
        checks(1)
        run, w, own = asked()
        check(own["waited"] and not own["cut_before"] and w["until"] - w["since"] == WAIT * MINUTE,
              "a check that no restart cut before is waited for until the restart's time is up, and no longer", json.dumps(w))
        back(run)
        cut = last()
        check(cut["cut_commands"] == [a] and cut["waited_s"] >= WAIT * MINUTE, "the restart cuts a check that is longer than its wait", json.dumps(cut))

        # ------------------------------------------------------------------ the second waits for it past its time
        checks(2)
        run, w, own = asked()
        check(own["waited"] and own["cut_before"] and w["until"] - w["since"] > 2 * WAIT * MINUTE and w["usual"] - w["since"] == WAIT * MINUTE,
              "the next restart says that an earlier one ended this check, and waits for it past its usual time: a short check that ended since changes nothing",
              json.dumps(w))
        # Twice the usual time is up: the check has then run far longer than the one that was cut.
        until(lambda: time.time() > w["since"] + 2 * WAIT * MINUTE, "twice the restart's usual time to be up")
        now = view()
        check(now["run"] == run and now["waiting"] and at_gate(h, f"a{a}") and h.task(a)["turns"][-1]["state"] == "running",
              "past its usual time the restart still waits: the check that was cut once runs on", json.dumps(now))
        open_gate(h, f"a{a}")
        back(run)
        cut = last()
        check(cut["cut_commands"] == [] and cut["waited_longer_for"] == [a] and cut["waited_s"] > WAIT * MINUTE and tries(h.task(a)).count("passed") == 3,
              "when that check has ended by itself Workroom restarts, has cut no command, and its record says for whom it waited longer",
              json.dumps([cut, tries(h.task(a))]))

        # ------------------------------------------------------------------ the third cuts at its time again
        checks(3)
        run, w, own = asked()
        check(own["waited"] and not own["cut_before"] and w["until"] - w["since"] == WAIT * MINUTE,
              "once a check as long as the cut one has ended with no restart cutting it, the next is waited for as any other", json.dumps(w))
        back(run)
        check(last()["cut_commands"] == [a] and last()["waited_longer_for"] == [], "and is cut when the restart's time is up", json.dumps(last()))

        # ------------------------------------------------------------------ a cap for one restart holds
        checks(4)
        run, w, own = asked({"at_most_minutes": WAIT})
        check(not own["cut_before"] and w["until"] - w["since"] == WAIT * MINUTE,
              "a cap that is set for one restart holds, whatever was cut before, and nothing says that it waits longer", json.dumps(w))
        back(run)
        check(last()["cut_commands"] == [a] and last()["waited_longer_for"] == [] and last()["waited_s"] < 2 * WAIT * MINUTE,
              "and that restart cuts the check at the cap, and its record names nobody it waited longer for", json.dumps(last()))

        # ------------------------------------------------------------------ a stop nobody asked for remembers nothing
        checks(5)
        h.kill()
        h.start()
        turns += 1
        checks(6)
        run, w, own = asked({"wait_minutes": 30})
        check(not own["cut_before"] and w["until"] - w["since"] == 30 * MINUTE,
              "after a stop nobody asked for, no command is known as cut by a restart", json.dumps(w))
        h.ok("POST", "/api/restart/cancel")
        open_gate(h, f"a{a}")
        h.go(a)
        h.wait(a, lambda v: idle(v) and "through" in says(v))
    except Exception as e:
        check(False, "the cut_once part ran to its end", repr(e))


GATED = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go; echo checked"


# fits: crates/workroom/src/engine/restart.rs crates/workroom/src/engine/check_line.rs
# seconds: 45
def cut_once_result(base, others):
    """The project's check, cut once by a restart, is waited for by the next one past its time, and so is what follows
    its end: while the check's end is not written yet (held here), Workroom does not restart, and after the restart
    the check has passed and did not begin again. Another task's check, which no restart cut, is waited for until the
    usual time only: it runs on while the restart waits longer, and is cut with it."""
    try:
        cfg = base / "cr-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        cfg.write_text(f"[restart]\nwait_minutes = {WAIT}\n")
        # While this file is there, a check that has given its place back does not write its end yet.
        hold = base / "cr-hold"
        h = Workroom(base / "h-cr", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MINUTE_SECS": str(MINUTE), "WORKROOM_TEST_CHECK_END_HOLD": str(hold)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cr"))})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATED})
        view = lambda: h.call("GET", "/api/restart")[1]
        last = lambda: h.entries("workroom.restart")[-1]["detail"]

        def runs(t, not_check=None):
            """The task's check runs and stands at its gate: its id, which is not `not_check`."""
            v = h.wait(t, lambda v: (v["check"] or {}).get("state") == "running" and v["check"]["id"] != not_check)
            at_gate(h, f"c{v['check']['id']}")
            return v["check"]["id"]

        def back(run):
            def up():
                try:
                    return view()["run"] != run and not h.cut_work()
                except Exception:
                    return False
            until(up, "Workroom to be up again", 60)

        first = h.new_task(p, "writenow checked.txt yes\nsay wrote it", title="Checked first", start=True)
        cut = runs(first)
        run = view()["run"]
        h.ok("POST", "/api/restart")
        back(run)
        check(last()["cut_commands"] == [first], "the restart cuts the project's check when its time is up", json.dumps(last()))
        # The check begins again by itself. Another task's check, which no restart cut, runs beside it.
        again = runs(first, cut)
        other = h.new_task(p, "writenow other.txt yes\nsay wrote it", title="Checked beside it", start=True)
        beside = runs(other)
        run = view()["run"]
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        own = {x["task"]: x for x in w["at_work"]}
        check(own[first]["cut_before"] and own[other]["waited"] and not own[other]["cut_before"]
              and w["usual"] - w["since"] == WAIT * MINUTE and w["until"] - w["since"] > 2 * WAIT * MINUTE,
              "the restart waits longer for the check that was cut, says so of that task only, and gives the usual time beside the later one", json.dumps(w))
        until(lambda: time.time() > w["since"] + 2 * WAIT * MINUTE, "twice the restart's usual time to be up")
        now = view()
        check(now["run"] == run and now["waiting"] and h.task(first)["check"]["state"] == "running" and h.task(other)["check"]["state"] == "running",
              "past the usual time it still waits, and both checks run on", json.dumps(now))
        # The check's command ends and its place is given back, and its end is not written yet.
        hold.write_text("")
        open_gate(h, f"c{again}")
        until(lambda: hold.read_text() == "waits", "the check to have given its place back")
        time.sleep(1)  # what must not happen: a restart before the check's end is written
        now = view()
        check(now["run"] == run and now["waiting"] and h.task(first)["check"]["state"] == "running",
              "with the check's place given back and its end not written yet, Workroom does not restart", json.dumps(now))
        hold.unlink()
        back(run)
        v = h.wait(first, lambda v: v["check"]["state"] != "running")
        check(v["check"]["id"] == again and v["check"]["state"] == "passed",
              "the check it waited longer for has passed after the restart: its result was written before, and it did not begin again", json.dumps(v["check"]))
        detail = last()
        check(detail["cut_commands"] == [other] and detail["waited_longer_for"] == [first],
              "the other task's check was not waited for longer: the restart cut it when the first had ended", json.dumps(detail))
        # That one begins again by itself, and ends.
        open_gate(h, f"c{runs(other, beside)}")
        h.wait(other, lambda v: v["check"]["state"] == "passed")
    except Exception as e:
        check(False, "the cut_once_result part ran to its end", repr(e))
