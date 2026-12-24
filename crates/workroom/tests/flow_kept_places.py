"""The flow check's `kept_places` part, in a Workroom of its own: `flow.py WORKROOM --only kept_places` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, record_of, says, until, Workroom

GB = 1024 * 1024  # in the kB of /proc/meminfo


# fits: crates/workroom/src/engine/kept_places.rs crates/workroom/src/engine/check_line.rs crates/workroom/src/engine/restart.rs
# seconds: 30
def kept_places(base, others):
    """Tasks keep their places in the line for heavy commands across a restart that was asked for. Three agents' checks
    stand in line on a machine that runs one at a time. After the restart the last of them asks first and goes, as the
    machine is free; the other two ask in the opposite order and still stand as they stood, with the time they have
    waited since before the restart. A stop nobody asked for keeps nothing."""
    try:
        cfg, memory = base / "kp-settings" / "config.toml", base / "kp-meminfo"
        cfg.parent.mkdir(parents=True)
        cfg.write_text('[machine]\ncommands = "1"\n')
        memory.write_text(f"MemTotal: {64 * GB} kB\nMemAvailable: {60 * GB} kB\n")
        h = Workroom(base / "h-kp", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MEMINFO_FILE": str(memory)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-kp"))})["id"]
        # An agent may run checks of its own where the project has a check; this one runs only when asked.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked", "when": "asked"})
        # The sandbox a turn goes on in after a restart is set up first: a heavy command of the task that comes before
        # its agent asks for anything, and must not use up the place the agent's check had.
        h.ok("POST", f"/api/projects/{p}/setup", {"command": "echo set up"})
        view = lambda: h.call("GET", "/api/restart")[1]
        waits = lambda t: h.task(t)["task"]["command_waits"] or {}
        # How many stand before the task's check in the line; None while its check does not wait there.
        ahead = lambda t: waits(t).get("ahead") if waits(t).get("what") == "The agent's check" else None

        def set_up(tasks, times):
            """The sandbox of each task's turn is set up, for the `times`th time: from here on only checks ask."""
            for t in tasks:
                until(lambda: len(record_of(h, t, "task.setup")) >= times, f"the setup of task {t}'s sandbox", 60)

        def back(before):
            def up():
                try:
                    return view()["run"] != before and not h.cut_work()
                except Exception:
                    return False
            until(up, "Workroom to be up again", 60)

        # Each agent asks for its check when it is let ("ask"), and the check runs until its gate is opened.
        asks = "waitfor ask\nwrs " + json.dumps([["run_check", {"command": f"{GATE}; echo ran"}]]) + "\nwaitfor go\nsay through"
        a, b, c = [h.new_task(p, asks, title=f"Asks {name}", start=True) for name in "abc"]
        goes = lambda t: at_gate(h, f"a{t}")
        set_up((a, b, c), 1)
        # c asks first and has the machine's one place, b is next, a stands behind b.
        h.go(c, "ask"); goes(c)
        h.go(b, "ask"); until(lambda: ahead(b) == 0, "b's check to stand in line")
        h.go(a, "ask"); until(lambda: ahead(a) == 1, "a's check to stand behind it")
        since = waits(b)["since"]

        # ------------------------------------------------------------------ a restart that was asked for
        before = view()["run"]
        h.restart_now({"now": True})
        back(before)
        for t in (a, b, c):
            h.wait(t, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
        set_up((a, b, c), 2)
        # The last of the line asks first. The machine is free, so it goes: nobody waits for a check that has not come.
        h.go(a, "ask"); goes(a)
        check(ahead(a) is None, "after a restart the machine does not stand free for a place that was kept: the first check that asks goes")
        # b asks before c, and c still stands before b, as it stood.
        h.go(b, "ask"); until(lambda: ahead(b) == 0, "b's check to stand in line again")
        h.go(c, "ask"); until(lambda: ahead(c) == 0 and ahead(b) == 1, "c's check to stand before b's, as before the restart")
        w = waits(b)
        check(w["since"] == since and "waits for room: 1 ahead of it" in w["words"],
              "a check that stood in line before the restart has its place again, and has waited since before the restart", json.dumps([w, since]))
        order = []
        for t in (a, c, b):
            goes(t); order.append([x for x in (a, b, c) if ahead(x) is not None]); open_gate(h, f"a{t}")
        check(order == [[b, c], [b], []], "the two go in the order they had before the restart, though they asked the other way round", json.dumps(order))
        for t in (a, b, c):
            h.go(t)
            h.wait(t, lambda v: idle(v) and "through" in says(v))

        # ------------------------------------------------------------------ a stop nobody asked for
        d, e, f = [h.new_task(p, asks, title=f"Asks {name}", start=True) for name in "def"]
        set_up((d, e, f), 1)
        h.go(d, "ask"); goes(d)
        h.go(e, "ask"); until(lambda: ahead(e) == 0, "e's check to stand in line")
        h.go(f, "ask"); until(lambda: ahead(f) == 1, "f's check to stand behind it")
        h.kill()
        h.start()
        for t in (d, e, f):
            h.wait(t, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
        set_up((d, e, f), 2)
        h.go(d, "ask"); goes(d)
        h.go(f, "ask"); until(lambda: ahead(f) == 0, "f's check to stand in line")
        h.go(e, "ask"); until(lambda: ahead(e) is not None, "e's check to stand in line")
        check(ahead(e) == 1 and ahead(f) == 0, "after a stop nobody asked for no place is kept: they stand as they ask", json.dumps([waits(e), waits(f)]))
        for t in (d, f, e):
            open_gate(h, f"a{t}")
            h.go(t)
            h.wait(t, lambda v: idle(v) and "through" in says(v))
    except Exception as e:
        check(False, "the kept_places part ran to its end", repr(e))
