"""The flow check's `every_agents_tool` part, in Workrooms of its own: `flow.py WORKROOM --only every_agents_tool` runs
it alone. What the parts share is in flowlib.py."""
import json, pathlib, shutil, sqlite3, time
from flow_model_chat import ChatServer
from flow_same_tools import every_kind
from flowlib import answer_all, check, idle, ModelServer, new_repo, record_of, says, step_yaml, workflow_yaml
from servicelib import Service, Services

FAKE_MCP = pathlib.Path(__file__).resolve().parent / "fake_mcp.py"


def accept(h):
    """Read "Before you start" again and accept it: what it said."""
    c = h.ok("GET", "/api/consent")
    h.ok("POST", "/api/consent", {"hash": c["hash"]})
    return c


def servers(h, kind, chat, view, turn=-1):
    """The person's tools the agent of a task was given in its last turn, by their ids."""
    if kind == "mo":
        offered = [x["function"]["name"] for x in chat.asked[-1]["body"].get("tools", [])]
        return sorted({n.split("__")[1] for n in offered if n.startswith("mcp__")} - {"workroom"})
    if kind == "pq":
        listed = json.loads((h.home / "pi" / f"s{view['sessions'][-1]['id']}" / "servers.json").read_text())
        return sorted({s["name"] for s in listed} - {"workroom"})
    line = [x for x in "\n".join(says(view)).splitlines() if x.startswith("mcp servers: ")][turn]
    return sorted({s.split(" (")[0] for s in line.removeprefix("mcp servers: ").split(", ")} - {"workroom", "none"})


