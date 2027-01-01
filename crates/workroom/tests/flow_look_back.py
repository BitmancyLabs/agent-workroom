"""The flow check's `look_back` part: `flow.py WORKROOM --only look_back` runs it alone.
What the parts share is in flowlib.py."""
import json, os, subprocess
from flowlib import check, new_repo, rested, step_yaml, until, workflow_yaml, Workroom

near = lambda a, b: a is not None and abs(a - b) < 0.006


# fits: crates/workroom/src/track/patterns.rs crates/workroom/src/track/waits.rs crates/workroom/src/track/command_names.rs crates/workroom/src/track/calls.rs crates/workroom/src/look_back_cli.rs crates/workroom/src/engine/track.rs
# seconds: 25
def look_back(base, others):
    """One task a stand-in reader sends back once: the request and `workroom look-back` agree on the turns and cost."""
    cfg = base / "lb-settings" / "config.toml"
    root = cfg.parent
    (root / "agents").mkdir(parents=True)
    (root / "prompts").mkdir()
    for name in ("builder", "reviewer"):
        (root / "agents" / f"{name}.md").write_text(
            f"---\nname: {name.capitalize()}\nkind: claude\nmode: accept-edits\n---\nDo the {name}'s work.\n"
        )
    (root / "prompts" / "build.md").write_text("waitfor go\nread README.md\ncost 1.5\nsay built\noutcome done\n")
    (root / "prompts" / "review.md").write_text("cost 0.25\nsay no date\noutcome changes\n")
    h = Workroom(base / "h-lb", {"WORKROOM_CONFIG": str(cfg)}).start()
    others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-lb"))})["id"]
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("ship", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", max_visits=9,
                  on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "review"}),
        step_yaml("review", "In review", "active", agent="reviewer", prompt="prompts/review.md", access="read", max_visits=9,
                  on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished", "changes": "build"}),
        step_yaml("finished", "Finished", "done"))})

    task = h.new_task(p, "Write the page.", title="Letter", workflow="ship")
    h.move(task, "build")
    h.wait(task, lambda v: len(v["turns"]) == 1 and v["turns"][0]["state"] == "running", secs=30)
    h.go(task)
    # Wait for turn 1 (build) -> turn 2 (review returns changes) -> turn 3 (build waiting for go).
    h.wait(task, lambda v: len(v["turns"]) == 3 and v["task"]["step"] == "build" and v["turns"][2]["state"] == "running", secs=60)
    (root / "prompts" / "review.md").write_text("cost 0.5\nsay good\noutcome approve\n")
    h.go(task)
    h.wait(task, lambda v: v["task"]["step"] == "finished" and rested(v) and len(v["turns"]) == 4, secs=60)

    env = {**os.environ, "WORKROOM_CONFIG": str(cfg)}

    def both():
        last = {}

        def ask():
            last.clear()
            a = h.ok("GET", "/api/track-record?by=pattern&days=14")
            c = json.loads(subprocess.run(
                [h.program, "look-back", "--json", "--days", "14", "--home", str(h.home)],
                env=env, capture_output=True, text=True, check=True,
            ).stdout)
            last.update(api=a["counting"], cli=c["counting"])
            return (a, c) if not (a["counting"] or c["counting"]) else None

        try:
            return until(ask, "both answers to stop counting")
        except AssertionError:
            if not last:
                raise
            still = ", ".join(k for k, v in last.items() if v)
            raise AssertionError(f"timed out waiting for both answers to stop counting; still counting: {still}") from None

    ans, cli = both()
    cli_text = subprocess.run(
        [h.program, "look-back", "--days", "14", "--home", str(h.home)],
        env=env, capture_output=True, text=True, check=True,
    )
    check(cli == ans, "API and `workroom look-back --json` agree", f"{cli}\nvs\n{ans}")
    check(ans["tasks"] == 1 and ans["turns"] == 4 and near(ans["usd"], 3.75), "all four turns are counted", str(ans))
    by = {row["pattern"]: row for row in ans["patterns"]}
    ag = by["returned_by_agent"]
    check(ag["tasks"] == 1 and ag["of"] == 1 and ag["times"] == 1 and ag["turns"] == 2
          and near(ag["usd"], 2.0) and near(ag["share_usd"], 2.0 / 3.75)
          and ag["examples"] == [{"id": task, "title": "Letter", "project_id": p}],
          "only the repair build and second reading count as returned_by_agent", str(ag))
    check(by["check"]["tasks"] == 0 and by["returned_by_person"]["tasks"] == 0,
          "no other pattern fired", str(by))
    check("The last 14 days: 1 task" in cli_text.stdout
          and "sent back by another agent" in cli_text.stdout
          and "$2.00" in cli_text.stdout
          and "This is what doing it again took." in cli_text.stdout,
          "plain output matches what happened", cli_text.stdout)
    waits = ans["waits"]
    read = {k["kind"]: k for k in waits["kinds"]}.get("Read", {})
    check((read.get("calls"), read.get("tasks"), waits["turns_not_known"]) == (2, 1, 0) and read["examples"] == ag["examples"]
          and waits["seconds"] == h.ok("GET", f"/api/tasks/{task}/times")["sums"]["tools_seconds"]
          and "What agents waited for" not in cli_text.stdout,
          "what agents waited for is in the same answer, and less than a minute of it is not printed", str(waits))
    check(h.call("GET", "/api/track-record?by=wrong")[0] == 400, "unknown by is refused")

    # After the project moves to another organization, both the request and the command tell the task by number alone.
    h.ok("POST", "/api/orgs", {"name": "Press"})
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "org", "value": "press"})
    moved_ans, moved_cli = both()
    check(moved_cli == moved_ans, "API and CLI still agree after the project moved", f"{moved_cli}\nvs\n{moved_ans}")
    moved_ag = {row["pattern"]: row for row in moved_ans["patterns"]}["returned_by_agent"]
    check(moved_ag["examples"] == [{"id": task, "title": "", "project_id": None, "elsewhere": True}],
          "moved task is told by number alone", str(moved_ag))
