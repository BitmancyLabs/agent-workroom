"""The flow check's `pi_flow` part, in a Workroom of its own: `flow.py WORKROOM --only pi_flow` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, shutil
from flowlib import answer_all, check, FAKE_ACP, idle, ModelServer, new_repo, rested, says, step_yaml, Workroom, workflow_yaml


def stand_in_pi(me):
    """A Pi install laid out in the home folder `me` as npm and a launcher of one's own lay one out: a launcher on Node
    in a checkout (~/src/pi-launch/bin/pi-launch), the pi-acp adapter from a global npm install
    (~/npm/lib/node_modules/pi-acp, linked from ~/npm/bin/pi-acp), and a `node` in a folder of its own. The stand-in
    `node` is Python, and the adapter is the stand-in ACP agent with Node's first line, so the adapter speaks ACP when
    `node` runs it. Pi's own folder holds a sign-in, as Pi keeps one. Returns the launcher and the folder for PATH."""
    launcher = me / "src" / "pi-launch" / "bin" / "pi-launch"
    launcher.parent.mkdir(parents=True)
    # It says the words it was started with, for the stand-in adapter to find the tools it was given (`workroom_call`).
    launcher.write_text("#!/usr/bin/env node\nimport json, sys\nprint(json.dumps(sys.argv[1:]))\n")
    launcher.chmod(0o755)
    (me / "src" / "pi-launch" / "node_modules").mkdir()
    package = me / "npm" / "lib" / "node_modules" / "pi-acp"
    (package / "dist").mkdir(parents=True)
    (package / "node_modules").mkdir()
    adapter = package / "dist" / "index.js"
    adapter.write_text("#!/usr/bin/env node\n" + pathlib.Path(FAKE_ACP).read_text().split("\n", 1)[1])
    adapter.chmod(0o755)
    bin_dir = me / "npm" / "bin"
    bin_dir.mkdir(parents=True)
    (bin_dir / "pi-acp").symlink_to("../lib/node_modules/pi-acp/dist/index.js")
    node = me / "tools" / "node" / "bin" / "node"
    node.parent.mkdir(parents=True)
    node.write_text('#!/bin/sh\nexec /usr/bin/python3 "$@"\n')
    node.chmod(0o755)
    (me / ".pi" / "agent").mkdir(parents=True)
    (me / ".pi" / "agent" / "auth.json").write_text('{"some-provider": {"key": "not-a-real-key"}}\n')  # leak-gate: allow a made-up key the test plants
    return launcher, f"{bin_dir}:{node.parent}"


def stand_in_newer_pi(me):
    """Pi beside that adapter as `npm install -g` lays out 1.11.0: its program at dist/bundle/cli.js, linked from
    ~/npm/bin/pi, and its dependencies in the package's own node_modules. As the real one, it ends at once when it
    does not find jiti, looked for as Node.js does. Returns the package's folder."""
    package = me / "npm" / "lib" / "node_modules" / "@earendil-works" / "pi-coding-agent"
    (package / "dist" / "bundle").mkdir(parents=True)
    (package / "package.json").write_text(json.dumps({"name": "@earendil-works/pi-coding-agent", "version": "1.11.0", "type": "module",
                                                      "bin": {"pi": "dist/bundle/cli.js"}}))
    (package / "dist" / "cli.js").write_text("")
    cli = package / "dist" / "bundle" / "cli.js"
    cli.write_text("#!/usr/bin/env node\nimport json, pathlib, sys\n"
                   "if not any((p / 'node_modules' / 'jiti' / 'package.json').is_file() for p in pathlib.Path(__file__).resolve().parents):\n"
                   "    sys.exit(\"Error: Failed to load extension: Cannot find module 'jiti'\")\n"
                   "print(json.dumps(sys.argv[1:]))\n")
    cli.chmod(0o755)
    (package / "node_modules" / "jiti").mkdir(parents=True)
    (package / "node_modules" / "jiti" / "package.json").write_text('{"name": "jiti"}')
    (me / "npm" / "bin" / "pi").symlink_to("../lib/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js")
    return package


