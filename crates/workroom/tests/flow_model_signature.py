"""The flow check's `model_signature` part, in a Workroom of its own: `flow.py WORKROOM --only model_signature` runs it
alone. What the parts share is in flowlib.py."""
import http.server, json, os, signal, subprocess, threading
from flowlib import answer_all, check, new_repo, says, Workroom, WORKROOM

REFUSED = [{"error": {"code": 400, "message": "Function call is missing a thought_signature in functionCall parts. This is required "
                      "for tools to work correctly, and missing thought_signature may lead to degraded model performance.",
                      "status": "INVALID_ARGUMENT"}}]
# The words of a person, and the answers with tool calls they get, each a list of pieces, each a list of calls.
READ, WRITE = ("read_file", {"path": "README.md"}), ("write_file", {"path": "nope.txt", "content": "x"})
SCRIPTS = {"ten in a row": [[[READ]]] * 10, "two in one piece": [[[READ, READ]]], "two in two pieces": [[[READ], [READ]]],
           "one to refuse": [[[WRITE]]], "once more": [[[READ]]]}
# What one request uses: 15 tokens of thinking are in the total alone.
USED = {"prompt_tokens": 40, "completion_tokens": 5, "total_tokens": 60}


class SigningServer:
    """A stand-in for a provider of the OpenAI chat API that signs its tool calls, as Google does for Gemini 3 and newer:
    a call comes whole in one piece, with no `index`, and the first of an answer has `extra_content` beside it. A request
    where a call does not have exactly what it was given (nothing, for one that got nothing) is answered 400. Once `signs`
    is False it gives no call such a part. It asks for the calls that SCRIPTS has for the person's newest words, then says
    "done". It keeps each request as it came."""
    def __init__(self):
        me, self.asked, self.given, self.signs = self, [], {}, True

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def do_GET(self): self.give(404, "text/plain", b"no such path")
            def do_POST(self):
                raw = self.rfile.read(int(self.headers.get("content-length") or 0))
                messages = json.loads(raw)["messages"]
                me.asked.append({"path": self.path, "raw": raw.decode(), "messages": messages})
                # A conversation begun elsewhere holds calls this server never gave.
                if any(c.get("extra_content") != me.given[c["id"]] for c in calls_of(messages) if c["id"] in me.given):
                    return self.give(400, "application/json", json.dumps(REFUSED).encode())
                events = me.events(messages)
                self.give(200, "text/event-stream", b"".join(f"data: {json.dumps(e)}\n\n".encode() for e in events) + b"data: [DONE]\n\n")
            def give(self, status, kind, data):
                self.send_response(status)
                self.send_header("content-type", kind); self.send_header("content-length", str(len(data)))
                self.end_headers(); self.wfile.write(data)

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def events(self, messages):
        newest = max(i for i, m in enumerate(messages) if m["role"] == "user")
        answers = SCRIPTS.get(messages[newest]["content"].splitlines()[-1], [])
        step = sum(m["role"] == "assistant" for m in messages[newest:])
        if step >= len(answers):
            return [{"choices": [{"delta": {"role": "assistant", "content": "done"}, "finish_reason": "stop", "index": 0}], "usage": USED}]
        events, first = [], self.signs
        for piece in answers[step]:
            calls = []
            for name, args in piece:
                call = {"function": {"arguments": json.dumps(args), "name": name}, "id": f"function-call-{self.port}{len(self.given):04}", "type": "function"}
                self.given[call["id"]] = {"google": {"thought_signature": f"CvcQAdHN2Oek{len(self.given)}"}} if first else None
                calls.append({"extra_content": self.given[call["id"]], **call} if first else call)
                first = False
            events.append({"choices": [{"delta": {"role": "assistant", "tool_calls": calls}, "index": 0}], "usage": USED})
        return events + [{"choices": [{"delta": {"role": "assistant"}, "finish_reason": "stop", "index": 0}], "usage": USED}]

    def close(self):
        self.httpd.shutdown(); self.httpd.server_close()


def calls_of(messages):
    return [c for m in messages for c in m.get("tool_calls") or []]


