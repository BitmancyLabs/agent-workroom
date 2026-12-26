"""The flow check's `agent_switch` part, in a Workroom of its own: `flow.py WORKROOM --only agent_switch` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


def agent_switch(base, others):
    """A turn that no step's action starts (a person's message, a start by hand) is taken by the agent of the step
    the item is in. That agent is put on the item, and told what it takes over, only when the turn really starts:
    a turn that a budget refuses changes nothing, and the next one that starts is told."""
    try:
        cfg = base / "as-settings" / "config.toml"
        (cfg.parent / "agents").mkdir(parents=True)
        (cfg.parent / "agents" / "helper.md").write_text("---\nname: Helper\nabout: Takes the second step\nkind: claude\nmode: ask\n---\nHelp.\n")
        (cfg.parent / "agents" / "plain.md").write_text("---\nname: Plain\nabout: Its page names no mode\nkind: claude\n---\nHelp.\n")
        h = Workroom(base / "h-as", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-as"))})["id"]
        notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("handover", "first",
            step_yaml("first", "First", "active"),
            step_yaml("second", "Second", "active", agent="helper"),
            step_yaml("finished", "Finished", "done"))})

        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("helped", "work",
            step_yaml("work", "Work", "active", agent="helper"),
            step_yaml("finished", "Finished", "done"))})

        # A first start by hand on a step that names an agent: that agent takes the turn, and is not told of an agent
        # before it (there was none) nor given the prompt twice.
        a = h.new_task(project, "heard", title="Fresh", workflow="helped", start=True)
        v = h.wait(a, idle)
        took = h.entries("task.agent", task=a)
        check(says(v)[-1] == "heard: heard" and not any("Another agent" in x for x in says(v))
              and len(took) == 1 and took[0]["detail"]["agent"] == "helper" and took[0]["detail"]["told"] == ""
              and any(n == "Helper takes this turn, as the agent of the step the item is in." for n in notes(v))
              and not any("the agent that worked last" in n for n in notes(v)),
              "a first start by hand on a step with an agent says nothing of an agent before it, and gives the prompt once",
              json.dumps({"says": says(v), "took": [e["detail"] for e in took], "notes": notes(v)})[:900])

        # An item worked on by its own agent, then moved to a step whose agent is another: the person's message there
        # is refused by a budget. Nothing of the other agent stays on the item, nothing says it took a turn.
        b = h.new_task(project, "heard", title="Handed over", workflow="handover", start=True)
        v = h.wait(b, idle)
        first_conversation = v["sessions"][0]["agent_session"]
        check(says(v)[-1] == "heard: heard" and h.entries("task.agent", task=b) == [] and first_conversation != "",
              "an item's first turn on a step that names no agent is its own agent's, told nothing more than its prompt", json.dumps(says(v)))
        h.move(b, "second")
        h.wait(b, rested)
        h.ok("POST", "/api/budgets", {"id": "per-item", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
        status, said = h.call("POST", f"/api/tasks/{b}/prompt", {"text": "heard"})
        v = h.task(b)
        check(status == 409 and "the budget for each work item" in said.get("error", "") and len(v["turns"]) == 1
              and h.entries("task.agent", task=b) == [] and not any("takes this turn" in n for n in notes(v))
              and v["task"]["agent_on"] is None and v["sessions"][0]["agent_session"] == first_conversation,
              "a turn a budget refuses puts no other agent on the item, keeps its conversation, and says no agent took it",
              json.dumps({"status": status, "said": said, "agent_on": v["task"]["agent_on"],
                          "notes": notes(v)[-3:], "conversation": v["sessions"][0]["agent_session"]})[:900])
        h.ok("POST", "/api/budgets/per-item", {"limit": 10})
        h.ok("POST", f"/api/tasks/{b}/prompt", {"text": "heard"})
        v = h.wait(b, lambda v: idle(v) and len(v["turns"]) == 2)
        took = h.entries("task.agent", task=b)
        told = took[0]["detail"]["told"] if took else ""
        check(len(took) == 1 and took[0]["detail"]["agent"] == "helper" and v["task"]["agent_on"] == {"agent": "helper", "name": "Helper"}
              and told.startswith("Another agent worked on this item before you") and told.endswith("The item: Handed over")
              and says(v)[-1].startswith("heard: [Workroom] Another agent worked on this item before you")
              and v["sessions"][0]["agent_session"] not in ("", first_conversation)
              and sum("takes this turn" in n for n in notes(v)) == 1,
              "the next turn that starts is the step's agent's, in a new conversation, told what it takes over (and not the prompt again, which is its message): the refused one did not use that up",
              json.dumps({"took": [e["detail"] for e in took], "says": says(v)[-2:], "agent_on": v["task"]["agent_on"], "notes": notes(v)[-3:]})[:900])

        # What the person chooses now is the item's: the step's agent does not take it along when the item leaves it.
        v = h.ok("POST", f"/api/tasks/{b}/config", {"model": "opus"})
        words = notes(v)[-1]
        h.move(b, "first")
        h.wait(b, rested)
        h.ok("POST", f"/api/tasks/{b}/prompt", {"text": "heard"})
        v = h.wait(b, lambda v: idle(v) and len(v["turns"]) >= 3)
        check(words == "You set the model to Opus. It is for the item's own agent, from its next turn. Helper keeps the model and thinking level of its own page."
              and v["task"]["agent_on"] is None and v["task"]["model"] == "opus",
              "a model chosen while a step's agent is on the item is the item's own agent's when that one takes over again",
              json.dumps({"words": words, "agent_on": v["task"]["agent_on"], "model": v["task"]["model"]}))

        # A freer mode is for the item's own agent alone, also where the step's agent names none; a stricter one holds for both.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("plainly", "work",
            step_yaml("work", "Work", "active", agent="plain"),
            step_yaml("own", "Own", "active"))})
        c = h.new_task(project, "heard", title="Modes", workflow="plainly", mode="ask", start=True)
        h.wait(c, idle)
        modes = []
        for mode in ("accept-edits", "plan"):
            h.ok("POST", f"/api/tasks/{c}/config", {"mode": mode})
            n = len(h.task(c)["turns"])
            h.ok("POST", f"/api/tasks/{c}/prompt", {"text": "heard"})
            v = h.wait(c, lambda v: idle(v) and len(v["turns"]) > n)
            modes.append((v["task"]["mode"], v["workflow"]["reply_to"]["mode"]))
            if mode == "accept-edits":
                h.move(c, "own")
                h.wait(c, rested)
                h.ok("POST", f"/api/tasks/{c}/prompt", {"text": "heard"})
                v = h.wait(c, lambda v: idle(v) and len(v["turns"]) > n + 1)
                modes.append((v["task"]["mode"], v["task"]["agent_on"]))
                h.move(c, "work")
                h.wait(c, rested)
        # Chosen before any step put an agent on the item: neither is that the step's agent's.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("own-first", "own",
            step_yaml("own", "Own", "active"),
            step_yaml("work", "Work", "active", agent="plain"))})
        d = h.new_task(project, "heard", title="Chosen first", workflow="own-first", mode="ask", start=True)
        h.wait(d, lambda v: idle(v) and len(v["turns"]) == 1)
        h.move(d, "work")
        h.wait(d, rested)
        h.ok("POST", f"/api/tasks/{d}/config", {"mode": "accept-edits"})
        h.ok("POST", f"/api/tasks/{d}/prompt", {"text": "heard"})
        v = h.wait(d, lambda v: idle(v) and len(v["turns"]) == 2)
        check(v["task"]["agent_on"] is not None and v["task"]["mode"] == "ask", "a freer mode chosen before a step's agent ever worked on the item is not that agent's either",
              json.dumps([v["task"]["agent_on"], v["task"]["mode"]]))
        check(modes == [("ask", "ask"), ("accept-edits", None), ("plan", "plan")],
              "a freer mode chosen for the item is its own agent's alone, and a stricter one the step's agent's too", json.dumps(modes))
    except Exception as e:
        check(False, f"the agent_switch part ran to its end ({type(e).__name__}: {e})")
