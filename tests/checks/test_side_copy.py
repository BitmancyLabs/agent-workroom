# seconds: 5
"""A side question's copy of a conversation costs little only while its request begins as the original's does.

The model's cache goes by the start of a request: the tools, then the system prompt, then the messages. This starts the
real Claude Code against a stand-in for the model on 127.0.0.1, as Workroom starts it, and holds the last request of a
conversation beside the first one of its copy (`--resume ID --fork-session`), part by part. The original has Workroom's
own tools and a tool server; the copy is given neither (`engine/aside.rs`). A task begun from an earlier message goes on
in such a copy too, cut where that message's turn began (`engine/from_message.rs`), and has Workroom's tools.

No account, no network and no real question is needed. It needs the program itself: the one in WORKROOM_REAL_CLAUDE, the
one a Workroom sandbox shows, or `claude` on the PATH. Without one every test here says that it was skipped.
"""
import glob
import http.server
import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHOWN = "/opt/workroom/agent/claude"
CLAUDE = os.environ.get("WORKROOM_REAL_CLAUDE") or (SHOWN if os.access(SHOWN, os.X_OK) else shutil.which("claude"))
WAIT = 60
SIDE = "What does this word mean?"


class Stand:
    """The model, and Workroom's own tools, on one port."""

    def __init__(self):
        self.asked, self.held, self.go = [], threading.Event(), threading.Event()
        stand = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def plain(self, status, body=b"", kind="application/json"):
                self.send_response(status)
                self.send_header("content-type", kind)
                self.send_header("content-length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_HEAD(self):
                self.plain(200)

            def do_GET(self):
                self.plain(405)

            def do_POST(self):
                body = self.rfile.read(int(self.headers.get("content-length", 0)))
                if self.path.startswith("/mcp"):
                    return stand.tool(self, json.loads(body))
                if "/v1/messages" not in self.path or "count_tokens" in self.path:
                    return self.plain(404, b"{}")
                stand.answer(self, json.loads(body))

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.go.set()
        self.server.shutdown()
        self.server.server_close()

    def tool(self, h, msg):
        """Workroom's own server: one tool, whose answer waits until the test lets it go."""
        if msg.get("id") is None:
            return h.plain(202)
        if msg["method"] == "initialize":
            result = {"protocolVersion": msg["params"]["protocolVersion"], "capabilities": {"tools": {}},
                      "serverInfo": {"name": "workroom", "version": "1"}, "instructions": "Workroom's own tools."}
        elif msg["method"] == "tools/list":
            result = {"tools": [{"name": n, "description": f"{n} of Workroom", "inputSchema": {"type": "object", "properties": {}}}
                                for n in ("run_check", "send_message")]}
        elif msg["method"] == "tools/call":
            self.held.set()
            self.go.wait(WAIT)
            result = {"content": [{"type": "text", "text": "the check passed"}]}
        else:
            result = {}
        h.plain(200, json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": result}).encode())

    def answer(self, h, req):
        n = len(self.asked)
        self.asked.append(req)
        last = json.dumps(req["messages"][-3:])
        calls = "CALL-THE-TOOL" in last and "the check passed" not in last and SIDE not in last
        h.send_response(200)
        h.send_header("content-type", "text/event-stream")
        h.send_header("connection", "close")
        h.end_headers()
        h.close_connection = True

        def say(kind, **data):
            h.wfile.write(f"event: {kind}\ndata: {json.dumps(dict(data, type=kind))}\n\n".encode())
            h.wfile.flush()

        used = {"input_tokens": 10, "output_tokens": 1, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}
        say("message_start", message={"id": f"msg_{n}", "type": "message", "role": "assistant", "model": req["model"],
                                      "content": [], "stop_reason": None, "stop_sequence": None, "usage": used})
        if calls:
            block = {"type": "tool_use", "id": f"toolu_{n}", "name": "mcp__workroom__run_check", "input": {}}
            say("content_block_start", index=0, content_block=block)
            say("content_block_delta", index=0, delta={"type": "input_json_delta", "partial_json": "{}"})
        else:
            say("content_block_start", index=0, content_block={"type": "text", "text": ""})
            say("content_block_delta", index=0, delta={"type": "text_delta", "text": f"<summary>answer {n}</summary>"})
        say("content_block_stop", index=0)
        say("message_delta", delta={"stop_reason": "tool_use" if calls else "end_turn", "stop_sequence": None}, usage={"output_tokens": 5})
        say("message_stop")


class Turn:
    """One start of the program, as `claude_argv` words it: its prompt on standard input, its requests answered."""

    def __init__(self, stand, folder, name, prompt, resume=None, copy=False, tools=True, search=True):
        work, conf = folder / name / "work", folder / name / "login"
        work.mkdir(parents=True, exist_ok=True)
        conf.mkdir(exist_ok=True)
        argv = [CLAUDE, "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                "--permission-prompt-tool", "stdio", "--model", "claude-opus-5-6"]
        if resume:
            argv += ["--resume", resume]
        if copy:
            argv += ["--fork-session"]
        argv += ["--append-system-prompt", "This turn only reads." if copy else "You are running inside Workroom.",
                 "--setting-sources", "user"]
        if tools:
            servers = {"workroom": {"type": "http", "url": f"{stand.url}/mcp", "timeout": 330000},
                       "docs": {"type": "stdio", "command": shutil.which("python3"), "env": {},
                                "args": [str(ROOT / "crates/workroom/tests/fake_mcp.py")]}}
            (folder / "servers.json").write_text(json.dumps({"mcpServers": servers}))
            argv += ["--mcp-config", str(folder / "servers.json")]
        argv += ["--strict-mcp-config"]
        env = {"PATH": os.environ["PATH"], "HOME": str(folder / name), "CLAUDE_CONFIG_DIR": str(conf), "TMPDIR": str(folder),
               "ANTHROPIC_BASE_URL": stand.url, "ANTHROPIC_API_KEY": "stand-in", "NO_PROXY": "127.0.0.1",
               "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "ENABLE_TOOL_SEARCH": "true" if search else "false"}
        self.child = subprocess.Popen(argv, cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.PIPE, text=True)
        self.id, self.result = "", None
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()
        self.send({"type": "user", "message": {"role": "user", "content": prompt}})

    def send(self, value):
        self.child.stdin.write(json.dumps(value) + "\n")
        self.child.stdin.flush()

    def read(self):
        for line in self.child.stdout:
            try:
                v = json.loads(line)
            except ValueError:
                continue
            self.id = v.get("session_id") or self.id
            if v.get("type") == "control_request" and v["request"].get("subtype") == "can_use_tool":
                self.send({"type": "control_response", "response": {"subtype": "success", "request_id": v["request_id"],
                           "response": {"behavior": "allow", "updatedInput": v["request"]["input"]}}})
            if v.get("type") == "result":
                self.result = v
                self.child.stdin.close()

    def end(self):
        self.reader.join(WAIT)
        if self.child.poll() is None:
            try:
                self.child.wait(5)
            except subprocess.TimeoutExpired:
                self.child.kill()
        err = self.child.stderr.read()
        self.child.stderr.close()
        self.child.stdout.close()
        assert self.result and not self.result.get("is_error"), f"no answer: {self.result} {err[-400:]}"
        return self


def bare(x):
    """Without the marks that say how far to keep the request: they move along with its end, and are no part of what is matched."""
    if isinstance(x, dict):
        return {k: bare(v) for k, v in x.items() if k != "cache_control"}
    return [bare(i) for i in x] if isinstance(x, list) else x


def as_blocks(message):
    """A message's words are sent as one text or as a list with one text, which the model reads as the same."""
    m = bare(message)
    if isinstance(m["content"], str):
        m["content"] = [{"type": "text", "text": m["content"]}]
    return json.dumps(m)


def differs(first, second):
    """What of `first` is not the start of `second`, by name; nothing when all of it is."""
    out = [k for k in sorted(set(first) | set(second)) if k not in ("messages", "metadata")
           and json.dumps(bare(first.get(k))) != json.dumps(bare(second.get(k)))]
    for i, m in enumerate(first["messages"]):
        if i >= len(second["messages"]) or as_blocks(m) != as_blocks(second["messages"][i]):
            out.append(f"message {i} of {len(first['messages'])}")
            break
    return out


@unittest.skipUnless(CLAUDE, "Claude Code is not here: set WORKROOM_REAL_CLAUDE to its program")
class TheCopysRequestBeginsAsTheOriginals(unittest.TestCase):
    def setUp(self):
        self.stand = Stand()
        self.folder = Path(tempfile.mkdtemp(prefix="side-copy-"))
        self.addCleanup(shutil.rmtree, self.folder, True)
        self.addCleanup(self.stand.close)

    def turn(self, *a, **how):
        return Turn(self.stand, self.folder, *a, **how)

    def last(self, since=0):
        """The newest request of the conversation itself: the program also asks small things beside it, without tools."""
        return [r for r in self.stand.asked[since:] if len(r.get("tools") or []) > 3][-1]

    def file_of(self, conversation):
        return Path(glob.glob(f"{self.folder}/task/login/projects/*/{conversation}.jsonl")[0])

    def copy(self, conversation, search=True, upto=None, tools=False):
        """Copy the conversation's file, all of it or its first `upto` bytes, and ask in the copy. Gives the copy's request."""
        file = self.file_of(conversation)
        text = file.read_bytes()
        to = self.folder / "side/login/projects" / file.parent.name
        to.mkdir(parents=True)
        (to / file.name).write_bytes(text[:upto or text.rindex(b"\n") + 1])
        since = len(self.stand.asked)
        side = self.turn("side", SIDE, resume=conversation, copy=True, tools=tools, search=search).end()
        self.assertNotEqual(side.id, conversation)
        self.assertEqual(file.read_bytes(), text, "the original's file changed")
        return self.last(since)

    def original(self, search=True):
        one = self.turn("task", "first words", search=search).end()
        self.turn("task", "second words", resume=one.id, search=search).end()
        return one.id

    def test_with_none_of_the_originals_tools(self):
        conversation = self.original()
        first = self.last()
        self.assertIn("mcp__workroom__run_check", json.dumps(first), "the original had Workroom's tools")
        self.assertIn("mcp__docs__echo", json.dumps(first), "the original had the tool server's")
        self.assertEqual(differs(first, self.copy(conversation)), [])

    def test_while_a_tool_of_the_original_runs(self):
        conversation = self.original()
        running = self.turn("task", "CALL-THE-TOOL", resume=conversation)
        self.assertTrue(self.stand.held.wait(WAIT), "the original's tool was called")
        first, file, size = self.last(), self.file_of(conversation), -1
        while size != file.stat().st_size:
            size = file.stat().st_size
            time.sleep(0.5)
        second = self.copy(conversation)
        self.assertEqual(differs(first, second), [])
        self.assertIsNone(running.child.poll(), "the original still runs")
        self.stand.go.set()
        running.end()
        self.assertNotIn(SIDE, file.read_text())
        self.assertIn("the check passed", json.dumps(self.last()["messages"]))

    def test_after_the_conversation_was_compacted(self):
        conversation = self.original()
        self.turn("task", "/compact", resume=conversation).end()
        self.turn("task", "words after it", resume=conversation).end()
        first = self.last()
        self.assertNotIn("second words", json.dumps(first["messages"][-1]))
        self.assertEqual(differs(first, self.copy(conversation)), [])

    def test_cut_where_a_later_turn_began(self):
        """What `conversation_file.rs` goes by: the file only grows, a turn's first line says that a message came in, and a
        copy that ends before that line knows all that was said until then and nothing after."""
        conversation = self.original()
        first, file = self.last(), self.file_of(conversation)
        before = file.read_bytes()
        for words in ("third words", "fourth words"):
            self.turn("task", words, resume=conversation).end()
        after = file.read_bytes()
        self.assertTrue(before.endswith(b"\n") and after.startswith(before), "the file only grew, by whole lines")
        came = json.loads(after[len(before):].splitlines()[0])
        self.assertEqual((came["type"], came.get("operation")), ("queue-operation", "enqueue"))
        second = self.copy(conversation, upto=len(before), tools=True)
        self.assertEqual(differs(first, second), [])
        said = json.dumps(second["messages"])
        self.assertTrue("second words" in said and "answer" in said)
        self.assertNotIn("third words", said)
        self.assertNotIn("fourth words", said)

    def test_without_tool_search_the_tools_differ(self):
        """Then the whole conversation is read anew: the page does not say that it is cheap (`cheap_again`, aside.rs)."""
        conversation = self.original(search=False)
        self.assertIn("tools", differs(self.last(), self.copy(conversation, search=False)))


if __name__ == "__main__":
    unittest.main()