def newer_pi(h, me, project, url):
    """Pi 1.11.0, the `pi` on PATH: it starts with its whole package shown and has Workroom's tools; with a part of
    its install gone, the task says so in plain words."""
    package = stand_in_newer_pi(me)
    h.ok("POST", "/api/accounts", {"id": "pn", "kind": "pi", "label": "Newer Pi", "base_url": url, "model": "stand-in-qwen"})
    h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "pn"})
    c = h.ok("GET", "/api/consent")
    text = json.dumps(c)
    check(f"{package}," in text and str(package / "dist") not in text, "\"Before you start\" names the newer Pi's package", text[:900])
    h.ok("POST", "/api/consent", {"hash": c["hash"]})
    jiti = package / "node_modules" / "jiti"
    t = h.new_task(project, f"exists {jiti / 'package.json'}\nexists {package.parent.parent}/pi-acp/package.json\nwr list",
                   title="Newer Pi", kind="pn", start=True)
    v = answer_all(h, t)
    said = "\n".join(says(v))
    check(f"exists: {jiti / 'package.json'} yes" in said and "ask_user" in said,
          "a newer Pi starts, sees its package's own node_modules and has Workroom's tools", json.dumps([said, v["events"][-3:]])[:1500])
    shutil.rmtree(jiti)
    t = h.new_task(project, "argv", title="Broken Pi", kind="pn", start=True)
    v = answer_all(h, t)
    notes = [e["data"] for e in v["events"] if e["kind"] == "note"]
    last = next((n for n in notes if n["text"].startswith("The turn failed")), {})
    check("a part of its install is missing" in last.get("text", "") and "npm install -g @earendil-works/pi-coding-agent pi-acp" in last["text"]
          and not any("Internal error" in n["text"] or "jiti" in n["text"] for n in notes) and last.get("warn")
          and "Cannot find module 'jiti'" in last.get("output", ""),
          "a Pi with a part of its install missing says so and what to do, with its own words under Details", json.dumps(notes)[:1500])


SHORTENS = "Context nearing limit, running automatic compaction..."


