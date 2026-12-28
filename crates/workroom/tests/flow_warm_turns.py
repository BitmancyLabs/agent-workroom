"""The flow check's `warm_turns` part, in a Workroom of its own: `flow.py WORKROOM --only warm_turns` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, signal, time
from flowlib import check, FAKE_ACP, idle, new_repo, processes_of, record_of, says, until, Workroom


def states_of(pids):
    """Each process's state letter, as /proc says it; gone ones are left out."""
    got = {}
    for pid in pids:
        try:
            text = pathlib.Path(f"/proc/{pid}/stat").read_text()
        except OSError:
            continue
        got[pid] = text[text.rfind(")") + 2]
    return got


def ran_as(view):
    """The run's name and the prompt count the stand-in said for each `pid` line, in order."""
    found = []
    for line in "\n".join(says(view)).splitlines():
        if line.startswith("process "):
            run, _, rest = line[len("process "):].partition(", prompt ")
            found.append((run, int(rest.split(" ")[0])))
    return found


# Seconds each minute of agent.warm_minutes lasts in this part's Workroom: long enough that a program is still kept
# between two turns sent one after the other under load.
MINUTE = 15


# seconds: 21
def warm_turns(base, others):
    """agent.warm_minutes: an agent's program kept ready between turns, held still, for the next turn in the same task;
    ended when what it was started with changes, when the task is finished, and after the minutes set. Each of the
    minutes is MINUTE seconds here (WORKROOM_TEST_MINUTE_SECS, debug builds only)."""
    def part(fn):
        try:
            fn()
        except Exception as e:
            check(False, f"a part of the warm-turn checks could not run to its end: {fn.__doc__}", f"{type(e).__name__}: {str(e)[:300]}")

    home, repo, cfg = base / "h-warm", new_repo(base / "repo-warm"), base / "warm-settings" / "config.toml"
    h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MINUTE_SECS": str(MINUTE)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def mine():
        """The agent programs of this Workroom's sessions now (their environment names its home), with their states."""
        return states_of([pid for pid, cmd in processes_of(home, h) if "fake_claude" in cmd])

    def off():
        """with the setting off, as by default, every turn starts its program afresh and nothing is left running"""
        t = h.new_task(project, "pid", title="Cold", start=True)
        h.wait(t, idle)
        h.prompt(t, "pid")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        runs = ran_as(v)
        check(len(runs) == 2 and runs[0][1] == 1 and runs[1][1] == 1 and runs[0][0] != runs[1][0],
              "with agent.warm_minutes off, each turn is a new run of the program", str(runs))
        check(until(lambda: not mine() or None, "the cold turns' programs to end", 10) is None or not mine(),
              "and none is left running between turns", str(mine()))

    def kept():
        """kept ready: held still between turns, the next turn goes on in the same run, nothing runs meanwhile"""
        status, said = h.call("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "61"})
        check(status == 400, "more than an hour is refused", str(said))
        h.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "1"})
        t = h.new_task(project, "pid\nticker ticks.txt", title="Warm", start=True)
        v = h.wait(t, idle)
        check(v["turns"][-1]["state"] == "done" and v["turns"][-1]["outcome"] == "finished",
              "a turn whose program is kept ends as a finished one", str(v["turns"])[:300])
        ends = record_of(h, t, "turn.end")
        check(ends and ends[-1].get("kept_ready") is True, "the record says the program was kept ready", str(ends)[-300:])
        sid = v["sessions"][0]["id"]
        work = home / "sessions" / f"s{sid}" / "work" / "ticks.txt"
        wt = pathlib.Path(v["task"]["worktree"])
        check((wt / "ticks.txt").exists(), "what the agent's process wrote before its turn ended was brought out and committed")
        held = mine()
        check(held and all(s in "Tt" for s in held.values()),
              "between turns the kept program is there, and stopped", str(held))
        # The process the agent left running wrote every tenth of a second while the turn ran. Held, it writes nothing.
        before = work.stat().st_size
        time.sleep(1.5)
        check(work.stat().st_size == before, "nothing in the sandbox runs between turns: a process the agent left writes nothing",
              f"{before} -> {work.stat().st_size}")
        started = time.time()
        h.prompt(t, "pid\nthinkhidden 2")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        runs = ran_as(v)
        notes = [e["data"] for e in v["events"] if e["kind"] == "note"]
        check(len(runs) == 2 and runs[1] == (runs[0][0], 2),
              "the next turn goes on in the same run of the program, which answers its second prompt", str(runs))
        check(any(n.get("kept_ready") for n in notes) and record_of(h, t, "agent.kept_ready"),
              "the page and the record say the agent was kept ready", str(notes)[-400:])
        check(work.stat().st_size > before, "and what was held goes on during that turn")
        check(time.time() - started < 30, "and the turn did not wait for a start", f"{time.time() - started:.1f}s")
        # The kept program says "init" with every message, as Claude Code does: nothing started, so no start is said.
        starts = [n for n in notes if n.get("text", "").startswith("Agent started")]
        check(len(starts) == 1, "only the first turn says the agent started", str(starts))
        # The model thinks with its words hidden, saying only how much as it goes: the page is told, once.
        status = [e["data"] for e in v["events"] if e["kind"] == "status"]
        check(status == [{"thinking": True}], "a model thinking unseen is said as thinking, once", str(status))

        # The task's model changes: the program was started with another, so it ends and the next turn starts one.
        h.ok("POST", f"/api/tasks/{t}/config", {"model": "opus"})
        h.prompt(t, "pid")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        runs = ran_as(v)
        check(len(runs) == 3 and runs[2][1] == 1 and runs[2][0] != runs[1][0],
              "a change of the task's model starts the program afresh", str(runs))
        check(len(mine()) >= 1, "and the new one is kept in its place")

        # Finished: the kept program ends with the task's sandbox.
        status, said = h.finish(t)
        check(status == 200, "the task finishes", str(said))
        check(until(lambda: not mine() or None, "the kept program to end", 15) is None or not mine(),
              "a finished task's kept program is ended", str(mine()))

    def gone():
        """a kept program that was killed between two turns: the next turn starts a new one, and nobody sees a fault"""
        h.ok("POST", "/api/accounts", {"id": "spoken", "kind": "acp", "label": "An ACP agent", "program": FAKE_ACP})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "claude,spoken"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        for kind, program in (("claude", "fake_claude"), ("spoken", "fake_acp")):
            # The stand-in says more after its answer: what waits to be read of it hides nothing.
            t = h.new_task(project, "pid" if kind == "claude" else "used antigravity 1 1 1\nafter\npid", title=f"Killed {kind}", kind=kind, start=True)
            h.wait(t, idle)
            # The agent's own process alone, below the sandbox's, as a machine short of memory picks one.
            its = [pid for pid, cmd in processes_of(home, h) if program in cmd and "bwrap" not in cmd and "workroom-fence" not in cmd]
            for pid in its:
                os.kill(int(pid), signal.SIGKILL)
            h.prompt(t, "pid")
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
            runs, notes = ran_as(v), [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
            check(len(its) >= 1 and v["turns"][-1]["state"] == "done" and len(runs) == 2 and runs[1][1] == 1 and runs[1][0] != runs[0][0]
                  and any("is started again" in n for n in notes) and not any("Broken pipe" in n or "could not write" in n for n in notes),
                  f"a kept program of {kind} that was killed is replaced by a new one, which answers the message",
                  f"{its} {runs} {v['turns'][-1]} {notes[-4:]}"[:900])
            check(len(record_of(h, t, "agent.kept_gone")) == 1, "and the record says so")

    def late_answer():
        """an answer a kept program gave by itself after the turn's own is not taken for the next message's"""
        t = h.new_task(project, "after\npid", title="Speaks late", start=True)
        h.wait(t, idle)
        h.prompt(t, "sleep 1\npid\nsay the real answer")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(says(v)[-1] == "the real answer" and ran_as(v)[-1][1] == 2 and abs(v["turns"][-1]["cost_usd"] - 1.001) < 1e-6,
              "a late answer of a kept program does not end the next turn, and what it cost is counted with that turn", f"{says(v)[-4:]} {v['turns'][-1]}"[:700])

    def ended_at_work():
        """a kept program that ended after it read the next prompt: the prompt is not sent again"""
        for verb, how in (("vanish", "killed"), ("vanishmute", "by itself, without a word")):
            t = h.new_task(project, "pid", title="Ends at work", kind="spoken", start=True)
            h.wait(t, idle)
            h.prompt(t, f"{verb} made.txt")
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
            made = pathlib.Path(v["task"]["worktree"]) / "made.txt"
            check(v["turns"][-1]["state"] == "failed" and made.read_text() == "done\n" and not record_of(h, t, "agent.kept_gone"),
                  f"a kept program that ended with the prompt read ({how}) is not given it again by another", f"{v['turns'][-1]} {made.read_text()!r}"[:600])

    def expires():
        """a kept program unused for agent.warm_minutes is ended"""
        t = h.new_task(project, "pid", title="Left", start=True)
        h.wait(t, idle)
        check(len(mine()) == 1, "kept after its turn", str(mine()))
        gone = until(lambda: not mine(), "the unused program to be ended", MINUTE * 3, every=1)
        check(gone, "after the minutes set unused, it is ended")
        h.prompt(t, "pid")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(ran_as(v)[-1][1] == 1 and v["turns"][-1]["state"] == "done", "and the next turn starts a new one", str(ran_as(v)))

    def failed():
        """a turn that fails is not kept"""
        t = h.new_task(project, "pid", title="Fails", start=True)
        h.wait(t, idle)
        h.prompt(t, "fail")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(v["turns"][-1]["state"] == "failed" and not mine(), "a failed turn leaves no program kept", str(mine()))
        h.prompt(t, "pid")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(ran_as(v)[-1][1] == 1, "the turn after it starts the program afresh", str(ran_as(v)))
        h.call("POST", f"/api/tasks/{t}/discard")

    part(off)
    part(kept)
    part(failed)
    part(expires)
    part(late_answer)
    part(gone)
    part(ended_at_work)
    h.kill(signal.SIGTERM)

    # An ACP agent: kept the same way, and its next turn sends the prompt with no `initialize` and no `session/load`.
    def acp():
        """an ACP agent kept ready: its conversation stays open, and the next turn needs no start or load"""
        home2, repo2 = base / "h-warm-acp", new_repo(base / "repo-warm-acp")
        env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp",
               "WORKROOM_AGENT_LOGIN_FILE": "none", "WORKROOM_AGENT_EGRESS": "", "WORKROOM_AGENT_WARM_MINUTES": "5",
               "WORKROOM_CONFIG": str(base / "warm-acp-settings" / "config.toml")}
        w = Workroom(home2, env).start(); others.append(w)
        p = w.ok("POST", "/api/projects", {"path": str(repo2)})["id"]
        t = w.new_task(p, "pid", title="ACP warm", start=True)
        w.wait(t, idle)
        w.prompt(t, "pid")
        v = w.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        runs = ran_as(v)
        check(len(runs) == 2 and runs[1] == (runs[0][0], 2) and v["turns"][-1]["state"] == "done",
              "an ACP agent's next turn goes on in the same run", str(runs))
        check(len(record_of(w, t, "agent.acp")) == 1 and any(l == "turn 2 of this conversation" for l in "\n".join(says(v)).splitlines()),
              "with no second initialize, in the same conversation", str(says(v)))
        waits = [e["data"].get("waiting") for e in v["events"] if e["kind"] == "note" and e["data"].get("kept_ready")]
        check(waits == ["model"], "the kept turn says it waits for the model, not for a start", str(waits))
        started = [e["data"].get("waiting") for e in v["events"] if e["kind"] == "note" and e["data"].get("text", "").startswith("Agent started")]
        check(started == ["model"], "so does the first turn, once its program started", str(started))
        # The agent's own command to summarise the conversation goes as the prompt's first word, and the line says what
        # the turn waits for. The count from before is not shown as how full the conversation is now.
        w.prompt(t, "/compact")
        v = w.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        waits = [e["data"].get("waiting") for e in v["events"] if e["kind"] == "note" and e["data"].get("kept_ready")]
        check(waits[-1:] == ["compact"] and v["turns"][-1]["state"] == "done", "a summary is waited for as one", str(waits))
        check(any(l.startswith("Compaction completed.") for l in "\n".join(says(v)).splitlines()),
              "the agent took it as its command", str(says(v))[-300:])
        report = json.loads(w.ok("GET", f"/api/tasks/{t}")["task"]["agent_report"] or "{}")
        check(report.get("context") == {"used": None, "size": 128000, "summarised": True},
              "how full it is now is not said until the agent says", str(report.get("context")))
        w.prompt(t, "pid")
        v = w.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        report = json.loads(w.ok("GET", f"/api/tasks/{t}")["task"]["agent_report"] or "{}")
        check(report.get("context", {}).get("used") == 48000, "and its next answer's count is shown again", str(report.get("context")))
        w.kill(signal.SIGTERM)

    part(acp)
