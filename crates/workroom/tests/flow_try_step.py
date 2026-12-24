"""The flow check's `try_step` part, in a Workroom of its own: `flow.py WORKROOM --only try_step` runs it alone. How such
a turn ends when it is cut is in flow_try_step_cut.py, and what its tools do in flow_try_step_tools.py.
What the parts share is in flowlib.py."""
import hashlib, json, pathlib
from flowlib import check, git, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom

STARTS = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}


def work_as_it_is(wt):
    """The item's branch, its commit, and every file of its folder with what is in it, ignored ones too."""
    files = {str(p.relative_to(wt)): hashlib.sha256(p.read_bytes()).hexdigest()
             for p in sorted(wt.rglob("*")) if p.is_file() and ".git" not in p.relative_to(wt).parts}
    return git(wt, "rev-parse", "HEAD").strip(), git(wt, "branch", "--show-current").strip(), git(wt, "status", "--porcelain"), files


def left_of(h, *names):
    """Files of these names that are left in any session's copy."""
    return [str(p) for name in names for p in (pathlib.Path(h.home) / "sessions").rglob(name)]


def allowed_until(h, task, want):
    """Allow what the item's agent asks for until `want(view)` holds; return the view."""
    def look(v):
        for p in v["permissions"]:
            h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        return want(v)
    return h.wait(task, look, secs=60)


