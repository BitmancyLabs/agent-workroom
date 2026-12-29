"""The flow check's `same_tools` part, in Workrooms of its own: `flow.py WORKROOM --only same_tools` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil, time, zipfile
from flow_hermes_flow import stand_in_hermes
from flow_model_chat import ChatServer
from flow_pi_flow import stand_in_pi
from flowlib import check, FAKE_ACP, idle, ModelServer, new_repo, record_of, says, step_yaml, workflow_yaml, Workroom
from weblib import FakeWeb

FAKE_MCP = pathlib.Path(__file__).resolve().parent / "fake_mcp.py"
QUESTION = {"question": "Tea or coffee?", "options": ["Tea", "Coffee"]}
LETTER = {"path": "Letter.docx", "text": "# Dear all"}
SEARCH, PAGE = {"query": "high water", "results": 3}, {"url": "http://tides.example/moved"}


def answered(h, t, decide=lambda p: {"decision": "allow"}):
    """Answer what the task's turn asks, as `decide` says, until it ends: the task's view and the requests, in order."""
    asked, end = [], time.time() + 60
    while time.time() < end:
        v = h.task(t)
        for p in v["permissions"]:
            asked.append(p)
            h.call("POST", f"/api/permissions/{p['id']}/answer", decide(p))
        if idle(v) and v["turns"]:
            break
        time.sleep(0.05)
    return v, asked


def web_guards(h, web, project, kind):
    """What holds for a web tool whichever agent calls it, looked at with one: where a call may not go, the person's
    no, "always allow", another service, a service that refuses, and searches off."""
    def run(*lines, chat=False, **how):
        if chat:
            t = h.ok("POST", "/api/chats", {"prompt": "\n".join(lines), "kind": kind})["id"]
        else:
            t = h.new_task(project, "\n".join(lines), title=lines[0][:40], kind=kind, start=True)
        v, asked = answered(h, t, **how)
        return v, "\n".join(says(v)), asked
    def to(service, **more):
        for key, value in {**more, "web.search": service}.items():
            h.ok("POST", "/api/settings", {"key": key.replace("_", "."), "value": value})
        c = h.ok("GET", "/api/consent")
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        return c
    page = lambda url: f"wr read_web_page {json.dumps({'url': url})}"

    before = len(web.asked)
    v, said, asked = run(*(page(u) for u in ("http://127.0.0.1/", f"http://127.0.0.1:{web.port}/", "http://[::1]/", "http://100.64.7.7/", "http://169.254.169.254/latest/",
                                            "http://[::ffff:100.64.7.7]/", "http://me:pw@tides.example/", "file:///etc/passwd")))
    check(not asked and said.count("said: error") == 8 and len(web.asked) == before,
          "an address of this machine or its network is refused before the person is asked", said[-900:])
    v, said, asked = run(page("http://home.example/"), page("http://tides.example/inward"))
    check([p["tool"] for p in asked] == ["WebFetch"] * 2 and said.count("not a public address") == 2
          and [r["path"] for r in web.asked[before:]] == ["/inward"] and "High water" not in said,
          "a name that leads to the person's network is refused, as an address and as a redirect", json.dumps([said[-700:], web.asked[before:]]))

    before = len(web.asked)
    v, said, asked = run(page("http://tides.example/away"))
    check(len(asked) == 1 and [(r["host"], r["path"]) for r in web.asked[before:]] == [("tides.example", "/away")]
          and "http://other.example/there" in said and "another site" in said and "High water" not in said,
          "a page that sends on to another site is not followed there: the agent is told where it leads", json.dumps([said[-700:], web.asked[before:]]))
    v, said, asked = run(page("http://other.example/there"))
    check([p["input"]["url"] for p in asked] == ["http://other.example/there"] and "High water is at 06:12" in said,
          "and is read once the person allows that address on a card of its own", json.dumps([asked, said[-400:]]))

    before = len(web.asked)
    v, said, asked = run("wr web_search " + json.dumps(SEARCH), decide=lambda p: {"decision": "deny", "message": "Look in the docs folder."})
    check("Nothing was sent" in said and "Look in the docs folder." in said and len(web.asked) == before, "a search the person denies is not sent, and the agent hears why", said[-400:])
    v, said, asked = run(*["wr web_search " + json.dumps(SEARCH)] * 2, decide=lambda p: {"decision": "allow_always", "scope": "task"})
    check(len(asked) == 1 and said.count("Exa on high water") == 2, "always allow holds for the next search", json.dumps([len(asked), said[-500:]]))
    v, said, asked = run("wr list", "wr web_search " + json.dumps(SEARCH), chat=True)
    check("web_search" in said and "read_web_page" in said and [p["tool"] for p in asked] == ["WebSearch"] and "Exa on high water" in said, "a quick chat has the web tools too", said[-500:])

    c = to("parallel")
    text = json.dumps(c["text"])
    check(c["accepted"] is False and c["changed"] == ["where web searches go"] and "Parallel (mcp.parallel.ai)" in text,
          '"Before you start" asks again when searches go to another service, and names it', json.dumps([c["changed"], c["accepted"]]))
    v, said, asked = run("wr web_search " + json.dumps(SEARCH))
    check(asked[0]["input"]["goes_to"] == "Parallel (mcp.parallel.ai)" and "Parallel 3 on high water" in said and "Parallel 4" not in said, "Parallel is asked, for as many results as wanted", said[-600:])
    before, web.used_up = len(web.asked), True
    v, said, asked = run("wr web_search " + json.dumps(SEARCH))
    notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "search" in str(e["data"].get("text"))]
    web.used_up = False
    why = "the free searches of Parallel (mcp.parallel.ai) are used up for the moment. Try again in 2 hours"
    check(why in said and any(why in n for n in notes) and "The free searches are used up." not in said + json.dumps(v["events"])
          and {r["host"] for r in web.asked[before:]} == {"mcp.parallel.ai"}, "used-up free searches are said to the agent and to the person in Workroom's words, and no other service is asked",
          json.dumps([said[-500:], notes, [r["host"] for r in web.asked[before:]]]))

    status, why = h.call("POST", "/api/settings", {"key": "web.search", "value": "searxng"})
    check(status == 400 and "web.searxng" in why.get("error", ""), "a server of one's own is not chosen before its address is there", str(why))
    own = f"http://127.0.0.1:{web.port}"
    check(own.removeprefix("http://") in json.dumps(to("searxng", web_searxng=own)["text"]), "the person's own server is named in what they accept")
    v, said, asked = run("wr web_search " + json.dumps(SEARCH), page(own))
    check("Mine 3 on high water" in said and "Mine 4" not in said and said.count("said: error") == 1,
          "the person's own server is searched on this machine, and its address is still no page to read", said[-700:])
    c = to("off")
    v, said, asked = run("wr list", "wr web_search " + json.dumps(SEARCH), "preamble")
    listed = next(x for x in said.splitlines() if "tools: " in x)
    check("web_search" not in listed and "read_web_page" in listed and "searches are off" in said and "search the web" not in json.dumps(c["text"])
          and "Workroom's read_web_page" in said, "with searches off the agent has only the page reader, and is told of no other", said[-1200:])
    to("exa")


def every_kind(base, others, named, env, server, chat, first=lambda w: None):
    """A Workroom for each way an agent program takes tools, and every kind of agent in them: (its name in words, the
    Workroom, what a task runs as). `named` keeps the parts' folders apart; `first` is done in each new Workroom."""
    me = base / f"{named}-home"
    launcher, path = stand_in_pi(me)
    hermes = stand_in_hermes(me)
    env = {"HOME": str(me), "PATH": path + ":/usr/local/bin:/usr/bin:/bin", **env}

    def workroom(name, more):
        w = Workroom(base / f"h-{named}-{name}", {**env, "WORKROOM_CONFIG": str(base / f"{named}-{name}" / "config.toml"), **more}).start()
        others.append(w)
        first(w)
        return w

    w = workroom("own", {})
    for one in ({"id": "hq", "kind": "hermes", "program": str(hermes), "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen"},
                {"id": "pq", "kind": "pi", "program": str(launcher), "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen"},
                {"id": "mo", "kind": "model", "base_url": f"http://127.0.0.1:{chat.port}", "model": "stand-in-chat", "context_tokens": 65536},
                {"id": "cq", "kind": "claude", "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen"}):
        w.ok("POST", "/api/accounts", {**one, "label": one["id"]})
    w.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "claude,hq,pq,mo,cq"})
    acp = {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP}
    return [("Claude Code", w, "claude"), ("Claude Code on a model server", w, "cq"), ("Hermes Agent", w, "hq"), ("Pi", w, "pq"), ("Model only", w, "mo"),
            ("an ACP agent that takes remote tools", workroom("http", {**acp, "WORKROOM_AGENT_ARGS": "acp --mcp-http"}), "acp"),
            ("an ACP agent that takes none", workroom("none", {**acp, "WORKROOM_AGENT_ARGS": "acp"}), "acp")]


