"""The flow check's `workspace_own` part, in a Workroom of its own: `flow.py WORKROOM --only workspace_own` runs it
alone. What the parts share is in flowlib.py."""
import json, subprocess
from flow_agent_pause_waits import post_signed
from flowlib import answer_all, check, idle, new_repo, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# fits: crates/workroom/src/engine/for_project.rs crates/workroom/src/engine/lead_choices.rs crates/workroom/src/config_cli.rs
# seconds: 25
def workspace_own(base, others):
    """A named agent and a workflow are for one workspace, and it says that its new tasks get them: a project there gets
    both unasked, its neighbours in another workspace and in none are refused them by name and are not offered them.
    Schedules and webhooks follow. Work under way goes on when a file is given to another workspace. A project does not move,
    and a workspace, an agent and a workflow are not removed, while that would leave one of them unusable. A save that does
    not mention the words keeps them."""
    cfg = base / "workspace-own" / "config.toml"
    press = cfg.parent / "orgs" / "press"
    bench = lambda id: press / "workspaces" / id / "workspace.md"
    def put(file, text):
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
    def workspace(id, name, words=""):
        put(bench(id), f"---\nschema_version: 1\nname: {name}\n{words}---\n")
    def agent(id, name, its=""):
        put(press / "agents" / f"{id}.md", f"---\nname: {name}\nkind: claude\n{its and f'workspace: {its}{chr(10)}'}---\n{id}-rule\n")
    def flow(id, its="", tail=""):
        text = workflow_yaml(id, "write", step_yaml("write", "Write", "active"), step_yaml("end", "End", "done"))
        return text.replace("start:", f"workspace: {its}\nstart:", 1) + tail if its else text + tail
    put(press / "org.md", "---\nschema_version: 1\nname: The press\n---\n")
    workspace("marketing", "Marketing", "agent: mia\nworkflow: letter\nrules.edits: ask\n")
    workspace("research", "Research")
    agent("mia", "Mia", "marketing"); agent("ann", "Ann")
    schedule = "\nschedules:\n  - id: tick\n    cron: \"0 0 1 1 *\"\n    title: Each time\n    project: letters\n    overlap: allow\n"
    put(press / "workflows" / "letter.yaml", flow("letter", "marketing", schedule))
    put(press / "workflows" / "plain.yaml", flow("plain"))
    repos = {name: new_repo(base / f"own-{name}") for name in ("shop", "lab", "loose")}
    where = {"shop": "marketing", "lab": "research"}
    cfg.write_text('[intake]\nschedules = "on"\n' + "".join(
        f'[projects."{repo}"]\norg = "press"\n' + (f'workspace = "{where[name]}"\n' if name in where else "") for name, repo in repos.items()))
    h = Workroom(base / "h-workspace-own", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_LEAD_SETTLE_MS": "200"}).start(); others.append(h)
    shop, lab, loose = (h.ok("POST", "/api/projects", {"path": str(repo)})["id"] for repo in repos.values())
    has = lambda t: (h.task(t)["task"]["named_agent"], h.task(t)["task"]["workflow"])
    settings = lambda p, **body: h.call("POST", f"/api/projects/{p}/settings", body)
    config = lambda *a: subprocess.run([WORKROOM, "config", *a], env={**h.env, "WORKROOM_HOME": str(h.home)}, capture_output=True, text=True, timeout=60)
    offered = lambda p: [a["id"] for a in h.ok("GET", f"/api/projects/{p}/agents")["agents"]]
    gets = lambda p: {k: (v["id"], v["from"], v["problem"]) for k, v in h.ok("GET", f"/api/projects/{p}/settings")["new_tasks"].items()}
    def refused(what, answer, *words, status=409):
        check(answer[0] == status and all(w in answer[1]["error"] for w in words), what, str(answer))

    # What new tasks get, and what they are offered.
    t = h.new_task(shop, "argv", title="Unasked", start=True); v = h.wait(t, idle)
    check(has(t) == ("mia", "letter") and any("mia-rule" in x for x in says(v)), "a project in the workspace gets its agent and its workflow without being asked", str(has(t)))
    plain = h.new_task(shop, "x", title="None of it", no_named_agent=True, workflow="plain")
    named = h.new_task(shop, "x", title="Another", agent="ann")
    account = h.new_task(shop, "x", title="An account", kind="claude")
    check([has(x) for x in (plain, named, account)] == [("", "plain"), ("ann", "letter"), ("", "letter")], "a task that names another, an account, or says none, gets that", str([has(x) for x in (plain, named, account)]))
    check([has(h.new_task(p, "x", title="Beside it")) for p in (lab, loose)] == [("", "simple")] * 2, "its neighbours get what they got before")
    refused("both an agent and none is no request", h.call("POST", "/api/tasks", {"project_id": shop, "title": "Asked", "prompt": "x", "agent": "ann", "no_named_agent": True}), "no_named_agent", status=400)
    check([sorted(offered(p)) for p in (shop, lab, loose)] == [["ann", "mia"], ["ann"], ["ann"]], "the agent is offered in that workspace's projects only", str([offered(p) for p in (shop, lab, loose)]))
    for p, there in ((lab, 'in the workspace "Research"'), (loose, "in no workspace")):
        refused(f"the agent is refused by name to the project {there}", h.call("POST", "/api/tasks", {"project_id": p, "title": "Asked", "prompt": "x", "agent": "mia"}), '"Mia"', '"Marketing"', there)
        refused("and so is the workflow", h.call("POST", "/api/tasks", {"project_id": p, "title": "Asked", "prompt": "x", "workflow": "letter"}), '"letter"', '"Marketing"', there)
        refused("as the project's default too", settings(p, key="workflow", value="letter"), '"Marketing"', there)
        refused("as its coordinator's agent", h.call("POST", f"/api/projects/{p}/coordinator", {"on": True, "agent": "mia"}), '"Mia"', there)
        refused("and for an attempt", h.call("POST", f"/api/projects/{p}/tries", {"title": "Two", "prompt": "x", "attempts": [{"agent": "mia"}, {}]}), '"Mia"', there)
        refused("and in a team chat about it", h.call("POST", "/api/rooms", {"org": "press", "agents": ["mia", "ann"], "project": p}), '"Mia"', there)
    room = h.ok("POST", "/api/rooms", {"org": "press", "agents": ["mia", "ann"]})
    room = room.get("id") or room["room"]["id"]
    refused("a team chat about no project may have it, and then is not made about one it is not for", h.call("POST", f"/api/rooms/{room}/project", {"project": lab}), '"Mia"')
    check(h.call("POST", f"/api/rooms/{room}/project", {"project": shop})[0] == 200, "but about one of its workspace")
    ran = config("project", str(repos["lab"]), "set", "workflow", "letter")
    check(ran.returncode == 1 and '"Marketing"' in ran.stderr, "workroom config refuses it as well", ran.stderr)
    check(gets(shop) == {"agent": ("mia", "workspace", None), "workflow": ("letter", "workspace", None)} and gets(loose) == {"agent": ("", "built in", None), "workflow": ("simple", "built in", None)},
          "a project's settings say what its new tasks get, and from where", str((gets(shop), gets(loose))))
    put(press / "workflows" / "default.yaml", flow("default"))
    check([gets(p)["workflow"][:2] for p in (shop, loose)] == [("letter", "workspace"), ("default", "organization")], "a workspace's comes before its organization's", str(gets(loose)))
    settings(shop, key="workflow", value="plain")
    check(gets(shop)["workflow"][:2] == ("plain", "project") and has(h.new_task(shop, "x", title="The project's")) == ("mia", "plain"), "and the project's own before both", str(gets(shop)))
    settings(shop, key="workflow", unset=True)

    # The coordinator is offered the same, and what it makes gets the same.
    lead = h.ok("POST", f"/api/projects/{lab}/coordinator", {"on": True, "may": "make"})["task"]; h.wait(lead, idle)
    def wr(name, args):
        before = len(says(h.task(lead))); h.prompt(lead, f"wr {name} {json.dumps(args)}")
        answered = lambda v: idle(v) and any("workroom said: " in x or "workroom refused: " in x for x in says(v)[before:])
        until(lambda: answered(answer_all(h, lead)), "the coordinator's call to be answered")
        return " ".join(says(h.task(lead))[before:])
    status = wr("project_status", {})
    check("- ann" in status and "- mia" not in status and "- letter" not in status and "- plain" in status, "a coordinator elsewhere is not offered them", status[-900:])
    said = wr("start_task", {"title": "No", "title": "Asked", "prompt": "x", "agent": "mia"})
    check("workroom refused" in said and "Marketing" in said, "nor given them", said[-600:])

    # Schedules and webhooks.
    fire = lambda: h.call("POST", "/api/schedules/press/letter/tick/fire")
    row = lambda: next(s for s in h.ok("GET", "/api/schedules")["schedules"] if s["id"] == "tick")
    intake = lambda name, *a: config("project", str(repos[name]), *a, "intake", *(["letters"] if a == ("set",) else []))
    by = lambda p: [t for t in h.ok("GET", "/api/state")["tasks"] if t["project_id"] == p and t["title"] in ("Each time", "[hook inbox] Came in")]
    intake("lab", "set"); until(lambda: '"Marketing"' in (row()["problem"] or ""), "the schedule to say why it makes nothing")
    s, said = fire(); ran = config("schedules")
    check(s == 409 and '"Marketing"' in said["error"] and by(lab) == [] and ran.returncode == 1 and "MAKES NOTHING: " in ran.stdout and '"Marketing"' in ran.stdout,
          "a schedule of the workspace's workflow makes nothing in a project elsewhere, and says why", f"{said} {ran.stdout}")
    intake("lab", "unset"); intake("shop", "set"); until(lambda: not row()["problem"], "the schedule to have its project")
    check(fire()[0] == 200, "in a project of its own it makes its task")
    made = until(lambda: by(shop), "the schedule's task")
    check(has(made[0]["id"]) == ("mia", "letter"), "with the workspace's agent", str(has(made[0]["id"])))
    refused("a webhook for a project elsewhere is not made on it", h.call("POST", "/api/hooks", {"id": "away", "project_id": loose, "workflow": "letter"}), '"Marketing"', status=400)
    h.ok("POST", "/api/hooks", {"id": "inbox", "project_id": shop, "title": "/title"})
    secret = h.ok("POST", "/api/hooks/inbox/secret")["secret"]
    check(post_signed(h, "/hooks/inbox", secret, b'{"title": "Came in"}') < 300, "a webhook is taken")
    came = until(lambda: [t for t in by(shop) if t["title"].endswith("Came in")], "the webhook's task")
    check(has(came[0]["id"]) == ("mia", "letter"), "and its task gets what the workspace says", str(has(came[0]["id"])))

    # Work under way goes on, also after its agent is given to another workspace.
    t = h.new_task(shop, "say on\nwaitfor go\nsay still-here", title="Under way", start=True); h.wait(t, lambda v: "on" in says(v))
    agent("mia", "Mia", "research"); h.go(t); h.wait(t, lambda v: idle(v) and "still-here" in says(v))
    h.prompt(t, "say and-again"); v = h.wait(t, lambda v: idle(v) and "and-again" in says(v))
    check(has(t) == ("mia", "letter"), "a task goes on as its agent after the agent's file moved to another workspace")
    refused("while a new one that would get it is refused, and gets nobody else", h.call("POST", "/api/tasks", {"project_id": shop, "title": "Asked", "prompt": "x"}), '"Mia"', '"Research"', '"Marketing"')
    problems = json.dumps(h.ok("GET", "/api/orgs")); ran = config("orgs")
    what = "its new tasks are refused where neither the task nor its project says which agent it gets"
    check(what in problems and ran.returncode == 1 and what in ran.stdout and gets(shop)["agent"][2],
          "the lists and workroom config say what is wrong with the workspace's word", ran.stdout)
    rules = h.ok("GET", f"/api/projects/{shop}/settings")["levels"]["workspace"]
    check(rules["problem"] is None, "and its limits hold on", str(rules))
    agent("mia", "Mia", "nowhere"); listed = {a["id"]: a for a in h.ok("GET", "/api/orgs/press/agents")["agents"]}
    check(listed["mia"]["ok"] is False and "nowhere" in listed["mia"]["problem"] and offered(lab) == ["ann"], "one for a workspace that is not there is offered nowhere, and says why", str(listed["mia"]))
    put(press / "agents" / "mia.md", "---\nname: Mia\nkin: claude\nworkspace: marketing\n---\nmia-rule\n")
    lists = [h.ok("GET", "/api/orgs/press/agents")["agents"], next(o for o in h.ok("GET", "/api/orgs")["orgs"] if o["id"] == "press")["agents"], h.ok("GET", f"/api/projects/{shop}/agents")["agents"]]
    rows = [next(a for a in l if a["id"] == "mia") for l in lists]
    check(all(a["ok"] is False and "kin" in a["problem"] and a.get("workspace") == "marketing" for a in rows) and offered(lab) == ["ann"],
          "one whose file is wrong still says whose it is, and is listed with what is wrong in that workspace's projects alone", str(rows))
    agent("mia", "Mia", "marketing")

    # A workspace that cannot be used and names them, or cannot be read: a new task is refused, unless it says them itself.
    words = bench("marketing").read_text()
    unasked = lambda **more: h.call("POST", "/api/tasks", {"project_id": shop, "title": "Asked", "prompt": "x", **more})
    def odd(): put(bench("marketing"), words.replace("rules.edits", "rules.odd"))
    def linked(): bench("marketing").unlink(); bench("marketing").symlink_to(bench("research"))
    for how, why in ((odd, "rules.odd"), (linked, "is a link")):
        how()
        refused(f"a new task is refused while its workspace cannot be used ({why})", unasked(), '"marketing"', why, "which named agent")
        refused("also for the workflow alone", unasked(no_named_agent=True), '"marketing"', why, "which workflow")
        s, said = unasked(no_named_agent=True, workflow="plain")
        check(s == 200 and has(said["id"]) == ("", "plain"), "but not one that says both itself", str(said))
        if how is odd:
            for what in ("agents/mia", "workflows/letter"):
                refused(f"{what} is not removed while the workspace whose file is wrong names it", h.call("POST", f"/api/orgs/press/{what}/remove"), "Marketing")
    bench("marketing").unlink(); made = [unasked()]
    workspace("marketing", "Marketing", "rules.odd: ask\n"); made.append(unasked())
    check(all(s == 200 and has(said["id"]) == ("", "default") for s, said in made), "one that is gone, or is wrong and names neither, makes a task as without it", str(made))
    put(bench("marketing"), words)

    # A paused one is waited for.
    h.ok("POST", "/api/orgs/press/agents/mia/pause", {"how": "finish"})
    t = h.new_task(shop, "say waited", title="Waits", start=True)
    until(lambda: (h.task(t)["task"]["line"] or {}).get("for") == "paused", "the task to wait for the workspace's paused agent")
    check(has(t)[0] == "mia" and "waited" not in says(h.task(t)), "a new task gets the workspace's agent while it is paused, and waits")
    h.ok("POST", "/api/orgs/press/agents/mia/resume", {"how": "all"}); h.wait(t, lambda v: idle(v) and "waited" in says(v))

    # What stands in the way of a move and of a removal.
    settings(shop, key="workflow", value="letter")
    refused("a project does not move away from its own workflow", settings(shop, key="workspace", value="research"), '"letter"', "first")
    refused("nor out of the workspace", settings(shop, key="workspace", unset=True), '"letter"')
    refused("nor to another organization", settings(shop, key="org", value="default"), "letter")
    ran = config("project", str(repos["shop"]), "set", "workspace", "research")
    check(ran.returncode == 1 and '"letter"' in ran.stderr, "nor by workroom config", ran.stderr)
    ran = config("project", str(repos["shop"]), "set", "org", "press")
    check(ran.returncode == 0 and gets(shop)["workflow"] == ("letter", "project", None), "which moves nothing when told the organization it is in", ran.stderr)
    settings(shop, key="workflow", unset=True)
    boss = h.ok("POST", f"/api/projects/{shop}/coordinator", {"on": True, "agent": "mia"})["task"]; h.wait(boss, idle)
    refused("nor away from its coordinator's agent", settings(shop, key="workspace", value="research"), "coordinator", '"Mia"')
    ran = config("project", str(repos["shop"]), "unset", "workspace")
    check(ran.returncode == 1 and "coordinator" in ran.stderr, "which workroom config reads too", ran.stderr)
    h.ok("POST", f"/api/projects/{shop}/coordinator", {"on": False})
    remove = lambda what: h.call("POST", f"/api/orgs/press/{what}/remove")
    refused("an agent that a workspace names is not removed", remove("agents/mia"), '"mia"', "Marketing")
    refused("nor a workflow", remove("workflows/letter"), '"letter"', "Marketing")
    s, said = settings(shop, key="workspace", value="research")
    check(s == 200, "a project that names nothing moves", str(said))
    on = lambda **more: h.call("POST", f"/api/projects/{shop}/coordinator", {"on": True, **more})
    refused("its coordinator, off when it moved, is not turned on again as an agent of the workspace it left", on(), '"Mia"', '"Marketing"', '"Research"')
    s, said = on(agent="ann")
    check(s == 200 and said["task"] != boss and has(said["task"])[0] == "ann", "and with another agent it starts a new conversation as that one", str(said)[:400])
    h.wait(said["task"], idle); h.ok("POST", f"/api/projects/{shop}/coordinator", {"on": False})
    check(on()[1]["task"] == said["task"], "which goes on when it is turned off and on again")
    refused("a workspace is not removed while an agent and a workflow are for it", remove("workspaces/marketing"), '"Mia"', '"letter"')

    # Each word is kept over a save that did not mention it, and one that is sent is not taken.
    h.ok("POST", "/api/orgs/press/agents/mia", {"name": "Mia", "kind": "claude", "model": "opus", "instructions": "mia-rule", "workspace": "research"})
    h.ok("POST", "/api/orgs/press/workspaces/marketing", {"about": "Campaigns", "limits": {"rules.edits": "deny"}, "agent": "ann"})
    head = bench("marketing").read_text(); mia = (press / "agents" / "mia.md").read_text()
    check("workspace: marketing\n" in mia and "opus" in mia, "a change of an agent keeps whose it is", mia)
    check("agent: mia\n" in head and "workflow: letter\n" in head and "about: Campaigns\n" in head and "rules.edits: deny\n" in head, "a change of a workspace keeps what its new tasks get", head)
    v = h.ok("GET", "/api/orgs/press/workflows/letter")
    check(v["workspace"] == "marketing" and next(w for w in h.ok("GET", "/api/orgs/press/workflows")["workflows"] if w["id"] == "letter")["workspace"] == "marketing", "the lists carry the workspace of each", str(v)[:300])
