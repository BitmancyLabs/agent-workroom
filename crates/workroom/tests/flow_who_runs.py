"""The flow check's `who_runs` part, in a Workroom of its own: `flow.py WORKROOM --only who_runs` runs it alone.
What the parts share is in flowlib.py."""
import json, signal
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, rested, says, step_yaml, workflow_yaml, Workroom

# What an agent's turn says when the task still has the old program's model or conversation.
STALE = ("names the model", "could not find its earlier conversation", "Session not found")


def who_runs(base, others):
    """However a task comes to run as another agent program, its model, its thinking level, the list of models and its
    conversation are not the old program's any more; between two accounts of one program it keeps its model."""
    try:
        me, cfg = base / "who-home", base / "who-settings" / "config.toml"
        for name in ("m", "n", "b", "cop", "e"):
            folder = me / "logins" / name
            folder.mkdir(parents=True)
            if name not in ("cop",):
                (folder / ".credentials.json").write_text(f"sign-in of {name}\n")
        (cfg.parent / "agents").mkdir(parents=True)
        (cfg.parent / "agents" / "boss.md").write_text("---\nname: Boss\nkind: claude\nmodel: opus\neffort: high\n---\nLead.\n")
        h = Workroom(base / "h-who", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)}).start(); others.append(h)
        code = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-who"))})["id"]
        papers = base / "papers"
        papers.mkdir()
        (papers / "letter.txt").write_text("Dear reader\n")
        documents = h.ok("POST", "/api/projects", {"path": str(papers), "keep_history": True})["id"]
        for name in ("m", "n", "b", "e"):
            h.ok("POST", "/api/accounts", {"id": name, "kind": "claude", "login_dir": f"~/logins/{name}", "offer": True})
        h.ok("POST", "/api/accounts", {"id": "cop", "kind": "copilot", "label": "My Copilot", "program": FAKE_ACP, "login_dir": "~/logins/cop", "offer": True})
        (cfg.parent / "agents" / "helper.md").write_text("---\nname: Helper\nkind: copilot\naccount: cop\nmodel: smart\n---\nHelp.\n")
        agree = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        agree()

        def ran(project, kind, title, **more):
            t = h.new_task(project, "say first", title=title, kind=kind, model="opus", effort="high", start=True, **more)
            h.wait(t, lambda v: idle(v) and v["turns"])
            return t

        notes = lambda v: [e["data"].get("text") or "" for e in v["events"] if e["kind"] == "note"]
        holds = lambda v: {k: v["task"][k] for k in ("kind", "model", "effort")} | {
            "models": [m["value"] for m in json.loads(v["task"]["agent_report"] or "{}").get("models", [])],
            "conversation": v["sessions"][0]["agent_session"], "account": v["sessions"][0]["agent"]}
        cleared = lambda kind: {"kind": kind, "model": "", "effort": "", "models": [], "conversation": "", "account": kind}

        def goes_on(t, what):
            """The next turn runs on the new program, with its own list, and says nothing of the old one's."""
            n = len(h.task(t)["turns"])
            h.prompt(t, "say after the move")
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == n + 1)
            stale = [x for x in notes(v) if any(s in x for s in STALE)]
            check(v["turns"][-1]["state"] == "done" and "after the move" in " ".join(says(v)[-1:]) and not stale
                  and holds(v)["models"] == ["fast", "smart"] and holds(v)["conversation"] != "",
                  f"{what}: its next turn runs on the new program, with that one's list, and nothing is said of the old model or conversation",
                  json.dumps([v["turns"][-1]["state"], holds(v), stale, says(v)[-2:]])[:900])

        # An account is removed, and what used it goes to another program: in a repository and in a folder of documents.
        moved = {"a repository": ran(code, "m", "Code on m"), "a folder of documents": ran(documents, "m", "Letter on m")}
        before = [holds(h.task(t)) for t in moved.values()]
        check(all(b["model"] == "opus" and b["effort"] == "high" and "fast" not in b["models"] and b["conversation"] for b in before),
              "a task has its model, thinking level, list and conversation before the move", json.dumps(before)[:600])
        h.ok("POST", "/api/accounts/m/remove", {"move_to": "cop"})
        for where, t in moved.items():
            v = h.task(t)
            check(holds(v) == cleared("cop") and any("model and thinking level are its own defaults" in x for x in notes(v)),
                  f"in {where}, a task whose account was removed for another program's is cleared at once, and says so",
                  json.dumps(holds(v)) + str(notes(v)[-1:]))
            goes_on(t, f"in {where}, moved from a removed account")

        # The same, to another account of the same program: the model stays, the conversation does not. And an item
        # that is with a step's agent meanwhile: the agent its workflow gives it back to is moved too.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("handover", "first",
            step_yaml("first", "First", "active"), step_yaml("second", "Second", "active", agent="helper"),
            step_yaml("finished", "Finished", "done"))})
        same, handed = ran(code, "n", "Same program"), ran(code, "n", "Handed over", workflow="handover")
        h.move(handed, "second")
        h.wait(handed, rested)
        goes_on(handed, "handed to a step's agent")
        helped = h.task(handed)
        users = h.ok("GET", "/api/accounts/n/users")["users"]
        check(helped["task"]["model"] == "smart" and {u["item"] for u in users} == {same, handed},
              "with a step's agent the item has that one's model, and the account it goes back to counts it as its user",
              json.dumps([holds(helped), users]))
        h.ok("POST", "/api/accounts/n/remove", {"move_to": "b"})
        v = h.task(same)
        check(holds(v) | {"models": 0} == {"kind": "b", "model": "opus", "effort": "high", "models": 0, "conversation": "", "account": "b"},
              "moved to another account of the same program, a task keeps its model and thinking level", json.dumps(holds(v)))
        check(holds(h.task(handed)) == holds(helped), "the step's agent goes on as it was", json.dumps(holds(h.task(handed))))
        h.ok("POST", "/api/accounts/b/remove", {"move_to": "cop"})
        h.move(handed, "first")
        h.wait(handed, rested)
        goes_on(handed, "given back by its workflow, after its own account was removed for another program's")
        v = h.task(handed)
        check([v["task"][k] for k in ("kind", "model", "effort")] == ["cop", "", ""], "and it has none of the first program's model", json.dumps(holds(v)))

        # The account becomes another program in the settings file, with a text editor.
        edited = ran(code, "e", "Edited by hand")
        text = cfg.read_text()
        head, table = text.split("[accounts.e]", 1)
        own, *rest = table.split("\n[", 1)
        cfg.write_text(head + f'[accounts.e]\nkind = "acp"\nprogram = "{FAKE_ACP}"\n' + "".join("\n[" + r for r in rest))
        agree()
        # Whoever reads the file first does not wait for it: the tasks are settled right after.
        v = h.wait(edited, lambda v: any("The account e now runs" in x for x in notes(v)))
        check(holds(v) == cleared("e") and any("The account e now runs" in x for x in notes(v)) and len(record_of(h, edited, "session.started_afresh")) == 1,
              "an account made another program in a text editor clears its tasks as well, once, and says so", json.dumps(holds(v)) + str(notes(v)[-2:]))
        goes_on(edited, "its account made another program by hand")

        # The account's limit is reached in a step whose agent names a model: on the other program it stays without.
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,cop"})
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("bossed", "work",
            step_yaml("work", "Work", "active", agent="boss"), step_yaml("finished", "Finished", "done"))})
        t = h.new_task(code, "limit 600\nsay on it", title="Limited", workflow="bossed", start=True)
        h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        conversation = holds(h.task(t))["conversation"]
        goes_on(t, "moved by agent.fallback in a step whose agent names a model")
        v = h.task(t)
        check([v["task"][k] for k in ("kind", "model", "effort")] == ["cop", "", ""] and holds(v)["conversation"] == conversation,
              "the model of the step's agent does not come back on the account the fallback chose, and its conversation goes on", json.dumps(holds(v)))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, f"the who_runs part ran to its end ({type(e).__name__}: {str(e)[:400]})")