# fits: crates/workroom/src/engine/mcp.rs crates/workroom/src/engine/task_agent.rs crates/workroom/src/engine/services/* crates/workroom/src/tools_bridge.rs crates/agent/src/pi_tools.mjs crates/chat-agent/src/servers.rs crates/workroom/src/consent/*
# seconds: 20
def every_agents_tool(base, others):
    """A tool the person gave every agent reaches a task with no named agent, for each kind of agent, and a quick chat;
    one given to nobody reaches none, nor does any tool for every agent a step that only reads the work. "Before you
    start" says who may use each, and asks again when more agents may. Who may use a tool is set from the tool too, and
    taking it back reaches the next turn of a task."""
    if not shutil.which("openssl"):
        return check(False, "this part needs the openssl program, to make a certificate for the stand-in service")
    server, chat, far = ModelServer(), ChatServer(), Service("far.example")
    web = Services(base / "every-web", far)
    try:
        program = base / "every-programs" / "fake_mcp.py"
        program.parent.mkdir(); shutil.copy(FAKE_MCP, program); program.chmod(0o755)

        def tools(w):
            shared = w.ok("POST", "/api/mcp", {"name": "Shared echo", "command": str(program), "users": {"every": True}})
            mine = w.ok("POST", "/api/mcp", {"id": "nobodys", "command": str(program)})
            check(shared["tool"]["id"] == "shared-echo" and shared["consent_needed"] is True and "No agent may use it yet" in mine["said"],
                  "a tool gets its id from its name, and one added with no word on who may use it is for nobody", str(shared) + str(mine))

        projects = []
        runs = every_kind(base, others, "every", web.env, server, chat, first=tools)
        for n, (name, h, kind) in enumerate(runs):
            c = accept(h)
            text = json.dumps(c["text"]).replace('\\"', '"')
            project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-every-{n}"))})["id"]
            projects.append(project)
            if n == 0:
                check(c["accepted"] is False and 'Tool (MCP server) shared-echo ("Shared echo"), for every agent' in text
                      and "Tool (MCP server) nobodys, for no agent yet" in text and "for every agent, in any task and any quick chat" in text,
                      "\"Before you start\" says which tool every agent may use, and which none", str(c["changed"]) + text[-1500:])
                claude, project_c = h, project
            t = h.new_task(project, "mcp", title=f"No named agent, {kind}", kind=kind, start=True)
            v = answer_all(h, t)
            got = servers(h, kind, chat, v)
            check(got == ["shared-echo"] and v["task"]["agent_tools"] == "", f"{name}: a task with no named agent is given the tool for every agent, and not the one for nobody", str(got) + str(says(v))[-300:])

        # A call of it asks first, and runs; a quick chat has it as well.
        h = claude
        t = h.new_task(project_c, "mcp\nmcpcall shared-echo echo hi", title="Calls it", start=True)
        first = h.wait(t, lambda v: v["permissions"])["permissions"][0]
        said = says(answer_all(h, t))
        check(first["tool"] == "mcp__shared-echo__echo" and "tool said: echo: hi" in said, "each call of it asks first", str(first) + str(said))
        chatted = h.ok("POST", "/api/chats", {"prompt": "mcp", "kind": "claude"})["id"]
        check(servers(h, "claude", chat, h.wait(chatted, lambda v: idle(v) and v["turns"])) == ["shared-echo"], "a quick chat is given it too")

        # A step that only reads the work is not given it.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looks", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", access="read", on={"enter": ["start_agent"]}, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
        reads = h.new_task(project_c, "mcp", title="Reads", workflow="looks")
        h.ok("POST", f"/api/tasks/{reads}/move", {"step": "look"})
        v = h.wait(reads, lambda v: v["turns"] and idle(v))
        check(servers(h, "claude", chat, v) == [] and record_of(h, reads, "session.sandbox")[0]["mcp"] == [], "a step that only reads the work is not given it", str(says(v)))

        # Taken back: nothing to accept, and the next turn of a task that had it has it no more.
        r = h.ok("POST", "/api/mcp/shared-echo/users", {"agents": []})
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "mcp"})
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(r["consent_needed"] is False and servers(h, "claude", chat, v) == [], "taken back from every agent, it asks nothing and the task's next turn has it no more", str(r) + str(says(v)))
        noted = lambda w: {k: v for k, v in w.entries("settings.mcp.users")[-1]["detail"].items() if k in ("id", "every", "grants_dropped")}
        check(noted(h) == {"id": "shared-echo", "every": False, "grants_dropped": 0}, "and the record says so", str(noted(h)))

        # Picked for one agent from the tool: the agent's own file says it, as its page would have written.
        for name in ("Ada", "Bo"):
            h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude", "instructions": f"You are {name}."})
        accept(h)  # as it reads now: the tool is for nobody
        users = lambda *ids: h.ok("POST", "/api/mcp/shared-echo/users", {"agents": [{"org": "default", "id": i} for i in ids]})
        r = users("ada")
        status, why = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "mcp"})
        c = accept(h)
        shown = {x["id"]: x for x in h.ok("GET", "/api/mcp")["tools"]}["shared-echo"]
        files = {a["id"]: a for a in h.ok("GET", "/api/orgs/default/agents")["agents"]}
        check(r["consent_needed"] is True and status == 409 and c["changed"] == ["who may use a tool you added"] and "for Ada" in json.dumps(c["text"])
              and files["ada"]["tools"] == ["shared-echo"] and files["ada"]["instructions"] == "You are Ada." and files["bo"]["tools"] == []
              and [a["id"] for a in shown["agents"]] == ["ada"] and shown["every"] is False and shown["name"] == "Shared echo"
              and [e["detail"]["id"] for e in h.entries("named_agent.change")] == ["ada"],
              "picked for one agent on the tool, it is in that agent's file, and no agent starts before that is accepted", str([r, status, c["changed"], files, shown]))
        ta = h.new_task(project_c, "mcp", title="Ada's", agent="ada", start=True)
        tb = h.new_task(project_c, "mcp", title="Bo's", agent="bo", start=True)
        got = [servers(h, "claude", chat, h.wait(x, lambda v: idle(v) and v["turns"])) for x in (ta, tb)]
        check(got == [["shared-echo"], []], "that agent's task is given it, and another agent's is not", str(got))
        # What the person allowed always for the tool goes when it is taken away, on the Tools page or on the agent's
        # own, and the record says how many: given again, which was accepted once and asks nothing, it asks first.
        def allowed_always():
            time.sleep(1.1)  # a request asked in the very second of a tool's change counts as asked before it
            h.ok("POST", f"/api/tasks/{ta}/prompt", {"text": "mcp\nmcpcall shared-echo echo hi"})
            asked = h.wait(ta, lambda v: v["permissions"])["permissions"][0]
            h.ok("POST", f"/api/permissions/{asked['id']}/answer", {"decision": "allow_always", "scope": "project"})
            h.wait(ta, idle)
            return asked["tool"] == "mcp__shared-echo__echo"
        ada = lambda tools: h.ok("POST", "/api/orgs/default/agents/ada", {**files["ada"], "tools": tools})
        for where, take in (("the Tools page", lambda: users()), ("the agent's own page", lambda: ada([]))):
            asked = allowed_always()
            take()
            took = h.entries("named_agent.change")[-1]["detail"]
            again = users("ada")
            check(asked and took["tools"] == [] and took["grants_dropped"] >= 1 and again["consent_needed"] is False,
                  f"taken from an agent on {where}, its \"always allow\" answers go too", str(took) + str(again))
        check(allowed_always(), "and given to the same agent again, the tool asks before its next call")
        r = users("bo")
        accept(h)
        h.ok("POST", f"/api/tasks/{ta}/prompt", {"text": "mcp"})
        v = h.wait(ta, lambda v: idle(v) and len(v["turns"]) == 5)
        check(r["consent_needed"] is True and servers(h, "claude", chat, v) == [] and v["task"]["agent_tools"] == "shared-echo",
              "moved to another agent, it asks again, and the first one's task has it no more", str(r) + str(says(v)))
        for bad in ({}, {"agents": [{"org": "default", "id": "nobody-here"}]}, {"every": "yes"}):
            status, why = h.call("POST", "/api/mcp/shared-echo/users", bad)
            check(status == 400, f"who may use it is said in full, or nothing changes: {bad}", str(why))
        check([a["id"] for a in h.ok("GET", "/api/mcp")["tools"][0]["agents"]] == ["bo"], "and nothing has changed")

        # Taken out of the settings while a turn runs: the turn's calls of it are refused, also with other tools allowed.
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "value": "allow"})
        h.ok("POST", "/api/mcp/nobodys/users", {"every": True})
        accept(h)
        t = h.new_task(project_c, "bash true\nmcpcall nobodys echo hi", title="Gone mid-turn", start=True)
        first = h.wait(t, lambda v: v["permissions"])["permissions"][0]
        h.ok("POST", "/api/mcp/nobodys/remove")
        h.ok("POST", f"/api/permissions/{first['id']}/answer", {"decision": "allow"})
        v = h.wait(t, idle)
        check(first["tool"] == "Bash" and not any("tool said: echo: hi" in x for x in says(v)), "a tool for every agent that is taken out mid-turn is not called any more", str(says(v)))
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "unset": True})

        # An ACP agent's "always allow" names no tool: given before every agent had this one, it does not cover it.
        name, h, _ = runs[-1]
        db = sqlite3.connect(h.home / "workroom.db")
        tasks = [r[0] for r in db.execute("SELECT id FROM tasks")]
        def allowed():
            db.execute("INSERT INTO rules (task_id, tool, prefix, created_ts) VALUES (?, 'acp:other', '', 0), (?, 'Bash', 'ls', 0)", (tasks[0], tasks[0]))
            db.execute("INSERT INTO project_rules (project_id, tool, prefix, created_ts) VALUES (?, 'acp:other', '', 0)", (project,))
            db.commit()
        left = lambda: sorted(r[0] for r in db.execute("SELECT tool FROM rules UNION SELECT tool FROM project_rules"))
        allowed()
        h.ok("POST", "/api/mcp/nobodys/users", {"every": True})
        entry = noted(h)
        check(left() == ["Bash"] and entry == {"id": "nobodys", "every": True, "grants_dropped": 2}, "a tool given to every agent takes out what ACP agents were allowed always", str(left()) + str(entry))
        h.ok("POST", "/api/mcp/nobodys/users", {"agents": []})
        cfg = base / "every-none" / "config.toml"
        by_hand = cfg.read_text()
        accept(h); allowed()
        cfg.write_text(by_hand.replace("[mcp.nobodys]\n", '[mcp.nobodys]\nagents = "every"\n'))
        needed = h.ok("GET", "/api/state")["consent_needed"]
        check(left() == ["Bash"] and needed is True, "given to every agent in a text editor, the same, and \"Before you start\" asks again", str(left()) + str(needed))
        cfg.write_text(by_hand); db.close()

        # A service on the internet given to every agent: each kind is told of its tools and calls one, by the same name
        # and with the same question, however its program takes tools. Workroom is what reaches the service.
        for (name, h, kind), project in zip(runs, projects):
            if "far" not in [x["id"] for x in h.ok("GET", "/api/mcp")["tools"]]:
                h.ok("POST", "/api/mcp", {"name": "Far", "url": far.url, "users": {"every": True}})
                accept(h)
            sent = len(far.calls())
            line = "tools: " + json.dumps([["mcp__far__find", {"text": kind}]]) if kind == "mo" else f"mcpcall far find {kind}"
            t = h.new_task(project, line, title=f"Far, {kind}", kind=kind, start=True)
            asked = h.wait(t, lambda v: v["permissions"])["permissions"][0]
            early = far.calls()[sent:]
            said = "\n".join(says(answer_all(h, t)))
            if kind == "mo":
                said = "\n".join(m["content"] for m in chat.asked[-1]["body"]["messages"] if m["role"] == "tool")
            check([asked["tool"], asked["input"], early] == ["mcp__far__find", {"text": kind}, []] and far.calls()[sent:] == [("find", {"text": kind})] and f"far.example find: {kind}" in said,
                  f"{name}: a service's tool is asked about once, by its name, called by Workroom, and answered", json.dumps([asked["tool"], asked["input"], early, said[-700:]]))
    finally:
        server.close(); chat.close(); web.close()