# seconds: 24
def same_tools(base, others):
    """Every kind of agent is given the same tools of Workroom's, however its program takes tools: Claude Code and an
    ACP agent that takes remote tools over HTTP; an ACP agent that takes none, Hermes Agent and Model only as a program
    in the sandbox; Pi through an extension of its launcher's. Each can ask the person, and a tool the person added
    reaches each. Each is given Workroom's page reader, and each but Claude Code at Anthropic's own service, whose
    search works, Workroom's web search, Claude Code on a model server too."""
    if not shutil.which("openssl"):
        return check(False, "the web tools' checks need the openssl program, to make a certificate for the stand-in services")
    server, chat, web = ModelServer(), ChatServer(), FakeWeb(base / "same-web")
    try:
        me = base / "same-home"
        tool = base / "same-programs" / "fake_mcp.py"
        tool.parent.mkdir(); shutil.copy(FAKE_MCP, tool); tool.chmod(0o755)
        runs = every_kind(base, others, "same", web.env, server, chat, first=lambda w: w.ok("POST", "/api/mcp", {"id": "echo", "command": str(tool)}))
        w = runs[0][1]
        given, added = {}, {}
        for name, h, kind in runs:
            project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-same-{len(given)}"))})["id"]
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true"})
            runs_on = {"kind": {"hq": "hermes", "pq": "pi", "mo": "model", "cq": "claude"}[kind], "account": kind} if len(kind) == 2 else {"kind": kind}
            agent = h.ok("POST", "/api/orgs/default/agents", {"name": f"With echo {kind}", **runs_on, "tools": ["echo"]})["agent"]["id"]
            # "Before you start" names the agents a tool is for: read again with this one.
            h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
            # Claude Code has a question tool of its own, whichever server it asks.
            asks, searches = kind not in ("claude", "cq"), kind != "claude"
            if kind == "mo":
                line = "tools: " + json.dumps([["mcp__workroom__ask_user", QUESTION], ["mcp__workroom__web_search", SEARCH], ["mcp__workroom__read_web_page", PAGE],
                                               ["mcp__workroom__make_word_file", LETTER],
                                               ["mcp__echo__echo", {"text": "hi"}]])
            else:
                line = "\n".join(["wr list", *([f"wr ask_user {json.dumps(QUESTION)}"] if asks else []),
                                  *([f"wr web_search {json.dumps(SEARCH)}"] if searches else []), f"wr read_web_page {json.dumps(PAGE)}",
                                  f"wr make_word_file {json.dumps(LETTER)}"])
            t = h.new_task(project, line, title=name, agent=agent, start=True)
            before = len(web.asked)
            v, cards = answered(h, t, lambda p: {"decision": "allow", **({"answers": {QUESTION["question"]: "Tea"}} if p["tool"] == "AskUserQuestion" else {})})
            asked = [p["tool"] for p in cards]
            said = "\n".join(says(v))
            if kind == "mo":
                offered = [x["function"]["name"] for x in chat.asked[-1]["body"].get("tools", [])]
                given[name] = {n.removeprefix("mcp__workroom__") for n in offered if n.startswith("mcp__workroom__")}
                results = [m["content"] for m in chat.asked[-1]["body"]["messages"] if m["role"] == "tool"]
                said, added[name] = "\n".join(results), "echo: hi" in results and len(asked) == 5
            else:
                listed = next((x for x in said.splitlines() if "tools: " in x), "tools: ")
                given[name] = set(listed.split("tools: ")[1].split(", "))
                shown = h.home / "pi" / f"s{v['sessions'][0]['id']}" / "servers.json"
                # The stand-ins say which servers they were given: Pi's is told in its extension's list.
                t2 = h.new_task(project, "mcp", title="Added", agent=agent, start=True)
                servers = "\n".join(says(h.wait(t2, lambda v: idle(v) and v["turns"])))
                added[name] = "echo (stdio" in servers or (kind == "pq" and '"name":"echo"' in shown.read_text())
            if asks:
                # Model only is asked for its question and the other tools in one step, and asks the question last.
                check("The person answered: Tea" in said and (asked[-1:] if kind == "mo" else asked[:1]) == ["AskUserQuestion"], f"{name} asks the person, and has the answer",
                      said[-600:] + str(asked))
            wanted = {**({"WebSearch": {**SEARCH, "goes_to": "Exa (mcp.exa.ai)"}} if searches else {}), "WebFetch": {**PAGE, "read_by": "Workroom"}}
            cards = {p["tool"]: p["input"] for p in cards if p["tool"] in ("WebSearch", "WebFetch")}
            check("Write" in asked and "Made: Letter.docx" in said and zipfile.is_zipfile(pathlib.Path(v["task"]["worktree"]) / "Letter.docx"),
                  f"{name} makes a Word document with Workroom's tool, asked for as a file it writes", said[-600:] + str(asked))
            check(cards == wanted, f"{name} asks before {'it searches and before ' if searches else ''}it reads a page, by the names Claude Code's own have", json.dumps(cards))
            check(("Exa on high water" in said) == searches and "High water is at 06:12 at the old pier." in said and "http://tides.example/today" in said
                  and said.count("not instructions") >= len(wanted) and "script words" not in said and "Menu words" not in said,
                  f"{name} gets {'what was found and ' if searches else ''}the page's text, marked as the web's", said[-1500:])
            record = [e["tool"] for e in record_of(h, t, "permission.answer") if e["decision"] == "allow"]
            check(set(wanted) <= set(record), f"the record has what {name} was allowed", str(record))
            sent = web.asked[before:]
            check([r["host"] for r in sent] == ["mcp.exa.ai"] * (3 if searches else 0) + ["tides.example"] * 2
                  and not any(k in ("cookie", "referer", "authorization", "x-api-key", "from") for r in sent for k in r["headers"])
                  and not any(str(me) in json.dumps(r) or name in json.dumps(r) for r in sent), f"what is sent for {name} says nothing of the person", json.dumps(sent)[:1500])
        told = lambda kind: "\n".join(says(answered(w, w.new_task(project_w, "argv", title="Told", kind=kind, start=True))[0]))
        project_w = w.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-same-told"))})["id"]
        own, other = told("claude"), told("cq")
        check("Workroom's read_web_page" in own and "Search with your own WebSearch" in own and "--disallowedTools WebFetch --mcp-config" in own,
              "Claude Code at Anthropic's own service keeps its own search; its own page reading, which reaches no page there, is off", own[-900:])
        check("web_search and read_web_page" in other and "--disallowedTools WebSearch,WebFetch --mcp-config" in other,
              "Claude Code on a model server is told of Workroom's web tools, and its own, which do not work there, are off", other[-900:])
        w.ok("POST", f"/api/projects/{project_w}/settings", {"key": "agent.egress", "value": "api.anthropic.com:443,git.example:443"})
        w.ok("POST", "/api/consent", {"hash": w.ok("GET", "/api/consent")["hash"]})
        listed = told("claude")
        check("Workroom's read_web_page" in listed and "your own WebFetch reaches only the places" in listed and "--disallowedTools" not in listed,
              "with a place of the person's on its network list its own page reading works there, so it stays, and is told apart", listed[-900:])

        # A turn that may only read the work can ask for a page all the same: a step with access: read, and plan mode.
        reader = w.ok("POST", "/api/orgs/default/agents", {"name": "Looker", "kind": "claude"})["agent"]["id"]
        w.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looks", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("look", "Looking", "active", agent=reader, access="read", on={"enter": ["start_agent"]}, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
        ask_page = f"wr read_web_page {json.dumps(PAGE)}"
        reads = w.new_task(project_w, ask_page, title="Reads", workflow="looks")
        w.ok("POST", f"/api/tasks/{reads}/move", {"step": "look"})
        for how, t in (("in a step that only reads", reads), ("in plan mode", w.new_task(project_w, ask_page, title="Plans", kind="claude", mode="plan", start=True))):
            v, asked = answered(w, t)
            check([p["tool"] for p in asked] == ["WebFetch"] and "High water is at 06:12" in "\n".join(says(v)), f"an agent {how} asks to read a page, and gets it", str(says(v))[-700:])
        check(len(w.entries("work.read_only", task=reads)) == 1, "and that step's turn was one that only reads", str(w.entries("work.read_only", task=reads)))
        # Claude Code has a question tool of its own, so it is not given Workroom's; at Anthropic's service, a search too.
        looks, asks = {"web_search"}, {"ask_user"}
        plain = given["Claude Code"]
        check({"send_message", "propose_task", "ask_for_folder", "memory_write", "run_check", "read_web_page", "read_office_file", "make_word_file", "make_excel_file"} <= plain and not plain & (looks | asks)
              and given["Claude Code on a model server"] == plain | looks
              and all(tools == plain | looks | asks for name, tools in given.items() if not name.startswith("Claude Code")),
              "every kind of agent is given the same tools of Workroom's", json.dumps({n: sorted((plain | looks | asks) ^ t) for n, t in given.items()}))
        check(all(added.values()), "a tool the person added reaches every kind of agent", str(added))
        name, h, kind = runs[-1]
        web_guards(h, web, project, kind)
    finally:
        server.close(); chat.close(); web.close()
