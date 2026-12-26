"""The flow check's `workspace_give` part, in a Workroom of its own: `flow.py WORKROOM --only workspace_give` runs it
alone. What the parts share is in flowlib.py."""
import threading
from flowlib import check, idle, new_repo, says, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/given.rs crates/workroom/src/engine/agents_page.rs crates/workroom/src/engine/workspaces.rs
# seconds: 12
def workspace_give(base, others):
    """A named agent and a workflow are given to one workspace, and a workspace is told what its new tasks get, by the
    page's API: each word is set, left out and taken out. It is refused, with nothing written, where something that uses
    the agent or the workflow now could not choose it any more: each such use is named, with where it is changed. Work under
    way goes on, and the answer counts it."""
    cfg = base / "workspace-give" / "config.toml"
    press = cfg.parent / "orgs" / "press"
    cfg.parent.mkdir(parents=True)
    repos = {name: new_repo(base / f"give-{name}") for name in ("shop", "lab", "loose")}
    cfg.write_text("")
    h = Workroom(base / "h-workspace-give", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_LEAD_SETTLE_MS": "200", "WORKROOM_BACKUP_KEEP": "0"}).start(); others.append(h)
    api = "/api/orgs/press"
    h.ok("POST", "/api/orgs", {"name": "Press"}); h.ok("POST", "/api/orgs", {"name": "Bakery"})
    for name in ("Marketing", "Research"):
        h.ok("POST", f"{api}/workspaces", {"name": name})
    h.ok("POST", "/api/orgs/bakery/workspaces", {"name": "Ovens"})
    where = {"shop": {"workspace": "marketing"}, "lab": {"workspace": "research"}, "loose": {}}
    shop, lab, loose = (h.ok("POST", "/api/projects", {"path": str(repo), "org": "press", **where[name]})["id"] for name, repo in repos.items())
    setting = lambda p, **body: h.ok("POST", f"/api/projects/{p}/settings", body)
    flow = lambda id, agent="": workflow_yaml(id, "write", step_yaml("write", "Write it", "active", **({"agent": agent} if agent else {})), step_yaml("end", "End", "done"))
    text_of = lambda id: (press / "workflows" / f"{id}.yaml").read_text()
    mia_file = press / "agents" / "mia.md"
    bench = lambda id: press / "workspaces" / id / "workspace.md"
    everything = lambda: {str(f): f.read_text() for f in sorted(press.rglob("*")) if f.is_file()}
    mia = {"name": "Mia", "kind": "claude", "instructions": "mia-rule"}
    give = lambda to: h.call("POST", f"{api}/agents/mia", {**mia, "workspace": to})
    letter = lambda to: h.call("POST", f"{api}/workflows/letter/workspace", {"workspace": to})
    bench_says = lambda id, **words: h.call("POST", f"{api}/workspaces/{id}", words)
    has = lambda t: (h.task(t)["task"]["named_agent"], h.task(t)["task"]["workflow"])

    def refused(what, ask, *words, status=409, without=()):
        """The request is refused in these words, and no file and no entry of the record came of it."""
        files, entries = everything(), len(h.written())
        s, said = ask()
        check(s == status and all(w in said["error"] for w in words) and not any(w in said["error"] for w in without), what, f"{s} {said}")
        check(everything() == files and len(h.written()) == entries, f"and nothing is written ({what})")

    # A new agent, for one workspace or everybody.
    h.ok("POST", f"{api}/agents", {**mia, "workspace": "marketing"})
    check("workspace: marketing\n" in mia_file.read_text() and h.entries("named_agent.add")[-1]["detail"]["workspace"] == "marketing", "a new agent is made for a workspace, and the record says so", mia_file.read_text())
    refused("not for one the organization does not have", lambda: h.call("POST", f"{api}/agents", {**mia, "workspace": "nowhere"}), "nowhere", status=400)
    refused("nor for another organization's", lambda: h.call("POST", f"{api}/agents", {**mia, "workspace": "ovens"}), "ovens", status=400)
    refused("nor for what is no word", lambda: h.call("POST", f"{api}/agents", {**mia, "workspace": ["marketing"]}), "workspace is an id", status=400)
    h.ok("POST", f"{api}/agents/mia", {**mia, "about": "Copy"})
    check("workspace: marketing\n" in mia_file.read_text(), "a change that does not say it keeps it", mia_file.read_text())
    s, said = give("")
    check(s == 200 and "workspace:" not in mia_file.read_text(), "an empty one makes it everybody's", str(said))
    for to in ("nowhere", "ovens"):
        refused(f"it is not given to {to}", lambda: give(to), to, status=400)
    s, said = give("marketing")
    check(s == 200 and said["said"] == "" and h.entries("named_agent.change")[-1]["detail"]["workspace"] == "marketing", "and a change gives it, with an entry in the record", str(said))
    give("")

    # A workflow, by its text and by the request for this word alone.
    h.ok("POST", f"{api}/workflows", {"text": flow("letter").replace("name: letter", "name: Letter   # the campaign's")})
    before = text_of("letter")
    s, said = letter("marketing")
    check(s == 200 and text_of("letter").replace("workspace: marketing\n", "") == before, "a workflow is given by one line, and the rest of its text stays", text_of("letter"))
    entry = h.entries("workflow.change")[-1]["detail"]
    check(entry["id"] == "letter" and "workspace: marketing" in entry["text"], "with an entry in the record", str(entry)[:300])
    listed = lambda p: h.ok("GET", f"/api/projects/{p}/workflows")
    check("letter" in [w["id"] for w in listed(shop)["workflows"]] and "letter" not in [w["id"] for w in listed(lab)["workflows"]] and [listed(p)["for_others"] for p in (shop, lab, loose)] == [0, 1, 1],
          "it is listed in that workspace's projects, and elsewhere counted as another's", str(listed(lab)))
    for to in ("nowhere", "ovens"):
        refused(f"a workflow is not given to {to}", lambda: letter(to), to, status=400)
    refused("nor without the word", lambda: h.call("POST", f"{api}/workflows/letter/workspace", {}), "send the workspace", status=400)
    refused("the built-in one is everybody's", lambda: h.call("POST", f"{api}/workflows/simple/workspace", {"workspace": "marketing"}), "built-in")
    s, said = letter("")
    check(s == 200 and text_of("letter") == before, "and taken back it is as it was", text_of("letter"))

    # What a workspace's new tasks get.
    s, said = bench_says("marketing", agent="mia", workflow="letter")
    check(s == 200 and "agent: mia\n" in bench("marketing").read_text() and "workflow: letter\n" in bench("marketing").read_text(), "a workspace is told what its new tasks get", str(said))
    entry = h.entries("workspace.change")[-1]["detail"]
    check((entry["agent"], entry["workflow"]) == ("mia", "letter"), "with an entry in the record", str(entry))
    t = h.new_task(shop, "say hello", title="Unasked", start=True); v = h.wait(t, idle)
    check(has(t) == ("mia", "letter") and "hello" in says(v), "a new task there gets both", str(has(t)))
    bench_says("marketing", about="Campaigns")
    check("agent: mia\n" in bench("marketing").read_text(), "a word left out stays")
    for word in ("agent", "workflow"):
        refused(f"no {word} that is not there", lambda: bench_says("marketing", **{word: "nobody"}), "Marketing", "nobody")
        refused(f"nor what is no {word}", lambda: bench_says("marketing", **{word: 7}), f"{word} is an id", status=400)
    h.ok("POST", "/api/orgs/bakery/agents", {"name": "Baker", "kind": "claude", "instructions": "x"})
    refused("nor another organization's", lambda: bench_says("marketing", agent="baker"), "baker")

    # What stands in the way of an agent: another workspace's word, a coordinator, a step. All of it is named at once.
    bench_says("research", agent="mia")
    lead = h.ok("POST", f"/api/projects/{lab}/coordinator", {"on": True, "agent": "mia"})["task"]; h.wait(lead, idle)
    h.ok("POST", f"{api}/workflows", {"text": flow("open", "mia")})
    lab_name = h.task(lead)["task"].get("project_name") or repos["lab"].name
    refused("an agent used elsewhere is not given away, and each use is named with where it is changed", lambda: give("marketing"),
            '"Mia" cannot be for "Marketing" alone', 'the workspace "Research"', "under Organizations", "the coordinator of the project", lab_name, 'the workflow "open"', '"Write it"', "Nothing was changed",
            without=('workspace "Marketing" get',))
    bench_says("research", agent=""); refused("without the first, the others are named", lambda: give("marketing"), "coordinator", '"open"', without=("Research",))
    h.ok("POST", f"/api/projects/{lab}/coordinator", {"on": False})
    h.ok("POST", f"{api}/workflows/open/remove")

    # What stands in the way of a workflow: another workspace's word, a project's own, a webhook.
    bench_says("research", workflow="letter"); setting(lab, key="workflow", value="letter")
    h.ok("POST", "/api/hooks", {"id": "inbox", "project_id": loose, "workflow": "letter"})
    refused("a workflow used elsewhere is not given away either", lambda: letter("marketing"), '"Marketing" alone', 'the workspace "Research"', repos["lab"].name, '"inbox"', repos["loose"].name, "Schedules and webhooks")
    refused("nor by its whole text", lambda: h.call("POST", f"{api}/workflows/letter", {"text": before.replace("start:", "workspace: marketing\nstart:", 1)}), '"inbox"')
    bench_says("research", workflow=""); setting(lab, key="workflow", unset=True)
    refused("the webhook alone is in its way too", lambda: letter("marketing"), '"inbox"', without=("Research",))
    h.ok("POST", "/api/hooks/inbox/remove")

    # Work under way elsewhere goes on, and is counted.
    s, said = letter("marketing")
    check(s == 200 and "open task" not in said["said"], "with nothing in the way it is given", str(said))
    # Whether a project may move is asked without moving it, and answered as the move would be.
    setting(shop, key="workflow", value="letter")
    # Only what a move writes is looked at: a turn from before may still add an entry of its own.
    moves = lambda: [len(h.entries(action)) for action in ("project.workspace", "project.org", "project.workflow")]
    files, settings_file, entries = everything(), cfg.read_text(), moves()
    may = lambda ask: h.ok("GET", f"/api/projects/{shop}/may-move?{ask}")
    for ask in ("workspace=research", "workspace=", "to=bakery"):
        no = may(ask)
        check(no["may"] is False and "letter" in no["why"] and no["change"] == {"what": "workflow", "id": "letter"}, f"it may not move, and why, and where that is changed ({ask})", str(no))
    s, no = h.call("POST", f"/api/projects/{shop}/settings", {"key": "workspace", "value": "research"})
    check(s == 409 and no["error"] == may("workspace=research")["why"], "in the words of the move itself", str(no))
    check(may("workspace=research&workflow=") == {"may": True} and may("to=bakery&workflow=") == {"may": True}, "with none named in the same move it may")
    check(may("workspace=nowhere&workflow=")["may"] is False, "but not to a workspace that is not there")
    check((everything(), cfg.read_text(), moves()) == (files, settings_file, entries), "and asking writes nothing")
    cfg.write_text(f'tasks.maker_quiet_hours = "soon"\n{settings_file}')
    s, no = h.call("POST", f"/api/projects/{lab}/settings", {"key": "workspace", "value": ""})
    asked = h.ok("GET", f"/api/projects/{lab}/may-move")
    check(s == 400 and "not saved" in no["error"] and asked == {"may": False, "why": no["error"], "change": None}, "nor where the settings could not be saved, in the same words", f"{no} {asked}")
    cfg.write_text(settings_file)
    setting(shop, key="workflow", unset=True)
    letter("")
    first = h.new_task(lab, "say on\nwaitfor go\nsay still-here", title="Under way", agent="mia", workflow="letter", start=True)
    h.wait(first, lambda v: "on" in says(v))
    s, said = letter("marketing")
    check(s == 200 and "1 open task elsewhere goes on with it." in said["said"], "one open task elsewhere is said", str(said))
    h.new_task(loose, "x", title="Later", agent="mia")
    s, said = give("marketing")
    said_of = said["said"]
    check(s == 200 and "open tasks elsewhere go on with it." in said_of, "and several are counted", said_of)
    h.go(first); v = h.wait(first, lambda v: idle(v) and "still-here" in says(v))
    check(has(first) == ("mia", "letter"), "the work goes on as it was")

    # Lists, and a word that became wrong in a text editor.
    offers = lambda p: h.ok("GET", f"/api/projects/{p}/agents")
    check([offers(p)["for_others"] for p in (shop, lab, loose)] == [0, 1, 1] and offers(lab)["agents"] == [], "a project's list says how many agents are for other workspaces", str(offers(lab)))
    words, its = bench("marketing").read_text(), mia_file.read_text()
    bench("marketing").write_text(words.replace("name: Marketing", "name: Marketing\nrules.odd: ask"))
    check([offers(p)["for_others"] for p in (shop, lab, loose)] == [0, 0, 0], "one whose own workspace's file is wrong is not said to be for another", str(offers(shop)))
    bench("marketing").write_text(words); mia_file.write_text(its.replace("workspace: marketing", "workspace: nowhere"))
    check(offers(shop)["for_others"] == 0, "nor is one whose workspace is not there", str(offers(shop)))
    mia_file.write_text(its)
    mine = lambda id: next(w for o in h.ok("GET", "/api/orgs")["orgs"] if o["id"] == "press" for w in o["workspaces"] if w["id"] == id)
    check("agent_problem" not in mine("marketing"), "a word that can be used has no problem beside it", str(mine("marketing")))
    mia_file.write_text(mia_file.read_text().replace("workspace: marketing", "workspace: research"))
    check("Research" in mine("marketing").get("agent_problem", "") and "workflow_problem" not in mine("marketing"), "one that cannot be used any more says why", str(mine("marketing")))
    s, said = bench_says("marketing", about="Still saved")
    check(s == 200 and "agent: mia\n" in bench("marketing").read_text(), "the rest of the workspace can be changed all the same", str(said))
    s, said = bench_says("marketing", agent="", workflow="")
    check(s == 200 and "agent:" not in bench("marketing").read_text() and "workflow:" not in bench("marketing").read_text(), "and an empty word takes each out", bench("marketing").read_text())
    give(""); letter("")

    # Two changes at once: the agent to Marketing, and Research's new tasks to the agent. One of them is refused, always.
    for n in range(6):
        got, ready = {}, threading.Barrier(2)
        def at_once(name, ask):
            ready.wait(); got[name] = ask()[0]
        pair = [threading.Thread(target=at_once, args=a) for a in (("give", lambda: give("marketing")), ("word", lambda: bench_says("research", agent="mia")))]
        for p in pair: p.start()
        for p in pair: p.join()
        if sorted(got.values()) != [200, 409] or mine("research").get("agent_problem"):
            check(False, "of two changes at once that cannot both be, one is refused", f"{n}: {got} {mine('research')}"); break
        bench_says("research", agent=""); give("")
    else:
        check(True, "of two changes at once that cannot both be, one is refused")
    check(h.ok("GET", "/api/record/verify?fresh=1").get("ok") is True, "the record still checks from its first entry")

    # An organization with no workspace: the words are for nobody, and its answers are as before.
    h.ok("POST", "/api/orgs/bakery/agents/baker", {"name": "Baker", "kind": "claude", "instructions": "y"})
    check("workspace:" not in (press.parent / "bakery" / "agents" / "baker.md").read_text(), "an agent nobody gave to a workspace has no word for it")
