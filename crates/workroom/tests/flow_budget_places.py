"""The flow check's `budget_places` part, in a Workroom of its own: `flow.py WORKROOM --only budget_places` runs it alone.
What the parts share is in flowlib.py."""
import subprocess

from flowlib import check, idle, new_repo, Workroom, WORKROOM


# fits: crates/workroom/src/budgets/places.rs crates/workroom/src/engine/budgets.rs crates/settings/src/budget_table.rs
# seconds: 8
def budget_places(base, others):
    """A budget of a workspace counts the projects that are in it now, and a project's its own: each refuses a turn of its
    projects at its limit and no other's. They are read from the settings file; the API does not write them yet."""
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
    check(status == 409 and "the budget lab" in said["error"] and "the project in" in said["error"] and "the budget team" not in said["error"],
          "a project at its limit starts no turn, and the refusal names its budget", str(said))
    check(say(a)[0] == 200, "its neighbour goes on"); h.wait(a, idle)
    status, said = say(a)
    check(status == 409 and "the budget team" in said["error"] and "the workspace marketing of default" in said["error"],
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
    check(status == 409 and "the budget team" in said["error"], "a workspace's file that is wrong lifts no limit", str(said))
    file.write_text(good)

    # What is there can be changed and let past; a new one is not written before the version to go back to reads it.
    for scope in ("workspace:default/marketing", f"project:{lab}"):
        status, said = h.call("POST", "/api/budgets", {"id": "more", "scope": scope, "measure": "turns", "limit": 5, "period": "week"})
        check(status == 400 and "cannot be set here yet" in said["error"] and "[budgets.more]" not in cfg.read_text(), f"not written yet: {scope.split(':')[0]}", str(said))
    status, said = h.call("POST", "/api/budgets/lab", {"scope": "workspace:default/marketing"})
    check(status == 400 and "cannot be set here yet" in said["error"], "nor by a change of what one counts", str(said))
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
    used = lambda: (listed()["desk"]["spent"], listed()["own"]["spent"],
                    sum(r["turns"] for r in h.ok("GET", "/api/usage?by=account&org=default&workspace=desk")["usage"]))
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
    check(all(st == 409 and "the budget desk" in x["error"] and "the budget own" in x["error"] for st, x in refused), "past them neither the coordinator nor a task starts", str(refused))
    said = h.call("POST", "/api/budgets/own", {"limit": 40}), h.call("POST", "/api/budgets/own/remove")
    gone = h.entries("settings.budget.remove")[-1]["detail"]["scope"]
    check([st for st, _ in said] == [200, 200] and gone == f"project:{desk}", "one written with a slash at the end of its folder is changed and removed as any other", str((said, gone)))
    check(side[0] == 200, "and a task of another workspace can still be asked beside", str(side))

    # Seen from one organization: its own. And on the command line.
    h.ok("POST", "/api/orgs", {"name": "The press"})
    check(not {"team", "lab"} & set(listed("?org=the-press")) and {"team", "lab"} <= set(listed("?org=default")),
          "another organization is not shown them", str(sorted(listed("?org=the-press"))))
    run = lambda *words: subprocess.run([WORKROOM, *words, "--home", str(h.home)], env=h.env, capture_output=True, text=True, timeout=60).stdout
    usage, doctor = run("usage"), run("doctor")
    line = next((l for l in usage.splitlines() if l.strip().startswith("team:")), "")
    check("the workspace marketing of default" in line and "% used" in line, "`workroom usage` counts them too", usage)
    check("there is no workspace nowhere" in doctor and doctor.count("there is no project in /srv/not-there") == 1 and f"there is no project in {lab}" not in doctor
          and "there is no project in /srv/not-there" in usage, "and one of what is not there is named by it and by the doctor", doctor[-1500:])
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record verifies after it")