# fits: crates/workroom/src/engine/access.rs
# seconds: 25
def try_step(base, others):
    """`access: try`: an agent that starts in the step changes what it likes in a copy, by the rules of a step that
    writes, and nothing of it is kept. Its last message is, for the step that comes after."""
    try:
        cfg = base / "ts-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "prompts").mkdir()
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        (root / "agents" / "asker.md").write_text("---\nname: Asker\nkind: claude\nmode: ask\n---\nask-rule\n")
        clock = base / "ts-clock"
        clock.write_text("0")
        h = Workroom(base / "h-ts", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
        repo = new_repo(base / "repo-ts")
        (repo / "CLAUDE.md").write_text("base-rule\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "the project's instructions")
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        prompt = lambda name, text: (root / "prompts" / name).write_text(text)
        add = lambda text: h.ok("POST", "/api/orgs/default/workflows", {"text": text})["id"]
        at = lambda step: (lambda v: v["task"]["step"] == step and rested(v))
        worktree = lambda v: pathlib.Path(v["task"]["worktree"])
        prompts_of = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]

        # The builder writes a file and the project's instructions; the next agent tries things in a copy of that; the
        # last is shown what the one before said.
        prompt("build.md", "writenow made.txt built\nwritenow CLAUDE.md planted-rule\noutcome done\n")
        prompt("try.md", "argv\nwritenow tried.txt by-hand\nwritenow made.txt overwritten\nbash echo by-a-command > by-command.txt && mkdir -p out && echo o > out/big.bin\n"
                         "helper cat tried.txt by-command.txt out/big.bin\nsay It would work with the blue one.\noutcome done\n")
        prompt("after.md", "holds It would work with the blue one.\nhelper ls\nwritenow last.txt x\noutcome done\n")
        add(workflow_yaml("tries", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", on=STARTS, outcomes={"done": "hold"}),
            step_yaml("hold", "Held", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"go": "try"}),
            step_yaml("try", "Trying", "active", agent="builder", prompt="prompts/try.md", access="try", max_visits=9, on=STARTS, outcomes={"done": "look"}),
            step_yaml("look", "Looking at it", "waiting", access="try", on={"enter": ["wait_for_person"]}, outcomes={"go": "after"}),
            step_yaml("after", "After", "active", agent="builder", prompt="prompts/after.md", show="[last_message]", on=STARTS, outcomes={"done": "end"}),
            step_yaml("end", "End", "done")))
        got = h.ok("GET", "/api/orgs/default/workflows/tries")
        check([s["access"] for s in got["workflow"]["steps"]] == ["write", "write", "write", "try", "try", "write", "write"] and "tries" not in got["workflow"]["steps"][3],
              "a step says access: try, the page is given that word, and a step that says nothing lets its agent change the work", json.dumps([s.get("access") for s in got["workflow"]["steps"]]))
        status, said = h.call("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("wrong", "a", step_yaml("a", "A", "active", access="admin"), step_yaml("b", "B", "done"))})
        check(status == 400 and 'access "admin" is not one of write, read, try' in said.get("error", ""), "any other word refuses the file, and the reason lists the three", str(said))

        t = h.new_task(project, "Find out whether it works.", title="Tries", workflow="tries")
        h.move(t, "build")
        v = h.wait(t, at("hold"), secs=60)
        wt = worktree(v)
        before = work_as_it_is(wt)
        h.move(t, "try")
        v = allowed_until(h, t, at("look"))
        said = " | ".join(says(v))
        built, tried = v["turns"][0], v["turns"][1]
        ran = json.dumps([e["data"] for e in v["events"] if e["kind"] == "tool_result"])
        check("by-hand" in said + ran and "by-a-command" in said + ran and "could not write" not in said and "not allowed" not in said and tried["state"] == "done",
              "in a step with access: try the agent writes a file and runs a command that writes another, and both work", (said + ran)[-900:])
        check(work_as_it_is(wt) == before and tried["commit_sha"] == "" and not left_of(h, "tried.txt", "by-command.txt", "big.bin"),
              "afterwards the item's branch, its commit and its folder are byte for byte as before, and the copy is gone",
              json.dumps([before[:3], work_as_it_is(wt)[:3], left_of(h, "tried.txt")])[:900])
        args = [x for x in says(v) if x.startswith("args: ")][0]
        check("base-rule" in args and "planted-rule" not in args and "build-rule" in args,
              "its agent is given the project's instructions as they were before the item's changes", args[-900:])
        check("you may change anything in your working folder" in args and "nothing of it is kept" in args and "Say what you found in your last message" in args and "This turn only reads" not in args,
              "it is told in plain sentences that it may change anything here, that nothing of it is kept, and to say what it found", args[-900:])
        check([x["access"] for x in v["turns"]] == ["write", "try"] and [e["detail"]["access"] for e in h.acted(t, "start_agent")] == ["write", "try"]
              and [e["detail"]["turn"] for e in h.entries("work.tried", task=t)] == [tried["id"]] and [e["detail"]["turn"] for e in h.entries("work.takeback", task=t)] == [built["id"]],
              "the page and the record say which turn was which, and that nothing of this one was kept", json.dumps([v["turns"][1], [e["detail"] for e in h.entries("work.tried", task=t)]])[:600])
        boxes = [e["detail"] for e in h.entries("session.sandbox", task=t)]
        same = lambda d: {k: d.get(k) for k in ("backend", "scope", "network", "commands_network", "tools_network", "work", "model_server")}
        check(len(boxes) == 2 and same(boxes[0]) == same(boxes[1]) and boxes[1]["work"] == "writable",
              "its sandbox and its network list are the same as those of a turn that writes", json.dumps(boxes)[:900])

        # A second turn in such a step, started by the person's message: from the item's work, without the first one's files.
        h.prompt(t, "helper ls\nhelper cat made.txt\nwritenow second.txt x")
        v = h.wait(t, lambda v: len(v["turns"]) == 3 and rested(v), secs=60)
        ran = json.dumps([e["data"] for e in v["events"] if e["kind"] in ("tool_result", "say") and e["id"] > [p["id"] for p in v["events"] if p["kind"] == "prompt"][-1]])
        check("tried.txt" not in ran and "by-command.txt" not in ran and "overwritten" not in ran and "built" in ran and v["turns"][2]["access"] == "try" and work_as_it_is(wt) == before,
              "a second turn there starts from the item's work, without the files of the first, and is one that tries things too", ran[-600:])
        check(v["workflow"]["reply_to"]["access"] == "try", "the page is told that a message there goes to an agent that only tries things", json.dumps(v["workflow"]["reply_to"]))
        h.prompt(t, "say It would work with the blue one.")
        h.wait(t, lambda v: len(v["turns"]) == 4 and rested(v), secs=60)
        h.move(t, "after")
        v = h.wait(t, at("end"), secs=60)
        check("It would work with the blue one." in prompts_of(v)[-1] and work_as_it_is(wt)[0] != before[0] and set(work_as_it_is(wt)[3]) == set(before[3]) | {"last.txt"},
              "the last message of the turn that tried things reaches the next step, whose own work is kept as ever", json.dumps([prompts_of(v)[-1][-400:], sorted(work_as_it_is(wt)[3])]))

        # What a writing step asks about is asked about, and what it refuses is refused, with the same agent and words.
        prompt("asks.md", "write asked.txt x\nbash echo y > asked-too.txt\nbash cat ~/.claude/.credentials.json\noutcome done\n")
        for word in ("write", "try"):
            add(workflow_yaml(f"asks-{word}", "todo", step_yaml("todo", "To do", "backlog"),
                step_yaml("work", "Working", "active", agent="asker", prompt="prompts/asks.md", access=word, on=STARTS, outcomes={"done": "end"}), step_yaml("end", "End", "done")))
        asked, picked = {}, {}
        for word in ("write", "try"):
            x = h.new_task(project, "Ask.", title=f"Asks {word}", workflow=f"asks-{word}")
            h.move(x, "work")
            for n in (1, 2):
                v = h.wait(x, lambda v: v["permissions"], secs=60)
                picked[word] = v["workflow"]["combines"]
                first = v["permissions"][0]
                h.ok("POST", f"/api/permissions/{first['id']}/answer", {"decision": "allow"})
                h.wait(x, lambda v: not v["permissions"] or v["permissions"][0]["id"] != first["id"])
            v = h.wait(x, at("end"), secs=60)
            asked[word] = [(e["data"].get("tool"), e["data"].get("decision"), e["data"].get("by")) for e in v["events"] if e["kind"] == "answer"]
        kept = [(worktree(v) / n).exists() for n in ("asked.txt", "asked-too.txt")]
        check(asked["write"] == asked["try"] and [a[2] for a in asked["try"]][:2] == ["person", "person"] and ("Bash", "deny", "rule") in asked["try"] and kept == [False, False],
              "an edit and a command a writing step asks about are asked about in a step that tries things too, and what a writing step refuses is refused", json.dumps(asked))
        check([picked[w]["of"] for w in ("write", "try")] == ["step", "item"], "the agent of a step that tries things is not picked to combine or mend the work; that of a step that writes is", json.dumps(picked))

        # A day later there is a backup with the workflow in it; lost and put back from there, the file says it still.
        backups = len(h.entries("workroom.backup"))
        clock.write_text(str(24 * 3600 + 60))
        until(lambda: len(h.entries("workroom.backup")) > backups, "the next day's backup")
        file, name = root / "workflows" / "tries.yaml", h.entries("workroom.backup")[-1]["detail"]["name"]
        written = file.read_text()
        file.unlink()
        lost = h.call("GET", "/api/orgs/default/workflows/tries")[0]
        file.write_text((h.home / "backups" / name / "settings" / "workflows" / "tries.yaml").read_text())
        back = h.ok("GET", "/api/orgs/default/workflows/tries")["workflow"]["steps"][3]["access"]
        check(lost == 404 and file.read_text() == written and "access: try" in written and back == "try", "a workflow put back from a backup has the choice still", f"{lost} {back}")
    except Exception as e:
        check(False, "the checks of a step that tries things could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")