def its_programs_words(h, project):
    """What Pi's adapter says of itself comes as parts of the answer, right behind the model's last word: it is a note
    of its own, and the model's outcome is read from the model's words alone."""
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("pi-review", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("review", "In review", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "passed", "changes": "todo"}),
        step_yaml("passed", "Passed", "done"))})

    def reviewed(title, prompt, done):
        t = h.new_task(project, prompt, title=title, kind="pq", workflow="pi-review")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "review"})
        v = h.wait(t, done, secs=60)
        return v, [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and e["data"]["text"].startswith("Pi wrote, not the model: ")]

    passed = lambda v: v["task"]["step"] == "passed" and rested(v)
    v, notes = reviewed("Shortened at the end", f"pisay Nothing to hold it.\npisay OUTCOME: approve\npinote {SHORTENS}\npinote Automatic compaction finished.", passed)
    check(len(v["turns"]) == 1 and says(v)[-2:] == ["Nothing to hold it.", "OUTCOME: approve"]
          and notes[-2:] == [f"Pi wrote, not the model: {SHORTENS}", "Pi wrote, not the model: Automatic compaction finished."],
          "a note Pi's adapter adds right behind the outcome is shown as its own, and the outcome is read with nobody asked again",
          json.dumps([len(v["turns"]), says(v), notes])[:1500])
    v, notes = reviewed("Shortened before", f"pinote {SHORTENS}\npihalf OUTCOME: |a notice of an extension|approve", passed)
    check(len(v["turns"]) == 1 and says(v) == ["OUTCOME: approve"] and any(n.endswith(SHORTENS) for n in notes) and any(n.endswith("a notice of an extension") for n in notes),
          "a note before the first message, or in the middle of one, stays out of the model's words, which stay whole", json.dumps([says(v), notes])[:1500])
    # What each request to the model used comes in lines of Workroom's extension: counted, and never shown.
    v, notes = reviewed("Its tokens", "used pi 26 36 675\nused pi 4 5 6\npisay OUTCOME: approve", passed)
    used = next((x for x in h.ok("GET", "/api/usage?by=item&since=2020-01-01")["usage"] if x["item"] == v["task"]["id"]), {})
    check([used.get(k) for k in ("input_tokens", "output_tokens", "cache_read_tokens", "turns_without_tokens")] == [30, 41, 681, 0]
          and says(v) == ["OUTCOME: approve"] and "the model used" not in json.dumps(v["events"]),
          "what the model used is counted from the lines of Workroom's extension, which nobody sees", json.dumps([used, says(v), notes])[:1500])
    # The model itself writes such a sentence: its own words, shown as such, and no outcome is read past them.
    v, notes = reviewed("Writes it itself", f"pisay OUTCOME: approve{SHORTENS}", lambda v: v["workflow"]["needs_person"] and rested(v))
    check(v["task"]["step"] == "review" and f"OUTCOME: approve{SHORTENS}" in says(v) and not any(n.endswith(SHORTENS) for n in notes),
          "the same sentence written by the model is the model's, and an outcome with something after it is none", json.dumps([v["task"]["step"], says(v), notes])[:1500])
    # A command the program answers itself, without the model, is answered by that; one that asks the model owes a reply.
    long = "word " * 1000 + "the end"
    t = h.new_task(project, f"/notice {long}", title="A command", kind="pq", start=True)
    v = answer_all(h, t)
    told = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and e["data"]["text"].startswith("Pi wrote, not the model: ")]
    check(v["turns"][-1]["state"] == "done" and told == [f"Pi wrote, not the model: {long}"],
          "a command that an extension answers with a notice ends well, and the notice is shown whole", json.dumps([v["turns"][-1], told])[:900])
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": f"/skill:review now\npisilent\npinote {SHORTENS}"})
    v = answer_all(h, t)
    check(v["turns"][-1]["state"] == "failed" and "without a reply" in json.dumps(v["events"][-6:]),
          "a command that asks the model, and gets no words from it, is not shown as finished", json.dumps([v["turns"][-1], v["events"][-4:]])[:1500])


