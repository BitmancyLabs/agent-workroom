"""The flow check's `software_factory` part, in a Workroom of its own: `flow.py WORKROOM --only software_factory` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, rested, Workroom


# fits: crates/workroom/src/engine/examples.rs crates/workroom/src/engine/actions/project_check.rs
# seconds: 55
def software_factory(base, others):
    """The template Software factory, written into an organization as a person would from New workflow, and run: a small
    request is built at once, a big one is planned and waits for the person, an unclear one comes to them, work that keeps
    coming back does too, a project with no check goes on to the checker, who is told so, and work that changes at Finish is
    checked again."""
    cfg = base / "sf-settings" / "config.toml"
    root = cfg.parent
    root.mkdir(parents=True)
    h = Workroom(base / "h-sf", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    made = h.ok("POST", "/api/orgs/default/workflow-examples/software-factory", {})
    got = h.ok("GET", "/api/orgs/default/workflows/software-factory")
    check(got.get("warnings", []) == [] and all(x["made"] for x in made["agents"] + made["prompts"])
          and [x["id"] for x in made["agents"]] == ["sorter", "planner", "builder", "reviewer"]
          and all(s.get("about") for s in got["workflow"]["steps"] if s["category"] not in ("done", "stopped")),
          "Software factory is written whole, with its four agents, and says what each step is for", json.dumps(made)[:600])

    project = lambda name: h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
    plain, checked = project("repo-sf-plain"), project("repo-sf-checked")
    h.ok("POST", f"/api/projects/{checked}/check-command", {"command": "test -f work.txt && echo tests-passed"})
    says = lambda name, text: (root / "prompts" / f"{name}.md").write_text(text + "\n")
    says("outline", "md PLANNED Done when: work.txt exists.\noutcome ready")
    says("build-the-item", "writenow work.txt built\nmd BUILT\noutcome done")
    says("check-by-trying", "say it holds\noutcome approve")

    def go(title, sorted_as, p=checked):
        says("sort", f"md SORTED Done when: work.txt exists.\noutcome {sorted_as}")
        t = h.new_task(p, "Do it.", title=title, workflow="software-factory")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "sort"})
        return t

    at = lambda t, step: h.wait(t, lambda v: v["task"]["step"] == step and rested(v), secs=120)
    went = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]
    told = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt"]
    picks = lambda t, word: h.ok("POST", f"/api/tasks/{t}/outcome", {"word": word})

    t = go("Small", "small")
    prompts = told(at(t, "ready"))
    picks(t, "done")
    check(went(t) == ["sort", "build", "test", "review", "ready", "finished"] and len(prompts) == 3 and "SORTED" in prompts[1]
          and all(x in prompts[2] for x in ("SORTED", "BUILT", "tests-passed")),
          "a small request is built at once, and its checker is shown the list, the builder's word and what the check said",
          json.dumps([went(t), prompts[-1:]])[:900])

    t = go("Big", "big")
    before = told(at(t, "plan-ok"))
    picks(t, "approve")
    prompts = told(at(t, "ready"))
    check(went(t) == ["sort", "plan", "plan-ok", "build", "test", "review", "ready"] and "SORTED" in before[1]
          and all("PLANNED" in x for x in prompts[2:]),
          "a big request is planned first and waits for the person, and builder and checker are shown the plan", json.dumps(went(t)))

    t = go("Unclear", "unclear")
    at(t, "needs-me")
    check(went(t) == ["sort", "needs-me"], "an unclear request comes to the person before anything is built", json.dumps(went(t)))
    says("sort", "md SORTED Done when: work.txt exists.\noutcome small")
    h.prompt(t, "The blue one.")
    prompts = told(at(t, "ready"))
    h.prompt(t, "Make it green.")
    h.wait(t, lambda v: len(went(t)) > 6 and v["task"]["step"] == "ready" and rested(v), secs=120)
    again = told(h.task(t))
    check(went(t) == ["sort", "needs-me", "sort", "build", "test", "review", "ready", "build", "test", "review", "ready"]
          and "The blue one." in prompts[1] and "Make it green." in again[4],
          "what the person writes to an item that waits goes to the agent it is for, and changed work is checked again",
          json.dumps([went(t), again[1:]])[:1200])

    # Newer work changed the same file: what the agent makes of the two at Finish is read before it goes in, and where it
    # fails the check it is mended first.
    repo = project("repo-sf-newer")
    h.ok("POST", f"/api/projects/{repo}/check-command", {"command": "if grep -qs wrong work.txt; then exit 1; fi; echo tests-passed", "fix_rounds": 0})
    ONCE = ["sort", "build", "test", "review", "ready", "finished"]
    for title, both, then in (("Clash", "both", ["review", "ready"]), ("Clash that fails", "wrong", ["build", "test", "review", "ready"])):
        says("build-the-item", f"onclash work.txt {both}\nwritenow work.txt {title}\nmd BUILT\noutcome done")
        t = go(title, "small", repo)
        at(t, "ready"); picks(t, "done")
        newer = h.new_task(repo, f"writenow work.txt newer than {title}", title="Newer", workflow="simple", mode="accept-edits", start=True)
        h.wait(newer, lambda v: idle(v) and v["turns"])
        h.finish(newer); h.wait(newer, lambda v: v["task"]["state"] == "merged")
        says("build-the-item", "writenow work.txt mended\nmd BUILT\noutcome done")
        h.finish(t)
        v = h.wait(t, lambda v: went(t) == ONCE + then and rested(v), secs=120)
        inside = (base / "repo-sf-newer" / "work.txt").read_text().strip()
        why = "Nobody has read the combined work yet" if both == "both" else "the project's check failed"
        check(v["task"]["state"] != "merged" and inside == f"newer than {title}" and any(why in x for x in told(v)[3:]),
              f"{title}: work that changes at Finish is checked again, and nothing of it is in the project before", json.dumps([went(t), inside, told(v)[3:]])[:1800])
        picks(t, "done"); h.finish(t)
        h.wait(t, lambda v: v["task"]["state"] == "merged")

    t = go("No check", "small", plain)
    prompts = told(at(t, "ready"))
    h.ok("POST", f"/api/projects/{plain}/settings", {"key": "workflow", "value": "software-factory"})
    warned = [(w["step"], w["text"]) for w in h.ok("GET", "/api/orgs/default/workflows/software-factory")["warnings"]]
    check(went(t) == ["sort", "build", "test", "review", "ready"] and "the project has none" in prompts[2]
          and len(warned) == 1 and warned[0][0] == "test" and "repo-sf-plain has none" in warned[0][1] and 'leads to "review"' in warned[0][1],
          "in a project with no check the work goes on to the checker, who is told that none has run, and the workflow's page says so",
          json.dumps([went(t), warned, prompts[-1:]])[:1200])

    says("check-by-trying", "say FOUND a fault\noutcome changes")
    t = go("Comes back", "small")
    v = at(t, "needs-me")
    check(went(t) == ["sort"] + ["build", "test", "review"] * 3 + ["needs-me"] and "FOUND a fault" in told(v)[3],
          "work that keeps coming back is built three times, each time with what was found, and is the person's then",
          json.dumps([went(t), v["workflow"]["why"]])[:900])
