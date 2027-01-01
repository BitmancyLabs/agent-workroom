"""The flow check's `model_chat` part, in a Workroom of its own: `flow.py WORKROOM --only model_chat` runs it alone.
What the parts share is in flowlib.py."""
import json, threading, http.server, time
from pathlib import Path
from flowlib import answer_all, check, idle, ModelServer, new_repo, says, Workroom


class ChatServer:
    """A stand-in for a model server that speaks the OpenAI chat API, as llama.cpp, vLLM and Ollama do: `POST
    /v1/chat/completions` answers in server-sent events, sent in chunks, with the model's thinking first, then the
    words "echo: " and the newest message's last line, then the tokens used. It keeps each request. Once `fail` is set,
    it answers 500 with those words instead.

    With tools, as a model that uses them: a newest line `tools: [[NAME, ARGS], ...]` asks for those calls (each name
    and each half of its arguments in a chunk of its own, as servers stream them), and once the tools gave back, it
    answers "done: " and what the last one gave. Once `no_tools` is set, a request with tools is refused with a 400, as
    llama.cpp without --jinja refuses it."""
    def __init__(self):
        asked = self.asked = []
        me = self
        self.fail = None
        self.no_tools = False

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"{}")
                asked.append({"path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}, "body": body})
                if self.path != "/v1/chat/completions" or me.fail:
                    data = (me.fail or "no such path").encode()
                    self.send_response(500 if me.fail else 404)
                    self.send_header("content-type", "text/plain"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                if me.no_tools and body.get("tools"):
                    data = b'{"error": {"code": 400, "message": "tools param requires --jinja flag"}}'
                    self.send_response(400)
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                newest = body["messages"][-1]
                last = (newest.get("content") or "").splitlines()[-1] if newest.get("content") else ""
                events = []
                if newest["role"] == "user" and last.startswith("tools: ") and body.get("tools"):
                    for i, (name, args) in enumerate(json.loads(last[len("tools: "):])):
                        text = json.dumps(args)
                        events += [{"choices": [{"delta": {"tool_calls": [{"index": i, "id": f"call_{len(asked)}_{i}", "type": "function", "function": {"name": name, "arguments": ""}}]}}]},
                                   {"choices": [{"delta": {"tool_calls": [{"index": i, "function": {"arguments": text[:len(text) // 2]}}]}}]},
                                   {"choices": [{"delta": {"tool_calls": [{"index": i, "function": {"arguments": text[len(text) // 2:]}}]}}]}]
                    events.append({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]})
                elif newest["role"] == "tool":
                    last = "done: " + newest["content"].strip().splitlines()[0]
                if not events:
                    events = [{"choices": [{"delta": {"role": "assistant", "reasoning_content": "weighing the words"}, "finish_reason": None}]},
                          {"choices": [{"delta": {"content": "echo: "}, "finish_reason": None}]},
                          {"choices": [{"delta": {"content": last}, "finish_reason": None}]},
                          {"choices": [{"delta": {}, "finish_reason": "stop"}]},
                          {"choices": [], "usage": {"prompt_tokens": 40, "completion_tokens": 2, "prompt_tokens_details": {"cached_tokens": 30}}}]
                self.send_response(200)
                self.send_header("content-type", "text/event-stream"); self.send_header("transfer-encoding", "chunked")
                self.end_headers()
                for e in [f"data: {json.dumps(e)}\n\n" for e in events] + ["data: [DONE]\n\n"]:
                    b = e.encode()
                    self.wfile.write(f"{len(b):x}\r\n".encode() + b + b"\r\n"); self.wfile.flush()
                self.wfile.write(b"0\r\n\r\n")
            do_GET = do_POST

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown(); self.httpd.server_close()


def model_chat(base, others):
    """Model only: an account that is nothing but its model server. A turn sends the conversation to the server in the
    OpenAI chat API through the sandbox's bridge, shows the thinking and the answer, keeps the conversation for the
    next turn, and changes nothing in the work copy; a server with no such path is asked in Anthropic's Messages API;
    a server's refusal is said in its own words; and a server Workroom cannot bridge is refused before anything starts."""
    chat, messages = ChatServer(), ModelServer()
    try:
        home, repo, cfg = base / "h-model", new_repo(base / "repo-model"), base / "model-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        facts = h.ok("GET", "/api/accounts")["kinds"]
        model = next((k for k in facts if k["kind"] == "model"), {})
        check(model.get("name") == "Model only" and model.get("ways") == ["key", "server"],
              "Model only is a kind of account, set up with a model server or an API key", json.dumps(model)[:400])
        status, said = h.call("POST", "/api/accounts", {"id": "mo", "kind": "model"})
        check(status == 400 and "needs base_url and model" in said.get("error", ""),
              "Model only without a model server is refused", str(said))
        h.ok("POST", "/api/accounts", {"id": "mo", "kind": "model", "label": "Straight to the model",
                                       "base_url": f"http://127.0.0.1:{chat.port}", "model": "stand-in-chat", "context_tokens": 8192})
        h.ok("POST", "/api/accounts", {"id": "ma", "kind": "model", "label": "Messages API",
                                       "base_url": f"http://127.0.0.1:{messages.port}", "model": "stand-in-qwen"})
        h.ok("POST", "/api/accounts", {"id": "mh", "kind": "model", "label": "Far away",
                                       "base_url": "https://127.0.0.1:9", "model": "far"})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "mo,ma,mh"})
        h.ok("POST", f"/api/projects/{project}/instructions", {"text": "Answer in one line."})
        c = h.ok("GET", "/api/consent")
        h.ok("POST", "/api/consent", {"hash": c["hash"]})

        t = h.new_task(project, "hello there", title="Plain chat", kind="mo", start=True)
        v = answer_all(h, t, decision="deny")
        said, kinds = says(v), [e["kind"] for e in v["events"]]
        # Workroom also asks GET /v1/models now and then, to say whether the server answers: only the chats count.
        posts = lambda: [a for a in chat.asked if a["path"] == "/v1/chat/completions"]
        first = posts()[0] if posts() else {}
        sent = first.get("body", {})
        check(said[-1:] == ["echo: hello there"] and "think" in kinds,
              "the model's answer and its thinking are shown", json.dumps(v["events"][-8:])[:1200])
        started = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and e["data"].get("text", "").startswith("Agent started")]
        check(started == ["Agent started: Model only."],
              "it starts as Model only, with no version: it is a part of Workroom, not a program of its own", str(started))
        # It takes 8192 tokens: Workroom's own tools would fill a third of it and more (the `same_tools` part has them).
        check("too few for Workroom's own tools" in " ".join(e["data"].get("text", "") for e in v["events"] if e["kind"] == "think"),
              "a model that takes few tokens is given the tools for files and commands alone, and the person reads so")
        check(first.get("path") == "/v1/chat/completions" and sent.get("model") == "stand-in-chat" and sent.get("stream") is True
              and [m["role"] for m in sent.get("messages", [])] == ["system", "user"]
              and {t["function"]["name"] for t in sent.get("tools", [])} == {"read_file", "list_files", "search", "write_file", "edit_file", "run_command"}
              and "working in the folder" in sent["messages"][0]["content"],
              "the server is asked in the OpenAI chat API, for the account's model, as a stream, with the tools and where they work",
              json.dumps(first)[:900])
        text = sent["messages"][1]["content"] if len(sent.get("messages", [])) > 1 else ""
        check(text.startswith("[Workroom]") and "Answer in one line." in text and text.endswith("hello there")
              and "sandbox" not in text and "working folder" not in text,
              "the project's instructions go first, and nothing about tools a model only does not have", text[:900])
        check(not v["permissions"] and not [e for e in v["events"] if e["kind"] in ("tool_use", "tool_result")]
              and not v["task"].get("changed_files"),
              "a plain answer uses no tool, asks no permission and changes nothing in the work copy",
              json.dumps([e for e in v["events"] if e["kind"] in ("tool_use", "tool_result")])[:600])

        used = next((x for x in h.ok("GET", "/api/usage?by=item&since=2020-01-01")["usage"] if x["item"] == t), {})
        check([used.get(k) for k in ("input_tokens", "output_tokens", "cache_read_tokens", "turns_without_tokens")] == [10, 2, 30, 0],
              "the turn's tokens are the server's, those from its cache apart from the ones it read anew", str(used))
        h.prompt(t, "and once more")
        v = answer_all(h, t, decision="deny")
        again = [m for m in posts()[-1]["body"]["messages"] if m["role"] != "system"] if posts() else []
        check(says(v)[-1:] == ["echo: and once more"] and [m["role"] for m in again] == ["user", "assistant", "user"]
              and again[1]["content"] == "echo: hello there" and again[2]["content"] == "and once more",
              "the next turn sends the whole conversation, the earlier answer included", json.dumps(again)[:900])

        chat.fail = "the model is still loading"
        h.prompt(t, "are you there")
        v = answer_all(h, t, decision="deny")
        shown = json.dumps(v["events"][-6:])
        check("500" in shown and "the model is still loading" in shown,
              "a server's refusal is shown in its own words", shown[:900])
        chat.fail = None

        # With tools: the model reads, writes and runs in the work copy. A change and a command are asked first, as
        # any agent's are; reading is not. What each tool gave back goes to the model, which then answers in words.
        calls = [["read_file", {"path": "README.md"}], ["write_file", {"path": "notes/plan.txt", "content": "step one\n"}],
                 ["run_command", {"command": "cat notes/plan.txt; echo ran"}]]
        before = len(posts())
        tt = h.new_task(project, "tools: " + json.dumps(calls), title="With tools", kind="mo", start=True)
        asked, vt = [], None
        end = time.time() + 60
        while time.time() < end:
            vt = h.task(tt)
            if vt["permissions"]:
                p = vt["permissions"][0]
                asked.append(json.dumps(p)[:300])
                h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
            elif idle(vt) and len(posts()) > before + 1:
                break
            time.sleep(0.05)
        wt = vt["task"].get("worktree") or ""
        written = (Path(wt) / "notes" / "plan.txt").read_text() if wt and (Path(wt) / "notes" / "plan.txt").exists() else None
        uses = [e["data"] for e in vt["events"] if e["kind"] == "tool"]
        results = [e["data"] for e in vt["events"] if e["kind"] == "tool_result"]
        check(len(uses) == 3 and len(results) == 3 and not any(r.get("is_error") for r in results)
              and "# " in results[0]["text"] and "step one" in results[2]["text"] and "ran" in results[2]["text"] and "exit code 0" in results[2]["text"],
              "each tool call is shown as it starts and with what it gave back", json.dumps(uses + results)[:1200])
        check(len(asked) == 2 and "plan.txt" in asked[0] and "cat notes/plan.txt" in asked[1],
              "writing a file and running a command were asked about first; reading was not", str(asked)[:600])
        check(written == "step one\n" or (vt["task"].get("changed_files") and "notes/plan.txt" in json.dumps(vt["task"]["changed_files"])),
              "the file the model wrote is in the work copy", f"{written!r} {json.dumps(vt['task'].get('changed_files'))[:300]}")
        follow = posts()[before + 1]["body"]["messages"] if len(posts()) > before + 1 else []
        tool_msgs = [m for m in follow if m["role"] == "tool"]
        call_ids = [c["id"] for m in follow if m["role"] == "assistant" for c in m.get("tool_calls", [])]
        check(len(tool_msgs) == 3 and [m["tool_call_id"] for m in tool_msgs] == call_ids and says(vt)[-1:] and says(vt)[-1].startswith("echo: done: ")
              and "ran" in tool_msgs[2]["content"],
              "what the tools gave back goes to the model with each call's id, and its answer in words ends the turn",
              json.dumps(follow)[:1200] + str(says(vt)[-2:]))

        before = len(posts())
        td = h.new_task(project, "tools: " + json.dumps([["write_file", {"path": "nope.txt", "content": "x"}]]), title="Refused", kind="mo", start=True)
        vd = answer_all(h, td, decision="deny")
        tool_back = [m for m in posts()[-1]["body"]["messages"] if m["role"] == "tool"] if len(posts()) > before else []
        check(tool_back and "did not allow" in tool_back[-1]["content"] and not (Path(vd["task"].get("worktree") or "/nonexistent") / "nope.txt").exists(),
              "a change the person refuses is not made, and the model is told so", json.dumps(tool_back)[:500])

        chat.no_tools = True
        before = len(posts())
        tn = h.new_task(project, "hello without tools", title="No tools", kind="mo", start=True)
        vn = answer_all(h, tn, decision="deny")
        tried = posts()[before:]
        thoughts = " ".join(e["data"].get("text", "") for e in vn["events"] if e["kind"] == "think")
        check(says(vn)[-1:] == ["echo: hello without tools"] and len(tried) == 2 and tried[0]["body"].get("tools") and not tried[1]["body"].get("tools")
              and "does not take tools" in thoughts and "--jinja" in thoughts,
              "a server that refuses tools is asked again without them, and the person reads why", json.dumps([t["body"].get("tools") is not None for t in tried]) + thoughts[:300])
        chat.no_tools = False

        t2 = h.new_task(project, "ping", title="Messages API", kind="ma", start=True)
        v = answer_all(h, t2, decision="deny")
        paths = [a["path"].split("?")[0] for a in messages.asked if a["method"] == "POST"]
        versioned = [a for a in messages.asked if a["path"].startswith("/v1/messages")]
        check(says(v)[-1:] == ["pong from stand-in-qwen"] and paths[:2] == ["/v1/chat/completions", "/v1/messages"]
              and versioned and versioned[0]["headers"].get("anthropic-version"),
              "a server with no OpenAI chat path is asked in Anthropic's Messages API", json.dumps(messages.asked)[:900])
        h.prompt(t2, "ping again")
        v = answer_all(h, t2, decision="deny")
        paths = [a["path"].split("?")[0] for a in messages.asked if a["method"] == "POST"]
        check(says(v)[-1:] == ["pong from stand-in-qwen"] and paths[2:] == ["/v1/messages"],
              "the conversation keeps to the API that answered", str(paths))

        t3 = h.new_task(project, "hi", title="Far away", kind="mh")
        status, said = h.call("POST", f"/api/tasks/{t3}/start")
        if status == 200:
            v = answer_all(h, t3, decision="deny")
            said = json.dumps(v["events"][-6:])
        check("Model only reaches a model server through Workroom's own bridge" in json.dumps(said),
              "an https:// server with no key is refused before anything starts", json.dumps(said)[:900])
    finally:
        chat.close(); messages.close()