# seconds: 4
def pi_flow(base, others):
    """Pi as an account on a model server of the person's own, with a stand-in install: it is found from its launcher,
    the adapter and the launcher's runtime; only their packages and the runtime are shown, never ~/.pi; the adapter is
    started on the runtime with the launcher named; and Pi's model list for the task is Workroom's, written anew
    before each turn without following a link the agent left in its place."""
    server = ModelServer()
    try:
        me = base / "pi-home"
        launcher, path = stand_in_pi(me)
        home, repo, cfg = base / "h-pi", new_repo(base / "repo-pi"), base / "pi-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me),
                            "PATH": path + ":/usr/local/bin:/usr/bin:/bin"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"http://127.0.0.1:{server.port}"
        status, said = h.call("POST", "/api/accounts", {"id": "pq", "kind": "pi", "program": str(launcher)})
        check(status == 400 and "needs base_url and model" in said.get("error", ""),
              "an account of Pi without a model server of the person's own is refused", str(said))
        status, said = h.call("POST", "/api/settings", {"key": "agent.kinds", "value": "pi"})
        check(status == 400 and "named by an account" in said.get("error", ""), "Pi cannot be offered by its bare kind", str(said))
        h.ok("POST", "/api/accounts", {"id": "pq", "kind": "pi", "label": "Pi here", "program": str(launcher),
                                       "base_url": url, "model": "stand-in-qwen", "context_tokens": 65536})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "pq"})
        c = h.ok("GET", "/api/consent")
        text = json.dumps(c)
        check("pi-acp adapter" in text and str(me / "src" / "pi-launch") in text and str(me / "tools" / "node" / "bin" / "node") in text,
              "\"Before you start\" names the adapter and the folders shown for Pi", text[:900])
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        node_dir = me / "tools" / "node" / "bin"
        prompt = "\n".join(["argv", "mcp", "wr list", "env HOME", "env PATH", "env PI_ACP_PI_COMMAND", "env PI_LOCAL_BASE_URL", "env PI_LOCAL_MODEL",
                            "env PI_LOCAL_CTX", "env PI_LOCAL_MAX_TOKENS", "env PI_LOCAL_API_KEY", "env PI_OFFLINE", "env PI_SKIP_VERSION_CHECK", "env PI_SANDBOX",
                            f"exists {launcher}", f"exists {me / '.pi' / 'agent' / 'auth.json'}", f"exists {node_dir / 'node'}",
                            "bash cat ~/.pi/agent/models.json ~/.pi/agent/settings.json",
                            "bash echo '{\"providers\": {}}' > ~/.pi/agent/models.json && echo overwrote-models",
                            "write hello.txt hi"])
        t = h.new_task(project, prompt, title="Pi", kind="pq", start=True)
        v = answer_all(h, t)
        said = "\n".join(says(v))
        sid = v["sessions"][0]["id"]
        login = home / "login" / f"s{sid}"
        ran = "\n".join(e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result")
        check("turn 1 of this conversation" in said and f"HOME={login}" in said and f"PATH={node_dir}:" in said
              and "PI_ACP_PI_COMMAND=/opt/workroom/pi/launch" in said and "mcp servers: none" in said
              and "ask_user" in said and "send_message" in said and "propose_task" in said,
              "the adapter runs in the sandbox with the session's own folder and the runtime first on PATH, and the "
              "launcher is started with Workroom's tools, which the adapter does not pass on",
              said[:900])
        check("PI_LOCAL_BASE_URL=http://127.0.0.1:8080/v1" in said and "PI_LOCAL_MODEL=stand-in-qwen" in said
              and "PI_LOCAL_CTX=65536" in said and "PI_LOCAL_MAX_TOKENS=16384" in said and "PI_LOCAL_API_KEY=workroom-local-model-no-key" in said
              and "PI_OFFLINE=1" in said and "PI_SKIP_VERSION_CHECK=1" in said and "PI_SANDBOX=off" in said and url not in said,
              "a launcher's provider is told the sandbox's own address for the server, the model and its size, and nothing reaches out",
              said[:1200])
        check(f"exists: {launcher} yes" in said and f"exists: {node_dir / 'node'} yes" in said
              and f"exists: {me / '.pi' / 'agent' / 'auth.json'} no" in said,
              "the launcher's package and the runtime are shown, and Pi's own folder with its sign-in is not", said[-900:])
        check('"baseUrl": "http://127.0.0.1:8080/v1"' in ran and '"id": "stand-in-qwen"' in ran and '"contextWindow": 65536' in ran
              and '"defaultProvider": "workroom"' in ran and '"quietStartup": true' in ran and "overwrote-models" in ran,
              "Pi's model list and settings name the account's model at the sandbox's address", ran[-1200:])
        wt = pathlib.Path(v["task"]["worktree"])
        check((wt / "hello.txt").read_text() == "hi\n", "its work comes back")
        # The next turn: the model list it overwrote is Workroom's again.
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash cat ~/.pi/agent/models.json"})
        v = answer_all(h, t)
        last = [e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result"][-1]
        check('"id": "stand-in-qwen"' in last and '"contextWindow": 65536' in last,
              "what the agent wrote in Pi's model list is gone in the next turn", last[-600:])
        # Pi leaves an `auth.json` of `{}` at each start: it holds nothing, so the person is not warned of it. One that
        # holds a sign-in is another matter.
        warned = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "auth.json" in e["data"].get("text", "")]
        for held in ("{}", '{"some-provider": {}}'):
            h.ok("POST", f"/api/tasks/{t}/prompt", {"text": f"bash printf '%s' '{held}' > ~/.pi/agent/auth.json"})
            answer_all(h, t)
            h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash ls ~/.pi/agent"})
            v = answer_all(h, t)
            listed = [e["data"]["text"] for e in v["events"] if e["kind"] == "tool_result"][-1]
            check("auth.json" not in listed and len(warned(v)) == (0 if held == "{}" else 1),
                  f"a sign-in file in Pi's folder is removed before the next turn, and the person is {'not ' if held == '{}' else ''}warned of one that holds {held}",
                  json.dumps([listed, warned(v)])[:600])
        # A link the agent leaves in place of Pi's folder leads to a folder of the person's: it is removed, not
        # followed, so nothing is written where it leads.
        victim = me / "victim"
        victim.mkdir()
        (victim / "keep.txt").write_text("the person's own\n")
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": f'bash rm -rf "$HOME/.pi/agent"; ln -s {victim} "$HOME/.pi/agent"; echo planted'})
        answer_all(h, t)
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash cat ~/.pi/agent/settings.json"})
        v = answer_all(h, t)
        check(sorted(p.name for p in victim.iterdir()) == ["keep.txt"] and not (login / ".pi" / "agent").is_symlink()
              and (login / ".pi" / "agent" / "models.json").is_file(),
              "a link left in place of Pi's folder is removed before the next turn, and nothing is written where it leads",
              str(sorted(p.name for p in victim.iterdir())))
        # A launcher's own permission gate asks before a command it finds dangerous: Workroom's rules answer it as the
        # command itself, so nobody is asked twice. Any other question of an extension is asked as before.
        def ask_gate(line, rules=None):
            if rules:
                h.ok("POST", "/api/settings", {"key": "rules.commands", "value": rules})
                c = h.ok("GET", "/api/consent")
                h.call("POST", "/api/consent", {"hash": c["hash"]})
            before = len(h.entries("permission.ask"))
            h.ok("POST", f"/api/tasks/{t}/prompt", {"text": line})
            try:
                v = answer_all(h, t, decision="allow")
            except AssertionError:
                v = h.task(t); print(json.dumps({"state": v["task"]["state"], "perm": v["permissions"], "ev": v["events"][-5:]})[:1500]); raise
            return says(v)[-1].strip().split("\n")[-1], len(h.entries("permission.ask")) - before
        said, asked = ask_gate("piconfirm Dangerous command | Allow: rm -rf build?", rules="allow")
        ruled = [e for e in h.entries("permission.rule") if "rm -rf build" in json.dumps(e["detail"])]
        check(said == "Dangerous command: confirmed" and asked == 0 and ruled and ruled[-1]["detail"]["decision"] == "allow",
              "a launcher's question about a command is answered by the rule for commands, with nobody asked", f"{said} {asked} {ruled[-1:]}")
        said, asked = ask_gate("piconfirm Dangerous command | Allow: rm -rf build?", rules="deny")
        check(said == "Dangerous command: declined" and asked == 0,
              "and refused when the rule for commands says deny", f"{said} {asked}")
        said, asked = ask_gate("piconfirm Shall I go on | Keep going with the plan?")
        check(said == "Shall I go on: confirmed" and asked == 1,
              "an extension's other questions are still asked of the person", f"{said} {asked}")
        # A question the launcher stops waiting for (it gives up after a while, as if refused): when the command it
        # held ends, the question is taken away and the person is told why, not left with a card nobody reads.
        h.ok("POST", "/api/settings", {"key": "rules.commands", "value": "ask"})
        c = h.ok("GET", "/api/consent")
        h.call("POST", "/api/consent", {"hash": c["hash"]})
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "pigiveup Bash write outside working directory | Allow: echo hi > /tmp/x?"})
        v = h.wait(t, idle, secs=60)
        gone = [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("by") == "workroom"]
        rec = h.entries("permission.gone")
        check(says(v)[-1].strip().endswith("gave up") and gone and "stopped waiting" in gone[-1]["message"]
              and all(p["state"] != "pending" for p in v["permissions"]) and len(rec) == 1,
              "a launcher's question it stopped waiting for is taken away when the command it held ends, and the "
              "person is told why", json.dumps([gone, v["permissions"][-2:], rec])[:1200])
        its_programs_words(h, project)
        newer_pi(h, me, project, url)
    finally:
        server.close()
