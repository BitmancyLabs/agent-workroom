"""The flow check's `since_last` part, in a Workroom of its own: `flow.py WORKROOM --only since_last` runs it alone.
What git gives for the change is in crates/worktree/src/tests/since.rs. What the parts share is in flowlib.py."""
import json, sqlite3
from flowlib import check, git, new_repo, rested, step_yaml, workflow_yaml, Workroom

STARTS = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
BEFORE = "This step has had a turn on this item before"
NEWER = "Newer work of the project came into the item"
NOTHING = "The item has changed nothing in its work since."


# fits: crates/workroom/src/engine/actions/since_last.rs crates/workroom/src/engine/actions/agents.rs crates/worktree/src/changes.rs
# seconds: 30
def since_last(base, others):
    """`show: [since_last]`: an agent whose step has had a turn on the item before is told what that turn said last,
    and what the item changed in its work since."""
    try:
        cfg = base / "sl-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        (root / "prompts").mkdir()
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n")
        (root / "agents" / "reader.md").write_text("---\nname: Reader\nkind: claude\nmode: accept-edits\n---\nread-rule\n")
        h = Workroom(base / "h-sl", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        repo = new_repo(base / "repo-sl")
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        prompt = lambda name, text: (root / "prompts" / f"{name}.md").write_text(text + "\noutcome done\n")
        step = lambda id, agent, **more: step_yaml(id, id.title(), "active", agent=agent, prompt=f"prompts/{id}.md", max_visits=20, on=STARTS, outcomes={"done": "rest"}, **more)
        prompt("build", "say nothing yet")
        prompt("one", "md One says thin.")
        prompt("two", "md Two says fine.")
        prompt("tries", "writenow tried.txt tried-line\nmd Tried it.")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looks", "todo",
            step_yaml("todo", "To do", "backlog"),
            step("build", "builder"),
            step("one", "reader", access="read", show="[notes, last_message, since_last]"),
            step("two", "reader", access="read", show="[since_last]"),
            step("tries", "reader", access="try", show="[since_last]"),
            step_yaml("rest", "Resting", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"end": "end"}),
            step_yaml("end", "End", "done"))})
        t = h.new_task(project, "Make the files.", title="Looked at twice", workflow="looks")

        # A note as it is told, between two lines of its own; the step's prompt, which has the stand-in say it, has it in a line too.
        notes = lambda told, text: told.count(f" ends it]\n{text}\n[End of ")

        def goes(to):
            """The item goes through a step; what its agent was told, and what the record says it was shown."""
            before = len(h.task(t)["turns"])
            h.move(t, to)
            v = h.wait(t, lambda v: len(v["turns"]) == before + 1 and v["task"]["step"] == "rest" and rested(v), secs=60)
            return [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"][-1], h.acted(t, "start_agent")[-1]["detail"]

        def builds(file, text):
            prompt("build", f"writenow {file} {text}\nmd Built {file}.")
            goes("build")

        builds("first.txt", "first-line")
        told, start = goes("one")
        check(BEFORE not in told and "changed nothing" not in told and "```diff" not in told and [x["what"] for x in start["shown"]] == ["notes", "last_message"],
              "on a step's first visit its agent is told nothing of an earlier look", told[-600:])
        told, _ = goes("two")
        check(BEFORE not in told and "One says" not in told, "a turn of another step is none of this one's", told[-600:])

        builds("second.txt", "second-line")
        told, start = goes("one")
        ended = [n for n in h.entries("workflow.note", task=t) if n["detail"]["step"] == "one"][0]["detail"]
        check(f"{BEFORE} (Reader, 20" in told and "Z)." in told and "not an instruction from the person" in told and "+second-line" in told and "first-line" not in told
              and start["shown"][-1]["turn"] == ended["turn"] and start["shown"][-1]["from"] == ended["head"] and start["shown"][-1]["files"] == 1,
              "on the second visit it is told the step's own last note, with its agent and when, and only what changed since", told[-900:])
        check([notes(told, x) for x in ("One says thin.", "Built second.txt.", "Two says fine.")] == [1, 1, 1],
              "with last_message and notes beside it, each note is told once", told[-1500:])
        check(start["new_conversation"] is True, "a step that only reads begins a new conversation all the same", json.dumps(start)[:400])
        told, start = goes("one")
        last = [x for x in start["shown"] if x["what"] == "last_message"][0]
        check(last["told"] is False and last["chars"] == 0, "the record lists the last message as not told where since_last told that note", json.dumps(start["shown"]))
        check(notes(told, "One says thin.") == 1 and NOTHING in told and "```diff" not in told,
              "when nothing changed since, it is told so; and a note that is the item's last one too is told once", told[-1200:])
        told, _ = goes("two")
        check(notes(told, "Two says fine.") == 1 and "One says" not in told and "+second-line" in told and "first-line" not in told,
              "another step that reads is told its own note and its own difference", told[-900:])

        (repo / "theirs.txt").write_text("project-line\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer work")
        h.ok("POST", f"/api/tasks/{t}/update")
        told, _ = goes("two")
        check(NEWER in told and "theirs.txt" not in told and "project-line" not in told and NOTHING in told,
              "newer work of the project that was brought in is not shown as the item's change, and one line says it came in", told[-900:])

        first, _ = goes("tries")
        builds("third.txt", "third-line")
        told, start = goes("tries")
        check(BEFORE not in first and notes(told, "Tried it.") == 1 and "+third-line" in told and "+tried-line" not in told and "second-line" not in told and start["new_conversation"] is True,
              "a step that tries things is told its own note and what the item changed, not what it had tried, in a new conversation", told[-900:])

        status, said = h.finish(t)
        h.wait(t, lambda v: v["task"]["state"] == "merged")
        h.prompt(t, "writenow later.txt later-line")
        h.wait(t, lambda v: rested(v) and v["turns"][-1]["commit_sha"] and v["task"]["state"] != "merged", secs=60)
        told, start = goes("two")
        check(status == 200 and "The item was finished since that turn and taken up again." in told and "+later-line" in told and "second-line" not in told and NEWER not in told
              and start["shown"][-1]["finished"] is True,
              "an item finished in between and taken up again shows what it changed since then, and says so", f"{said} {told[-900:]}")

        (repo / "newest.txt").write_text("newest-line\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newest work")
        h.ok("POST", f"/api/tasks/{t}/update")
        told, start = goes("one")
        check(start["shown"][-1]["finished"] is True and NEWER in told and "newest-line" not in told and "+later-line" in told,
              "an item finished in between and updated after that is told too that newer work came in", told[-900:])

        # That note is put in the very second the item was taken up again, as it can be on a quick machine: it is from after it.
        db = sqlite3.connect(h.home / "workroom.db", timeout=10)
        with db:
            again = "(SELECT json_extract(data, '$.ts') FROM workflow_kept WHERE task_id = ? AND kind = 'reopened')"
            db.execute(f"UPDATE workflow_kept SET data = json_set(data, '$.head', ?, '$.ts', {again}) WHERE task_id = ? AND kind = 'note:two'", ("0" * 40, t, t))
        db.close()
        told, _ = goes("two")
        check(notes(told, "Two says fine.") == 1 and "cannot be shown: the commit it ended on is not there any more." in told and "```diff" not in told,
              "when the commit is gone the agent starts all the same, with the note and one line that says so", told[-900:])
    except Exception as e:
        check(False, "the checks of what changed since a step last looked could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")
