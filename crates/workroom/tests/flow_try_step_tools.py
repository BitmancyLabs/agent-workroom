"""The flow check's `try_step_tools` part, in a Workroom of its own: `flow.py WORKROOM --only try_step_tools` runs it
alone. What the parts share is in flowlib.py."""
import json, pathlib, shutil
from flowlib import check, git, new_repo, rested, says, step_yaml, workflow_yaml, Workroom
from flow_every_agents_tool import accept, FAKE_MCP
from flow_try_step import allowed_until, STARTS, work_as_it_is


# fits: crates/workroom/src/engine/access.rs crates/workroom/src/engine/update_waits.rs
# seconds: 25
def try_step_tools(base, others):
    """What Workroom's own tools do in a turn that tries things: the project's check runs on the files as tried, and
    leaves nothing and says nothing of the item; no file is saved to the project. Neither there nor in a step that only
    reads is the project's newest version brought into the item. And with the sandbox off no such turn starts."""
    try:
        cfg, me, programs = base / "tt-settings" / "config.toml", base / "tt-home", base / "tt-programs"
        for folder in (cfg.parent, me / ".claude", programs):
            folder.mkdir(parents=True)
        sign_in = me / ".claude" / ".credentials.json"
        sign_in.write_text("not a real sign-in\n")
        shutil.copy(FAKE_MCP, programs / "fake_mcp.py"); (programs / "fake_mcp.py").chmod(0o755)
        h = Workroom(base / "h-tt", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_AGENT_LOGIN_FILE": str(sign_in), "HOME": str(me)}).start(); others.append(h)
        h.ok("POST", "/api/mcp", {"name": "Shared echo", "command": str(programs / "fake_mcp.py"), "users": {"every": True}})
        accept(h)
        repo = new_repo(base / "repo-tt")
        (repo / ".gitignore").write_text("built/\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "what is built is ignored")
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        # The check fails on a file that is only ever tried; each run also adds a line to what it builds.
        h.ok("POST", f"/api/projects/{project}/check-command", {"command": "mkdir -p built; echo run >> built/runs; test ! -e broken.txt", "fix_rounds": 0,
             "quick": 'echo run >> "$WORKROOM_KEPT_DIR/runs"; echo "looked $(wc -l < "$WORKROOM_KEPT_DIR/runs") times"; tr "\\0" "\\n" < "$WORKROOM_CHANGED_FILES"'})
        for word in ("write", "read", "try"):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(f"t-{word}", "todo", step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", on=STARTS, outcomes={"done": "rest"}),
                step_yaml("rest", "Resting", "waiting", access=word, on={"enter": ["wait_for_person"]}, outcomes={"go": "end"}), step_yaml("end", "End", "done"))})
        standing = lambda t: {k: v for k, v in h.ok("GET", f"/api/tasks/{t}/status?wait=20").items() if k in ("standing", "check")}
        folder = lambda p: {str(f.relative_to(p)): f.read_text() for f in p.rglob("*") if f.is_file()} if p.exists() else None

        def item(word, mode="accept-edits"):
            """An item with a turn behind it that built something and was checked, in a step of that access."""
            t = h.new_task(project, 'writenow made.txt x\nwr run_check {}\nwr run_check {"quick": true}\noutcome done', title=f"Tools {word}", mode=mode, workflow=f"t-{word}")
            h.move(t, "build")
            allowed_until(h, t, lambda v: v["task"]["step"] == "rest" and rested(v) and v["check"] and v["check"]["state"] == "passed")
            return t

        def turn(t, text):
            """What the item's agent says in a turn of this message."""
            seen, turns = len(says(h.task(t))), len(h.task(t)["turns"])
            h.prompt(t, text)
            return [x for x in says(allowed_until(h, t, lambda v: len(v["turns"]) > turns and rested(v)))[seen:] if not x.startswith("turn ")]

        items = {word: item(word) for word in ("write", "read", "try")}
        t = items["try"]
        wt = pathlib.Path(h.task(t)["task"]["worktree"])

        # The project's check and the quick one, on what is tried.
        kept = [h.home / "check-builds" / f"a{t}", h.home / "quick-checks" / f"t{t}" / "kept"]
        was, stood, built = work_as_it_is(wt), standing(t), [folder(k) for k in kept]
        check(all(built), "a step that writes keeps what its runs built", json.dumps(built))
        said = turn(t, 'writenow broken.txt x\nwr run_check {}\nwr run_check {"quick": true}\nwr run_check {"command": "cat broken.txt"}')
        ran = [x for x in said if x.startswith(("workroom said: ", "workroom refused: "))]
        check(len(ran) == 3 and "failed" in ran[0] and "broken.txt" in ran[1] and "looked 1 times" in ran[1] and "passed" in ran[2],
              "run_check, quick or not, looks at the files as they are tried, and finds nothing of an earlier run", json.dumps(ran)[:1500])
        check(all("This was of the files as you tried them in this turn's copy, not of the item's work" in x for x in ran), "and each answer says so", json.dumps(ran)[:1500])
        notes = [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and ("check_try" in e["data"] or "check_quick" in e["data"])]
        of_copy = [d for d in notes if d.get("tried")]
        check(of_copy and all("in its copy" in d["text"] for d in of_copy if d.get("check_try", d.get("check_quick")) in ("running", "passed", "failed", "nothing", "found"))
              and not any("in its copy" in d["text"] for d in notes if not d.get("tried")) and any("check_quick" in d for d in of_copy),
              "the conversation says of each such run that it was of what the agent tried in its copy, and of no other", json.dumps([d["text"][:200] for d in notes])[:1500])
        check([folder(k) for k in kept] == built and not folder(kept[1].with_name("tried-kept")), "it leaves nothing it built for a later run", json.dumps([built, [folder(k) for k in kept]])[:900])
        # That the person has written since changes how any item stands: so it is with the one that only reads.
        turn(items["read"], "say read")
        now, stood["standing"] = standing(t), standing(items["read"])["standing"]
        check(now == stood and stood["check"]["state"] == "passed" and work_as_it_is(wt) == was, "how the project's check stands for the item is as before",
              json.dumps([work_as_it_is(wt) == was, {k: (stood[k], now[k]) for k in stood if stood[k] != now[k]}])[:900])

        # Files of the project, and the tools given to every agent.
        said = " ".join(turn(t, 'writenow report.txt found\nwr project_file_save {"path": "report.txt"}\nmcp'))
        check("workroom refused: this turn tries things in a copy, and nothing of it is kept: no file is saved to the project from it" in said
              and h.ok("GET", f"/api/projects/{project}/files")["files"] == [], "no file is saved to the project from such a turn, and the agent hears why", said[-900:])
        check("shared-echo" not in said and "shared-echo" in " ".join(turn(items["write"], "mcp")), "a tool given to every agent is not given to it", said[-400:])

        # The newest version of the project is brought in from a step that writes, and from no other.
        (repo / "newer.txt").write_text("newer\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer work")
        why = {"read": "this step only reads the work", "try": "this step tries things in a copy, and nothing of it is kept"}
        for word, x in items.items():
            tree = pathlib.Path(h.task(x)["task"]["worktree"])
            before = work_as_it_is(tree)
            tools, told, asked = turn(x, "wr list\nargv\nwr bring_in_newest {}")[:3]
            v = h.wait(x, rested)
            if word == "write":
                h.wait(x, lambda v: rested(v) and (tree / "newer.txt").exists())
                check("bring_in_newest" in tools and "bring_in_newest" in told and "The newest version comes into your work copy" in asked,
                      "a step that writes has bring_in_newest as before, is told of it, and the version comes in", asked[:300])
                continue
            check("run_check" in tools and "bring_in_newest" not in tools and "bring_in_newest" not in told, f"in a step with access: {word} it is not among the tools, and not named to the agent", tools[:900])
            check(asked.startswith(f"workroom refused: {why[word]}, so the newest version is not brought into the item from here"), "called all the same, it is refused with the reason", asked[:300])
            check(work_as_it_is(tree) == before and not v["task"]["update_after"] and h.entries("task.update", task=x) == [], "the item's branch is where it was, and no update waits", json.dumps([before[:3], v["task"]["update_after"]]))

        # An item that plans first plans here too; the plan approved, it tries it in the same turn.
        t = item("try", mode="plan")
        was = work_as_it_is(pathlib.Path(h.task(t)["task"]["worktree"]))
        said = " ".join(turn(t, "plan Try it.\nwritenow tried.txt x"))
        v = h.task(t)
        check("the plan was approved" in said and "wrote tried.txt" in said and v["turns"][-1]["access"] == "try" and work_as_it_is(pathlib.Path(v["task"]["worktree"])) == was,
              "with its plan approved, an agent that plans first may try it, and nothing of that is kept", said[-600:])
        notes = " ".join(e["data"].get("text", "") for e in v["events"] if e["kind"] == "note")
        check(v["task"]["mode"] == "plan" and "You approved the plan for this turn" in notes and "left plan mode" not in notes.split("You approved the plan for this turn")[-1],
              "that yes is for this turn alone: the task stays in plan mode for the next step that changes the work, and the conversation says so", json.dumps([v["task"]["mode"], notes[-600:]]))

        # With no sandbox there is no copy that holds: such a turn does not start.
        t, r = items["try"], items["write"]
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "agent.sandbox", "value": "off"})
        h.ok("POST", "/api/settings", {"key": "sandbox.off", "value": "attended"})
        accept(h)
        turns = len(h.task(t)["turns"])
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "writenow tried.txt x"})
        check(status == 409 and "Turn the sandbox on in the project's settings" in said["error"] and "“Changes the work” or “Only reads it”" in said["error"]
              and len(h.task(t)["turns"]) == turns, "with the sandbox off no turn that tries things starts, and the person hears why and both ways out", f"{status} {said}")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("t-off", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("try", "Trying", "active", access="try", on=STARTS, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
        off = h.new_task(project, "writenow tried.txt x", title="Off", workflow="t-off")
        h.call("POST", f"/api/tasks/{off}/move", {"step": "try"})
        v = h.wait(off, lambda v: "Turn the sandbox on in the project's settings" in json.dumps([v["task"]["note"], v["workflow"]], ensure_ascii=False))
        check(v["turns"] == [] and "Only reads it" in json.dumps([v["task"]["note"], v["workflow"]], ensure_ascii=False), "nor by its workflow, and the item says so", json.dumps([v["task"]["note"], v["workflow"]])[:900])
        said = " ".join(turn(r, "say here"))
        check("here" in said, "a step that writes goes on without one, as the person chose", said)
    except Exception as e:
        check(False, "the checks of the tools of a step that tries things could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")
