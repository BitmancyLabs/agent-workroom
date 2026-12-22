"""The flow check's `same_tools` part, in Workrooms of its own: `flow.py WORKROOM --only same_tools` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil, time
from flow_hermes_flow import stand_in_hermes
from flow_model_chat import ChatServer
from flow_pi_flow import stand_in_pi
from flowlib import check, FAKE_ACP, idle, ModelServer, new_repo, says, Workroom

FAKE_MCP = pathlib.Path(__file__).resolve().parent / "fake_mcp.py"
QUESTION = {"question": "Tea or coffee?", "options": ["Tea", "Coffee"]}


def same_tools(base, others):
    """Every kind of agent is given the same tools of Workroom's, however its program takes tools: Claude Code and an
    ACP agent that takes remote tools over HTTP; an ACP agent that takes none, Hermes Agent and Model only as a program
    in the sandbox; Pi through an extension of its launcher's. Each can ask the person, and a tool the person added
    reaches each."""
    server, chat = ModelServer(), ChatServer()
    try:
        me = base / "same-home"
        launcher, path = stand_in_pi(me)
        hermes = stand_in_hermes(me)
        tool = base / "same-programs" / "fake_mcp.py"
        tool.parent.mkdir(); shutil.copy(FAKE_MCP, tool); tool.chmod(0o755)
        env = {"HOME": str(me), "PATH": path + ":/usr/local/bin:/usr/bin:/bin"}

        def workroom(name, more):
            w = Workroom(base / f"h-same-{name}", {**env, "WORKROOM_CONFIG": str(base / f"same-{name}" / "config.toml"), **more}).start()
            others.append(w)
            w.ok("POST", "/api/mcp", {"id": "echo", "command": str(tool)})
            return w

        w = workroom("own", {})
        for one in ({"id": "hq", "kind": "hermes", "program": str(hermes), "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen"},
                    {"id": "pq", "kind": "pi", "program": str(launcher), "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen"},
                    {"id": "mo", "kind": "model", "base_url": f"http://127.0.0.1:{chat.port}", "model": "stand-in-chat", "context_tokens": 65536}):
            w.ok("POST", "/api/accounts", {**one, "label": one["id"]})
        w.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "claude,hq,pq,mo"})
        acp = {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP}
        runs = [("Claude Code", w, "claude"), ("Hermes Agent", w, "hq"), ("Pi", w, "pq"), ("Model only", w, "mo"),
                ("an ACP agent that takes remote tools", workroom("http", {**acp, "WORKROOM_AGENT_ARGS": "acp --mcp-http"}), "acp"),
                ("an ACP agent that takes none", workroom("none", {**acp, "WORKROOM_AGENT_ARGS": "acp"}), "acp")]
        given, added = {}, {}
        for name, h, kind in runs:
            h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
            project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-same-{len(given)}"))})["id"]
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true"})
            runs_on = {"kind": {"hq": "hermes", "pq": "pi", "mo": "model"}[kind], "account": kind} if len(kind) == 2 else {"kind": kind}
            agent = h.ok("POST", "/api/orgs/default/agents", {"name": f"With echo {kind}", **runs_on, "tools": ["echo"]})["agent"]["id"]
            if kind == "mo":
                line = "tools: " + json.dumps([["mcp__workroom__ask_user", QUESTION], ["mcp__echo__echo", {"text": "hi"}]])
            else:
                line = "wr list" + ("" if kind == "claude" else f"\nwr ask_user {json.dumps(QUESTION)}")
            t = h.new_task(project, line, title=name, agent=agent, start=True)
            asked, end = [], time.time() + 60
            while time.time() < end:
                v = h.task(t)
                for p in v["permissions"]:
                    asked.append(p["tool"])
                    said = {"decision": "allow"}
                    if p["tool"] == "AskUserQuestion":
                        said["answers"] = {QUESTION["question"]: "Tea"}
                    h.call("POST", f"/api/permissions/{p['id']}/answer", said)
                if idle(v) and v["turns"]:
                    break
                time.sleep(0.05)
            said = "\n".join(says(v))
            if kind == "mo":
                offered = [x["function"]["name"] for x in chat.asked[-1]["body"].get("tools", [])]
                given[name] = {n.removeprefix("mcp__workroom__") for n in offered if n.startswith("mcp__workroom__")}
                results = [m["content"] for m in chat.asked[-1]["body"]["messages"] if m["role"] == "tool"]
                said, added[name] = "\n".join(results), "echo: hi" in results and len(asked) == 2
            else:
                listed = next((x for x in said.splitlines() if "tools: " in x), "tools: ")
                given[name] = set(listed.split("tools: ")[1].split(", "))
                shown = h.home / "pi" / f"s{v['sessions'][0]['id']}" / "servers.json"
                # The stand-ins say which servers they were given: Pi's is told in its extension's list.
                t2 = h.new_task(project, "mcp", title="Added", agent=agent, start=True)
                servers = "\n".join(says(h.wait(t2, lambda v: idle(v) and v["turns"])))
                added[name] = "echo (stdio" in servers or (kind == "pq" and '"name":"echo"' in shown.read_text())
            if kind != "claude":
                # Model only is asked for its question and another tool in one step, and asks the question last.
                check("The person answered: Tea" in said and asked[-1:] == ["AskUserQuestion"], f"{name} asks the person, and has the answer",
                      said[-600:] + str(asked))
        # Claude Code has a question tool of its own, so it is not given Workroom's.
        want = given["Claude Code"] | {"ask_user"}
        check({"send_message", "propose_task", "ask_for_folder", "memory_write", "run_check"} <= want
              and all(tools == want for name, tools in given.items() if name != "Claude Code"),
              "every kind of agent is given the same tools of Workroom's", json.dumps({n: sorted(want ^ t) for n, t in given.items()}))
        check(all(added.values()), "a tool the person added reaches every kind of agent", str(added))
    finally:
        server.close(); chat.close()
