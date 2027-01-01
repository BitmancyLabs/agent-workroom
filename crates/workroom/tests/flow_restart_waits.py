"""The flow check's `restart_waits` part, in a Workroom of its own: `flow.py WORKROOM --only restart_waits` runs it alone.
What the parts share is in flowlib.py."""
import http.client, json, signal, threading, time
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, rested, says, step_yaml, until, workflow_yaml, Workroom

# Seconds each minute of restart.wait_minutes lasts in this part's Workroom.
MINUTE = 6


# seconds: 42
def restart_waits(base, others):
    """A restart asked for while work runs waits for the commands that take long and run then (here: a project's check),
    not for turns: no turn and no such command starts meanwhile, what would have started does so after it, and a turn
    that still runs when the command has ended is cut, told so, and goes on by itself. Each of the minutes is MINUTE
    seconds here (WORKROOM_TEST_MINUTE_SECS, debug builds only)."""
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
        at_work = lambda w: {x["task"]: (x["what"], x["runs"], x["waited"]) for x in w["at_work"]}
        WHY = "Workroom was restarted on purpose. A restart waits for commands that take long, not for turns"

        def another_run(before, secs=60):
            def up():
                try:
                    return view()["run"] != before and not h.cut_work()
                except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
                    return False
            until(up, "Workroom to have started again", secs, 0.1)

        def begun_again(v):
            """A turn that was cut has begun again: its agent says something after the note of the cut."""
            kinds = [e["kind"] if "was cut here" not in str(e["data"].get("text", "")) else "cut" for e in v["events"]]
            return "cut" in kinds and "say" in kinds[kinds.index("cut"):]

        def check_at_gate(title):
            """A task whose turn has ended and whose check, which comes by itself after it, runs and stands at its gate."""
            t = h.new_task(p, f"writenow {title.lower().replace(' ', '-')}.txt a\nsay wrote", title=title, mode="accept-edits", start=True)
            h.wait(t, lambda v: idle(v) and v["turns"])
            until(lambda: (h.task(t)["check"] or {}).get("state") == "running", "the check to run after the turn", 60, 0.05)
            gate = f"c{h.task(t)['check']['id']}"
            at_gate(h, gate)
            return t, gate

        # ------------------------------------------------------------------ it waits for the command, not for the turns
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            "two", "one", step_yaml("one", "One", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: two"]}),
            step_yaml("two", "Two", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: end"]}), step_yaml("end", "End", "done"))})
        rested_one = h.new_task(p, "say ready", title="Rests", start=True)
        h.wait(rested_one, idle)
        # A turn that fails keeps back what was written while it ran, until the person has looked.
        failed = h.new_task(p, "waitfor go\nfail", title="Failed", start=True)
        h.prompt(failed, "say held back")
        h.go(failed)
        h.wait(failed, lambda v: idle(v) and states(v) == ["failed"])
        check(len(h.task(failed)["queued"]) == 1, "a message written while a turn ran that failed waits", str(h.task(failed)["queued"]))
        slow = h.new_task(p, "say at work\nwaitfor go\nheard\nsay the slow turn ended", title="Slow", start=True)
        flow = h.new_task(p, "say at work\nwaitfor go\nsay a step ended", title="In steps", workflow="two")
        unstarted = h.new_task(p, "say the first turn", title="Not started")
        working(slow); working(flow)
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked, gate = check_at_gate("Checked")
        run, pid = view().get("run"), h.proc.pid
        said = h.ok("POST", "/api/restart")
        w = said.get("restart", {}).get("waiting") or {}
        check(said["restarting"] is False and w and w["for"] == "commands" and w["until"] - w["since"] == 10 * MINUTE
              and at_work(w) == {slow: ("turn", "", False), flow: ("turn", "", False), checked: ("check", "The project's check", True)},
              "a restart asked for while a check runs does not happen at once: it says that it waits for the check and not for the turns, and for 10 minutes at most", str(said))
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
        # A turn goes on meanwhile, and ends: the step after it would start an agent, which is kept.
        h.go(flow)
        h.wait(flow, lambda v: states(v) == ["done"])
        until(lambda: at_work(view()["waiting"]) == {slow: ("turn", "", False), checked: ("check", "The project's check", True)}, "the turn that ended to be gone from what it would cut")
        check(view()["run"] == run, "while the check still runs, it goes on waiting, whatever the turns do", str(view()))
        open_gate(h, gate)
        another_run(run)
        entry = h.entries("workroom.restart")[-1]["detail"]
        c = h.task(checked)["check"]
        check(c["state"] == "passed" and len(h.entries("check.run", task=checked)) == 1 and h.proc.pid == pid,
              "it restarts when the check has ended, which is not run a second time", str(c)[:300])
        h.wait(slow, begun_again)
        v = h.task(slow)
        check(entry["cut_turns"] == [v["turns"][0]["id"]] and entry["cut_commands"] == [] and states(v)[0] == "interrupted" and v["turns"][0]["cut_why"] == WHY,
              "the turn that still ran is not waited for: it is cut, and keeps why; the record names it", f"{entry} {v['turns']}")
        check(any(WHY in n and "was cut here" in n for n in notes(v)), "the task's conversation tells the person so", str(notes(v)))
        h.go(slow)
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        check(states(v) == ["interrupted", "done"] and any(WHY in s for s in says(v)) and "the slow turn ended" in says(v),
              "its agent is told so too, and goes on by itself", str(says(v)))
        v = h.wait(rested_one, lambda v: idle(v) and len(v["turns"]) == 2)
        u = h.wait(unstarted, lambda v: idle(v) and v["turns"])
        check("sent meanwhile" in says(v) and not v["queued"] and "the first turn" in says(u) and len(u["turns"]) == 1 and not u["task"]["starts_after_restart"],
              "after it the message is sent and the kept task starts, each by itself", str(says(v)) + str(says(u)))
        v = h.wait(failed, lambda v: idle(v) and not v["queued"])
        check(states(v) == ["failed", "done", "done"] and [x for x in says(v) if x in ("promised", "held back")] == ["promised", "held back"],
              "so is one behind a message that a failed turn keeps back, and that one goes once a turn went well", f"{states(v)} {says(v)}")
        v = h.wait(flow, lambda v: v["task"]["step"] == "end" and rested(v))
        check(states(v) == ["done", "done"],
              "a workflow whose step would have started an agent meanwhile goes on with it after the restart", str(states(v)))
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ with no command that runs, it does not wait
        slow = h.new_task(p, "say at work\nwaitfor go\nsay not lost either", title="Only a turn", start=True)
        working(slow)
        run = view()["run"]
        said = h.restart_now({})
        another_run(run)
        h.wait(slow, begun_again)
        h.go(slow)
        v = h.wait(slow, lambda v: idle(v) and len(v["turns"]) == 2)
        check((said is None or said["restarting"] is True) and states(v) == ["interrupted", "done"] and v["turns"][0]["cut_why"] == WHY and "not lost either" in says(v),
              "where only turns run, a restart happens at once: the turn is cut and goes on", str(said) + str(v["turns"])[:300])

        # ------------------------------------------------------------------ called off
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked, gate = check_at_gate("Called off")
        run = view()["run"]
        h.ok("POST", "/api/restart")
        late = h.new_task(p, "say started after all", title="Kept, then let go", start=True)
        h.prompt(rested_one, "say sent, then let go")
        check(h.task(late)["turns"] == [], "while it waits, nothing starts")
        off = h.ok("POST", "/api/restart/cancel")
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
        v = h.wait(late, lambda v: idle(v) and v["turns"])
        x = h.wait(rested_one, lambda v: idle(v) and len(v["turns"]) == 3)
        check(off["waiting"] is None and "sent, then let go" in says(x) and h.task(checked)["check"]["state"] == "running",
              "called off, what was kept starts at once, beside the check that still runs", str(off) + str(says(x)))
        open_gate(h, gate)
        until(lambda: h.task(checked)["check"]["state"] == "passed", "the check to end", 60, 0.05)
        time.sleep(1)
        check(view()["run"] == run and h.call("POST", "/api/restart/cancel")[0] == 409, "and Workroom does not restart")

        # ------------------------------------------------------------------ what comes due while it waits
        # An agent's own check that is asked for meanwhile does not begin, its agent is told why, and it begins when the
        # restart is called off. A workflow's command is held back too (after a restart: flow_command_waits.py).
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            "commands", "one", step_yaml("one", "One", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: two"]}),
            step_yaml("two", "Two", "active", on={"enter": [f"run_command: {{ run: {json.dumps(['echo', 'stepped'])}, timeout: 60 }}"]}, outcomes={"ok": "end", "failed": "end"}),
            step_yaml("end", "End", "done"))})
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked, gate = check_at_gate("While it waits")
        own = h.new_task(p, 'say at work\nwaitfor go\nwrs [["run_check", {"command": "touch one.txt"}]]\nwrs [["run_check", {"command": "touch two.txt"}]]\nwrs [["wait_for", {"run": 1, "seconds": 300}]]\nwrs [["wait_for", {"run": 2, "seconds": 300}]]\nsay had its checks',
                         title="Asks for a check", start=True)
        steps = h.new_task(p, "say at work\nwaitfor go\nsay a step ended", title="Runs a command", workflow="commands")
        working(own); working(steps)
        run = view()["run"]
        h.ok("POST", "/api/restart", {"wait_minutes": 30})
        tries = lambda: [e["data"]["check_try"] for e in h.task(own)["events"] if e["kind"] == "note" and e["data"].get("check_try") and e["data"].get("run") == 1]
        h.go(own)
        until(lambda: any("Run 2 does not begin now: Workroom is about to restart" in s for s in says(h.task(own))), "the agent to be told that its checks are held back")
        v = h.task(own)
        second = [s for s in says(v) if "Run 2 does not begin now" in s][-1]
        check(tries() == ["room"] and any("Run 1 does not begin now: Workroom is about to restart" in s for s in says(v))
              and any("Workroom is about to restart, so it does not begin now" in n for n in notes(v)) and not h.entries("check.tried", task=own)
              and (v["task"]["command_waits"] or {}).get("words", "").startswith("The agent's check does not start now: Workroom is about to restart"),
              "an agent's check asked for while a restart waits does not begin, and its agent, the conversation and the task say why", str(says(v)) + str(notes(v)))
        check("It stands behind run 1 (`touch one.txt`), which does not begin now either" in second and "After a restart it is not made: ask for it again with run_check then" in second
              and "begins by itself once run 1" not in second,
              "a second check behind it is told the same, and not that it begins when the first is over", second)
        h.go(steps)
        words = lambda: (h.task(steps)["task"]["command_waits"] or {}).get("words", "")
        until(words, "the workflow's command to wait", 60, 0.05)
        time.sleep(1.5)  # one that would start has the time to
        w = view()
        check(w["run"] == run and w["waiting"] is not None and words().startswith("The workflow's command does not start now: Workroom is about to restart")
              and not h.acted(steps, "run_command") and h.task(steps)["task"]["step"] == "two",
              "a workflow's command that comes due while a restart waits does not start, and says why", words() + str(w)[:300])
        h.ok("POST", "/api/restart/cancel")
        h.wait(steps, lambda v: v["task"]["step"] == "end", secs=60)
        check([e["detail"]["result"] for e in h.acted(steps, "run_command")] == ["ok"], "called off, it runs, and its workflow goes on", str(h.acted(steps, "run_command"))[:300])
        v = h.wait(own, lambda v: idle(v) and "had its checks" in says(v), secs=60)
        check(tries() == ["room", "running", "passed"] and len(h.entries("check.tried", task=own)) == 2 and any("`touch one.txt` passed" in s for s in says(v)),
              "called off, the agent's check begins by itself, and its agent has the result", str(tries()) + str(says(v))[-400:])
        open_gate(h, gate)
        until(lambda: h.task(checked)["check"]["state"] == "passed", "the check to end", 60, 0.05)
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ the time set is up
        h.ok("POST", "/api/settings", {"key": "restart.wait_minutes", "value": "1"})
        check(h.call("POST", "/api/settings", {"key": "restart.wait_minutes", "value": "soon"})[0] == 400, "how long it waits is a setting, checked as any")
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        checked, gate = check_at_gate("Too slow")
        run = view()["run"]
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        another_run(run)
        entry = h.entries("workroom.restart")[-1]["detail"]
        check(w["until"] - w["since"] == MINUTE and entry["waited_s"] >= MINUTE and entry["cut_commands"] == [checked] and entry["cut_turns"] == [],
              "a check that has not ended when the time is up is cut; the record names its task", f"{w} {entry}")
        until(lambda: (h.task(checked)["check"] or {}).get("state") == "running" and f"c{h.task(checked)['check']['id']}" != gate, "the check to run again after the restart", 60, 0.05)
        again = f"c{h.task(checked)['check']['id']}"
        at_gate(h, again)
        open_gate(h, again)
        until(lambda: h.task(checked)["check"]["state"] == "passed" and h.entries("check.run", task=checked), "the check that runs again to end, and to be in the record", 60, 0.05)
        check(any("Workroom was restarted before the check had ended: it runs again." in n for n in notes(h.task(checked))) and len(h.entries("check.run", task=checked)) == 1,
              "a check that was cut runs again by itself, and its task says so", str(notes(h.task(checked))))
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ now
        slow = h.new_task(p, "sleepfirst 60\nsay went on", title="Cut now", start=True)
        working(slow)
        run = view()["run"]
        said = h.restart_now({"now": True})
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
        v = h.wait(t, lambda v: idle(v) and v["turns"] and states(v)[-1] == "done")
        check(at_work(w) == {t: ("turn", "", True)} and "waited for" in says(v),
              "a restart waits for a turn whose files are still being copied, until it is a turn; cut then or not, it is not lost", str(w) + str(states(v)))
        t = start_slowly("Cut at a slow start", "waitfor go\nsay not lost")
        run = view()["run"]
        h.restart_now({"now": True})
        slow_start.unlink()  # not before the restart is asked for: that waits for the copying, and then cuts the turn
        another_run(run)
        # Its agent waits, so that no machine is quick enough to end the turn before the cut. It is let go when it has
        # begun again.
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
