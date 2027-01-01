"""The flow check's `restart_cuts` part, in a Workroom of its own: `flow.py WORKROOM --only restart_cuts` runs it alone.
What the parts share is in flowlib.py."""
import http.client, pathlib, shutil, signal, subprocess
from flowlib import at_gate, check, CONSENT, FAKE_ACP, GATE, idle, new_repo, open_gate, says, until, Workroom, WORKROOM

# Seconds each minute of the settings lasts in this part's Workroom, and the minutes a restart waits for commands.
MINUTE, WAIT = 2, 2


# fits: crates/workroom/src/engine/cuts.rs crates/workroom/src/engine/stopping.rs crates/workroom/src/programs.rs
# seconds: 70
def restart_cuts(base, others):
    """One long turn over many restarts: each asked for cuts it and it goes on by itself each time; the next one says
    how often it was cut and waits for a check that runs, not for the turn. Until the restart, what starts uses the
    programs this Workroom started with although an update's are in place. A stop Workroom is told of is no fault of
    the turn's. A question a restart cut is asked again. (Three crashes in a row, which leave the turn to the person,
    are in flow_walk.py.)"""
    try:
        cfg = base / "rc-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        # The second line is a setting an earlier version had: a file that still holds it is read, and it does nothing.
        cfg.write_text(f"[restart]\nwait_minutes = {WAIT}\nwait_longer_minutes = 10\n\n"
                       f'[agent]\nkinds = "other"\n\n[accounts.other]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp"\n')
        # The programs in a folder of their own, so that an update can replace them under the running Workroom.
        there = base / "rc-program"; there.mkdir()
        from_ = pathlib.Path(WORKROOM).parent
        for name in ("workroom", "workroom-fence"):
            shutil.copy2(from_ / name, there / name)
        # Copied here, as an installed Workroom does it: this part is about those copies.
        h = Workroom(base / "h-rc", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MINUTE_SECS": str(MINUTE), "WORKROOM_TEST_PROGRAMS_LINKED": ""})
        h.program = there / "workroom"
        # A sandbox program that is a link is refused at the start, not copied and run from the copy.
        linked = base / "rc-linked"; linked.mkdir()
        shutil.copy2(there / "workroom", linked / "workroom")
        (linked / "workroom-fence").symlink_to(there / "workroom-fence")
        subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(base / "h-rc-linked")], env=h.env, check=True, capture_output=True)
        try:
            got = subprocess.run([str(linked / "workroom"), "start", "--home", str(base / "h-rc-linked"), "--port", "0"], env=h.env, capture_output=True, text=True, timeout=30)
            refused = got.returncode != 0 and "with no link in it" in got.stderr
        except subprocess.TimeoutExpired:
            got, refused = "it started and ran", False
        check(refused, "a start whose installed sandbox program is a link is refused, and says why", str(got)[-900:])

        h.start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rc"))})["id"]
        states = lambda v: [t["state"] for t in v["turns"]]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        view = lambda: h.call("GET", "/api/restart")[1]
        # Its turn number `n` runs, and its agent has said its word in it.
        at_work = lambda t, n: h.wait(t, lambda v: states(v)[-1:] == ["running"] and len(v["turns"]) == n and says(v).count("on it") >= n)

        def again(body, secs=60):
            """Asks for a restart and waits until Workroom has started again."""
            before = view()["run"]
            h.restart_now(body)
            back(before, secs)

        def back(before, secs=60):
            def up():
                try:
                    return view()["run"] != before and not h.cut_work()
                except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
                    return False
            until(up, "Workroom to have started again", secs, 0.1)

        def shown(t):
            port = h.url.rsplit(":", 1)[1]
            return subprocess.run([WORKROOM, "task", "show", str(t), "--port", port], env=h.env, capture_output=True, text=True).stdout

        # ------------------------------------------------------------------ three restarts asked for, one long turn
        long = h.new_task(p, "say on it\nsleep 90\nsay the long turn ended", title="Long", start=True)
        at_work(long, 1)
        for n in (2, 3, 4):
            again({"now": True})
            v = at_work(long, n)
            check(states(v) == ["interrupted"] * (n - 1) + ["running"], f"cut by {n - 1} restarts in a row that were asked for, the turn runs again by itself", str(states(v)))
        check(not [x for x in h.ok("GET", "/api/notices")["notices"] if x["task_id"] == long], "and the bell asks nothing of the person")
        said = shown(long)
        check("working" in said and "3 times in a row now; it goes on by itself" in said, "workroom task show says how often it was cut, and that it goes on", said)

        # ------------------------------------------------------------------ the next one waits for a check, not for the turn
        # An update has put its files in place, and its sandbox program cannot even run: what starts before the restart
        # must not use it.
        for name in ("workroom", "workroom-fence"):
            (there / f"{name}.new").write_text("#!/bin/sh\nexit 9\n"); (there / f"{name}.new").chmod(0o755)
            (there / f"{name}.new").rename(there / name)
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked"})
        new = h.new_task(p, "writenow new.txt x\nsay started meanwhile", title="New", mode="accept-edits", start=True)
        v = h.wait(new, lambda v: idle(v) and v["turns"])
        until(lambda: (h.task(new)["check"] or {}).get("state") == "running", "the check to run after the turn", 60, 0.05)
        gate = f"c{h.task(new)['check']['id']}"
        at_gate(h, gate)
        check(states(v) == ["done"] and "started meanwhile" in says(v),
              "before the restart is asked for, a turn and a check start in sandboxes of the program this Workroom started with", str(v["turns"])[:300])
        # An agent other than Claude Code: Workroom's program holds the Node debugger's port in its sandbox and then
        # becomes the agent, so with the installed file shown there the agent would not start.
        other = h.new_task(p, "say the other agent started", title="Other", kind="other", start=True)
        v = h.wait(other, lambda v: idle(v) and v["turns"])
        check(states(v) == ["done"] and "the other agent started" in "\n".join(says(v)).splitlines(),
              "and so does a turn of an agent that is not Claude Code, whose sandbox is shown this start's own Workroom too", str(v["turns"])[:600] + str(notes(v))[-600:])
        w = h.ok("POST", "/api/restart", {"wait_minutes": 30})["restart"]["waiting"]
        work = {x["task"]: x for x in w["at_work"]}
        check(w["until"] - w["since"] == 30 * MINUTE and w["update"] is True and work[long]["cuts"] == 3 and work[long]["waited"] is False
              and work[new]["waited"] is True and work[new]["runs"] == "The project's check",
              "the next restart says how often the turn was cut, and that it waits for the check that runs and not for the turn", str(w))
        said = shown(long)
        check("It waits for commands that run, not for turns" in said and "goes on by itself after the restart" in said and "It was cut 3 times before." in said,
              "workroom task show says that the turn is not waited for, how often it was cut, and that it goes on by itself", said)
        said = shown(new)
        check("for what this task runs now" in said, "and of the task with the check, that it is waited for", said)
        late = h.new_task(p, "say started after it", title="Late", start=True)
        check(h.task(late)["turns"] == [], "while it waits no new turn starts")

        # ------------------------------------------------------------------ minutes for this one restart
        same = h.ok("POST", "/api/restart", {"wait_minutes": 45})["restart"]["waiting"]
        check(same["until"] == w["until"], "asked for again with more minutes, the time that was said first holds", str(same))
        sooner = h.ok("POST", "/api/restart", {"wait_minutes": 20})["restart"]["waiting"]
        check(sooner["since"] == w["since"] and sooner["until"] < w["until"], "asked for again with fewer, it is sooner", str(sooner))
        h.ok("POST", "/api/restart/cancel")
        h.wait(late, lambda v: idle(v) and "started after it" in says(v))
        w = h.ok("POST", "/api/restart", {"wait_minutes": 20, "at_most_minutes": 15})["restart"]["waiting"]
        check(w["until"] - w["since"] == 15 * MINUTE, "at most so many minutes holds whatever else is said", str(w))
        h.ok("POST", "/api/restart/cancel")
        got = [h.call("POST", "/api/restart", {"at_most_minutes": m})[0] for m in ("5", 1441)]
        check(got == [400, 400] and view()["waiting"] is None, "what is no number of minutes is refused", str(got))

        # ------------------------------------------------------------------ the check ends, and the turn is cut once more
        for name in ("workroom", "workroom-fence"):
            shutil.copy2(from_ / name, there / f"{name}.new"); (there / f"{name}.new").rename(there / name)
        run = view()["run"]
        h.ok("POST", "/api/restart", {"wait_minutes": 30})
        open_gate(h, gate)
        back(run)
        cut = h.entries("workroom.restart")[-1]["detail"]
        v = at_work(long, 5)
        check(cut["waited_s"] < 30 * MINUTE and cut["cut_commands"] == [] and states(v) == ["interrupted"] * 4 + ["running"] and h.task(new)["check"]["state"] == "passed",
              "when the check has ended Workroom restarts, long before its time is up: the turn is cut once more, and goes on after it", str(cut) + str(states(v)))
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ told to stop, which is no fault of the turn's
        for n in (6, 7, 8):
            # (Not SIGINT: a shell that runs this part in the background has it ignored, and Workroom keeps to that.)
            h.kill(signal.SIGTERM if n != 7 else signal.SIGHUP)
            h.start()
            v = at_work(long, n)
        check(states(v) == ["interrupted"] * 7 + ["running"] and all("told to stop" in t["cut_why"] for t in v["turns"][4:7]),
              "a stop that Workroom is told of is written on the turn, and does not count against it", str([t["cut_why"] for t in v["turns"]]))
        h.ok("POST", f"/api/tasks/{long}/stop"); h.wait(long, idle)

        # ------------------------------------------------------------------ a turn that waits for the person's answer
        asks = h.new_task(p, "say on it\nask Which one?|This|That\nsay thanks", title="Asks", start=True)
        h.wait(asks, lambda v: v["permissions"])
        again({"now": True})
        v = h.wait(asks, lambda v: len(v["turns"]) == 2 and v["permissions"])
        check('You had asked the person this' in v["turns"][1]["prompt"] and '"Which one?"' in v["turns"][1]["prompt"]
              and any("waited for your answer, and the question went with it" in n for n in notes(v)),
              "a question a restart cut is asked again, and the agent is told that it went unanswered", v["turns"][1]["prompt"][:500])
        h.ok("POST", f"/api/tasks/{asks}/stop"); h.wait(asks, idle)

        # ------------------------------------------------------------------ a check's result the agent had not read yet
        # An agent's own check ended, and Workroom restarted before the agent asked for the result. The line of runs is
        # gone with the restart; `wait_for` still gives the result, from what the conversation kept of it.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked"})
        reads = h.new_task(p, 'say on it\nwrs [["run_check", {"command": "echo kept-result"}]]\nsay made', title="Reads later", start=True)
        ended = lambda v: [e["data"]["check_try"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_try") in ("passed", "failed", "unsure", "error")]
        h.wait(reads, lambda v: idle(v) and ended(v))
        # The turn that the restart cuts is one of its own: started again, it must not make a run 1 of its own.
        h.prompt(reads, "waitfor go\nsay never")
        h.wait(reads, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
        again({"now": True})
        h.wait(reads, lambda v: len(v["turns"]) == 3)
        h.ok("POST", f"/api/tasks/{reads}/stop"); h.wait(reads, idle)
        h.prompt(reads, 'wrs [["wait_for", {"run": 1, "seconds": 5}]]\nsay read it')
        v = h.wait(reads, lambda v: "read it" in says(v))
        told = [s for s in says(v) if "Run 1 ended a while ago, or before Workroom was started again" in s]
        check(ended(v) == ["passed"] and told and "kept-result" in told[-1] and "there is no run 1" not in str(says(v)),
              "a check of the agent's that ended before a restart still gives its result to wait_for afterwards", str(says(v))[-900:])
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})

        # ------------------------------------------------------------------ an agent that answers its team chat
        for name in ("Alpha", "Beta"):
            h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude", "instructions": f"{name.lower()}-rule"})
        made = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Launch"})
        rid, chat = made["room"]["id"], made["agents"][0]["task"]
        room = lambda: h.ok("GET", f"/api/rooms/{rid}")
        h.ok("POST", f"/api/rooms/{rid}/say", {"text": "@alpha\nsay on it\nsleepfirst 60\nsay the chat's answer"})
        h.wait(chat, lambda v: "on it" in says(v))
        again({"now": True})
        until(lambda: any(l["who"] == "agent" and "the chat's answer" in l["text"] for l in room()["lines"]), "the agent's answer in the chat", 40)
        lines = [l["text"] for l in room()["lines"]]
        check(any("asked again by itself" in l for l in lines) and not any("lost" in l for l in lines),
              "an agent cut while it answered its team chat is asked again by itself", str(lines))
    except Exception as e:
        check(False, "the restart_cuts part ran to its end", repr(e)[:900])