def asked_directly(home, server, path, prompts, sid=None):
    """Runs Model only's program as Workroom starts it for an account whose provider has this path (none: a server of the
    person's own), for these prompts of one conversation. Gives the conversation's id and why each prompt ended."""
    env = {**os.environ, "HOME": str(home), "WORKROOM_CHAT_BASE_URL": f"http://127.0.0.1:{server.port}", "WORKROOM_CHAT_MODEL": "stand-in"}
    if path:
        env["WORKROOM_CHAT_PATH"] = path
    with subprocess.Popen([WORKROOM, "chat-agent"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as p:
        def ask(method, **params):
            p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n"); p.stdin.flush()
            for line in p.stdout:
                said = json.loads(line)
                if said.get("id") == 1 and "method" not in said:
                    return said.get("result", said.get("error"))
            raise AssertionError(f"the program ended at {method}")
        if sid:
            ask("session/load", sessionId=sid, mcpServers=[])
        else:
            sid = ask("session/new", cwd=str(home), mcpServers=[])["sessionId"]
        ended = [ask("session/prompt", sessionId=sid, prompt=[{"type": "text", "text": text}]) for text in prompts]
        p.stdin.close()
    return sid, ended


# fits: crates/chat-agent/src/api.rs crates/chat-agent/src/ask.rs crates/chat-agent/src/chat.rs crates/chat-agent/src/turn.rs
# seconds: 10
def model_signature(base, others):
    """A server's own part of a tool call (Google's signature) goes back with that call in every later request, over a
    restart too, and to no other provider's path; calls with no number are told apart; the thinking that only the total
    has is counted."""
    server = SigningServer()
    try:
        h = Workroom(base / "h-signed", {"WORKROOM_CONFIG": str(base / "signed-settings" / "config.toml")}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-signed"))})["id"]
        h.ok("POST", "/api/accounts", {"id": "si", "kind": "model", "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in"})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "si"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        results = lambda v: [bool(e["data"].get("is_error")) for e in v["events"] if e["kind"] == "tool_result"]
        last = lambda v: json.dumps(v["events"][-4:])[:900]

        t = h.new_task(project, "ten in a row", title="Signed", kind="si", start=True)
        v = answer_all(h, t)
        check(says(v)[-1:] == ["done"] and results(v) == [False] * 10 and len(server.asked) == 11,
              "ten answers in a row with a signed tool call: each call goes back with its signature, and the turn goes on to its end", last(v))
        used = next((x for x in h.ok("GET", "/api/usage?by=item&since=2020-01-01")["usage"] if x["item"] == t), {})
        check([used.get(k) for k in ("input_tokens", "output_tokens")] == [11 * 40, 11 * 20],
              "the turn's tokens are the ones the server said, with the thinking that only its total has", str(used))
        check("thought_signature" not in json.dumps(v) and "extra_content" not in json.dumps(v), "the signature is not shown")

        h.kill(signal.SIGTERM); h.start()
        before = len(server.asked)
        for text, count in (("two in one piece", 2), ("two in two pieces", 2)):
            had = len(results(h.task(t)))
            h.prompt(t, text)
            v = answer_all(h, t)
            check(says(v)[-1:] == ["done"] and results(v)[had:] == [False] * count,
                  f"{text}: two calls with no number are two calls, each with its own arguments", last(v))
        back = calls_of(server.asked[before]["messages"]) if len(server.asked) > before else []
        check(len(back) == 10 and all(c.get("extra_content") for c in back),
              "after a restart of Workroom the calls from before it still have their signatures", json.dumps(back)[:600])
        h.prompt(t, "one to refuse")
        v = answer_all(h, t, decision="deny")
        h.prompt(t, "once more")
        v = answer_all(h, t)
        check(says(v)[-2:] == ["done", "done"] and results(v)[-2:] == [True, False],
              "a call the person refused goes back with its signature too, and the conversation goes on", last(v))
        keys = {k for asked in server.asked for c in calls_of(asked["messages"]) for k in c}
        check(keys == {"id", "type", "function", "extra_content"}, "a request says nothing of where a signature came from", str(keys))

        # A call whose signature the server does not know any more: its own words end the turn, and the tools stay.
        last_call = calls_of(server.asked[-1]["messages"])[-1]["id"]
        kept, server.given[last_call] = server.given[last_call], {"google": {"thought_signature": "another"}}
        before = len(server.asked)
        h.prompt(t, "once more")
        v = answer_all(h, t)
        check(len(server.asked) == before + 1 and "missing a thought_signature" in last(v) and "does not take tools" not in json.dumps(v["events"]),
              "a refusal that speaks of a signature ends the turn in the server's own words, and is not taken for one of tools", last(v))
        server.given[last_call] = kept
        h.prompt(t, "once more")
        v = answer_all(h, t)
        check(says(v)[-1:] == ["done"] and results(v)[-1:] == [False], "the next turn has its tools still", last(v))

        # A provider known by name is asked at its real address, so here the program is run by itself, with each path.
        home = base / "moved-home"; home.mkdir(); (home / "README.md").write_text("# here\n")
        own, other = "/v1beta/openai/chat/completions", "/v1/chat/completions"
        sid, ended = asked_directly(home, server, own, ["once more"])
        elsewhere = SigningServer()
        try:
            elsewhere.signs = False
            for path in (other, None):
                ended += asked_directly(home, elsewhere, path, ["once more"], sid)[1]
            check([e.get("stopReason") for e in ended] == ["end_turn"] * 3 and {a["path"] for a in elsewhere.asked} == {other}
                  and len(calls_of(elsewhere.asked[-1]["messages"])) == 3 and not any("extra" in a["raw"] for a in elsewhere.asked),
                  "a conversation moved to another provider's path goes on, and that one is sent no word of the first one's part", str(ended)[:600])
        finally:
            elsewhere.close()
        ended = asked_directly(home, server, own, ["once more"], sid)[1]
        check([e.get("stopReason") for e in ended] == ["end_turn"] and calls_of(server.asked[-1]["messages"])[0].get("extra_content"),
              "moved back, the first provider gets its own part again", str(ended)[:600])

        # A server that sends no such part sees nothing of it.
        server.signs, before = False, len(server.asked)
        t = h.new_task(project, "two in two pieces", title="Not signed", kind="si", start=True)
        v = answer_all(h, t)
        check(says(v)[-1:] == ["done"] and len(server.asked) == before + 2 and not any("extra" in json.dumps(calls_of(a["messages"])) or "extra_content" in a["raw"] for a in server.asked[before:]),
              "a server that sends no part of its own with a call is sent requests without the word", last(v))
    finally:
        server.close()
