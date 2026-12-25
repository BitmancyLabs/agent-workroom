"""The flow check's `going_round_end` part, in a Workroom of its own: `flow.py WORKROOM --only going_round_end` runs it
alone. What the parts share is in flowlib.py; what counts as going round is in flow_going_round.py."""
import signal
from flowlib import FAKE_ACP, check, git, idle, new_repo, record_of, rested, says, step_yaml, until, workflow_yaml, Workroom

ENDED = "The agent asked for the same thing 100 times in a row and got the same answer each time, so Workroom stopped it"
LOOP = "again 400 echo same"


# fits: crates/workroom/src/engine/turn/mod.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/recover.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/going_round.rs
# seconds: 45
def going_round_end(base, others):
    """What follows a turn that Workroom ended itself, here one of an agent that asked for the same thing 100 times: it
    failed, and nothing starts it again by itself, whatever its command says, after a restart, after a hard end of
    Workroom before the turn was saved, and after a failed check. A person's stop in the same moment goes first, and a
    workflow does what it does after any failed turn."""
    root = base / "ge-settings"
    (root / "agents").mkdir(parents=True)
    (root / "prompts").mkdir()
    cfg = root / "config.toml"
    cfg.write_text(f'[agent]\nkinds = "other"\n\n[accounts.other]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp"\n')
    (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nbuild-rule\n")
    (root / "agents" / "second.md").write_text("---\nname: Second\nkind: acp\naccount: other\n---\nbuild-rule\n")
    (root / "prompts" / "loop.md").write_text(LOOP + "\noutcome done\n")
    # While the first is there, a turn that Workroom ends goes no further than that.
    hold, clock = base / "ge-hold", base / "ge-clock"
    clock.write_text("0")
    h = Workroom(base / "h-ge", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_QUICK_CALL_MS": "600000", "WORKROOM_TEST_ENDING_HOLD": str(hold),
                                 "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ge"))})["id"]
    ways = [("Claude Code", {}), ("an ACP agent", {"kind": "other"})]

    def start(title, *lines, project=p, **more):
        return h.new_task(project, "\n".join(lines), title=title, mode="accept-edits", start=True, **more)
    ended = lambda v: v["turns"] and v["turns"][-1]["state"] != "running" and idle(v)
    notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
    turns = lambda v: [(t["state"], t["outcome"][:60]) for t in v["turns"]]
    failed = lambda v: len(v["turns"]) == 1 and v["turns"][0]["state"] == "failed" and v["turns"][0]["outcome"].startswith(ENDED)

    # Words that would start a turn again, or its conversation anew, stand in the command here, and so in the reason.
    traps = {}
    for name, more in ways:
        for words in ("No conversation found", "OAuth token, Failed to authenticate", "You have hit your limit, usage limit reached"):
            traps[(name, words)] = start(f"{name}: {words}", f"again 400 echo {words}", **more)
    for (name, words), t in traps.items():
        v = h.wait(t, ended, secs=90)
        check(failed(v) and words in v["turns"][0]["outcome"], f"{name}: the turn failed for the reason given, and does not start again for the words {words!r} in it", turns(v))
        h.prompt(t, "say on")
        v = h.wait(t, lambda v: ended(v) and len(v["turns"]) == 2, secs=60)
        check(v["turns"][-1]["state"] == "done" and any("turn 2 of this conversation" in s for s in says(v)), f"{name}: a message goes on in the same conversation ({words!r})", (turns(v), says(v)[-3:]))

    # A normal restart, and a hard end before the turn is saved. A turn that was cut at work goes on by itself each time:
    # once it does, those that do not had their chance.
    over = {name: start(f"Restarted, {name}", LOOP, **more) for name, more in ways}
    for t in over.values():
        h.wait(t, ended, secs=60)

    def cut_at_work():
        t = start("Cut at work", "waitfor go", "say went on")
        h.wait(t, lambda v: any("turn 1 of this conversation" in s for s in says(v)))
        return t

    def goes_on(t):
        h.wait(t, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running", secs=60)
        h.go(t)
        h.wait(t, ended, secs=60)
    works = cut_at_work()
    h.kill(signal.SIGTERM)
    h.start()
    goes_on(works)
    for name, t in over.items():
        v = h.task(t)
        check(failed(v) and idle(v), f"{name}: the turn does not start again after a restart", turns(v))

    def held(*tasks, stop=()):
        """Those tasks at the moment where Workroom has ended their turn and nothing of it is saved; `stop`: the ones a
        person stops then."""
        for t in tasks:
            until(lambda: record_of(h, t, "turn.ended_by_workroom"), f"Workroom to end the turn of task {t}", 60)
            check(h.task(t)["turns"][0]["state"] == "running", "Workroom has ended the turn, and its end is not saved yet", turns(h.task(t)))
        until(lambda: hold.read_text() == "waits", "Workroom to wait there")
        for t in stop:
            h.ok("POST", f"/api/tasks/{t}/stop", {})
    flow = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("round", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("work", "Working", "active", agent="builder", prompt="prompts/loop.md", on=flow, outcomes={"done": "end"}),
        step_yaml("timed", "Working on time", "active", agent="builder", prompt="prompts/loop.md", stall_after="1h", on_stall="late", on=flow, outcomes={"done": "end"}),
        step_yaml("timed2", "Another on time", "active", agent="second", prompt="prompts/loop.md", stall_after="1h", on_stall="late", on=flow, outcomes={"done": "end"}),
        step_yaml("late", "Too late", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"stop": "end"}),
        step_yaml("end", "End", "done"))})

    def item(title, step):
        t = h.new_task(p, "Do the work.", title=title, workflow="round")
        h.move(t, step)
        return t
    works = cut_at_work()
    hold.write_text("")
    cut = {name: start(f"Killed, {name}", "writenow made.txt kept", LOOP, **more) for name, more in ways}
    stopped = {name: start(f"Stopped and killed, {name}", LOOP, **more) for name, more in ways}
    in_flow = item("Killed in a workflow", "work")
    held(*cut.values(), *stopped.values(), in_flow, stop=stopped.values())
    h.kill()
    hold.unlink()
    h.start()
    goes_on(works)
    for name, t in cut.items():
        v = h.task(t)
        check(failed(v) and idle(v) and v["task"]["note"].startswith(ENDED[:80]) and sum(ENDED in n for n in notes(v)) == 1,
              f"{name}: a hard end of Workroom before the turn was saved leaves it failed, with its reason, and it does not start again", (turns(v), v["task"]["note"], notes(v)))
        check(git(v["task"]["worktree"], "show", "HEAD:made.txt") == "kept\n", f"{name}: and what it had written is kept")
        got = record_of(h, t, "workroom.recover")
        check(len(got) == 1 and got[0]["starts_again"] is False and got[0]["ended_why"].startswith(ENDED), f"{name}: the record says so", got)
    for name, t in stopped.items():
        v = h.task(t)
        check([x["state"] for x in v["turns"]] == ["stopped"] and idle(v) and v["turns"][0]["outcome"] == "stopped by a person",
              f"{name}: one that a person stopped in that moment is stopped by the person, also after a hard end", turns(v))
    v = h.task(in_flow)
    check(failed(v) and v["task"]["step"] == "work" and v["workflow"]["needs_person"] and ENDED in v["workflow"]["why"],
          "an item of a workflow caught in that moment waits for the person, with the reason", (turns(v), v["workflow"]))

    # The person's stop in that moment, with nothing cut.
    hold.write_text("")
    stopped = {name: start(f"Stopped, {name}", LOOP, **more) for name, more in ways}
    held(*stopped.values(), stop=stopped.values())
    hold.unlink()
    for name, t in stopped.items():
        v = h.wait(t, ended)
        check([x["state"] for x in v["turns"]] == ["stopped"] and v["turns"][0]["outcome"] == "stopped by a person",
              f"{name}: a person who presses Stop as Workroom ends the turn has stopped it", turns(v))

    # The project's check fails on what the turn left: not sent to the agent, until somebody has written to it.
    repo = new_repo(base / "repo-ge-check")
    q = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{q}/check-command", {"command": "echo '1 failed'; exit 1"})
    holds = lambda v: [e["data"] for e in v["events"] if e["data"].get("check_held") == "ended"]
    sent = lambda v: [e["data"] for e in v["events"] if e["data"].get("check_fix")]
    checked = {name: start(f"Checked, {name}", "writenow made.txt one", LOOP, project=q, **more) for name, more in ways}
    for name, t in checked.items():
        v = h.wait(t, lambda v: ended(v) and holds(v), secs=90)
        check(failed(v) and holds(v)[0]["send"] and "Workroom ended its last turn" in holds(v)[0]["text"] and not sent(v),
              f"{name}: a check that fails on what the turn left is not sent to the agent, and the page says why", (turns(v), holds(v)))
        h.prompt(t, "writenow made.txt two")
        v = h.wait(t, lambda v: sent(v) and ended(v), secs=90)
        check(len(holds(v)) == 1 and len(v["turns"]) >= 3, f"{name}: once the person has written, a failed check goes to the agent as always", (turns(v), sent(v)))

    # In a workflow: the item waits for the person with the reason, and moves on by its step's time limit alone.
    items = {"Claude Code": item("On time", "timed"), "an ACP agent": item("Another on time", "timed2")}
    waits = item("No limit", "work")
    for name, t in [*items.items(), ("a step with no time limit", waits)]:
        v = h.wait(t, lambda v: v["turns"] and rested(v) and v["workflow"]["needs_person"], secs=60)
        check(failed(v) and v["task"]["step"] in ("timed", "timed2", "work") and ENDED in v["workflow"]["why"], f"{name}: the item waits for the person in its step, with the reason", (turns(v), v["workflow"]))
    clock.write_text("3700")
    for name, t in items.items():
        v = h.wait(t, lambda v: v["task"]["step"] == "late" and rested(v), secs=30)
        check(failed(v), f"{name}: once the step's `stall_after` is up, the item goes to `on_stall`, with no other turn", turns(v))
    v = h.task(waits)
    check(failed(v) and v["task"]["step"] == "work", "one in a step with no time limit still waits", (turns(v), v["task"]["step"]))
    check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
