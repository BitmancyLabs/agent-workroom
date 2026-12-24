"""The flow check's `try_step_cut` part, in a Workroom of its own: `flow.py WORKROOM --only try_step_cut` runs it alone.
What the parts share is in flowlib.py."""
import contextlib, json, pathlib, sqlite3, subprocess
from flowlib import check, new_repo, rested, says, step_yaml, workflow_yaml, Workroom, WORKROOM
from flow_try_step import left_of, STARTS, work_as_it_is


# fits: crates/workroom/src/engine/access.rs
# seconds: 25
def try_step_cut(base, others):
    """However a turn that tries things ends (a person stops it, it fails, Workroom is killed under it), nothing of it
    is kept, and after a restart it goes on as one that tries things. One that waited in line does what the item's step
    says, whatever its row says."""
    try:
        cfg = base / "tc-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "prompts").mkdir()
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        h = Workroom(base / "h-tc", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tc"))})["id"]
        worktree = lambda v: pathlib.Path(v["task"]["worktree"])
        prompts_of = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        running = lambda v: v["turns"] and v["turns"][-1]["state"] == "running"

        def database(sql, *with_):
            """Change a row while Workroom is not running, as a program of another version would have left it."""
            with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as db, db:
                return db.execute(sql, with_).rowcount

        (root / "prompts" / "ready.md").write_text("say ready\noutcome done\n")
        for word in ("write", "try", "read"):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(f"c-{word}", "todo", step_yaml("todo", "To do", "backlog"),
                step_yaml("first", "First", "active", agent="builder", prompt="prompts/ready.md", access=word, on=STARTS, outcomes={"done": "rest"}),
                step_yaml("rest", "Resting", "waiting", access=word, on={"enter": ["wait_for_person"]}, outcomes={"go": "end"}), step_yaml("end", "End", "done"))})

        def item(title, first="writenow tried.txt x", word="try"):
            """An item in a resting step, with a turn behind it. With `first`, its agent has just written a file it only
            tries, or is refused one, and waits for `go`."""
            t = h.new_task(project, "Try it.", title=title, workflow=f"c-{word}")
            h.move(t, "first")
            v = h.wait(t, lambda v: v["task"]["step"] == "rest" and rested(v), secs=60)
            wt = worktree(v)
            was = work_as_it_is(wt)
            if first:
                h.prompt(t, f"{first}\nsay {title} is under way\nwaitfor go\nsay {title} went on\nhelper ls")
                h.wait(t, lambda v: f"{title} is under way" in says(v), secs=60)
            return t, wt, was

        # Stopped by a person, and failed.
        t, wt, was = item("Stopped")
        there = left_of(h, "tried.txt")
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, lambda v: rested(v) and not running(v), secs=60)
        check(there and v["turns"][-1]["state"] == "stopped" and work_as_it_is(wt) == was and not left_of(h, "tried.txt"),
              "a person stops a turn that tries things: the item's work is as before, and the copy is gone", json.dumps([v["turns"][-1], left_of(h, "tried.txt")])[:600])
        t, wt, was = item("Failed", first="")
        h.prompt(t, "writenow tried.txt x\nfail")
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and rested(v), secs=60)
        check(v["turns"][-1]["state"] == "failed" and work_as_it_is(wt) == was and not left_of(h, "tried.txt"),
              "one that fails leaves nothing either", json.dumps([v["turns"][-1], left_of(h, "tried.txt")])[:600])

        # Workroom is killed under one of them, and under one that reads. Each goes on as what it was.
        t, wt, was = item("Cut")
        r, rwt, rwas = item("Read", "say reading", "read")
        h.kill()
        check(database("UPDATE turns SET read_only = 1 WHERE state = 'running' AND read_only = 1") == 2 and len(left_of(h, "tried.txt")) == 1,
              "Workroom is killed under both; each turn is kept as one of which nothing comes back, in the word an older Workroom reads too")
        h.start()
        v = h.wait(t, lambda v: len(prompts_of(v)) == 3 and running(v), secs=60)
        told = prompts_of(v)[-1]
        check(v["turns"][-1]["access"] == "try" and v["turns"][-2]["access"] == "try" and "What you had tried in your working folder is gone" in told and "kept" not in told.split("The request was:")[0],
              "after the restart the turn goes on as one that tries things, and its agent is told that what it tried is gone", told[:600])
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("What the agent had tried in its copy is gone" in n for n in notes) and not any("was brought back" in n for n in notes),
              "and so is the person, in the item's conversation", json.dumps(notes[-3:])[:600])
        h.wait(t, lambda v: says(v).count("Cut is under way") == 2, secs=60)
        check(work_as_it_is(wt) == was and len(left_of(h, "tried.txt")) == 1, "nothing of the cut turn came into the item", json.dumps(work_as_it_is(wt)[:3]))
        h.go(t)
        v = h.wait(t, lambda v: rested(v) and "Cut went on" in says(v), secs=60)
        check(work_as_it_is(wt) == was and not left_of(h, "tried.txt") and [e["detail"]["tries"] for e in h.entries("workroom.recover", task=t)] == [True],
              "and nothing of the one that went on is kept when it ends", json.dumps(work_as_it_is(wt)[:3]))
        h.wait(r, lambda v: says(v).count("Read is under way") == 2, secs=60)
        h.ok("POST", f"/api/tasks/{r}/stop")
        v = h.wait(r, rested, secs=60)
        check([x["access"] for x in v["turns"]] == ["read"] * 3 and work_as_it_is(rwt) == rwas, "one that only read goes on reading, beside it", json.dumps([x["access"] for x in v["turns"]]))

        # A turn that reads runs when Workroom is updated: the program before it knew no `tries`, and its database has no
        # such column. A file is put in the turn's copy, as if the sandbox had let one through.
        h.prompt(r, "say before the update\nwaitfor go")
        h.wait(r, lambda v: "before the update" in says(v), secs=60)
        h.kill()
        for table in ("turns", "turn_line"):
            database(f"ALTER TABLE {table} DROP COLUMN tries")
        copy = h.home / "sessions" / f"s{v['turns'][-1]['session_id']}" / "work"
        there = copy.is_dir()
        (copy / "planted.txt").write_text("x")
        # Such a start says that it changes the database before it says where its page is, so it is read here.
        h.proc = subprocess.Popen([WORKROOM, "start", "--home", str(h.home), "--port", "0"], env=h.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        h.url = next(line for line in h.proc.stdout if " is at http" in line).split(" is at ")[1].strip().rstrip("/")
        v = h.wait(r, lambda v: len(v["turns"]) == 5 and says(v).count("before the update") == 2, secs=60)
        h.ok("POST", f"/api/tasks/{r}/stop")
        h.wait(r, rested, secs=60)
        check(there and [x["access"] for x in v["turns"]] == ["read"] * 5 and work_as_it_is(rwt) == rwas and not left_of(h, "planted.txt"),
              "a turn that read when Workroom was updated under it still brings nothing back, and goes on reading", json.dumps([there, [x["access"] for x in v["turns"]], left_of(h, "planted.txt")]))

        # A line of turns that wait: six items wait behind one, and Workroom is stopped. An older one rewrites the rows
        # as it knows them. `kept` waits in a step that tries things, its row untouched; of `plain` the row says only
        # that it reads; `left` waits in a step that reads, and `wrote` in one that writes, each with the word of an
        # earlier turn left in its row. The row of `moved` says that it writes, in a step that tries things; that of
        # `back` the other way around. (An item that a person moves meanwhile: flow_step_decides.py.)
        steps = dict(kept="try", plain="try", left="read", wrote="write", moved="try", back="write")
        waits = {name: item(name.capitalize(), "", word)[0] for name, word in steps.items()}
        kept, plain, left, wrote, moved, back = waits.values()
        first = item("First", "")[0]
        # The limit of the account: that of the machine lets a turn that only reads pass.
        cfg.write_text('[agent]\nturns_at_once = "claude=1"\n')
        h.prompt(first, "say here\nwaitfor go")
        h.wait(first, lambda v: "here" in says(v))
        for x in waits.values():
            h.prompt(x, "told\nwritenow tried.txt x")
        for x in waits.values():
            h.wait(x, lambda v: v["task"]["line"])
        h.kill()
        rows = [database("UPDATE turn_line SET tries = 1 WHERE task_id = ? AND read_only = 0 AND tries = 0", wrote),
                database("UPDATE turn_line SET tries = tries WHERE task_id = ? AND read_only = 1 AND tries = 1", kept),
                database("UPDATE turn_line SET tries = 0 WHERE task_id = ? AND read_only = 1 AND tries = 1", plain),
                database("UPDATE turn_line SET tries = 1 WHERE task_id = ? AND read_only = 1 AND tries = 0", left),
                database("UPDATE turn_line SET read_only = 0, tries = 0 WHERE task_id = ? AND read_only = 1 AND tries = 1", moved),
                database("UPDATE turn_line SET read_only = 1, tries = 1 WHERE task_id = ? AND read_only = 0 AND tries = 0", back)]
        check(rows == [1] * 6, "a turn that tries things waits as one that keeps nothing, with its own word beside it", str(rows))
        h.start()
        h.wait(first, running, secs=60)
        h.ok("POST", f"/api/tasks/{first}/stop")
        ended = {x: h.wait(x, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] != "running" and rested(v), secs=60) for x in waits.values()}
        got = {n: [v["turns"][-1]["access"], "could not write tried.txt" in " ".join(says(v)), (worktree(v) / "tried.txt").exists()] for n, v in zip(waits, ended.values())}
        does = {"write": ["write", False, True], "try": ["try", False, False], "read": ["read", True, False]}
        check(got == {n: does[word] for n, word in steps.items()}, "one that waited does what the item's step says, whatever its row says", json.dumps(got))
        own = [f"/s{ended[x]['turns'][-1]['session_id']}/" for x in (wrote, back)]
        left_behind = [p for p in left_of(h, "tried.txt") if not any(o in p for o in own)]
        check(not left_behind, "and those that keep nothing left nothing", str(left_behind))
    except Exception as e:
        check(False, "the checks of a cut turn that tries things could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")
