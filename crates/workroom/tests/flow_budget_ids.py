"""The flow check's `budget_ids` part, in a Workroom of its own: `flow.py WORKROOM --only budget_ids` runs it alone.
What the parts share is in flowlib.py."""
from concurrent.futures import ThreadPoolExecutor

from flowlib import check, new_repo, Workroom


# fits: crates/workroom/src/engine/budgets.rs crates/workroom/src/budgets/places.rs
# seconds: 4
def budget_ids(base, others):
    """A budget added without an id gets one made from what it counts and its period, which the answer says: never one that
    is taken, here or in another organization, nor one a removed budget left something under. An id that is given is kept."""
    cfg = base / "budget-ids" / "config.toml"
    cfg.parent.mkdir(parents=True)
    h = Workroom(base / "h-budget-ids", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    h.ok("POST", "/api/orgs", {"name": "The press"})
    for org in ("default", "the-press"):
        h.ok("POST", f"/api/orgs/{org}/workspaces", {"name": "Marketing"})
    folder = new_repo(base / "bi-secret-folder")
    project = h.ok("POST", "/api/projects", {"path": str(folder), "name": "日本語"})["id"]
    add = lambda scope, org="default", **more: h.call("POST", f"/api/budgets?org={org}", {"scope": scope, "measure": "turns", "limit": 500, "period": "month", **more})
    made = lambda *a, **more: add(*a, **more)[1].get("budget", {}).get("id")

    theirs = made("workspace:the-press/marketing", "the-press")
    status, said = add("workspace:default/marketing")
    check((theirs, status, said["budget"]["id"]) == ("marketing-month", 200, "marketing-month-2") and "press" not in str(said),
          "an id that is taken in another organization is counted on, and nothing of that is named", str((theirs, said)))
    check([made(f"project:{folder}"), made(f"project:{folder}", id="", period="week"), made("item", id=" ", period="day")] == ["project-month", "project-week", "each-item-day"],
          "a name with no letter or digit gives the kind's word, never the folder, and an empty id is none")

    baker = new_repo(base / "bi-baker")
    h.ok("POST", "/api/projects", {"path": str(baker), "name": "Müller"})
    check(made(f"project:{baker}") == "muller-month", "an accented letter gives its plain one")

    with ThreadPoolExecutor(8) as pool:
        at_once = list(pool.map(lambda _: made("account:claude"), range(8)))
    check(sorted(at_once) == sorted(["claude-month"] + [f"claude-month-{n}" for n in range(2, 9)]), "of several saved at once each gets its own", str(at_once))
    check(set(at_once) <= {b["id"] for b in h.ok("GET", "/api/budgets")["budgets"]}, "and all of them are there")

    # Turns allowed past a budget are kept under its id: a new one does not begin with those of one that was removed.
    h.ok("POST", "/api/budgets/project-month/allow?org=default", {"turns": 3}); h.ok("POST", "/api/budgets/project-month/remove?org=default")
    check(made(f"project:{folder}") == "project-month-2", "the id of a removed budget that turns were allowed past is not made again")

    before = cfg.read_text()
    check(made("org:default", id="my-own") == "my-own", "an id that is given is kept")
    again, wrong, number = add("org:default", id="my-own"), add("org:default", id="My Own"), add("org:default", id=7)
    check((again[0], wrong[0], number[0]) == (409, 400, 400) and "there is a budget my-own already" in again[1]["error"] and cfg.read_text().count("[budgets.") == before.count("[budgets.") + 1,
          "and refused as before when it is taken or none", str((again, wrong, number)))

    # A project that goes to another organization leaves its use behind; within one, that organization's goes along.
    put = lambda key, value: h.ok("POST", f"/api/projects/{project}/settings", {"key": key, "value": value}).get("budgets", "")
    into, away = put("workspace", "marketing"), put("org", "the-press")
    back = put("workspace", "marketing")
    check("tasks made in this organization have used in this period goes along: the budget for the workspace Marketing counts it now" in into and into == back,
          "a project put in a workspace brings what its tasks of that organization used, and no more is said", str((into, back)))
    check("stays with the organization its tasks were made in: the budget for the workspace Marketing no longer counts it" in away and "goes along" not in away,
          "one that goes to another organization is said to leave it", away)
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record verifies after it")
