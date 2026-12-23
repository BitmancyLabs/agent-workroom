"""The flow check's `restart_waits` part, in a Workroom of its own: `flow.py WORKROOM --only restart_waits` runs it alone.
What the parts share is in flowlib.py."""
import http.client, signal, threading, time
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested, says, step_yaml, until, workflow_yaml, Workroom

# Seconds each minute of restart.wait_minutes lasts in this part's Workroom.
MINUTE = 3


# seconds: 33
def restart_waits(base, others):
    """A restart asked for while agents work waits for them: no turn starts meanwhile, what would have started does so
    after it, and nothing is cut unless the time set is up or the person says now. A turn cut then is told so. Each of
    the minutes is MINUTE seconds here (WORKROOM_TEST_MINUTE_SECS, debug builds only)."""
    try:
        cfg = base / "rw-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        slow_start, clock = base / "rw-slow-start", base / "rw-clock"
        clock.write_text("0")  # with a clock of its own, Workroom looks each second for what is to go on after a restart
        h = Workroom(base / "h-rw", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MINUTE_SECS": str(MINUTE), "WORKROOM_TEST_CLOCK_FILE": str(clock),
                                     "WORKROOM_TEST_SLOW_START": str(slow_start)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rw"))})["id"]
        states = lambda v: [t["state"] for t in v["turns"]]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        # At work, and its agent has begun: one cut before it has a conversation starts it anew, and sleeps again.
        working = lambda t: h.wait(t, lambda v: "running" in states(v) and says(v))
        view = lambda: h.call("GET", "/api/restart")[1]

        def another_run(before, secs=60):
            def up():
                try:
                    return view()["run"] != before and not h.cut_work()
                except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
                    return False
            until(up, "Workroom to have started again", secs, 0.1)

        # ------------------------------------------------------------------ it waits, and starts nothing meanwhile
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            "two", "one", step_yaml("one", "One", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: two"]}),
            step_yaml("two", "Two", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: end"]}), step_yaml("end", "End", "done"))})
        rested_one = h.new_task(p, "say ready", title="Rests", start=True)
        h.wait(rested_one, idle)
        # A turn that fails keeps back what was written while it ran, until the person has looked.
        failed = h.new_task(p, "sleepfirst 2\nfail", title="Failed", start=True)
        h.prompt(failed, "say held back")
        h.wait(failed, lambda v: idle(v) and states(v) == ["failed"])
        check(len(h.task(failed)["queued"]) == 1, "a message written while a turn ran that failed waits", str(h.task(failed)["queued"]))
        slow = h.new_task(p, "say at work\nwaitfor go\nsay the slow turn ended", title="Slow", start=True)
        flow = h.new_task(p, "say at work\nwaitfor go\nsay a step ended", title="In steps", workflow="two")
        unstarted = h.new_task(p, "say the first turn", title="Not started")
        working(slow); working(flow)
        run, pid = view().get("run"), h.proc.pid
        said = h.ok("POST", "/api/restart")
        w = said.get("restart", {}).get("waiting") or {}
        check(said["restarting"] is False and w and sorted(x["task"] for x in w["at_work"]) == sorted([slow, flow]) and w["until"] - w["since"] == 15 * MINUTE,
              "a restart asked for while agents work does not happen at once: it says which it waits for, and for 15 minutes at most", str(said))
        check(h.ok("GET", "/api/state")["restart"]["waiting"]["at_work"] == view()["waiting"]["at_work"], "the state the page reads says so too")
        again = h.ok("POST", "/api/restart")["restart"]["waiting"]
        check(again["until"] == w["until"] and again["since"] == w["since"], "asked for again, it is the same restart, at the same time", str(again))
        h.prompt(rested_one, "say sent meanwhile")
        h.prompt(failed, "say promised")
        h.ok("POST", f"/api/tasks/{unstarted}/start")
        v, u = h.task(rested_one), h.task(unstarted)
        check(len(v["queued"]) == 1 and len(v["turns"]) == 1, "a message sent meanwhile waits in its line, and starts no turn", str(v["queued"]) + str(states(v)))
        check(u["turns"] == [] and u["task"]["starts_after_restart"] is True and any("starts by itself once Workroom is up again" in n for n in notes(u)),
              "a task started meanwhile is kept, and says when it starts", str(u["task"])[:300] + str(notes(u)))
        told = h.task(failed)["task"]["waits"] or {}
        check(told.get("for") == "restart", "a task says that a message goes after the restart, also behind one that is held back", str(told))
        h.go(flow)
        h.wait(flow, lambda v: states(v) == ["done"])
        until(lambda: [x["task"] for x in view()["waiting"]["at_work"]] == [slow], "the restart to wait for the other one alone")
        check(view()["run"] == run, "while one of them still works, it goes on waiting", str(view()))
        h.go(slow)
        another_run(run)
        entry = h.entries("workroom.restart")[-1]["detail"]
        v = h.task(slow)
        check(states(v) == ["done"] and "the slow turn ended" in says(v) and entry["cut_turns"] == [] and h.proc.pid == pid,
              "it restarts when the last turn has ended, and cuts nothing", str(states(v)) + str(entry))
        v = h.wait(rested_one, lambda v: idle(v) and len(v["turns"]) == 2)
        u = h.wait(unstarted, lambda v: idle(v) and v["turns"])
        check("sent meanwhile" in says(v) and not v["queued"] and "the first turn" in says(u) and len(u["turns"]) == 1 and not u["task"]["starts_after_restart"],
              "after it the message is sent and the kept task starts, each by itself", str(says(v)) + str(says(u)))
        v = h.wait(failed, lambda v: idle(v) and not v["queued"])
        check(states(v) == ["failed", "done", "done"] and [x for x in says(v) if x in ("promised", "held back")] == ["promised", "held back"],
              "so is one behind a message that a failed turn keeps back, and that one goes once a turn went well", f"{states(v)} {says(v)}")
        v = h.wait(flow, lambda v: v["task"]["step"] == "end" and rested(v))
        check(states(v) == ["done", "done"] and entry["running_turns"] == 0,
              "a workflow whose step would have started an agent meanwhile goes on with it after the restart", str(states(v)))

        # ------------------------------------------------------------------ a check that runs is waited for
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked = h.new_task(p, "writenow a.txt a\nsay wrote", title="Checked", mode="accept-edits", start=True)
        h.wait(checked, lambda v: idle(v) and v["turns"])
        # The check that comes by itself after the turn: one asked for here too would be a second one.
        until(lambda: (h.task(checked)["check"] or {}).get("state") == "running", "the check to run after the turn", 60, 0.05)
        gate = f"c{h.task(checked)['check']['id']}"
        at_gate(h, gate)
        run = view()["run"]
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        open_gate(h, gate)
        another_run(run)
        c =h.task(checked)["check"]
        check([x["what"] for x in w["at_work"]] == ["check"] and c["state"] == "passed" and len(h.entries("check.run", task=checked)) == 1,
              "a check that runs is waited for, and is not run a second time", str(w) + str(c)[:300])
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ called off
        slow = h.new_task(p, "say at work\nwaitfor go\nsay not cut", title="Slow again", start=True)
        working(slow)
        run = view()["run"]
        h.ok("POST", "/api/restart")
        late = h.new_task(p, "say started after all", title="Kept, then let go", start=True)
        h.prompt(rested_one, "say sent, then let go")
        check(h.task(late)["turns"] == [], "while it waits, nothing starts")
        off = h.ok("POST", "/api/restart/cancel")
        v = h.wait(late, lambda v: idle(v) and v["turns"])
        x = h.wait(rested_one, lambda v: idle(v) and len(v["turns"]) == 3)
        check(off["waiting"] is None and "sent, then let go" in says(x) and states(h.task(slow)) == ["running"],
              "called off, what was kept starts at once, beside the turn that still runs", str(off) + str(says(x)))
        h.go(slow)
        v = h.wait(slow, idle)
        time.sleep(1)
        check(states(v) == ["done"] and view()["run"] == run and h.call("POST", "/api/restart/cancel")[0] == 409, "and Workroom does not restart")

        # ------------------------------------------------------------------ the time set is up
        h.ok("POST", "/api/settings", {"key": "restart.wait_minutes", "value": "1"})
        check(h.call("POST", "/api/settings", {"key": "restart.wait_minutes", "value": "soon"})[0] == 400, "how long it waits is a setting, checked as any")
        slow = h.new_task(p, "sleepfirst 60\nheard\nsay went on", title="Too slow", start=True)
        working(slow)
        run = view()["run"]
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        another_run(run)
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        why = "Workroom was restarted on purpose, after it had waited 1 minute for running turns to end"
        entry = h.entries("workroom.restart")[-1]["detail"]
        check(w["until"] - w["since"] == MINUTE and v["turns"][0]["ended_ts"] >= w["until"] and states(v) == ["interrupted", "done"] and v["turns"][0]["cut_why"] == why and entry["cut_turns"] == [v["turns"][0]["id"]],
              "a turn that has not ended when the time is up is cut, and keeps why; the record names it", f"{w} {v['turns']} {entry}")
        check(any(why in n and "was cut here" in n for n in notes(v)), "the task's conversation tells the person so", str(notes(v)))
        check(any(why in s for s in says(v)) and "went on" in says(v), "its agent is told so too, and goes on by itself", str(says(v)))

        # ------------------------------------------------------------------ now
        slow = h.new_task(p, "sleepfirst 60\nsay went on", title="Cut now", start=True)
        working(slow)
        run = view()["run"]
        said =h.ok("POST", "/api/restart", {"now": True})
        another_run(run)
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        check(said["restarting"] is True and states(v) == ["interrupted", "done"] and "without waiting" in v["turns"][0]["cut_why"],
              "now restarts at once, and the turn it cut says that nothing was waited for", str(said) + str(v["turns"])[:300])

        # ------------------------------------------------------------------ a turn whose files are still being copied
        def start_slowly(title, prompt):
            """Starts a task whose files are being copied until `slow_start` is taken away, and comes back while they are."""
            t = h.new_task(p, prompt, title=title)
            slow_start.write_text("")
            def ask():
                try:
                    h.call("POST", f"/api/tasks/{t}/start")
                except OSError:
                    pass  # Workroom restarted before it answered
            threading.Thread(target=ask, daemon=True).start()
            until(lambda: slow_start.read_text() == "waits", "the copying to begin", 20, 0.05)
            return t
        t = start_slowly("Stopped at a slow start", "say never")
        status, said = h.call("POST", f"/api/tasks/{t}/stop")
        slow_start.unlink()
        v = h.wait(t, lambda v: idle(v) and v["turns"])
        check(status == 200 and states(v) == ["stopped"] and "never" not in says(v),
              "Stop while a turn's files are still being copied stops it: its program never starts", f"{status} {said} {states(v)} {says(v)}")
        t = start_slowly("Waited for at a slow start", "say waited for")
        run = view()["run"]
        w = h.ok("POST", "/api/restart", {"wait_minutes": 15})["restart"]["waiting"]
        slow_start.unlink()
        another_run(run)
        v = h.task(t)
        check([x["task"] for x in w["at_work"]] == [t] and states(v) == ["done"], "a restart waits for a turn whose files are still being copied", str(w) + str(states(v)))
        t = start_slowly("Cut at a slow start", "waitfor go\nsay not lost")
        run = view()["run"]
        h.ok("POST", "/api/restart", {"now": True})
        slow_start.unlink()  # not before the restart is asked for: that waits for the copying, and then cuts the turn
        another_run(run)
        # Its agent waits, so that no machine is quick enough to end the turn before the cut. It is let go when it has
        # begun again: when it says something after the note of the cut.
        def begun_again(v):
            kinds = [e["kind"] if "was cut here" not in str(e["data"].get("text", "")) else "cut" for e in v["events"]]
            return "cut" in kinds and "say" in kinds[kinds.index("cut"):]
        h.wait(t, begun_again)
        h.go(t)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(states(v) == ["interrupted", "done"] and "not lost" in says(v), "one that a restart now cuts there is not lost: it goes on after it", str(states(v)) + str(says(v)))

        # ------------------------------------------------------------------ a crash is not on purpose; what is refused
        slow = h.new_task(p, "sleepfirst 60\nheard\nsay went on", title="Crashed", start=True)
        working(slow)
        h.kill(signal.SIGKILL)
        h.start()
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        check(states(v) == ["interrupted", "done"] and not v["turns"][0]["cut_why"] and not any("on purpose" in s for s in says(v)),
              "a turn that a crash cut is not said to be cut on purpose", str(v["turns"][0]))
        got = [h.call("POST", "/api/restart", b)[0] for b in ({"wait_minutes": "5"}, {"wait_minutes": 1441}, {"service": "workroom"})]
        check(got == [400, 400, 409] and view()["waiting"] is None,
              "a wait that is no number of minutes is refused, and so is a service that does not run this Workroom", str(got))
    except Exception as e:
        check(False, "the restart_waits part ran to its end", repr(e)[:600])
