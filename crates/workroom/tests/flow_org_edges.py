"""The flow check's `org_edges` part, in a Workroom of its own: `flow.py WORKROOM --only org_edges` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, subprocess
from flowlib import check, idle, new_repo, says, step_yaml, workflow_yaml, Workroom, WORKROOM


def org_edges(base, others):
    """A project, its organization and the workflow it names stay in step: a project does not go to an organization
    that lacks the workflow its new tasks get."""
    try:
        cfg = base / "oe-settings" / "config.toml"
        root = cfg.parent
        root.mkdir(parents=True)
        h = Workroom(base / "h-oe", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        repo = new_repo(base / "repo-oe")
        pa = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        config = lambda *words: subprocess.run([WORKROOM, "config", "project", str(repo.resolve()), *words], env=h.env, capture_output=True, text=True)
        triage = workflow_yaml("triage", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done"))
        h.ok("POST", "/api/orgs/default/workflows", {"text": triage})
        h.ok("POST", "/api/orgs", {"id": "desk", "name": "Desk"})
        h.ok("POST", f"/api/projects/{pa}/settings", {"key": "workflow", "value": "triage"})
        settings_before = cfg.read_text()
        status, said = h.call("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "desk"})
        by_hand = config("set", "org", "desk")
        check(status == 409 and 'names the workflow "triage"' in said.get("error", "") and by_hand.returncode != 0
              and 'names the workflow "triage"' in by_hand.stderr and cfg.read_text() == settings_before
              and h.call("POST", "/api/tasks", {"project_id": pa, "title": "Still", "prompt": "x"})[0] == 200,
              "a project that names a workflow is not put in an organization that has none of that id, from the page or the command line",
              f"{status} {said} {by_hand.stderr}")
        h.ok("POST", "/api/orgs/desk/workflows", {"text": triage})
        h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "desk"})
        t = h.ok("POST", "/api/tasks", {"project_id": pa, "title": "Moved", "prompt": "x"})
        h.ok("POST", "/api/orgs/default/workflows/triage/remove")
        back = config("unset", "org")
        check((t["org"], t["workflow"]) == ("desk", "triage") and back.returncode != 0 and "has no workflow" in back.stderr,
              "where the organization has it, the project goes; back to one that has lost it, it does not", t["workflow"] + back.stderr)

        # A removed organization whose folder kept other files: listed with what to do, and made again in that folder.
        h.ok("POST", "/api/orgs", {"id": "lab", "name": "Lab"})
        h.ok("POST", "/api/orgs/lab/workflows", {"text": triage})
        gone = h.ok("POST", "/api/orgs/lab/remove")
        listed = {o["id"]: o for o in h.ok("GET", "/api/orgs")["orgs"]}
        status, again = h.call("POST", "/api/orgs", {"id": "lab", "name": "Lab again"})
        listed2 = {o["id"]: o for o in h.ok("GET", "/api/orgs")["orgs"]}
        check(gone["left"] and not listed["lab"]["ok"] and "add an organization with this id" in listed["lab"]["problem"]
              and status == 200 and again.get("reused") is True and listed2["lab"]["ok"] and listed2["lab"]["name"] == "Lab again"
              and [w["id"] for w in h.ok("GET", "/api/orgs/lab/workflows")["workflows"] if w["id"] == "triage"] == ["triage"]
              and h.call("POST", "/api/orgs", {"id": "lab", "name": "Third"})[0] == 409,
              "an organization removed with other files left in its folder can be added again by its id, and has those files again",
              json.dumps([gone, listed["lab"], status, again])[:700])

        # Only a real folder in orgs/ is taken over: a link to a folder elsewhere (whose workflows would then run as
        # this organization's) and a plain file of that name are refused, and nothing is written through them.
        outside = base / "oe-outside"
        (outside / "workflows").mkdir(parents=True)
        (outside / "workflows" / "triage.yaml").write_text(triage)
        (root / "orgs" / "linked").symlink_to(outside)
        (root / "orgs" / "plain").write_text("not a folder\n")
        linked = h.call("POST", "/api/orgs", {"id": "linked", "name": "Linked"})
        plain = h.call("POST", "/api/orgs", {"id": "plain", "name": "Plain"})
        ids = [o["id"] for o in h.ok("GET", "/api/orgs")["orgs"] if o.get("ok")]
        check(linked[0] == 409 and "a link" in linked[1].get("error", "") and plain[0] == 409 and "a file" in plain[1].get("error", "")
              and not (outside / "org.md").exists() and (root / "orgs" / "plain").read_text() == "not a folder\n"
              and "linked" not in ids and "plain" not in ids,
              "an organization is not made in a link to a folder elsewhere, nor where a file of its id is: both are refused with 409",
              json.dumps([linked, plain, ids])[:600])
        held_by_both(h, base)
    except Exception as e:
        import traceback
        check(False, "the organization edge checks could not run to their end", f"{type(e).__name__}: {str(e)[:600]} {traceback.format_exc()[-900:]}")


def held_by_both(h, base):
    """A task is held to the limits of the organization it was made in and to those of the one its project is in now."""
    h.ok("POST", "/api/orgs", {"id": "strict", "name": "Strict", "limits": {"rules.commands": "deny", "sessions.reach": "off"}})
    h.ok("POST", "/api/orgs", {"id": "loose", "name": "Loose"})
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-oe-moves"))})["id"]
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "rules.commands", "value": "allow"})
    agree = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    agree()
    old = h.new_task(project, "bash touch oe-before", start=True, title="Made before")
    def ran(task):
        """Whether its last command ran."""
        view = h.wait(task, lambda v: v["permissions"] or idle(v))
        name = view["turns"][-1]["prompt"].split()[-1]
        return not view["permissions"] and any(pathlib.Path(h.home).rglob(name))
    def rows(task): return {r["key"]: r for r in h.ok("GET", f"/api/tasks/{task}/levels")["rows"]}
    def held(task):
        return [(r["in_use"], r["held"], (r.get("held_by") or {}).get("name")) for r in map(rows(task).get, ("rules.commands", "sessions.reach"))]
    first, free = ran(old), held(old)
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "value": "strict"})
    h.prompt(old, "bash touch oe-after")
    then, there = ran(old), held(old)
    check(first and free[0][:2] == ("allow", False) and not then and there == [("deny", True, "Strict"), ("off", True, "Strict")],
          "a task whose project goes to another organization is held to that one's limits, and its levels say so", f"{first} {free} {then} {there}")
    new = h.new_task(project, "bash touch oe-inside", start=True, title="Made there")
    inside = ran(new)
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "value": "loose"})
    h.prompt(new, "bash touch oe-outside"); h.prompt(old, "bash touch oe-again")
    out, again = ran(new), ran(old)
    check(not inside and not out and again and held(new) == [("deny", True, "Strict"), ("off", True, "Strict")] and held(old)[0][:2] == ("allow", False),
          "and to those of the one it was made in, wherever its project goes", f"{inside} {out} {again} {held(new)} {held(old)}")

    # A task that changes another project too is held to the limits of that one's organization, wherever it goes.
    second = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-oe-second")), "org": "loose"})["id"]
    h.ok("POST", f"/api/projects/{second}/settings", {"key": "rules.commands", "value": "allow"})
    h.ok("POST", f"/api/projects/{project}/together", {"projects": [second]})
    agree()
    both = h.new_task(project, "bash touch oe-both", title="Changes two", also=[second], start=True)
    alone = ran(both)
    h.ok("POST", f"/api/projects/{second}/settings", {"key": "org", "value": "strict"})
    check(alone and held(both)[0] == ("deny", True, "Strict"), "and to those of another project it changes", f"{alone} {held(both)}")

    # A quick chat of an organization that was removed is the built-in one's.
    h.ok("POST", "/api/orgs/default", {"name": "Default", "limits": {"sessions.reach": "family"}})
    chat = h.ok("POST", "/api/chats", {"org": "loose", "title": "Hi", "prompt": "say hi"})["id"]
    h.wait(chat, idle)
    was = held(chat)[1]
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "unset": True})
    h.ok("POST", "/api/orgs/loose/remove")
    now = held(chat)[1]
    check(was[0] != "family" and now == ("family", True, "Default"), "a quick chat is held to the built-in organization's limits once its own is removed", f"{was} {now}")

    # An account for one organization alone is not for another one that is made later under its id.
    h.ok("POST", "/api/orgs", {"id": "guest", "name": "Guest"})
    for id, orgs in (("lone", ["guest"]), ("shared", ["guest", "strict"])):
        h.ok("POST", "/api/accounts", {"id": id, "kind": "claude", "label": id.title(), "login_dir": f"~/logins/oe-{id}", "orgs": orgs})
    orgs_of = lambda: {a["id"]: a["orgs"] for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] in ("lone", "shared")}
    h.ok("POST", "/api/orgs/guest/remove")
    status, said = h.call("POST", "/api/orgs", {"id": "guest", "name": "Another"})
    kept = orgs_of()
    h.ok("POST", "/api/accounts/lone", {"orgs": ["strict"]})
    made = h.ok("POST", "/api/orgs", {"id": "guest", "name": "Another"})
    check(status == 409 and "Lone" in said.get("error", "") and kept["lone"] == ["guest"] and made["ok"] and orgs_of() == {"lone": ["strict"], "shared": ["strict"]},
          "an account kept for an organization that was removed is not a later one's of the same id", f"{status} {said} {kept} {orgs_of()}")
