"""The flow check's `pi_thinking` part, in a Workroom of its own: `flow.py WORKROOM --only pi_thinking` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/pi_thinking.rs crates/workroom/src/engine/model_server/thinking.rs crates/agent/src/pi/thinking.rs
import json
from flow_pi_flow import stand_in_newer_pi, stand_in_pi
from flowlib import answer_all, check, ModelServer, new_repo, says, until, Workroom


def qwen(enabled, effort):
    """The words a Qwen 4 on vLLM puts into its prompt, and what it refuses."""
    if enabled is False:
        effort = "off"
    elif effort not in (None, "low", "high", "xhigh"):
        raise ValueError(f'unsupported Qwen4 reasoning_effort "{effort}"; expected xhigh, high, low, or off')
    return f"Reasoning effort is set to {effort or 'low'}."


def switch(enabled, effort):
    return "no thought" if enabled is False else "thinks"


def unnamed(enabled, effort):
    """One that does by itself what no level does."""
    return "no thought" if enabled is False else f"thinks {effort or 'as it likes'}"


# seconds: 6
def pi_thinking(base, others):
    """How much the model of a person's own server thinks, for Pi: what the server takes is offered and nothing else, a
    chosen level arrives at the server, a task where nobody chose gets what the server does by itself, and a level the
    server takes no more is left out and said."""
    server, plain = ModelServer(), ModelServer()
    server.template, plain.template, plain.levels = qwen, unnamed, ["low", "high"]
    try:
        me = base / "think-home"
        launcher, path = stand_in_pi(me)
        stand_in_newer_pi(me)
        adapter = me / "npm" / "lib" / "node_modules" / "pi-acp"
        (adapter / "package.json").write_text('{"name": "pi-acp", "version": "0.0.36"}')
        home, repo = base / "h-think", new_repo(base / "repo-think")
        h = Workroom(home, {"WORKROOM_CONFIG": str(base / "think-settings" / "config.toml"), "HOME": str(me),
                            "PATH": path + ":/usr/local/bin:/usr/bin:/bin"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        def account(id, at, **more):
            h.ok("POST", "/api/accounts", {"id": id, "kind": "pi", "label": id, "base_url": f"http://127.0.0.1:{at.port}", "model": "stand-in-qwen", **more})

        account("pt", server); account("pl", plain); account("po", server, program=str(launcher))
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "pt,pl,po"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        # The menu is there before a task has run.
        offered = lambda id: h.ok("GET", "/api/state")["agent_reports"].get(id) or {}
        names = lambda report: [e["name"] for e in report.get("efforts") or []]
        until(lambda: names(offered("pt")) and names(offered("pl")), "the levels each server takes")
        check(names(offered("pt")) == ["Off", "Low", "High", "Extra high"] and names(offered("pl")) == ["Off", "Low", "High"],
              "the levels the server takes are offered before the first turn, and no other", json.dumps([offered("pt"), offered("pl")])[:900])
        wrote = [s for at in (server, plain) for s in at.served if s.startswith("POST") and s.split()[1].split("?")[0] not in ("/tokenize", "/apply-template")]
        check(not wrote and not server.chats and not plain.chats, "no server had to write an answer to say them", str(wrote))

        def turn(t, text="piask", **config):
            if config:
                h.ok("POST", f"/api/tasks/{t}/config", config)
            h.ok("POST", f"/api/tasks/{t}/prompt", {"text": text})
            return answer_all(h, t)
        report = lambda v: json.loads(v["task"]["agent_report"])
        files = lambda v: [json.loads((home / "login" / f"s{v['sessions'][0]['id']}" / ".pi" / "agent" / f"{f}.json").read_text()) for f in ("models", "settings")]
        kwargs = lambda at: at.chats[-1]["sent"].get("chat_template_kwargs")

        # Nobody chose: the server's own default, said by name.
        t = h.new_task(project, "piask", title="Thinks", kind="pt", start=True)
        v = answer_all(h, t)
        models, settings = files(v)
        model = models["providers"]["workroom"]["models"][0]
        check(server.chats[-1]["prompt"] == qwen(None, None) and settings["defaultThinkingLevel"] == "low" and model["reasoning"] is True
              and model["thinkingLevelMap"] == {"minimal": None, "low": "low", "medium": None, "high": "high", "xhigh": "xhigh", "max": None},
              "a task where nobody chose a level gets what the server does by itself", json.dumps([server.chats, settings, model])[:1500])
        sent = server.chats[-1]["sent"]
        check(sent["messages"][0]["role"] == "system" and "reasoning_effort" not in sent, "the prompt keeps its role, and the level is sent in one place", json.dumps(sent))
        # Chosen, it arrives; and the adapter, which says a level as a change of mode too, ends no turn by it.
        v = turn(t, effort="high")
        check(kwargs(server) == {"enable_thinking": True, "reasoning_effort": "high"} and v["turns"][-1]["state"] == "done"
              and names(report(v)) == ["Off", "Low", "High", "Extra high"],
              "a chosen level arrives at the server in chat_template_kwargs", json.dumps([server.chats[-1], v["turns"][-1], v["events"][-3:]])[:1500])
        v = turn(t, effort="off")
        check(kwargs(server) == {"enable_thinking": False}, "\"off\" arrives with no effort beside it", json.dumps(kwargs(server)))
        # Back to the default: the conversation was last at "off", and does not stay there.
        v = turn(t, effort="")
        check(server.chats[-1]["prompt"] == qwen(None, None), "a level let go is the server's default again, also in a conversation that was at another",
              json.dumps(server.chats[-1]))

        check(not h.entries("session.settings_replaced"), "another level is not told in the record as a file the agent changed")

        # The server loads another model, which knows only on and off.
        server.template = switch
        h.ok("GET", "/api/accounts?fresh=1")
        v = turn(t, effort="xhigh")
        left_out = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "without the thinking level xhigh" in e["data"].get("text", "")]
        check(kwargs(server) == {"enable_thinking": True} and len(left_out) == 1 and "does not take it" in left_out[0] and names(report(v)) == ["Off", "On"],
              "a level the server takes no more is left out and said, and on and off are offered by those names", json.dumps([kwargs(server), left_out, report(v).get("efforts")])[:1200])
        # And one that always thinks the same: no choice, and why.
        server.template = lambda enabled, effort: "hi"
        h.ok("GET", "/api/accounts?fresh=1")
        v = turn(t, effort="")
        check(kwargs(server) is None and report(v)["efforts"] == [] and "always thinks the same" in report(v)["effort_why"]
              and "reasoning" not in files(v)[0]["providers"]["workroom"]["models"][0] and "defaultThinkingLevel" not in files(v)[1],
              "a model that always thinks the same has no choice, says why, and the list is as it was before", json.dumps([kwargs(server), report(v), files(v)])[:1500])
        server.template = qwen
        h.ok("GET", "/api/accounts?fresh=1")

        # llama.cpp, with a default that is none of its levels: nothing is sent until somebody chooses.
        t = h.new_task(project, "piask", title="Its own way", kind="pl", start=True)
        v = answer_all(h, t)
        check(kwargs(plain) is None and plain.chats[-1]["prompt"] == "thinks as it likes" and names(report(v)) == ["Off", "Low", "High"],
              "where no level does what the server does by itself, nothing is sent", json.dumps([plain.chats[-1], report(v).get("efforts")])[:900])
        turn(t, effort="off")
        check(kwargs(plain) == {"enable_thinking": False}, "and \"off\" is said once it is chosen", json.dumps(kwargs(plain)))
        turn(t, effort="")
        check(kwargs(plain) is None, "and nothing again once it is let go", json.dumps(kwargs(plain)))

        # A launcher of the person's own that brings its own provider: told in a variable, set to nothing.
        (adapter / "own-provider.json").write_text(json.dumps({"id": "mine/its-model", "levels": ["low", "medium", "high"]}))
        t = h.new_task(project, "pilevel\nenv PI_LOCAL_MODEL_JSON", title="Own provider", kind="po", start=True)
        v = answer_all(h, t)
        said = "\n".join(says(v))
        entry = json.loads(said.split("PI_LOCAL_MODEL_JSON=")[1].split("\n")[0])
        check(entry["id"] == "stand-in-qwen" and entry["thinkingLevelMap"] == model["thinkingLevelMap"] and entry["compat"] == model["compat"]
              and entry["defaultThinkingLevel"] == "low" and str(server.port) not in json.dumps(entry),
              "a launcher of one's own is told the model's entry in a variable", said[:1200])
        check("level medium, set: []" in said and "defaultThinkingLevel" not in files(v)[1] and names(report(v)) == ["low", "medium", "high"],
              "nothing changes for one that brings its own provider: it is offered as it says itself, and no level is set", json.dumps([said[:300], report(v), files(v)[1]])[:1200])
        v = turn(t, "pilevel", effort="high")
        check("level high, set: ['high']" in says(v)[-1], "and a level it offers can be chosen", says(v)[-1])
        (adapter / "own-provider.json").write_text(json.dumps({"id": "mine/its-model", "levels": ["off"], "start": "off"}))
        v = turn(t, "pilevel", effort="")
        check(report(v)["efforts"] == [] and "brings its own model provider" in report(v)["effort_why"], "one that offers a single level has no choice, and why is said", json.dumps(report(v))[:600])
    finally:
        server.close(); plain.close()
