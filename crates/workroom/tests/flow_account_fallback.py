"""The flow check's `account_fallback` part, in a Workroom of its own: `flow.py WORKROOM --only account_fallback` runs it alone.
What the parts share is in flowlib.py."""
import os, signal, time
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, step_yaml, until, workflow_yaml, Workroom


def two_accounts(base, name, others):
    """A Workroom with the default sign-in and an account `b` with a sign-in of its own, `agent.fallback` claude,b."""
    me = base / f"{name}-home"
    for file, text in ((me / ".claude" / ".credentials.json", "default sign-in\n"), (me / "logins" / "b" / ".credentials.json", "sign-in of b\n"),
                       (me / "logins" / "c" / ".credentials.json", "sign-in of c\n")):
        file.parent.mkdir(parents=True); file.write_text(text)
    home, repo, cfg = base / f"h-{name}", new_repo(base / f"repo-{name}"), base / f"{name}-settings" / "config.toml"
    (cfg.parent / "agents").mkdir(parents=True)
    (cfg.parent / "agents" / "helper.md").write_text("---\nname: Helper\nkind: claude\n---\nHelp.\n")
    h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
    h.start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    return h, project


def of_one_organization(base, others):
    """An account for one organization alone, not the built-in one, runs that one's quick chats: it is offered there, is
    what they run as when new work runs as it, and neither is so for any other's."""
    h, project = two_accounts(base, "one-org", others)
    accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    for name in ("Lab", "Porch"):
        h.ok("POST", "/api/orgs", {"name": name})
    h.ok("POST", "/api/accounts/b", {"orgs": ["lab"]})
    h.ok("POST", "/api/settings", {"key": "agent.default", "value": "b"})
    accept()
    offered = {org: {k["word"]: k["default"] for k in h.ok("GET", f"/api/state?org={org}")["chat_kinds"]} for org in ("lab", "default", "porch")}
    check(offered == {"lab": {"b": True, "claude": False}, "default": {"claude": False}, "porch": {"claude": False}},
          "an account of one organization is offered in that one's quick chats, and in no other's", str(offered))
    chat = lambda org, **more: h.call("POST", "/api/chats", {"title": "Whose", "prompt": "say hello", "org": org, **more})
    made = [chat("lab", kind="b"), chat("lab"), chat("porch", kind="claude")]
    ran = [h.wait(said["id"], lambda v: idle(v) and v["turns"]) for status, said in made if status == 200]
    check([(v["task"]["kind"], v["turns"][-1]["state"]) for v in ran] == [("b", "done")] * 2 + [("", "done")],
          "one runs as it, chosen or as what new work runs as", str(made)[:600])
    refused = [chat(org, **kind) for org in ("porch", "default") for kind in ({}, {"kind": "b"})]
    check([status for status, _ in refused] == [409] * 4, "one of another organization does not, whether it is named or nobody chose", str(refused)[:600])
    status, said = chat("porch", kind="nothing")
    check(status == 400 and "can run claude (" in said["error"], "nor is it named there as one that could be chosen", str(said)[:300])
    check([v["agent_off"] for v in ran] == [None] * 3, "a chat that can run has nothing to say about its agent", "")
    theirs, others_chat = ran[0]["task"]["id"], ran[2]["task"]["id"]
    status, said = h.call("POST", f"/api/tasks/{others_chat}/runs-as", {"runs_as": "b"})
    check(status == 409 and h.task(others_chat)["task"]["kind"] == "", "nor does a chat that is there go over to it", str(said)[:300])

    # A project's coordinator talks in a quick chat, which goes by the project's organization, wherever that is now.
    h.ok("POST", "/api/orgs/lab/agents", {"name": "Guide", "kind": "claude", "account": "b", "instructions": "Coordinate."})
    h.ok("POST", "/api/orgs/lab/agents", {"name": "Mate", "kind": "claude", "instructions": "Help."})
    room = h.ok("POST", "/api/rooms", {"org": "lab", "name": "Round table", "agents": ["guide", "mate"]})["room"]["id"]
    h.ok("POST", f"/api/rooms/{room}/say", {"text": "@guide say from the table"})
    said = until(lambda: [m for m in h.ok("GET", f"/api/rooms/{room}")["lines"] if m.get("agent") == "guide"], "the team chat's answer")
    check(h.task(said[0]["task_id"])["task"]["kind"] == "b", "an agent on it answers in its organization's team chat", str(said)[:300])
    to = lambda org: h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "value": org})
    to("lab")
    accept()
    on = h.ok("POST", f"/api/projects/{project}/coordinator", {"on": True, "agent": "guide"})
    v = h.wait(on["task"], lambda v: idle(v) and v["turns"])
    check(on["started"] is True and v["task"]["kind"] == "b" and v["turns"][-1]["state"] == "done",
          "a project's coordinator runs as an account of the project's organization alone", str([on["started"], v["task"]["kind"]]))
    # The project moves only where its coordinator's agent is: Porch has a Guide too, on the default sign-in.
    h.ok("POST", "/api/orgs/porch/agents", {"name": "Guide", "kind": "claude", "instructions": "Coordinate."})
    to("porch")
    accept()
    status, said = h.call("POST", f"/api/tasks/{on['task']}/prompt", {"text": "say more"})
    off = h.task(on["task"])["agent_off"] or {}
    check(status == 409 and "only other organizations may use" in said["error"] and len(h.task(on["task"])["turns"]) == 1 and off.get("elsewhere") is True
          and off["name"] == "Second plan" and off["movable"] is True, "and no longer once the project is in another, which its page says", str([said, off])[:600])
    h.ok("POST", "/api/accounts/b", {"orgs": ["porch"]})
    status, said = h.call("POST", f"/api/tasks/{theirs}/prompt", {"text": "say more"})
    check(status == 409 and len(h.task(theirs)["turns"]) == 1, "a chat that ran as it takes no more turns once the account is another organization's", str(said)[:300])


