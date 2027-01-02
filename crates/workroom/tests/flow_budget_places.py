"""The flow check's `budget_places` part, in a Workroom of its own: `flow.py WORKROOM --only budget_places` runs it alone.
What the parts share is in flowlib.py."""
import subprocess

from flowlib import check, idle, new_repo, Workroom, WORKROOM


# fits: crates/workroom/src/budgets/places.rs crates/workroom/src/engine/budgets.rs crates/settings/src/budget_table.rs
# seconds: 12
def budget_places(base, others):
    """A budget of a workspace counts the projects that are in it now, and a project's its own: each refuses a turn of its
    projects at its limit and no other's. The API adds and changes them, and Usage by project and by workspace adds up."""
    cfg = base / "budget-places" / "config.toml"
    cfg.parent.mkdir(parents=True)
    letters, lab = new_repo(base / "bp-letters"), new_repo(base / "bp-lab")
    table = lambda id, scope, limit: f'[budgets.{id}]\nscope = "{scope}"\nmeasure = "turns"\nlimit = {limit}\nperiod = "total"\nwarn_at = 100\n'
    h = Workroom(base / "h-budget-places", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    first, second = (h.ok("POST", "/api/projects", {"path": str(p)})["id"] for p in (letters, lab))
    h.ok("POST", "/api/orgs/default/workspaces", {"name": "Marketing"})
    place = lambda project, value: h.ok("POST", f"/api/projects/{project}/settings", {"key": "workspace", "value": value})
    place(first, "marketing")
    with cfg.open("a") as f:
        f.write("\n" + table("team", "workspace:default/marketing", 2) + table("lab", f"project:{lab}", 1)
                + table("gone", "workspace:default/nowhere", 1) + table("left", "project:/srv/not-there", 1))
    listed = lambda query="": {b["id"]: b for b in h.ok("GET", f"/api/budgets{query}")["budgets"]}
    say = lambda task: h.call("POST", f"/api/tasks/{task}/prompt", {"text": "say more"})

    a = h.new_task(first, "say one", title="A letter", start=True); h.wait(a, idle)
    b = h.new_task(second, "say one", title="A trial", start=True); h.wait(b, idle)
    now = listed()
    check((now["team"]["spent"], now["team"]["state"], now["lab"]["spent"], now["lab"]["state"]) == (1, "ok", 1, "stopped"),
          "a workspace's budget counts the turns of its projects, and a project's its own", str(now)[:600])
    status, said = say(b)
    check(status == 409 and "the budget for the project bp-lab (1 turn in all) is used up" in said["error"] and str(lab) not in said["error"] and "Marketing" not in said["error"],
          "a project at its limit starts no turn, and the refusal names the project, not its folder", str(said))
    stop = h.entries("budget.stop")[-1]["detail"]
    check((stop["budget"], stop["scope"]) == ("lab", f"project:{lab}"), "the record keeps the budget's id and the folder", str(stop))
    check(say(a)[0] == 200, "its neighbour goes on"); h.wait(a, idle)
    status, said = say(a)
    check(status == 409 and "the budget for the workspace Marketing (2 turns in all) is used up" in said["error"] and "marketing" not in said["error"],
          "at the workspace's limit no turn of its projects starts", str(said))
    check("no workspace nowhere" in now["gone"].get("problem", "") and "no project in /srv/not-there" in now["left"].get("problem", "")
          and "problem" not in now["team"], "a budget of a workspace or a project that is not there says so", str(now["gone"]) + str(now["left"]))

    # As the projects are now: the one put in the workspace brings what it used, the one taken out is no longer held.
    place(second, "marketing"); after = listed()["team"]["spent"]
    place(first, ""); left = listed()["team"]["spent"]
    check((after, left) == (3, 1) and say(a)[0] == 200, "a project put in brings what it used, one taken out is held no longer", str((after, left)))
    h.wait(a, idle); place(first, "marketing")
    file = cfg.parent / "workspaces" / "marketing" / "workspace.md"
    good = file.read_text(); file.write_text("---\nnonsense: 1\n---\n")
    status, said = say(a)
    check(status == 409 and "the budget for the workspace marketing" in said["error"], "a workspace's file that is wrong lifts no limit", str(said))
    file.write_text(good)

    # Added over the API, for what is there: not for a workspace the organization lacks, or a folder with no project.
    h.ok("POST", "/api/orgs", {"name": "The press"})
    printing = new_repo(base / "bp-letters" / "inner")
    inner = h.ok("POST", "/api/projects", {"path": str(printing)})["id"]
    h.ok("POST", f"/api/projects/{inner}/settings", {"key": "org", "value": "the-press"})
    h.ok("POST", "/api/orgs/the-press/workspaces", {"name": "Printing"})
    new = lambda scope, org="default", id="more": h.call("POST", f"/api/budgets?org={org}", {"id": id, "scope": scope, "measure": "turns", "limit": 5, "period": "week"})
    before = cfg.read_text()
    refused = {scope: new(scope) for scope in ("workspace:default/nowhere", "workspace:the-press/printing", "workspace:default/printing", "project:/srv/not-there", f"project:{printing}")}
    check(all(st in (400, 404) for st, _ in refused.values()) and cfg.read_text() == before, "one for what is not there, or is another organization's, is not saved", str(refused))
    check("there is no workspace nowhere in the organization Default" in refused["workspace:default/nowhere"][1]["error"]
          and refused[f"project:{printing}"][1]["error"].replace(str(printing), "X") == refused["project:/srv/not-there"][1]["error"].replace("/srv/not-there", "X"),
          "it says so, and of another organization's project no more than of none", str(refused))
    # Written another way it is the same scope: neither saved, nor told from one that is not there.
    ways = [(f" project:{printing}", " project:/srv/not-there"), (f"project:{printing}/", "project:/srv/not-there/"), (" workspace:the-press/printing", " workspace:the-press/nowhere")]
    others_, none_ = ([new(way[i]) for way in ways] for i in (0, 1))
    check(cfg.read_text() == before and [(st, said["error"].replace(str(printing), "X")) for st, said in others_] == [(st, said["error"].replace("/srv/not-there", "X")) for st, said in none_]
          and all(st in (400, 404) for st, _ in others_), "nor is one with a space before it or a slash after it", str((others_, none_)))
    made = new("workspace:default/marketing"), new(f"project:{letters}", id="own-letters"), new(f"project:{printing}", "the-press", "press")
    check([st for st, _ in made] == [200] * 3 and "for the workspace Marketing" in made[0][1]["said"], "a workspace's and a project's are added, each in its organization", str(made))
    named = listed("?org=default")
    check((named["more"]["name"], named["own-letters"]["name"], named["own-letters"]["beside"], named["own-letters"]["project"]) == ("Marketing", "bp-letters", "", first)
          and "press" not in named and str(printing) not in str(named) and set(listed("?org=the-press")) == {"press"}, "each is listed by its name, in its own organization alone", str(named)[:900])

    # One whose workspace or project is gone: changed, let past, made to count something that is there, but nothing else gone.
    ask = lambda id, body, what="": h.call("POST", f"/api/budgets/{id}{what}?org=default", body)
    done = ask("gone", {"limit": 7}), ask("left", {"limit": 7}), ask("left", {"turns": 1}, "/allow"), ask("gone", {"scope": "workspace:default/marketing"}), ask("left", {"scope": f"project:{lab}"})
    check([st for st, _ in done] == [200] * 5, "one whose thing is gone can still be changed, let past and made to count another", str(done))
    status, said = ask("gone", {"scope": "workspace:default/nowhere"})
    check(status == 400 and "no workspace nowhere" in said["error"], "but not made to count what is not there", str(said))
    for id in ("more", "own-letters", "gone", "left"): h.ok("POST", f"/api/budgets/{id}/remove?org=default")
    h.ok("POST", "/api/budgets/press/remove?org=the-press")
    with cfg.open("a") as f:
        f.write("\n" + table("gone", "workspace:default/nowhere", 1) + table("left", "project:/srv/not-there", 1))
    h.ok("POST", "/api/budgets/team", {"limit": 40}); h.ok("POST", "/api/budgets/lab/allow", {"turns": 1})
    check(say(a)[0] == 200 and say(b)[0] == 200, "a raised limit and a turn that a person allowed let the next turns start")
    h.wait(a, idle); h.wait(b, idle)

    # A project's coordinator talks in a quick chat and counts with its project, also the one it had before; a side question is
    # its task's. What the Usage page has for the workspace is the same number.
    desk = new_repo(base / "bp-desk")
    third = h.ok("POST", "/api/projects", {"path": str(desk)})["id"]
    h.ok("POST", "/api/orgs/default/workspaces", {"name": "Desk"}); place(third, "desk")
    with cfg.open("a") as f:
        f.write(table("desk", "workspace:default/desk", 3) + table("own", f"project:{desk}/", 3))
    lead = h.ok("POST", f"/api/projects/{third}/coordinator", {"on": True})["task"]; h.wait(lead, idle)
    # `since` so that the sum still holds the turns the two budgets of the whole counted before this month.
    used = lambda: (listed()["desk"]["spent"], listed()["own"]["spent"],
                    sum(r["turns"] for r in h.ok("GET", "/api/usage?by=account&org=default&workspace=desk&since=2020-01-01")["usage"]))
    one = used(); anew = h.ok("POST", f"/api/projects/{third}/coordinator", {"on": True, "new": True})["task"]; h.wait(anew, idle)
    two = used()
    check(anew != lead and one[0] >= 1 and len(set(one)) == 1 and two[0] > one[0] and len(set(two)) == 1,
          "a coordinator counts with its project, and a new one does not begin the budget anew", str((one, two)))
    c = h.new_task(third, "say one", title="A desk", start=two[0] < 3)
    while listed()["desk"]["spent"] < 3:
        h.wait(c, idle)
        if listed()["desk"]["spent"] < 3: say(c)
    h.wait(c, idle) if two[0] < 3 else None
    refused = [h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say more"}) for t in (anew, c)]
    side = h.call("POST", f"/api/tasks/{a}/sides", {"text": "what is this?"})
    check(all(st == 409 and "the budget for the workspace Desk" in x["error"] and "the budget for the project bp-desk" in x["error"] for st, x in refused), "past them neither the coordinator nor a task starts", str(refused))
    said = h.call("POST", "/api/budgets/own", {"limit": 40}), h.call("POST", "/api/budgets/own/remove")
    gone = h.entries("settings.budget.remove")[-1]["detail"]["scope"]
    check([st for st, _ in said] == [200, 200] and gone == f"project:{desk}", "one written with a slash at the end of its folder is changed and removed as any other", str((said, gone)))
    check(side[0] == 200, "and a task of another workspace can still be asked beside", str(side))

    # Usage by project and by workspace: a replaced coordinator, a side question and a quick chat are in it, and the parts
    # are the whole and what each workspace shows by itself.
    h.wait(side[1]["id"], idle) if "id" in side[1] else None
    chat = h.ok("POST", "/api/chats", {"title": "Small talk", "prompt": "say hi"})["id"]; h.wait(chat, idle)
    # `since` so that a turn made before the first of this month is still in the answer.
    usage = lambda by, more="": h.ok("GET", f"/api/usage?by={by}&org=default&since=2020-01-01{more}")["usage"]
    turns = lambda rows: sum(r["turns"] for r in rows)
    projects, spaces = {r["name"]: r for r in usage("project")}, {r["name"]: r for r in usage("workspace")}
    check(turns(projects.values()) == turns(spaces.values()) == turns(usage("account")) and projects["Quick chats"]["turns"] == 1, "by project and by workspace the parts add up to the whole", str((projects, spaces))[:900])
    check({name: spaces[name]["turns"] for name in spaces} == {name: turns(usage("account", f"&workspace={id}")) for name, id in (("Marketing", "marketing"), ("Desk", "desk"), ("No workspace", "-"))},
          "and each workspace has what its own view shows", str(spaces)[:900])
    check(projects["bp-desk"]["turns"] == spaces["Desk"]["turns"] == listed()["desk"]["spent"] and projects["bp-desk"]["project"] == third, "a project has its replaced coordinator's turns", str(projects["bp-desk"]))

    # A project that goes to another workspace takes its use along, and a workspace that goes leaves its budget: both are said.
    moved = h.ok("POST", f"/api/projects/{third}/settings", {"key": "workspace", "value": "marketing"})["budgets"]
    check("the budget for the workspace Desk no longer counts it" in moved and "the budget for the workspace Marketing counts it now" in moved, "a move between workspaces says that the use goes along", moved)
    said = h.ok("POST", "/api/orgs/default/workspaces/desk/remove")["said"]
    check("Its budget (3 turns in all) stays" in said and "counts nothing from now on" in said and listed()["desk"]["gone"], "a workspace that goes says which budget counts nothing now, and leaves it", said)

    # Of a project that moved to another organization its turns stay, without its name.
    h.ok("POST", f"/api/projects/{third}/settings", {"key": "org", "value": "the-press"})
    away = usage("project"); names = [r["name"] for r in away]
    check("bp-desk" not in str(away) and "Projects now in another organization" in names and turns(away) == turns(usage("account")), "its organization now is not told on", str(names))

    # Seen from one organization: its own. And on the command line.
    check(not {"team", "lab"} & set(listed("?org=the-press")) and {"team", "lab"} <= set(listed("?org=default")),
          "another organization is not shown them", str(sorted(listed("?org=the-press"))))
    run = lambda *words: subprocess.run([WORKROOM, *words, "--home", str(h.home)], env=h.env, capture_output=True, text=True, timeout=60).stdout
    usage, doctor = run("usage"), run("doctor")
    parts = run("usage", "--by", "project", "--since", "2020-01-01"), run("usage", "--by", "workspace", "--since", "2020-01-01")
    check("bp-letters" in parts[0] and "Quick chats" in parts[0] and "Marketing" in parts[1] and "No workspace" in parts[1], "`workroom usage` adds up by both, by name", "\n".join(parts))
    line = next((l for l in usage.splitlines() if l.strip().startswith("team:")), "")
    check("the workspace marketing of default" in line and "% used" in line, "`workroom usage` counts them too", usage)
    check("there is no workspace nowhere" in doctor and doctor.count("there is no project in /srv/not-there") == 1 and f"there is no project in {lab}" not in doctor
          and "there is no project in /srv/not-there" in usage, "and one of what is not there is named by it and by the doctor", doctor[-1500:])
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record verifies after it")
