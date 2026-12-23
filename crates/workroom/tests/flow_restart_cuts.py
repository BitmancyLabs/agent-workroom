"""The flow check's `restart_cuts` part, in a Workroom of its own: `flow.py WORKROOM --only restart_cuts` runs it alone.
What the parts share is in flowlib.py."""
import http.client, pathlib, shutil, signal, subprocess, time
from flowlib import check, CONSENT, idle, new_repo, says, until, Workroom, WORKROOM

# Seconds each minute of the settings lasts in this part's Workroom, and its minutes: the last part of a restart's wait,
# in which nothing starts, and all of it for a turn that was cut before.
MINUTE, WAIT, LONGER = 2, 2, 10


# fits: crates/workroom/src/engine/cuts.rs crates/workroom/src/engine/stopping.rs crates/workroom/src/programs.rs
# seconds: 75
def restart_cuts(base, others):
    """One long turn over many restarts: each asked for cuts it and it goes on by itself each time; the next one waits
    longer for it, and meanwhile new work starts as usual, with the programs this Workroom started with although an
    update's are in place. A stop Workroom is told of is no fault of the turn's. A question nobody answers holds no
    restart up. (Three crashes in a row, which leave the turn to the person, are in flow_walk.py.)"""
    try:
        cfg = base / "rc-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        cfg.write_text(f"[restart]\nwait_minutes = {WAIT}\nwait_longer_minutes = {LONGER}\n")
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
            h.ok("POST", "/api/restart", body)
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

        # ------------------------------------------------------------------ the next one waits longer, and holds nobody up
        # An update has put its files in place, and its sandbox program cannot even run: a turn that starts now must
        # not use it.
        for name in ("workroom", "workroom-fence"):
            (there / f"{name}.new").write_text("#!/bin/sh\nexit 9\n"); (there / f"{name}.new").chmod(0o755)
            (there / f"{name}.new").rename(there / name)
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        one = {x["task"]: x for x in w["at_work"]}[long]
        check(w["until"] - w["since"] == LONGER * MINUTE and w["until"] - w["closes"] == WAIT * MINUTE and w["closing"] is False
              and w["update"] is True and one["cuts"] == 3 and one["longer"] is True,
              "the next restart waits longer for the turn, and says for which, how often it was cut and until when", str(w))
        said = shown(long)
        check("waits for this task until" in said and "goes on by itself after the restart" in said and "waited for longer" in said,
              "workroom task show says until when, and that the turn goes on by itself if it is cut", said)
        new = h.new_task(p, "writenow new.txt x\nsay started meanwhile", title="New", mode="accept-edits", start=True)
        v = h.wait(new, lambda v: idle(v) and v["turns"], secs=10)
        now = view()["waiting"]
        check(states(v) == ["done"] and "started meanwhile" in says(v) and now and now["closing"] is False,
              "meanwhile new work starts as usual, in a sandbox of the program this Workroom started with", str(v["turns"])[:300] + str(now))
        for name in ("workroom", "workroom-fence"):
            shutil.copy2(from_ / name, there / f"{name}.new"); (there / f"{name}.new").rename(there / name)
        run = now["since"] and view()["run"]
        until(lambda: (view()["waiting"] or {}).get("closing"), "the last part of the wait", 20, 0.1)
        now = view()["waiting"]
        late = h.new_task(p, "say started after it", title="Late", start=True)
        check(h.task(late)["turns"] == [] and now["until"] == w["until"], "in the last part no new turn starts, and the time that was said holds", str(now))
        back(run)
        cut = h.entries("workroom.restart")[-1]["detail"]
        v = at_work(long, 5)
        check(cut["waited_s"] >= LONGER * MINUTE - 1 and states(v) == ["interrupted"] * 4 + ["running"],
              "when the time is up the turn is cut all the same, and goes on after it", str(cut) + str(states(v)))
        h.wait(late, lambda v: idle(v) and "started after it" in says(v))

        # ------------------------------------------------------------------ minutes for this one restart
        w = h.ok("POST", "/api/restart", {"wait_minutes": 1})["restart"]["waiting"]
        check(w["until"] - w["since"] == LONGER * MINUTE and w["until"] - w["closes"] == MINUTE, "minutes to wait are those in which nothing starts, not all of it", str(w))
        w = h.ok("POST", "/api/restart", {"at_most_minutes": 5})["restart"]["waiting"]
        check(w["until"] - w["since"] <= 5 * MINUTE + 2, "at most so many minutes in all holds whatever runs", str(w))
        h.ok("POST", "/api/restart/cancel")
        w = h.ok("POST", "/api/restart", {"at_most_minutes": 1})["restart"]["waiting"]
        check(w["until"] - w["since"] == MINUTE and w["closing"] is True, "and less than the last part is that part alone", str(w))
        h.ok("POST", "/api/restart/cancel")
        got = [h.call("POST", "/api/restart", {"at_most_minutes": m})[0] for m in ("5", 1441)]
        check(got == [400, 400] and view()["waiting"] is None, "what is no number of minutes is refused", str(got))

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
        time.sleep(2 * MINUTE + 1)  # the two minutes a person has to answer at once
        w = h.ok("POST", "/api/restart")["restart"]["waiting"]
        check(w["closing"] is True and w["until"] - w["since"] <= WAIT * MINUTE and [(x["asks"], x["longer"]) for x in w["at_work"]] == [(True, False)],
              "a turn cut before that waits for an answer is not waited for longer", str(w))
        h.ok("POST", "/api/restart/cancel")
        h.ok("POST", f"/api/tasks/{asks}/stop"); h.wait(asks, idle)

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
