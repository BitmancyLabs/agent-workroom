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

    # Seen from one organization: its own. And on the command line.
    h.ok("POST", "/api/orgs", {"name": "The press"})
    check(not {"team", "lab"} & set(listed("?org=the-press")) and {"team", "lab"} <= set(listed("?org=default")),
          "another organization is not shown them", str(sorted(listed("?org=the-press"))))
    run = lambda *words: subprocess.run([WORKROOM, *words, "--home", str(h.home)], env=h.env, capture_output=True, text=True, timeout=60).stdout
    usage, doctor = run("usage"), run("doctor")
    line = next((l for l in usage.splitlines() if l.strip().startswith("team:")), "")
    check("the workspace marketing of default" in line and "% used" in line, "`workroom usage` counts them too", usage)
    check("there is no workspace nowhere" in doctor and f"the project in {lab}" in doctor, "and the doctor names them", doctor[-1500:])
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record verifies after it")