# seconds: 33
def account_fallback(base, others):
    """With agent.fallback, an item whose account reached its usage limit goes on at once with the next account of the
    list, in a new conversation in the same work; without it, it waits for the reset."""
    try:
        later = [always_limited(base, others), other_refuses(base, others), other_kind(base, others)]
        of_one_organization(base, others)
        h, project = two_accounts(base, "fallback", others)
        # One name at a time, as the page's list adds them: one alone is kept, and said to move nothing yet.
        status, said = h.call("POST", "/api/settings", {"key": "agent.fallback", "value": "claude"})
        check(status == 200 and "One account alone moves nothing yet" in said.get("said", ""), "a fallback list of one account is kept, and said to move nothing yet", str(said)[:300])
        status, said = h.call("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,claude"})
        check(status == 400 and "named twice" in said.get("error", ""), "an account named twice is refused", str(said)[:300])
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        t = h.new_task(project, "limit 600 default sign-in\nheard\nwritenow moved.txt ok", title="Goes on elsewhere", start=True)
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
        moved = record_of(h, t, "task.account_fallback")
        check([x["state"] for x in v["turns"]] == ["failed", "done"] and moved and moved[0]["from"] == "claude" and moved[0]["to"] == "b"
              and v["task"]["kind"] == "b" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["moved.txt"],
              "the item whose account hit its limit goes on at once as the next account of agent.fallback, and does the work",
              str([x["state"] for x in v["turns"]]) + str(moved) + str(v["task"].get("kind")))
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("goes on as Second plan" in n and "new conversation" in n for n in notes) and any("moved from the account claude" in x for x in says(v)),
              "the item and its agent are told it moved to the other account (the person by its label), in a new conversation", str(notes[-4:]) + str(says(v)[-3:]))
        t2 = h.new_task(project, "say hello", title="Starts elsewhere", start=True)
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and v2["task"]["kind"] == "b",
              "a new item on the resting account starts on the next account of the list instead of being refused", str(v2["task"].get("kind")))

        # A step that names an agent of the resting account: the item goes on as the next account, and stays there in
        # its conversation for the follow-ups. The step's agent on the account the fallback chose is not another agent.
        add = lambda text: h.ok("POST", "/api/orgs/default/workflows", {"text": text})
        add(workflow_yaml("helped", "work", step_yaml("work", "Work", "active", agent="helper"), step_yaml("finished", "Finished", "done")))
        hp = h.new_task(project, "say first", title="Helped elsewhere", workflow="helped", start=True)
        v = h.wait(hp, lambda v: idle(v) and v["turns"])
        conversation = v["sessions"][0]["agent_session"]
        for n, text in ((2, "say second"), (3, "say third")):
            h.prompt(hp, text)
            v = h.wait(hp, lambda v: idle(v) and len(v["turns"]) == n)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check([x["state"] for x in v["turns"]] == ["done"] * 3 and v["task"]["kind"] == "b" and conversation != ""
              and v["sessions"][0]["agent_session"] == conversation and len(record_of(h, hp, "task.account_fallback")) == 1
              and sum("goes on as Second plan" in n for n in notes) == 1,
              "an item whose step names an agent of the resting account moves to the next account once, and its follow-ups go on there in the same conversation",
              str([x["state"] for x in v["turns"]]) + str(v["task"].get("kind")) + f" {conversation} {v['sessions'][0]['agent_session']} " + str(notes[-4:]))

        # The items an item made end while its turn runs; the turn is cut by a limit and its second try, on the next
        # account, is refused (a budget): no turn's end looks at the items then, so the refusal does.
        h.ok("POST", "/api/accounts", {"id": "c", "kind": "claude", "label": "Third plan", "login_dir": "~/logins/c", "offer": True})
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b,c"})
        # A quick chat of another organization passes over an account that this one alone may use.
        h.ok("POST", "/api/orgs", {"name": "Lab"})
        h.ok("POST", "/api/accounts/b", {"orgs": ["default"]})
        # One made with the accounts it may use has those and no other: what it was not given stays with the others.
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        orgs_of = lambda: {a["id"]: a["orgs"] for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] in ("b", "c")}
        for accounts, why in ((["b", "gone"], 'there is no account "gone"'), ("b", "accounts is a list")):
            status, said = h.call("POST", "/api/orgs", {"name": "Desk", "accounts": accounts})
            check(status == 400 and why in said["error"] and orgs_of() == {"b": ["default"], "c": []} and len(h.ok("GET", "/api/orgs")["orgs"]) == 2,
                  "an organization that is to use an account that is not there is not made, and no account changes", str(said))
        h.ok("POST", "/api/orgs", {"name": "Desk", "accounts": ["b"]})
        check(orgs_of() == {"b": ["default", "desk"], "c": ["default", "lab"]} and h.entries("org.accounts")[-1]["detail"]["accounts"] == ["b"]
              and h.ok("GET", "/api/state")["consent_needed"] is False,
              "an organization made with the accounts it may use has those and no other, and the others keep theirs", str(orgs_of()))
        status, said = h.call("POST", "/api/chats", {"title": "At the desk", "prompt": "say hello", "org": "desk", "kind": "c"})
        check(status == 409 and "only other organizations may use" in said["error"], "nothing in it runs as one it was not given", str(said))
        h.ok("POST", "/api/orgs/desk/remove")
        h.ok("POST", "/api/orgs", {"name": "Desk", "accounts": ["c"]})
        check(orgs_of() == {"b": ["default"], "c": ["default", "lab", "desk"]}, "made again under an old name, it does not have what the one before was given", str(orgs_of()))
        # One that was for the removed one alone: a list with none in it would be everyone's, so the person says.
        h.ok("POST", "/api/orgs/desk/remove")
        h.ok("POST", "/api/accounts/b", {"orgs": ["desk"]})
        before = orgs_of()
        status, said = h.call("POST", "/api/orgs", {"name": "Desk", "accounts": []})
        check(status == 409 and "Second plan" in said["error"] and orgs_of() == before and "desk" not in [o["id"] for o in h.ok("GET", "/api/orgs")["orgs"]],
              "an account that was for the removed one alone is not passed on unasked: it is named, and nothing is made", str(said))
        h.ok("POST", "/api/orgs", {"name": "Desk", "accounts": ["b"]})
        check(orgs_of()["b"] == ["desk"], "picked, it is the new one's", str(orgs_of()))
        h.ok("POST", "/api/accounts/b", {"orgs": ["default", "desk"]})
        h.ok("POST", "/api/accounts/c", {"orgs": []})
        h.ok("POST", "/api/orgs", {"name": "Porch"})
        check(orgs_of() == {"b": ["default", "desk"], "c": []}, "one made without saying changes no account", str(orgs_of()))
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        asked = h.ok("POST", "/api/chats", {"title": "In the lab", "prompt": "say hello", "org": "lab"})["id"]
        v = h.wait(asked, lambda v: idle(v) and v["turns"])
        check(v["turns"][-1]["state"] == "done" and v["task"]["kind"] == "c",
              "a quick chat whose account rests goes on as the next account its organization may use, not as one only another may",
              str([v["turns"][-1]["state"], v["turns"][-1].get("error"), v["task"].get("kind")]))
        add(workflow_yaml("piece", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done")))
        add(workflow_yaml("maker", "split",
            step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Piece, workflow: piece}]", "start_agent"],
                                                           "children_done": ["move_to: end"]}),
            step_yaml("end", "End", "done")))
        h.ok("POST", "/api/budgets", {"id": "one-turn", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        mk = h.new_task(project, "sleep 4\nlimit 600 sign-in of b\nsay after", title="Maker", workflow="maker")
        v = h.wait(mk, lambda v: v["task"]["state"] == "working" and v["workflow"]["children"])
        h.ok("POST", f"/api/tasks/{v['workflow']['children'][0]['id']}/move", {"step": "closed"})
        v = h.wait(mk, lambda v: v["task"]["step"] == "end", secs=40)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check([t["state"] for t in v["turns"]] == ["failed"] and any("could not be started again" in n and "the budget for each work item (1 turn in all)" in n for n in notes)
              and h.entries("task.move", task=mk)[-1]["detail"]["by"] == "children_done",
              "the items an item made end during a turn whose second try is refused: what follows them runs once that try is refused, not never",
              str([t["state"] for t in v["turns"]]) + str(notes[-3:]))
        h.kill(signal.SIGTERM)
        for finish in later:
            finish()
    except Exception as e:
        check(False, "the fallback checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


def always_limited(base, others):
    """Both accounts of the list are limited every time: the cut turn starts again once, on the other account, and is
    not sent back and forth between them. Returns what checks it at the end."""
    h, project = two_accounts(base, "fallback2", others)
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    t = h.new_task(project, "limitalways 1\nsay never", title="Limited everywhere", start=True)

    def finish():
        try:
            h.wait(t, lambda v: len(v["turns"]) >= 2 and idle(v), secs=60)
            # Both accounts' rests (5 s at least) and the 15 s after a reset have passed: a bounce would have come.
            time.sleep(25)
            v = h.task(t)
            check([x["state"] for x in v["turns"]] == ["failed", "failed"] and v["task"]["resumes_at"] is None
                  and len(record_of(h, t, "task.account_fallback")) == 1 and v["turns"][1]["prompt"].count("The request was:") == 1,
                  "a turn started again on the next account after a limit, and cut there too, is not started again a second time",
                  str([(x["state"], x["prompt"][:80]) for x in v["turns"]]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of two limited accounts could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def other_refuses(base, others):
    """The next account's budget is used up: the item is not moved (nothing in the record, its account and its
    conversation as they were), and its cut turn starts again at its own account's reset. Returns what checks it at
    the end."""
    h, project = two_accounts(base, "fallback3", others)
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    h.ok("POST", "/api/budgets", {"id": "b-turns", "scope": "account:b", "measure": "turns", "limit": 1, "period": "total", "tz": "UTC"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    used = h.new_task(project, "say the one turn of b", title="Uses b", kind="b", start=True)
    h.wait(used, lambda v: idle(v) and v["turns"])
    t = h.new_task(project, "say first", title="Stays", start=True)
    v0 = h.wait(t, lambda v: idle(v) and v["turns"])
    conversation = v0["sessions"][0]["agent_session"]
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "limit 8 default sign-in\nwritenow stayed.txt ok"})
    # Looked at now, before the reset starts the turn again.
    v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v) and v["task"]["resumes_at"], secs=30)
    refused = (v, record_of(h, t, "task.account_fallback"))

    def finish():
        try:
            v, moved = refused
            check(not moved and v["task"]["kind"] in ("", "claude")
                  and v["sessions"][0]["agent_session"] == conversation
                  and not any("goes on as" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
                  "a move to an account whose budget refuses the turn is not made: no record of it, the item's account and conversation as they were",
                  str(moved) + str(v["task"].get("kind")) + str(v["sessions"][0]["agent_session"]))
            v = h.wait(t, lambda v: len(v["turns"]) == 3 and idle(v), secs=60)
            check(v["turns"][-1]["state"] == "done" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["stayed.txt"],
                  "the cut turn the next account refused starts again at its own account's reset", str([x["state"] for x in v["turns"]]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a refused move could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish


def other_kind(base, others):
    """The next account is another kind of agent: the item's model and thinking level, which name Claude Code's, are
    left to the new program's own. Returns what checks it at the end."""
    bin_dir = base / "fallback-bin"; bin_dir.mkdir()
    (bin_dir / "copilot").symlink_to(FAKE_ACP)
    fake_home = base / "fallback4-home"; fake_home.mkdir()
    repo, cfg = new_repo(base / "repo-fallback4"), base / "fallback4-settings.toml"
    cfg.write_text(f'[projects."{repo}"]\nagent.egress = ""\n')
    h = Workroom(base / "h-fallback4", {"WORKROOM_CONFIG": str(cfg), "HOME": str(fake_home), "PATH": f"{bin_dir}:{os.environ['PATH']}",
                                        "WORKROOM_AGENT_KINDS": "copilot"}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,copilot"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    t = h.new_task(project, "limit 600\nwritenow other.txt ok", title="Moves to Copilot", model="opus", effort="high", start=True)

    def finish():
        try:
            v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v), secs=60)
            notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
            check(v["task"]["kind"] == "copilot" and v["task"]["model"] == "" and v["task"]["effort"] == ""
                  and v["turns"][-1]["state"] == "done" and not any("names the model opus" in n for n in notes)
                  and any("another kind of agent" in n for n in notes),
                  "an item moved to another kind of agent leaves Claude Code's model and thinking level to the new program's own",
                  str({k: v["task"].get(k) for k in ("kind", "model", "effort", "mode")}) + str(notes[-3:]))
            h.kill(signal.SIGTERM)
        except Exception as e:
            check(False, "the checks of a move to another kind of agent could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
    return finish
