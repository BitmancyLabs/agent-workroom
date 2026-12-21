"""The flow check's `model_chat` part, in a Workroom of its own: `flow.py WORKROOM --only model_chat` runs it alone.
What the parts share is in flowlib.py."""
import json, threading, http.server
from flowlib import answer_all, check, ModelServer, new_repo, says, Workroom


class ChatServer:
    """A stand-in for a model server that speaks the OpenAI chat API, as llama.cpp, vLLM and Ollama do: `POST
    /v1/chat/completions` answers in server-sent events, sent in chunks, with the model's thinking first, then the
    words "echo: " and the newest message's last line, then the tokens used. It keeps each request. Once `fail` is set,
    it answers 500 with those words instead."""
    def __init__(self):
        asked = self.asked = []
        me = self
        self.fail = None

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
                last = body["messages"][-1]["content"].splitlines()[-1]
                events = [{"choices": [{"delta": {"role": "assistant", "reasoning_content": "weighing the words"}, "finish_reason": None}]},
                          {"choices": [{"delta": {"content": "echo: "}, "finish_reason": None}]},
                          {"choices": [{"delta": {"content": last}, "finish_reason": None}]},
                          {"choices": [{"delta": {}, "finish_reason": "stop"}]},
                          {"choices": [], "usage": {"prompt_tokens": 40, "completion_tokens": 2}}]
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
        check(first.get("path") == "/v1/chat/completions" and sent.get("model") == "stand-in-chat" and sent.get("stream") is True
              and [m["role"] for m in sent.get("messages", [])] == ["user"],
              "the server is asked in the OpenAI chat API, for the account's model, as a stream", json.dumps(first)[:900])
        text = sent["messages"][0]["content"] if sent.get("messages") else ""
        check(text.startswith("[Workroom]") and "Answer in one line." in text and text.endswith("hello there")
              and "sandbox" not in text and "working folder" not in text,
              "the project's instructions go first, and nothing about tools a model only does not have", text[:900])
        check(not v["permissions"] and not [e for e in v["events"] if e["kind"] in ("tool_use", "tool_result")]
              and not v["task"].get("changed_files"),
              "no tool is used, no permission is asked and nothing changes in the work copy",
              json.dumps([e for e in v["events"] if e["kind"] in ("tool_use", "tool_result")])[:600])

        h.prompt(t, "and once more")
        v = answer_all(h, t, decision="deny")
        again = posts()[-1]["body"]["messages"] if posts() else []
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
