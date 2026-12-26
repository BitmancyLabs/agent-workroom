"""The flow check's `fresh_rounds` part, in a Workroom of its own: `flow.py WORKROOM --only fresh_rounds` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, new_repo, rested, step_yaml, workflow_yaml, Workroom


# seconds: 25
def fresh_rounds(base, others):
    """A step's limit on tries (`max_visits`) counts from the person's last decision. An item that used up its tries
    comes to the person and says why in plain words; "build again" then gives the steps after it their full number of
    tries, so the work is tested and reviewed again; the limit holds inside the new round; a comment and the
    workflow's own moves start no round; and the counts kept with the item stay the true ones."""
    try:
        cfg = base / "fr-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        for name in ("builder", "reviewer"):
            (root / "agents" / f"{name}.md").write_text(f"---\nname: {name.capitalize()}\nkind: claude\n---\nDo the {name}'s work.\n")
        (root / "prompts").mkdir()
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        (root / "prompts" / "review.md").write_text("md The second page has no date.\noutcome changes\n")
        h = Workroom(base / "h-fr", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-fr"))})["id"]
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        # At rest and the person's, in the step that asks them or where the workflow stopped.
        yours = lambda v: rested(v) and (v["task"]["step"] == "decide" or v["workflow"]["needs_person"])
        visits = lambda v: json.loads(v["task"]["visits"])
        new = lambda title, workflow: h.new_task(pa, "Write the page.", title=title, workflow=workflow)
        # The steps an item came to after the first `n` moves in its record.
        way = lambda task, n=0: [e["detail"]["to"] for e in h.entries("task.move", task=task)][n:]
        pick = lambda task, word: h.ok("POST", f"/api/tasks/{task}/outcome", {"word": word})
        notes = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "moved" in e["data"]]

        def flow(id, test, build_tries, **asks):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=build_tries, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"], "comment": ["start_agent"]}, outcomes={"done": "test"}),
                step_yaml("test", "Testing", "active", manual=False, max_visits=2, on_cap="decide",
                          on={"enter": [f"run_command: {{ run: {json.dumps(test)}, timeout: 30 }}", "use_outcome"]}, outcomes={"ok": "review", "failed": "build"}),
                step_yaml("review", "In review", "active", manual=False, agent="reviewer", prompt="prompts/review.md", access="read", max_visits=2, on_cap="decide",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished", "changes": "build"}),
                step_yaml("decide", "Needs a decision", "waiting", max_visits=1, on={"enter": ["wait_for_person"], **asks}, outcomes={"build": "build", "stop": "finished"}),
                step_yaml("finished", "Finished", "done"))})
        flow("sent-back", ["true"], 3)
        flow("red-tests", ["sh", "-c", "echo page-two: no date; exit 3"], 2)

        # The tests always fail: built and tested twice, then the person's, who is told what the test wrote.
        b = new("Red", "red-tests")
        h.move(b, "build")
        v = h.wait(b, yours, secs=120)
        red = ["build", "test", "build", "test", "decide"]
        why = v["workflow"]["why"]
        check(way(b) == red and "“Building”" in why and "2 tries" in why and "“Testing”" in why and "did not pass" in why and "page-two: no date" in why,
              "when the tests always fail it says which step it kept coming back to, how many tries, and what the test wrote", f"{way(b)} {why}")
        pick(b, "build")
        v = h.wait(b, lambda v: yours(v) and len(way(b)) > len(red), secs=120)
        check(way(b, len(red)) == red and len(h.acted(b, "run_command")) == 4, "after \"build again\" the tests run on each new build, and the limit stops the second round", str(way(b, len(red))))

        # The review sends it back each time: built three times, tested and reviewed twice, and then it is the person's.
        a = new("Sent back", "sent-back")
        h.move(a, "build")
        v = h.wait(a, at("decide"), secs=120)
        once = ["build", "test", "review", "build", "test", "review", "build", "decide"]
        why = v["workflow"]["why"]
        check(way(a) == once and v["workflow"]["waiting"], "a review that always sends the work back brings the item to the person when a step's tries are used up", str(way(a)))
        check("“Testing”" in why and "2 tries" in why and "Reviewer" in why and "“In review”" in why and "The second page has no date." in why
              and "waits for you to choose: build, stop" in why and "max_visits" not in why and "on_cap" not in why,
              "where the person decides it says which step it kept coming back to, how many tries that had, and what the reviewer wrote", why)
        said = notes(v)[-1]
        check(said.startswith("Moved from Building to Needs a decision by the workflow.") and "2 tries" in said and "The second page has no date." in said,
              "the conversation says the same where the item was moved", said)

        # "Build again": the test and the review really run, as often as in the first round, and then the limit holds. The
        # step that asks the person takes an item once a round here: it takes it again too.
        pick(a, "build")
        v = h.wait(a, lambda v: yours(v) and len(way(a)) > len(once), secs=120)
        check(way(a, len(once)) == once, "the person's \"build again\" starts a fresh round: the test and the review run on the new build, and the limit stops that round too",
              str(way(a, len(once))))
        tests, starts = h.acted(a, "run_command"), [e["detail"]["agent"] for e in h.acted(a, "start_agent")]
        check(len(tests) == 4 and starts == ["builder", "reviewer", "builder", "reviewer", "builder"] * 2
              and visits(v) == {"todo": 1, "build": 6, "test": 4, "review": 4, "decide": 2} and v["workflow"]["visits"] == visits(v),
              "the counts kept with the item stay the true ones: every time a step ran, over both rounds", json.dumps([len(tests), starts, visits(v)]))
        moves = [e for e in h.entries("task.move", task=a)]
        person = [e["detail"] for e in moves if e["actor"] == "person"]
        capped = [e["detail"]["capped"] for e in moves if e["detail"].get("capped")]
        check([m.get("fresh_round") for m in person] == [True, True] and all("fresh_round" not in e["detail"] for e in moves if e["actor"] != "person")
              and [m["visits"] for m in person] == [1, 4] and capped == [{"wanted": "test", "visits": 2, "max_visits": 2}] * 2,
              "the record says which moves began a round, counts each step over the item's whole life, and says what the limit counted", json.dumps([person, capped])[:900])
        check("2 tries since you last decided (4 in all)" in v["workflow"]["why"] and v["workflow"]["moves"] == 14,
              "the second time it says both counts, and the workflow's own moves are still counted over the item's whole life", f"{v['workflow']['why']} {v['workflow']['moves']}")

        # A move by hand and running the step again are the person's decision too.
        n = len(way(a))
        h.move(a, "build")
        h.wait(a, lambda v: yours(v) and len(way(a)) > n, secs=120)
        check(way(a, n) == once, "a move by hand starts a fresh round as a chosen outcome does", str(way(a, n)))

        # A comment is words for the agent, not a decision: it starts no round. The builder reports no outcome, so the
        # item stays in Building, its second try; the person's message makes it go on, and the limit still holds.
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        c = new("Talked to", "red-tests")
        h.move(c, "build")
        v = h.wait(c, at("decide"), secs=120)
        # Before the choice: the turn it starts reads this file at once.
        (root / "prompts" / "build.md").write_text("say I am not sure\noutcome -\n")
        pick(c, "build")
        v = h.wait(c, lambda v: v["task"]["step"] == "build" and rested(v) and v["workflow"]["needs_person"], secs=120)
        n = len(way(c))
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h.prompt(c, "Go on.\noutcome done")
        v = h.wait(c, at("decide"), secs=120)
        fresh = [e["detail"].get("fresh_round") for e in h.entries("task.move", task=c) if e["actor"] == "person"]
        # One of the round's two tries of Building was used before the message: one more after it, not two.
        check(way(c, n) == ["test", "build", "test", "decide"] and fresh == [True, True], "a comment gives no step its tries back", f"{way(c)} {fresh}")

        # A message in a step that says it moves the item is a decision: the words reach the agent, with all the tries.
        flow("answered", ["sh", "-c", "exit 3"], 2, comment=["move_to: build"])
        e = new("Answered", "answered")
        h.move(e, "build")
        h.wait(e, at("decide"), secs=120)
        n = len(way(e))
        h.prompt(e, "The second page needs a date.")
        v = h.wait(e, lambda v: yours(v) and len(way(e)) > n + 1, secs=120)
        first = h.entries("task.move", task=e)[n]["detail"]
        check(way(e, n) == red and first["by"] == "comment" and first["fresh_round"] and any("The second page needs a date." in x["data"]["text"] for x in v["events"] if x["kind"] == "prompt"),
              "a message that its step says moves the item starts a fresh round, and reaches the agent", json.dumps([way(e, n), first])[:900])

        # A message that reopens a finished item is a decision: the steps after the work have all their tries.
        (root / "prompts" / "review.md").write_text("md Good.\noutcome approve\n")
        d = h.new_task(pa, "writenow page.txt one", title="Reopened", workflow="sent-back")
        h.move(d, "build")
        h.wait(d, at("finished"), secs=120)
        for text in ("two", "three"):
            merged = h.finish(d)
            check(merged[0] == 200, "the finished item is merged before the message that reopens it", str(merged))
            h.prompt(d, f"writenow page.txt {text}\noutcome done")
            v = h.wait(d, lambda v: v["task"]["state"] != "merged" and v["task"]["step"] in ("finished", "decide") and rested(v), secs=120)
        check(way(d) == ["build", "test", "review", "finished"] * 3 and visits(v)["test"] == 3,
              "a follow-up that reopens a finished item starts a fresh round: its third change is tested and reviewed too, past the step's two tries", str(way(d)))
        check([(e["detail"]["to"], e["detail"].get("fresh_round")) for e in h.entries("task.move", task=d) if e["detail"].get("by") == "reopen"] == [("build", True)] * 2
              and all("fresh_round" not in e["detail"] for e in h.entries("task.reopen", task=d)),
              "a finished item's reopening moves it to the step where its work is done, not to the tests, and that move is marked as the round's beginning")

        # Merged where it stands, in Building with one test of its round's two run: the message that reopens it moves it
        # nowhere, so the reopening itself is marked in the record, and the tests have both their tries again.
        (root / "prompts" / "build.md").write_text("sleep 3\nmd I built it.\noutcome done\n")
        e2 = h.new_task(pa, "writenow place.txt one", title="In its step", workflow="red-tests")
        h.move(e2, "build")
        h.wait(e2, lambda v: v["task"]["state"] == "working", secs=60)
        (root / "prompts" / "build.md").write_text("say I am not sure\noutcome -\n")
        h.wait(e2, lambda v: v["task"]["step"] == "build" and rested(v) and v["workflow"]["needs_person"], secs=120)
        n = len(way(e2))
        stood = way(e2) == ["build", "test", "build"]
        merged = h.finish(e2)
        (root / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        h.prompt(e2, "writenow place.txt two\noutcome done")
        v = h.wait(e2, lambda v: at("decide")(v) and len(way(e2)) > n, secs=120)
        marks = [e["detail"].get("fresh_round") for e in h.entries("task.reopen", task=e2)]
        check(stood and merged[0] == 200 and marks == [True] and way(e2, n) == ["test", "build", "test", "decide"],
              "an item merged in a step that is not final begins a round there when a message reopens it, and the record's reopening says so", f"{way(e2)} {marks} {merged[0]}")
        check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
    except Exception as e:
        check(False, "the fresh_rounds part ran to its end", repr(e))
