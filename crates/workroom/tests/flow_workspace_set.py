"""The flow check's `workspace_set` part, in a Workroom of its own: `flow.py WORKROOM --only workspace_set` runs it alone.
What the parts share is in flowlib.py."""
import subprocess

from flowlib import answer_all, check, idle, new_repo, says, until, Workroom, WORKROOM


# fits: crates/workroom/src/engine/workspaces.rs crates/workroom/src/engine/orgs.rs crates/workroom/src/orgs.rs crates/workroom/src/workspaces.rs crates/workroom/src/config_cli.rs crates/workroom/src/engine/settings_page.rs
# seconds: 12
def workspace_set(base, others):
    """A person sets a workspace's notes and limits, and which of an organization's limits are the same for everyone, over the
    API: read back, held by a task, refused where it is set for everyone, taken out, and in the record. No project is put in a
    workspace that is reached through a link."""
    cfg = base / "workspace-set" / "config.toml"
    cfg.parent.mkdir(parents=True)
    cfg.write_text('rules.commands = "allow"\n')
    repo = new_repo(base / "set-letters")
    h = Workroom(base / "h-workspace-set", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    h.ok("POST", "/api/orgs", {"name": "The press"})
    project = h.ok("POST", "/api/projects", {"path": str(repo), "org": "the-press"})["id"]
    org, at = "/api/orgs/the-press", "/api/orgs/the-press/workspaces"
    file = cfg.parent / "orgs" / "the-press" / "workspaces" / "marketing" / "workspace.md"
    asked = lambda v: v["permissions"]
    listed = lambda: next(o for o in h.ok("GET", "/api/orgs")["orgs"] if o["id"] == "the-press")
    mine = lambda: next(w for w in listed()["workspaces"] if w["id"] == "marketing")
    last = lambda action: h.entries(action)[-1]
    settings = lambda **body: h.call("POST", f"/api/projects/{project}/settings", body)
    row = lambda: next(r for r in h.ok("GET", f"/api/projects/{project}/settings")["levels"]["rows"] if r["key"] == "rules.commands")
    in_use = lambda: next(p for p in h.ok("GET", "/api/state")["projects"] if p["id"] == project)["agent"]["rules"]["commands"]
    yes = h.ok("GET", "/api/consent")["hash"]

    # Set as it is made, read back, and changed one thing at a time: what is left out stays, as another page saved it.
    made = h.ok("POST", at, {"name": "Marketing", "notes": "house-style-one", "limits": {"rules.commands": "ask"}})["workspace"]
    check(made["notes"] == "house-style-one" and made["limits"] == {"rules.commands": "ask"} and mine()["limits"] == made["limits"] and mine()["notes"] == made["notes"],
          "a workspace is made with its notes and limits, and they are read back", str(made))
    entry = last("workspace.add")
    check(entry["actor"] == "person" and entry["detail"]["limits"] == made["limits"] and entry["detail"]["notes"] == "house-style-one", "the record has them", str(entry))
    h.ok("POST", f"{at}/marketing", {"notes": "house-style-two"}); h.ok("POST", f"{at}/marketing", {"limits": {"messages.reach": "off"}})
    entry = last("workspace.change")["detail"]
    check(mine()["notes"] == "house-style-two" and mine()["limits"] == {"rules.commands": "ask", "messages.reach": "off"} and mine()["name"] == "Marketing"
          and (entry["notes"], entry["limits"]) == (mine()["notes"], mine()["limits"]), "two changes of two things both stay, and the record has what holds then", str(entry))
    for limits, why in (({"rules.commands": "maybe"}, "rules.commands is"), ({"sandbox.off": "never"}, "not a limit a workspace has"), ({"rules.network": "ask"}, "not a limit"), ("ask", "limits is")):
        status, said = h.call("POST", f"{at}/marketing", {"limits": limits})
        check(status == 400 and why in said["error"], f"refused: {limits}", str(said))

    # Held by a task. Taken out while its turn runs, that turn keeps what it began with, as with any rule made looser.
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "workspace", "value": "marketing"})
    t = h.new_task(project, "argv\nbash echo one > one.txt\nwaitfor go\nbash echo two > two.txt", title="A letter", start=True)
    v = h.wait(t, asked)
    check(any("house-style-two" in x for x in says(v)), "its agent is told the notes, and asks before a command", str(says(v))[-300:])
    h.ok("POST", f"/api/permissions/{asked(v)[0]['id']}/answer", {"decision": "allow"})
    h.ok("POST", f"{at}/marketing", {"limits": {"rules.commands": ""}}); h.go(t)
    v = h.wait(t, lambda v: idle(v) or asked(v))
    check(asked(v) and mine()["limits"] == {"messages.reach": "off"} and in_use() == "allow", "a limit that the person takes out loosens no turn that runs", str(asked(v)))
    answer_all(h, t); h.prompt(t, "bash echo four > four.txt")
    v = h.wait(t, lambda v: asked(v) or idle(v))
    check(not asked(v) and any("ran: echo four" in x for x in says(v)), "and its next turn goes ahead", str(says(v))[-300:])

    # Which limits are the same for everyone: said with a limit, kept while only its word changes, and gone with it.
    h.ok("POST", f"{at}/marketing", {"limits": {"rules.commands": "deny"}})
    status, said = h.call("POST", org, {"only": {"rules.commands": True}})
    check(status == 400 and "no limit" in said["error"], "what has no limit is not the same for everyone", str(said))
    held = h.ok("POST", org, {"limits": {"rules.commands": "ask"}, "only": {"rules.commands": True}})["org"]
    text = lambda: (cfg.parent / "orgs" / "the-press" / "org.md").read_text()
    check(held["only"] == ["rules.commands"] and "rules.commands: only ask\n" in text() and last("org.change")["detail"]["only"] == ["rules.commands"], "an organization sets a limit for everyone, and the record says so", text())
    h.ok("POST", org, {"limits": {"rules.commands": "deny"}})
    kept = "rules.commands: only deny\n" in text()
    h.ok("POST", org, {"limits": {"rules.commands": "ask"}})
    check(kept and "rules.commands: only ask\n" in text(), "a word sent alone leaves that as it was", text())

    # There no word is set by a workspace, a project or `workroom config`; a stricter one it has still holds until taken out.
    config = lambda *a: subprocess.run([WORKROOM, "config", "project", str(repo.resolve()), *a], env=h.env, capture_output=True, text=True)
    def refused(what, status, said):
        check(status == 409 and 'The press sets "' in said["error"] and "for everyone" in said["error"], f"{what} is refused, by the organization's name", str(said))
    refused("a workspace's own word", *h.call("POST", f"{at}/marketing", {"limits": {"rules.commands": "ask"}}))
    refused("a new workspace's", *h.call("POST", at, {"name": "Research", "limits": {"rules.commands": "deny"}}))
    refused("a project's", *settings(key="rules.commands", value="deny"))
    ran = config("set", "rules.commands", "deny")
    check(ran.returncode == 1 and 'The press sets "' in ran.stderr and "rules.commands" not in cfg.read_text().split("[projects")[1], "and so does workroom config refuse it", ran.stderr)
    check(in_use() == "deny" and row()["for_everyone"] is True and row()["levels"]["workspace"] == "deny", "the stricter word the workspace has still holds", str(row()))
    h.ok("POST", f"{at}/marketing", {"about": "Campaigns", "limits": {"rules.commands": "deny"}})
    check(mine()["limits"]["rules.commands"] == "deny", "another change leaves it, and saying it again is no new word")
    h.ok("POST", f"{at}/marketing", {"limits": {"rules.commands": ""}})
    check(in_use() == "ask" and "rules.commands" not in last("workspace.change")["detail"]["limits"], "taken out, the organization's holds, and the record says so", str(last("workspace.change"))[:400])
    v = h.wait(h.new_task(project, "bash echo three > three.txt", title="Another", start=True), lambda v: asked(v) or idle(v))
    check(asked(v), "and a task there asks"); answer_all(h, v["task"]["id"])

    # A project that had its own word from before.
    h.ok("POST", org, {"only": {"rules.commands": False}})
    check("only" not in text() and last("org.change")["detail"]["only"] == [], "each part may decide again, and the record says so", text())
    check(settings(key="rules.commands", value="deny")[0] == 200, "then a project sets its own")
    h.ok("POST", org, {"only": {"rules.commands": True}})
    shown = config("list").stdout
    check(in_use() == "deny" and 'rules.commands = deny   (The press sets "' in shown and "unset takes this one out" in shown, "a stricter word of the project's still holds, and workroom config says whose the limit is", shown)
    ran = config("unset", "rules.commands")
    until(lambda: in_use() == "ask", "the running Workroom to follow")
    check(ran.returncode == 0, "workroom config takes it out", ran.stderr)
    h.ok("POST", org, {"only": {"rules.commands": False}}); settings(key="rules.commands", value="deny"); h.ok("POST", org, {"only": {"rules.commands": True}})
    status, _ = settings(key="rules.commands", unset=True)
    check(status == 200 and in_use() == "ask" and last("settings.project.unset")["detail"]["key"] == "rules.commands", "and so does the page, in the record", str(status))

    # Looser than the organization is no limit, so it is not set. What it was before the organization was stricter stays.
    h.ok("POST", org, {"limits": {"rules.commands": "deny"}, "only": {"rules.commands": False}})
    status, said = h.call("POST", f"{at}/marketing", {"limits": {"rules.commands": "ask"}})
    check(status == 409 and "at most deny" in said["error"], "a workspace sets nothing looser than its organization", str(said))
    h.ok("POST", org, {"limits": {"rules.commands": ""}})
    check("rules.commands" not in text(), "an organization's limit goes as a person takes it out", text())
    check(h.ok("GET", "/api/consent")["hash"] == yes, "and none of it asks for \"Before you start\" again")

    # One that is reached through a link is said not to be usable, and why, everywhere a project could be put in it.
    (file.parent.parent / "lent").symlink_to(file.parent)
    lent = next(w for w in listed()["workspaces"] if w["id"] == "lent")
    check(lent["ok"] is False and "is a link to somewhere else" in lent["problem"], "a workspace that is a link is listed as one that cannot be used", str(lent))
    status, said = settings(key="workspace", value="lent")
    ran = config("set", "workspace", "lent")
    check(status == 400 and "is a link" in said["error"] and ran.returncode == 1 and "is a link" in ran.stderr, "no project is put in it, over the API or with workroom config", f"{said} {ran.stderr}")
    more = h.call("POST", "/api/projects", {"path": str(new_repo(base / "set-more")), "org": "the-press", "workspace": "lent"})
    orgs = subprocess.run([WORKROOM, "config", "orgs"], env=h.env, capture_output=True, text=True)
    check(more[0] == 400 and "is a link" in more[1]["error"] and orgs.returncode == 1 and "workspace lent   NOT USED: it is a link" in orgs.stdout, "nor as it is added, and workroom config orgs says so", f"{more} {orgs.stdout}")
