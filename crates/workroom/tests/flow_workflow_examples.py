"""The flow check's `workflow_examples` part, in a Workroom of its own: `flow.py WORKROOM --only workflow_examples` runs it alone.
What the parts share is in flowlib.py."""
import json, os
from flowlib import check, FAKE, new_repo, rested, Workroom


def workflow_examples(base, others):
    """An example workflow written into an organization adds all its files or none: a named agent or a prompt file
    of the organization's own that has the example's name is kept and used only when a step can use it, and one that
    cannot be used is refused before anything is written."""
    try:
        cfg = base / "we-settings" / "config.toml"
        root = cfg.parent
        (root / "agents").mkdir(parents=True)
        # A `copilot` program on the PATH (the stand-in agent), so a project may run Copilot by its own settings.
        bin_dir = base / "we-bin"
        bin_dir.mkdir()
        (bin_dir / "copilot").symlink_to(FAKE)
        h = Workroom(base / "h-we", {"WORKROOM_CONFIG": str(cfg), "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}).start(); others.append(h)
        files = lambda: sorted(str(p.relative_to(root)) for p in root.rglob("*") if not p.is_dir() or p.is_symlink())
        add = lambda id: h.call("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": id, "name": id})

        # An agent file of the example's name that does not read: it is not "kept", and nothing is written.
        (root / "agents" / "reviewer.md").write_text("no front matter here\n")
        before = files()
        status, said = add("broken-agent")
        check(status == 409 and "reviewer" in said.get("error", "") and files() == before,
              "an example whose agent the organization has in a file that cannot be used is refused, and writes nothing",
              f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "agents" / "reviewer.md").unlink()

        # A prompt of the example's name that is a folder, or a link out of the organization's folder: not a prompt
        # a step can read, so refused before anything is written.
        (root / "prompts" / "review.md").mkdir(parents=True)
        before = files()
        status, said = add("folder-prompt")
        check(status == 409 and "prompts/review.md" in said.get("error", "") and files() == before,
              "an example whose prompt's name is a folder is refused, and writes nothing", f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "prompts" / "review.md").rmdir()
        outside = base / "we-outside.md"
        outside.write_text("elsewhere\n")
        (root / "prompts" / "build.md").symlink_to(outside)
        before = files()
        status, said = add("linked-prompt")
        check(status == 409 and "prompts/build.md" in said.get("error", "") and files() == before and outside.read_text() == "elsewhere\n",
              "an example whose prompt's name is a link out of the organization's folder is refused, and writes nothing",
              f"{status} {said} {sorted(set(files()) - set(before))}")
        (root / "prompts" / "build.md").unlink()

        # A write that fails after the agents were made (here prompts/ is a file, so no prompt can be written in it):
        # the agents this call made are taken back, through the same door, and the record has both.
        (root / "prompts").rmdir()
        (root / "prompts").write_text("not a folder\n")
        before = files()
        status, said = add("late-failure")
        agent_rec = [(e["action"], e["detail"].get("id")) for e in h.entries(prefix="named_agent.")]
        check(status >= 400 and files() == before
              and sorted(agent_rec) == sorted([("named_agent.add", "builder"), ("named_agent.add", "reviewer"), ("named_agent.remove", "builder"), ("named_agent.remove", "reviewer")]),
              "an example that fails after some of its files were written takes them back, and the record has both",
              f"{status} {said} {sorted(set(files()) - set(before))} {agent_rec}")
        (root / "prompts").unlink()

        # With nothing in the way, every file is made; a second copy keeps and uses them.
        made = h.ok("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "first", "name": "Ship #2"})
        again = h.ok("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "second", "name": "Fix: crash"})
        names = {w["id"]: w.get("name") for w in h.ok("GET", "/api/orgs/default/workflows")["workflows"]}
        check(all(a["made"] for a in made["agents"] + made["prompts"]) and not any(a["made"] for a in again["agents"] + again["prompts"])
              and names.get("first") == "Ship #2" and names.get("second") == "Fix: crash",
              "an example makes its files where there are none, a second copy uses them, and each keeps the name given",
              json.dumps([made["agents"], made["prompts"], again["agents"], names])[:600])

        # A check command given with the example: a step of its own runs it after each build, and the reviewer, which
        # runs nothing itself, is shown what it printed. One that is not one line is refused before anything is written.
        listed = {x["id"]: x for x in h.ok("GET", "/api/workflow-examples")["examples"]}
        before = files()
        s_bad, bad = h.call("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "bad-check", "name": "Bad check", "check": "make test\nrm -rf ."})
        check(listed["build-and-review"]["takes_check"] is True and s_bad == 400 and "one line" in bad.get("error", "") and files() == before,
              "the example says it takes a check command, and one of more than one line is refused before anything is written", f"{s_bad} {bad}")
        h.ok("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "checked", "name": "Checked", "check": "test -f work.txt && echo tests-passed"})
        got = h.ok("GET", "/api/orgs/default/workflows/checked")
        steps = {x["id"]: x for x in got["workflow"]["steps"]}
        order = [x["id"] for x in got["workflow"]["steps"]]
        check(got.get("warnings", []) == []
              and order.index("build") < order.index("check") < order.index("review")
              and steps["build"]["outcomes"]["done"] == "check" and steps["check"]["outcomes"] == {"ok": "review", "failed": "build"}
              and steps["check"]["on"]["enter"][0] == {"run_command": {"run": ["sh", "-c", "test -f work.txt && echo tests-passed"], "timeout": 600}}
              and "command_output" in steps["build"]["show"],
              "with a check command the example gets a Checking step between the build and the review, which runs it", json.dumps(steps.get("check"))[:500])
        (root / "prompts" / "build.md").write_text("writenow work.txt built\nmd I built work.txt.\noutcome done\n")
        (root / "prompts" / "review.md").write_text("say the reviewer read the test output\noutcome approve\n")
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-we"))})["id"]
        t = h.new_task(pa, "Add the file.", title="Checked work", workflow="checked")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "build"})
        v = h.wait(t, lambda v: v["task"]["step"] == "approval" and rested(v), secs=120)
        prompts = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        ran = v["workflow"]["command"]
        moves = [(e["detail"]["from"], e["detail"]["to"]) for e in h.entries("task.move", task=t)]
        check(moves == [("todo", "build"), ("build", "check"), ("check", "review"), ("review", "approval")]
              and len(prompts) == 2 and "tests-passed" in prompts[1] and ": ok" in prompts[1]
              and ran["step"] == "check" and ran["result"] == "ok" and ran["run"] == ["sh", "-c", "test -f work.txt && echo tests-passed"]
              and "tests-passed" in ran["output"] and ran["head"] == v["turns"][0]["commit_sha"] and "told" not in ran,
              "the built work is checked by the command, the reviewer is told its output and result, and the item's view keeps the last command for Review & finish",
              json.dumps({"moves": moves, "ran": ran, "review": prompts[-1][-600:] if prompts else ""})[:1200])
        # Bug review: one agent that only reads, whose list waits for the person. It takes no check command.
        listed = {x["id"]: x for x in h.ok("GET", "/api/workflow-examples")["examples"]}
        bug = listed.get("bug-review", {})
        check([x["name"] for x in h.ok("GET", "/api/workflow-examples")["examples"]] == ["Draft and approve", "Research and decide", "Plan, build and review", "Software factory", "Build and review", "Bug review"]
              and bug.get("takes_check") is False and bug.get("prompts") == ["prompts/bug-review.md"]
              and bug.get("agents") == [{"id": "bug-reviewer", "name": "Bug reviewer"}],
              "the templates are listed in order, those for any kind of work first, Bug review with its one prompt and its one agent", json.dumps(listed)[:600])
        s_check, said_check = h.call("POST", "/api/orgs/default/workflow-examples/bug-review", {"check": "make test"})
        made = h.ok("POST", "/api/orgs/default/workflow-examples/bug-review", {})
        got = h.ok("GET", "/api/orgs/default/workflows/bug-review")
        steps = {x["id"]: x for x in got["workflow"]["steps"]}
        check(s_check == 400 and "takes no check command" in said_check.get("error", "")
              and made["agents"] == [{"id": "bug-reviewer", "made": True}] and made["prompts"] == [{"path": "prompts/bug-review.md", "made": True}]
              and got.get("warnings", []) == [] and steps["review"]["access"] == "read" and steps["review"]["agent"] == "bug-reviewer"
              and steps["findings"]["category"] == "waiting" and steps["review"]["outcomes"]["done"] == "findings"
              and "Do not file issues" in (root / "prompts" / "bug-review.md").read_text(),
              "Bug review is written whole: its agent, its prompt, and a review that only reads and waits for the person",
              json.dumps({"made": made, "steps": steps})[:900])
        (root / "prompts" / "bug-review.md").write_text("read README.md\nsay 1. README.md:1 says throwaway\noutcome done\n")
        t = h.new_task(pa, "Look over the whole project.", title="Bugs", workflow="bug-review")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "review"})
        v = h.wait(t, lambda v: v["task"]["step"] == "findings" and rested(v), secs=120)
        check(len(v["turns"]) == 1 and v["turns"][0]["commit_sha"] == "" and v["task"]["state"] == "idle" and v["task"]["merge_sha"] == "",
              "on Bug review the reviewer reads, changes nothing, and its list waits for the person", json.dumps(v["turns"])[:600])

        # What the person types to the list that waits goes to the reviewer, not to an agent that may change the work.
        h.prompt(t, "Look at the prices too.")
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and v["task"]["step"] == "findings" and rested(v), secs=120)
        asked = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        check("Look at the prices too." in asked[1] and "say 1. README.md:1" in asked[1] and v["turns"][1]["read_only"] and v["turns"][1]["commit_sha"] == "",
              "what the person writes to an item that waits goes to the template's own agent, which only reads", json.dumps([asked[1:], v["turns"][1:]])[:900])

        # Plan, build and review: a plan that waits for the person, the work, the check command, then another agent
        # checks it against the plan, shown the plan's note, and the item waits for the person's OK.
        made = h.ok("POST", "/api/orgs/default/workflow-examples/plan-build-review", {"check": "test -f work.txt && echo tests-passed"})
        got = h.ok("GET", "/api/orgs/default/workflows/plan-build-review")
        steps = {x["id"]: x for x in got["workflow"]["steps"]}
        check(got.get("warnings", []) == [] and made["agents"] == [{"id": "planner", "made": True}, {"id": "builder", "made": False}, {"id": "reviewer", "made": False}]
              and steps["review"]["independent_of"] == ["build"] and steps["check"]["outcomes"] == {"ok": "review", "failed": "build"}
              and steps["plan-ok"]["next_move"] == "person" and steps["plan"]["next_move"] == "agent" and all(x.get("about") for x in got["workflow"]["steps"] if x["category"] != "done" and x["category"] != "stopped"),
              "Plan, build and review is written with its planner, uses the builder and reviewer there are, checks between the build and the review, and says what each step is for",
              json.dumps({"made": made, "steps": list(steps)})[:900])
        (root / "prompts" / "outline.md").write_text("md Done when: 1. work.txt exists.\noutcome ready\n")
        (root / "prompts" / "do-the-work.md").write_text("writenow work.txt built\nmd I built work.txt.\noutcome done\n")
        (root / "prompts" / "check-the-work.md").write_text("say line 1 holds\noutcome approve\n")
        t = h.new_task(pa, "Add the file.", title="Planned work", workflow="plan-build-review")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "plan"})
        h.wait(t, lambda v: v["task"]["step"] == "plan-ok" and rested(v), secs=120)
        h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "approve"})
        v = h.wait(t, lambda v: v["task"]["step"] == "approval" and rested(v), secs=180)
        prompts = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
        moves = [(e["detail"]["from"], e["detail"]["to"]) for e in h.entries("task.move", task=t)]
        check(moves == [("todo", "plan"), ("plan", "plan-ok"), ("plan-ok", "build"), ("build", "check"), ("check", "review"), ("review", "approval")]
              and len(prompts) == 3 and "Done when: 1. work.txt exists." in prompts[1] and "Done when: 1. work.txt exists." in prompts[2]
              and "I built work.txt." in prompts[2] and "tests-passed" in prompts[2],
              "on Plan, build and review the plan waits for the person, the builder and the checker are each shown the plan, and the checker the builder's note and the check's output",
              json.dumps({"moves": moves, "check": prompts[-1][-900:] if prompts else ""})[:1500])
        check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")

        # The login the example's agents run as is one a task of this organization may choose: a project of
        # another organization that runs its own login by its own settings does not offer it here.
        h.ok("POST", "/api/orgs", {"id": "desk", "name": "Desk"})
        other = new_repo(base / "repo-we-desk")
        pd = h.ok("POST", "/api/projects", {"path": str(other)})["id"]
        h.ok("POST", f"/api/projects/{pd}/settings", {"key": "org", "value": "desk"})
        set_kind = h.call("POST", f"/api/projects/{pd}/settings", {"key": "agent.kind", "value": "copilot"})
        kinds = next(x["kinds"] for x in h.ok("GET", "/api/state")["projects"] if x["id"] == pd)
        here = h.call("POST", "/api/orgs/default/workflow-examples/build-and-review", {"id": "on-copilot", "name": "On Copilot", "account": "copilot"})
        there = h.call("POST", "/api/orgs/desk/workflow-examples/build-and-review", {"id": "on-copilot", "name": "On Copilot", "account": "copilot"})
        check(set_kind[0] == 200 and kinds[0]["word"] == "copilot" and here[0] == 400 and "not offered" in here[1].get("error", "")
              and there[0] == 200,
              "an example's agents run only as a login a task of its organization may choose, not one a project of another organization runs",
              json.dumps([set_kind, kinds[:1], here, there[0]])[:700])

        # An example organization for someone new to all of it: a household, made in one step with its notes and two
        # example workflows and their agents, each file in the record. The person's own name wins over the example's.
        listed = h.ok("GET", "/api/workflow-examples")["orgs"]
        home = h.ok("POST", "/api/orgs", {"example": "household", "name": "Our family"})
        wfs = {w["id"]: w.get("name") for w in h.ok("GET", f"/api/orgs/{home['org']['id']}/workflows")["workflows"]}
        org_dir = root / "orgs" / home["org"]["id"]
        check({x["id"] for x in listed} == {"household", "small-business", "research"}
              and home["org"]["name"] == "Our family" and "Never send" in home["org"]["notes"]
              and all(w["added"] for w in home["workflows"]) and {"draft-and-approve", "research-and-decide"} <= set(wfs)
              and (org_dir / "agents" / "writer.md").is_file() and (org_dir / "agents" / "researcher.md").is_file(),
              "an example organization is made in one step with its notes, two example workflows and their agents, the person's name kept",
              json.dumps([home, wfs])[:900])
        # With no login chosen, an example's agents run as what new work runs as, not the program its files name.
        h.ok("POST", "/api/settings", {"key": "agent.kind", "value": "copilot"})
        h.ok("POST", "/api/orgs", {"id": "plain", "name": "Plain"})
        h.ok("POST", "/api/orgs/plain/workflow-examples/draft-and-approve", {})
        writer = (root / "orgs" / "plain" / "agents" / "writer.md").read_text()
        check("kind: copilot" in writer and "kind: claude" not in writer,
              "an example added with no login chosen runs its agents as the person's default login", writer[:400])
        s_bad, bad = h.call("POST", "/api/orgs", {"example": "castle", "name": "Castle"})
        check(s_bad == 404 and not (root / "orgs" / "castle").exists(),
              "an example organization that is not there is refused, and nothing is made", json.dumps([s_bad, bad])[:400])
    except Exception as e:
        import traceback
        check(False, "the example workflow checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")
