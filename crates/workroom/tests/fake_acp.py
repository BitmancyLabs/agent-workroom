#!/usr/bin/python3
"""A stand-in for an agent program that speaks the Agent Client Protocol (version 1) itself, as `agy acp` and
`copilot --acp --stdio` do, for the tests of this program. JSON-RPC 2.0, one message per line on standard input and
output. It calls no model and needs no network; it needs a sign-in only when told to.

What it does is written in the prompt, one command a line; other lines are ignored:
  say TEXT                 an answer in words, sent in two parts
  pid                      say a name made for this run and how many prompts it has answered (more than one when
                           Workroom keeps it ready between turns, `agent.warm_minutes`)
  think TEXT               a thought
  write PATH TEXT          ask to edit, and write the file if allowed
  agyedit PATH TEXT        ask to edit PATH as Antigravity CLI asks (`args` with `Path`, `Target` and `Replacement`, the
                           title `File PATH`, its `locations` and a diff), TEXT being the text to replace, and append a
                           line to the file if allowed
  askother TITLE|JSON      ask, as a call of kind other titled TITLE (`\\n` a line break), to do what JSON holds
  agybash WHY|COMMAND      ask to run COMMAND as Antigravity CLI asks (`CommandLine`, WHY as `toolSummary`, and how long
                           it waits), and run it if allowed
  writenow PATH TEXT       write the file without asking (as an agent in an "accept edits" mode would)
  bash COMMAND             ask to execute, and run it if allowed
  read PATH                ask to read, and say the first line if allowed
  getweb URL               get a page of the web without asking: a call of the kind `fetch`; `getwebno URL` fails to
  pibash COMMAND           run COMMAND without asking, sent as Pi's adapter (pi-acp 0.0.36) sends it: the call first
                           named `bash` with no input and a terminal, the command only in its title in later updates,
                           and what it printed only in the updates' `_meta.terminal_output`, ending with no text
  again N COMMAND          run COMMAND N times, one after another, without asking, each a call with its input, as an agent
                           that goes round does; `piagain N COMMAND` sends each as `pibash` does
  waitfor NAME             wait until the check that runs this puts a file NAME in the working folder (flowlib's
                           Workroom.go), and take it away
  piask                    ask the model server one thing as Pi does, by the model list and the settings Workroom wrote
                           and at the conversation's thinking level (`pi_model`), and say what it answered
  pilevel                  say the conversation's thinking level, and the ones that were set in it
  piread PATH              read PATH without asking, sent as Pi's adapter sends it: named `read` with no input, the
                           input in updates (first a part of it, `partialArgs`), the first line as the answer
  pisay TEXT               say TEXT as Pi says a message with Workroom's extension: the extension's two marked lines
                           around it (`_meta.piAcp.notify`), and no line end after it
  pisilent                 a message as Pi sends it that has no words in it
  /notice TEXT             (the prompt's first word) a command an extension of Pi's answers with a notice, without the model
  pinote TEXT              what the adapter says itself, as it sends it: a part of the answer with no mark
  pihalf A|TEXT|B          the message A B, with a marked note of an extension's, TEXT, in the middle of it
  messages A|B             two messages with nothing between them but their ids (`messageId`)
  cutoff TEXT              say TEXT and end the turn as an agent whose reply reached its model's length limit does
                           (stopReason max_tokens), and every later turn of the conversation the same way; with
                           `cutoff once TEXT`, the next turn says "went on after the cut" and goes on as asked
  /compact                 (the prompt's first word) summarise the conversation as Pi's adapter does: a reply that says so,
                           and no usage_update after it
  steplimit TEXT           say TEXT and end the turn as an agent that made the most requests it makes in one turn does
                           (stopReason max_turn_requests)
  plan A|B                 send a plan with two entries
  argv                     say the arguments it was started with and what Workroom offered at `initialize`
  preamble                 say, on one line, what the prompt's text holds ahead of the person's request (Workroom's
                           note and the project's instructions, on the first prompt of a conversation)
  env NAME                 say the value of a variable
  signin                   say whether the sign-in link in its home folder leads to a file it can read
  blocks                   say what kinds of parts the prompt had (an image with its type, a resource link with its
                           name) and the model, thinking level and mode its conversation is set to
  attached                 say the files and pictures the prompt's text says were attached, and for each saved in the
                           working folder whether it is there and its size
  itemfiles                say as JSON which of the item's files Workroom's own line named (`told`), and what is in the
                           folder of attached files, each with its bytes as base64 (`there`)
  cost AMOUNT [UNIT]       this turn costs so much: the report after the prompt (usage_update) then names what the
                           conversation has cost so far, in UNIT (USD when left out). Without it no cost is reported
  used WAY IN OUT READ     one request to its model read IN tokens anew and READ from a cache, and wrote OUT; said as the
                           program WAY says it: `copilot` (a line in its own folder at once, and the answer names the
                           total since the program was started, the cached ones part of the input), `hermes` (that
                           answer alone), `antigravity` (the turn's total in a usage_update, and in the answer),
                           `pi` (a marked line of Workroom's extension) or `turn` (the turn's own, in the answer)
  after                    what `used antigravity` said last is said once more after the answer, with a new title
  vanish FILE              write one more line to FILE, say nothing, and end at once, as one the system ended
  vanishmute FILE          the same before it has said anything of the turn, not even that it began, and by itself, with
                           code 1
  mcp                      say which MCP servers its conversation was opened with (`mcpServers` of `session/new` or
                           `session/load`)
  net HOST PORT            ask the sandbox's proxy for a tunnel to HOST:PORT, and say its answer
  bindport PORT            try to take 127.0.0.1:PORT and say `held` or `free`, as a Node debugger would on SIGUSR1
  selfmode MODE            change its own mode to MODE, as an agent may at any time (current_mode_update), and go on
  asked                    say what the turn asked, whole, with what Workroom put before the person's words
  silent                   end the turn without a word, as Antigravity CLI did after a refused command
  stoponno                 the turn's `read`, `bash` and `write` lines are asked for one after another, saying nothing;
                           once one is refused, the ones after it are dropped (each a call that failed with nothing in
                           it) and the turn ends without a word, as Antigravity CLI 1.6 does after a "no", whoever
                           said it (a person or a rule of Workroom's)
  stubborn                 with stoponno: every later prompt of the conversation runs this prompt's stoponno lines
                           again, so the agent stops on the same refusal after it was told why
  only TEXT                the whole answer is TEXT and nothing else, as Copilot CLI sends a failed request to its
                           model service ("Error: You have exceeded your monthly quota ...")
  agylimit TEXT            the first time in a conversation: end the turn with TEXT as its own message (messageId)
                           and an ordinary end_turn, as Antigravity CLI sends a quota warning
  spent TEXT               the same, until an agent that took the item over from another account is asked: the whole
                           prompt is then answered as if this line were not there
  wr TOOL JSON             call Workroom's own tool TOOL with the input JSON on the `workroom` server its conversation
                           was opened with (streamable HTTP: initialize, the initialized notice, then tools/call), as
                           an agent calls a remote tool it was given without asking, and say what it said
  wrgive SECONDS TOOL JSON the same, giving up on the call after SECONDS, as an MCP client with a short timeout does
  mcpcall SERVER TOOL TEXT call the tool TOOL of the server SERVER with {"text": TEXT}, with no question of its own, and
                           say what it answered; TOOL `list` says the server's tools
Its conversations are kept in its home folder, so `session/load` continues the count of turns, and an unknown id is an error, as with a real agent.
It offers config options (models fast and smart, thinking low and high, modes default, plan and never-ask) and two
commands, and takes images; after each prompt it reports how full its conversation is (12000 tokens a turn, of
128000); started with `--old-lists`, it offers models and modes the older way instead (`models` and
`modes`, set with `session/set_model` and `session/set_mode`); started with `--lists-twice`, it lists its first model a
second time under another name, as Copilot CLI lists "Auto". Every setting it is asked for is said in a line of its
standard error. Started with `--sign-in PATH` (a path below its home folder), `session/new` refuses unless that file can be read, as a
real agent that is not signed in does. Started with `--mcp-http`, it says at `initialize` that it takes MCP servers
over HTTP (`mcpCapabilities.http`); every ACP agent takes one that is a program. Started with `--slow-init`, it waits
three seconds before it answers `initialize`, so a test can change the settings while a turn starts. Started with
`--no-images`, it says at `initialize` that it takes no images (`promptCapabilities.image` false), as an agent on a
model that reads none does. Started with
`--empty-mcp-config`, it writes an empty `.gemini/config/mcp_config.json` in its home folder as it starts, as
Antigravity CLI does each time. Started with `--asks-on-load`, it sends its commands and a request of its own
(`fs/read_text_file`) after the conversation it sends again and before its answer to `session/load`.
"""
import json, os, subprocess, sys, threading, time, uuid

args = sys.argv[1:]
home = os.environ.get("HOME", "/tmp")
sign_in = args[args.index("--sign-in") + 1] if "--sign-in" in args else None
steer_mode = args[args.index("--steer-mode") + 1] if "--steer-mode" in args else "inject"
steer_gate = args[args.index("--steer-gate") + 1] if "--steer-gate" in args else None
pending_steer = []
steer_seen = 0
out_lock = threading.Lock()
store = os.path.join(home, ".fake-acp")
os.makedirs(store, exist_ok=True)
if "--empty-mcp-config" in args:
    os.makedirs(os.path.join(home, ".gemini", "config"), exist_ok=True)
    open(os.path.join(home, ".gemini", "config", "mcp_config.json"), "w").close()
offered = {}
# What this run has done, apart from its conversations: the prompts it answered.
run = {"prompts": 0, "id": uuid.uuid4().hex[:8], "used": [0, 0, 0]}
old_lists = "--old-lists" in args
config = {"model": "fast", "think": "low", "mode": "default"}
conversation = None
mcp_given = []
next_id = 1000


def out(obj):
    with out_lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def update(sid, u):
    out({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": u}})


def save():
    # Replaced whole, so a stand-in killed while it writes leaves the last conversation, not an empty file.
    path = os.path.join(store, conversation["id"] + ".json")
    with open(path + f".{os.getpid()}.tmp", "w") as f:
        json.dump(conversation, f)
    os.replace(path + f".{os.getpid()}.tmp", path)


def say(sid, text):
    # ACP version 1 does not mark where one message ends: parts that come one after another are one message.
    text += "\n"
    half = len(text) // 2
    for part in (text[:half], text[half:]):
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": part}})


def a_part(sid, text, **more):
    update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, **more})


def pi_notice(sid, text):
    """What an extension of Pi's tells the person, as pi-acp sends it from 0.0.32."""
    a_part(sid, text, _meta={"piAcp": {"notify": {"level": "info"}}})


def pi_message(sid, *parts):
    """A message of the model's as Pi sends it with Workroom's extension. A part that is a list is a notice."""
    pi_notice(sid, "workroom: the model writes")
    for one in parts:
        pi_notice(sid, one[0]) if isinstance(one, list) else a_part(sid, one)
    pi_notice(sid, "workroom: the model has written")


def used(sid, way, tokens):
    """One request to the model, said as the program `way` says it at once. What its answer names is kept in `run`."""
    if way in ("antigravity", "turn") and run.get("turn") != run["prompts"]:
        run["used"] = [0, 0, 0]
    run.update(way=way, turn=run["prompts"], used=[a + b for a, b in zip(run["used"], tokens)])
    fresh, wrote, cached = tokens
    if way == "copilot":
        folder = os.path.join(home, ".copilot", "session-state", sid)
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, "events.jsonl"), "a") as f:
            f.write(json.dumps({"type": "session.usage_record", "data": {"usage": {
                "model": "stand-in-gpt", "inputTokens": fresh + cached, "outputTokens": wrote, "cacheReadTokens": cached, "cacheWriteTokens": 0}}}) + "\n")
        update(sid, {"sessionUpdate": "usage_update", "used": fresh + cached + wrote, "size": 128_000})
    elif way == "antigravity":
        update(sid, {"sessionUpdate": "usage_update", "used": sum(tokens), "size": 128_000, "_meta": {"antigravity": {"turnUsage": usage()}}})
    elif way == "pi":
        pi_notice(sid, "workroom: the model used " + json.dumps({"input": fresh, "output": wrote, "cacheRead": cached, "cacheWrite": 0}))


def usage():
    """The `usage` of an answer, as the program says it."""
    fresh, wrote, cached = run["used"]
    beside = run["way"] in ("antigravity", "turn")
    return {"inputTokens": fresh if beside else fresh + cached, "outputTokens": wrote, "cachedReadTokens": cached, "cachedWriteTokens": 0,
            "thoughtTokens": min(wrote, 3), "totalTokens": fresh + wrote + cached}


def ask(sid, kind, title, raw, extra=None):
    """Show a tool call, then ask about it (with `extra` fields in the call). Returns (tool call id, allowed)."""
    global next_id
    tid = "call_" + uuid.uuid4().hex[:10]
    update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": title, "kind": kind, "status": "pending", "rawInput": raw})
    next_id += 1
    rid = next_id
    options = [{"optionId": "ok-once", "name": "Allow", "kind": "allow_once"},
               {"optionId": "ok-always", "name": "Always allow", "kind": "allow_always"},
               {"optionId": "no-once", "name": "Reject", "kind": "reject_once"}]
    out({"jsonrpc": "2.0", "id": rid, "method": "session/request_permission",
         "params": {"sessionId": sid, "toolCall": {"toolCallId": tid, "title": title, "kind": kind, "rawInput": raw, **(extra or {})}, "options": options}})
    while True:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("id") == rid and "method" not in msg:
            outcome = (msg.get("result") or {}).get("outcome") or {}
            return tid, outcome.get("outcome") == "selected" and outcome.get("optionId", "").startswith("ok-")
        handle(msg)


def done(sid, tid, text, failed=False):
    update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "failed" if failed else "completed",
                 "content": [{"type": "content", "content": {"type": "text", "text": text}}]})


def options():
    sel = lambda cid, name, cat, values: {"id": cid, "name": name, "category": cat, "type": "select", "currentValue": config[cid],
                                          "options": [{"value": v, "name": v.capitalize()} for v in values]}
    model = sel("model", "Model", "model", ["fast", "smart"])
    if "--lists-twice" in args:
        model["options"].insert(1, {"value": "fast", "name": "Fast again"})
    return [model, sel("think", "Thinking", "thought_level", ["low", "high"]),
            sel("mode", "Mode", "mode", ["default", "plan", "never-ask"])]


PI_LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max"]


def pi_model():
    """As Pi with its adapter from 0.0.33: the model it runs on, by what Workroom wrote in its list and settings, with
    `levels`, the ones Pi offers for it. A file `own-provider.json` beside the adapter's package stands for a launcher that
    brings its own provider and reads no list. None for a stand-in that is no such Pi: its adapter says no version."""
    package = os.path.join(os.path.dirname(os.path.dirname(os.path.realpath(__file__))), "package.json")
    if not (os.environ.get("PI_ACP_PI_COMMAND") and os.path.exists(package)):
        return None
    own = os.path.join(os.path.dirname(package), "own-provider.json")
    if os.path.exists(own):
        with open(own) as f:
            return {"start": "medium", **json.load(f)}
    with open(os.path.join(home, ".pi", "agent", "models.json")) as f:
        provider = json.load(f)["providers"]["workroom"]
    with open(os.path.join(home, ".pi", "agent", "settings.json")) as f:
        start = json.load(f).get("defaultThinkingLevel", "medium")
    model, words = provider["models"][0], provider["models"][0].get("thinkingLevelMap", {})
    # Null hides a level, and the last two are there only when the list names them.
    levels = [l for l in PI_LEVELS if words.get(l, None if l in ("xhigh", "max") else l) is not None] if model.get("reasoning") else ["off"]
    return {"id": "workroom/" + model["id"], "levels": levels, "start": start, "model": model, "url": provider["baseUrl"], "key": provider["apiKey"]}


def pi_level(pi):
    """The conversation's level: the one it was last at, also in a later run, else the settings'; the nearest one offered."""
    level = conversation.setdefault("level", pi["start"])
    if level not in pi["levels"]:
        at = PI_LEVELS.index(level)
        level = conversation["level"] = next((l for l in PI_LEVELS[at:] if l in pi["levels"]), None) or next(l for l in reversed(PI_LEVELS[:at]) if l in pi["levels"])
    save()
    return level


def pi_options(pi):
    return [{"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": pi["id"], "options": [{"value": pi["id"], "name": pi["id"]}]},
            {"id": "thought_level", "name": "Thinking", "category": "thought_level", "type": "select", "currentValue": pi_level(pi),
             "options": [{"value": l, "name": f"Thinking: {l}"} for l in pi["levels"]]}]


def pi_kwargs(model, level):
    """What Pi puts into `chat_template_kwargs` at this level (buildChatTemplateKwargs in Pi's openai-completions.ts)."""
    out, thinks, words = {}, level != "off", model.get("thinkingLevelMap", {})
    if model.get("compat", {}).get("thinkingFormat") != "chat-template":
        return out
    for name, value in model["compat"].get("chatTemplateKwargs", {}).items():
        if isinstance(value, dict):
            if not thinks and value.get("omitWhenOff"):
                continue
            value = thinks if value["$var"] == "thinking.enabled" else words.get(level, level if thinks else None)
        if value is not None:
            out[name] = value
    return out


def pi_ask():
    """One request to the model as Pi sends it, at the conversation's level."""
    import urllib.request
    pi = pi_model()
    model, level = pi["model"], pi_level(pi)
    compat, thinks = model.get("compat", {}), model.get("reasoning")
    body = {"model": model["id"], "messages": [{"role": "developer" if thinks and compat.get("supportsDeveloperRole") is not False else "system", "content": "s"},
                                               {"role": "user", "content": "hi"}]}
    if thinks and level != "off" and compat.get("supportsReasoningEffort") is not False:
        body["reasoning_effort"] = level
    kwargs = pi_kwargs(model, level)
    if kwargs:
        body["chat_template_kwargs"] = kwargs
    request = urllib.request.Request(pi["url"] + "/chat/completions", json.dumps(body).encode(),
                                     {"content-type": "application/json", "authorization": "Bearer " + pi["key"]})
    with urllib.request.urlopen(request, timeout=10) as r:
        return json.load(r)["choices"][0]["message"]["content"]


def offer():
    pi = pi_model()
    if pi:
        # The levels a second time, as modes, as pi-acp does.
        return {"configOptions": pi_options(pi), "modes": {"currentModeId": pi_level(pi), "availableModes": [{"id": l, "name": f"Thinking: {l}"} for l in pi["levels"]]}}
    if old_lists:
        return {"models": {"currentModelId": config["model"], "availableModels": [{"modelId": m, "name": m.capitalize()} for m in ("fast", "smart")]},
                "modes": {"currentModeId": config["mode"], "availableModes": [{"id": m, "name": m} for m in ("default", "plan", "never-ask")]}}
    return {"configOptions": options()}


def workroom_call(name, arguments, timeout, of="workroom"):
    """One call of a tool on the server `of` that it was given, over HTTP or as a program, or (as Pi's adapter, which
    passes no server on) that the launcher it starts was given; what to say."""
    import http.client, select, subprocess, urllib.parse
    given = mcp_given
    launcher = os.environ.get("PI_ACP_PI_COMMAND")
    if launcher and not given:
        # The stand-in launcher says the words it was started with: the extension that brings the tools is one.
        words = json.loads(subprocess.run([launcher, "--mode", "rpc"], capture_output=True, text=True).stdout or "[]")
        if "-e" in words:
            with open(os.path.join(os.path.dirname(words[words.index("-e") + 1]), "servers.json")) as f:
                given = json.load(f)
    server = next((s for s in given if s.get("name") == of), None)
    if server is None:
        return f"no {of} server was given"
    headers = {"content-type": "application/json", "accept": "application/json, text/event-stream"}
    if server.get("type") == "http":
        where = urllib.parse.urlsplit(server["url"])
        conn = http.client.HTTPConnection(where.hostname, where.port, timeout=timeout)
        close = conn.close
        def post(body):
            conn.request("POST", where.path, json.dumps(body), headers)
            r = conn.getresponse()
            data = r.read()
            return r.status, (json.loads(data) if data else None)
    else:
        env = {**os.environ, **{v["name"]: v["value"] for v in server["env"]}}
        program = subprocess.Popen([server["command"], *server["args"]], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        def close():
            program.stdin.close(); program.wait()
        def post(body):
            program.stdin.write(json.dumps(body).encode() + b"\n"); program.stdin.flush()
            if "id" not in body:
                return 202, None
            if not select.select([program.stdout], [], [], timeout)[0]:
                raise OSError("timed out")
            line = program.stdout.readline()
            return (200, json.loads(line)) if line else (0, None)
    try:
        status, init = post({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                             "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}}})
        if status != 200 or "result" not in (init or {}):
            return f"initialize: {status} {init}"
        headers["mcp-protocol-version"] = init["result"]["protocolVersion"]
        post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        if name == "list":
            status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            return "tools: " + ", ".join(t["name"] for t in ((said or {}).get("result") or {}).get("tools", []))
        status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
        result = (said or {}).get("result") or {}
        text = "".join(p.get("text", "") for p in result.get("content", [])) or f"{status} {said}"
        return ("error: " if result.get("isError") else "") + text
    except (OSError, ValueError) as e:
        return f"gave up on the call: {e}"
    finally:
        close()


def stop_on_no(sid, prompt):
    """The `stoponno` turn: no words, and nothing more after a refusal but the calls it drops."""
    refused = False
    for raw in prompt.split("\n"):
        verb, _, rest = raw.strip().partition(" ")
        if verb not in ("read", "bash", "write"):
            continue
        kind, title, given = {"read": ("read", f"Read {rest}", {"Path": rest}),
                              "bash": ("execute", rest, {"CommandLine": rest}),
                              "write": ("edit", f"Write {rest.partition(' ')[0]}", {"Path": rest.partition(" ")[0]})}[verb]
        if refused:
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": title, "kind": kind, "status": "pending", "rawInput": given})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "failed"})
            continue
        tid, ok = ask(sid, kind, title, given)
        if not ok:
            done(sid, tid, f"permission check failed for {title}", True)
            refused = True
        elif verb == "read":
            try:
                done(sid, tid, open(rest).readline().strip())
            except OSError as e:
                done(sid, tid, str(e), True)
        elif verb == "bash":
            r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
            done(sid, tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0)
        else:
            name, _, text = rest.partition(" ")
            open(os.path.join(os.getcwd(), name), "w").write(text + "\n")
            done(sid, tid, f"wrote {name}")


def agy_edit(sid, rest):
    """Ask to edit as Antigravity CLI does; returns (tool call id, allowed, path)."""
    name, _, text = rest.partition(" ")
    path = os.path.join(os.getcwd(), name)
    args = {"Path": path, "Target": text, "Replacement": text + " (changed)"}
    tid, ok = ask(sid, "edit", f"File {name}", args, extra={"name": "edit_file", "args": args, "locations": [{"path": path}],
                  "content": [{"type": "diff", "path": path, "oldText": text, "newText": args["Replacement"]}]})
    return tid, ok, path


def run_prompt(msg):
    global next_id, steer_mode, steer_gate
    sid = msg["params"]["sessionId"]
    blocks = msg["params"]["prompt"]
    prompt = "".join(p.get("text", "") for p in blocks if p.get("type") == "text")
    conversation["turns"] += 1
    run["prompts"] += 1
    conversation["prompts"].append(prompt)
    save()
    if any(l.strip() == "silent" for l in prompt.split("\n")):
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    if conversation.get("stubborn"):
        prompt = conversation["stubborn"]
    if any(l.strip() == "stoponno" for l in prompt.split("\n")):
        if any(l.strip() == "stubborn" for l in prompt.split("\n")):
            conversation["stubborn"] = prompt
            save()
        stop_on_no(sid, prompt)
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    # Its own command to summarise the conversation, as Pi's adapter takes it: only when the prompt starts with it. The
    # model reads the conversation (a pause), the reply says so, and no count of how full it is now follows.
    if prompt.startswith("/compact"):
        time.sleep(1)
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Compaction completed.\nTokens before: " + str(12_000 * conversation["turns"])}})
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    if prompt.startswith("/notice "):
        pi_notice(sid, prompt.split(" ", 1)[1])
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    if "The person moved this item from" in prompt:
        prompt = "\n".join(l for l in prompt.split("\n") if not l.strip().startswith("spent "))
    only = [l.strip().split(" ", 1)[1] for l in prompt.split("\n") if l.strip().startswith(("only ", "spent "))]
    if only:
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": only[0]}})
        out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
        return
    for line in prompt.split("\n"):
        if line.strip().startswith("vanishmute "):
            with open(line.strip().split(" ", 1)[1], "a") as f:
                f.write("done\n")
            os._exit(1)
    last = f"turn {conversation['turns']} of this conversation" + (" (loaded)" if conversation.get("loaded") else "")
    say(sid, last)
    # A conversation whose reply was cut off (`cutoff`): asked to go on, it is cut again, or goes on once.
    cutting = conversation.get("cutting")
    if cutting and not any(l.strip().startswith("cutoff") for l in prompt.split("\n")):
        if cutting == "always":
            say(sid, "cut again")
            out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "max_tokens"}})
            return
        conversation["cutting"] = None
        save()
        say(sid, "went on after the cut")
    # A quick check made of a person's sentences: as in fake_claude.py.
    if "quick-check/rules.py" in prompt and os.path.exists(".stand-in-turns.json"):
        prompt += "".join("\n" + line for line in dict(enumerate(json.load(open(".stand-in-turns.json")), 1)).get(conversation["turns"], []))
    lines = []
    for raw in prompt.split("\n"):
        verb, _, rest = raw.strip().partition(" ")
        times, _, command = rest.partition(" ")
        lines += [f"pibash {command}"] * int(times) if verb == "piagain" else [raw]
    for raw in lines:
        line = raw.strip()
        verb, _, rest = line.partition(" ")
        if verb == "again":
            times, _, command = rest.partition(" ")
            for _ in range(int(times)):
                tid = "call_" + uuid.uuid4().hex[:10]
                update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": command, "kind": "execute", "status": "in_progress", "rawInput": {"command": command}})
                r = subprocess.run(["/bin/sh", "-c", command], capture_output=True, text=True)
                done(sid, tid, r.stdout + r.stderr, r.returncode != 0)
            last = f"asked {times} times"; say(sid, last)
        elif verb == "steermode":
            steer_mode = rest.strip()
        elif verb == "steergate":
            steer_gate = rest.strip()
        elif verb == "steercount":
            say(sid, f"steer_seen: {steer_seen}")
        elif verb == "waitfor":
            while not os.path.exists(rest):
                time.sleep(0.05)
            os.remove(rest)
            if steer_mode != "inject_silent":
                while pending_steer:
                    say(sid, f"steered: {pending_steer.pop(0)}")
        elif verb == "say":
            last = rest; say(sid, rest)
        elif verb == "agylimit":
            if not conversation.get("agylimit"):
                conversation["agylimit"] = True
                save()
                update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": f"\n{rest}\n"}, "messageId": f"step-{conversation['turns']}"})
                out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
                return
        elif verb == "pisay":
            half = len(rest) // 2
            pi_message(sid, rest[:half], rest[half:])
        elif verb == "piask":
            say(sid, "the model said: " + pi_ask())
        elif verb == "pilevel":
            say(sid, f"level {pi_level(pi_model())}, set: {conversation.get('set', [])}")
        elif verb == "pisilent":
            pi_message(sid)
        elif verb == "pinote":
            a_part(sid, rest)
        elif verb == "pihalf":
            before, note, after = rest.split("|")
            pi_message(sid, before, [note], after)
        elif verb == "messages":
            for n, text in enumerate(rest.split("|")):
                a_part(sid, text[:3], messageId=f"m{n}")
                a_part(sid, text[3:], messageId=f"m{n}")
        elif verb == "pid":
            last = f"process {run['id']}, prompt {run['prompts']} of this run"; say(sid, last)
        elif verb == "think":
            update(sid, {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": rest}})
        elif verb in ("write", "writenow"):
            name, _, text = rest.partition(" ")
            path = os.path.join(os.getcwd(), name)
            if verb == "write":
                tid, ok = ask(sid, "edit", f"Write {name}", {"path": path, "content": text})
            else:
                tid, ok = "call_" + uuid.uuid4().hex[:10], True
                update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": f"Write {name}", "kind": "edit", "status": "in_progress", "rawInput": {"path": path}})
            if ok:
                try:
                    os.makedirs(os.path.dirname(path), exist_ok=True)
                    open(path, "w").write(text + "\n")
                    done(sid, tid, f"wrote {path}"); last = f"wrote {name}"
                except OSError as e:
                    done(sid, tid, f"could not write: {e}", True); last = f"could not write {name}: {e}"
            else:
                done(sid, tid, "refused", True); last = f"not allowed to write {name}"
            say(sid, last)
        elif verb in ("piconfirm", "askother"):
            # A Pi extension's confirm, as the pi-acp adapter asks it: no tool call first, id pi-ui-N, kind other,
            # the extension's title and message in rawInput, and Yes / No.
            title, _, message = (p.strip() for p in rest.partition("|"))
            given = {"method": "confirm", "title": title, "message": message}
            if verb == "askother":
                title, given = title.replace("\\n", "\n"), json.loads(message)
            next_id += 1
            rid = next_id
            out({"jsonrpc": "2.0", "id": rid, "method": "session/request_permission",
                 "params": {"sessionId": sid, "toolCall": {"toolCallId": f"pi-ui-{rid}", "title": title, "kind": "other", "status": "pending", "rawInput": given},
                            "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}]}})
            while True:
                got = read()
                if got is None:
                    sys.exit(0)
                if got.get("id") == rid and "method" not in got:
                    outcome = (got.get("result") or {}).get("outcome") or {}
                    break
                handle(got)
            last = f"{title}: " + ("confirmed" if outcome.get("optionId") == "yes" else "declined"); say(sid, last)
        elif verb == "pigiveup":
            # A Pi extension's confirm held inside the command it is about, given up after a few seconds as Pi gives
            # up after a minute: the command ends refused, and the question is never answered.
            import select
            title, _, message = (p.strip() for p in rest.partition("|"))
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": "bash", "kind": "execute", "status": "pending",
                         "rawInput": {"command": message}})
            next_id += 1
            rid = next_id
            out({"jsonrpc": "2.0", "id": rid, "method": "session/request_permission",
                 "params": {"sessionId": sid, "toolCall": {"toolCallId": f"pi-ui-{rid}", "title": title, "kind": "other", "status": "pending",
                                                           "rawInput": {"method": "confirm", "title": title, "message": message}},
                            "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}]}})
            answered = False
            while not answered and select.select([sys.stdin], [], [], 3)[0]:
                got = read()
                if got is None:
                    sys.exit(0)
                if got.get("id") == rid and "method" not in got:
                    answered = True
                else:
                    handle(got)
            done(sid, tid, "permission-gate: user declined", True)
            last = f"{title}: " + ("answered" if answered else "gave up"); say(sid, last)
        elif verb == "agyedit":
            tid, ok, path = agy_edit(sid, rest)
            if ok:
                open(path, "a").write(rest.partition(" ")[2] + "\n")
                done(sid, tid, f"edited {path}"); last = f"edited {rest.partition(' ')[0]}"
            else:
                done(sid, tid, "refused", True); last = f"not allowed to edit {rest.partition(' ')[0]}"
            say(sid, last)
        elif verb in ("bash", "agybash"):
            why, _, rest = rest.partition("|") if verb == "agybash" else ("", "", rest)
            tid, ok = ask(sid, "execute", rest, {"CommandLine": rest, "WaitMsBeforeAsync": 5000, "toolSummary": why} if why else {"command": rest})
            if ok:
                r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
                done(sid, tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0); last = f"ran: {rest}"
            else:
                done(sid, tid, "refused", True); last = "not allowed to run it"
            if steer_mode != "inject_silent":
                say(sid, last)
                if pending_steer:
                    say(sid, f"steered: {pending_steer.pop(0)}")
        elif verb == "read":
            tid, ok = ask(sid, "read", f"Read {rest}", {"path": rest})
            if ok:
                try:
                    first = open(rest).readline().strip()
                    done(sid, tid, first); last = f"read: {first}"
                except OSError as e:
                    done(sid, tid, str(e), True); last = f"could not read: {e}"
            else:
                done(sid, tid, "refused", True); last = "not allowed to read it"
            say(sid, last)
        elif verb == "pibash":
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": "bash", "kind": "execute", "status": "pending",
                         "content": [{"type": "terminal", "terminalId": tid}], "_meta": {"terminal_info": {"terminal_id": tid, "cwd": os.getcwd()}}})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "title": rest[: len(rest) // 2], "kind": "execute", "status": "pending"})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "title": rest, "kind": "execute", "status": "pending"})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "title": rest, "kind": "execute", "status": "in_progress"})
            r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
            printed = r.stdout + r.stderr
            for part in (printed[: len(printed) // 2], printed[len(printed) // 2:]):
                if part:
                    update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "in_progress",
                                 "_meta": {"terminal_output": {"terminal_id": tid, "data": part}}})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "failed" if r.returncode else "completed",
                         "_meta": {"terminal_exit": {"terminal_id": tid, "exit_code": r.returncode, "signal": None}}})
            last = f"pi ran: {rest}"; say(sid, last)
        elif verb == "piread":
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": "read", "kind": "read", "status": "pending"})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "pending", "rawInput": {"partialArgs": '{"path": "' + rest[:2]}})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "pending", "rawInput": {"path": rest},
                         "locations": [{"path": os.path.join(os.getcwd(), rest)}]})
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": tid, "status": "in_progress", "rawInput": {"path": rest}})
            try:
                first = open(rest).readline().strip()
                done(sid, tid, first); last = f"pi read: {first}"
            except OSError as e:
                done(sid, tid, str(e), True); last = f"could not read: {e}"
            say(sid, last)
        elif verb in ("getweb", "getwebno"):
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": f"Fetching {rest}", "kind": "fetch", "status": "pending", "rawInput": {"url": rest}})
            done(sid, tid, "what the page says" if verb == "getweb" else "no network", verb == "getwebno")
        elif verb == "cutoff":
            once, _, text = rest.partition(" ")
            conversation["cutting"] = "once" if once == "once" else "always"
            save()
            say(sid, text if once == "once" else rest)
            out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "max_tokens"}})
            return
        elif verb == "steplimit":
            say(sid, rest)
            out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "max_turn_requests"}})
            return
        elif verb == "selfmode":
            config["mode"] = rest
            update(sid, {"sessionUpdate": "current_mode_update", "currentModeId": rest})
            time.sleep(1)
        elif verb == "plan":
            update(sid, {"sessionUpdate": "plan", "entries": [{"content": c, "priority": "medium", "status": "pending"} for c in rest.split("|")]})
        elif verb == "blocks":
            kinds = [p["type"] + (f" {p['mimeType']}" if p["type"] == "image" else f" {p.get('name')}" if p["type"] == "resource_link" else "") for p in blocks]
            last = f"parts: {', '.join(kinds)}; model {config['model']}, thinking {config['think']}, mode {config['mode']}"; say(sid, last)
        elif verb == "attached":
            found = []
            for line in prompt.split("\n"):
                head = next((h for h in ("[File attached by the person: ", "[Picture attached by the person: ") if line.startswith(h)), None)
                if head is None:
                    continue
                name = line[len(head):].split(",")[0].split("]")[0].rstrip(".")
                if " saved in your working folder at " in line:
                    path = line.split(" saved in your working folder at ", 1)[1].split(" (", 1)[0]
                    full = os.path.join(os.getcwd(), path)
                    found.append(f"{name} at {path}: " + (f"{os.path.getsize(full)} bytes" if os.path.isfile(full) else "missing"))
                else:
                    found.append(f"{name} in the message")
            last = "attached: " + ("; ".join(found) or "none"); say(sid, last)
        elif verb == "itemfiles":
            import base64, re
            told = re.findall(r"`\.workroom/attachments/([^`]+)`", "\n".join(l for l in prompt.split("\n") if "Files the person attached to this item" in l))
            folder = os.path.join(os.getcwd(), ".workroom", "attachments")
            files = [n for n in (sorted(os.listdir(folder)) if os.path.isdir(folder) else []) if n != ".gitignore" and os.path.isfile(os.path.join(folder, n))]
            held = {n: base64.b64encode(open(os.path.join(folder, n), "rb").read()).decode() for n in files}
            last = "item files " + json.dumps({"told": told, "there": held}); say(sid, last)
        elif verb == "mcp":
            last = "mcp servers: " + (", ".join(f"{s.get('name')} ({s.get('type', 'stdio')} {s.get('command') or s.get('url')})" for s in mcp_given) or "none")
            say(sid, last)
        elif verb == "preamble":
            last = "preamble: " + prompt.split("[The person's request]")[0].replace("\n", " "); say(sid, last)
        elif verb == "asked":
            last = "asked: " + prompt.split("[The person's request]")[-1].replace("\n", " "); say(sid, last)
        elif verb == "argv":
            last = "args: " + " ".join(args) + " offered: " + json.dumps(offered, sort_keys=True); say(sid, last)
        elif verb == "env":
            last = f"{rest}={os.environ.get(rest, '(unset)')}"; say(sid, last)
        elif verb == "signin":
            link = os.path.join(home, sign_in or ".none")
            try:
                open(link).read(1)
                last = f"sign-in readable at {link} -> {os.readlink(link) if os.path.islink(link) else 'a file'}"
            except OSError as e:
                last = f"no sign-in at {link}: {e.strerror}"
            say(sid, last)
        elif verb == "used":
            way, *tokens = rest.split()
            used(sid, way, [int(n) for n in tokens])
        elif verb == "after":
            run["after"] = run["prompts"]
        elif verb == "vanish":
            with open(rest, "a") as f:
                f.write("done\n")
            os.kill(os.getpid(), 9)
        elif verb == "cost":
            amount, _, unit = rest.partition(" ")
            conversation["cost"] = round(conversation.get("cost", 0) + float(amount), 6)
            conversation["unit"] = unit or "USD"
            save()
        elif verb == "exists":
            last = f"exists: {rest} {'yes' if os.path.exists(rest) else 'no'}"; say(sid, last)
        elif verb == "mcpcall":
            of, name, text = (rest.split(" ", 2) + ["", ""])[:3]
            last = f"{of} said: " + workroom_call(name, {"text": text}, 20, of); say(sid, last)
        elif verb in ("wr", "wrgive"):
            timeout = 600
            if verb == "wrgive":
                secs, _, rest = rest.partition(" ")
                timeout = float(secs)
            name, _, given = rest.partition(" ")
            tid = "call_" + uuid.uuid4().hex[:10]
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": tid, "title": f"workroom: {name}", "kind": "other", "status": "in_progress",
                         "rawInput": json.loads(given or "{}")})
            last = f"{name} said: " + workroom_call(name, json.loads(given or "{}"), timeout)
            done(sid, tid, last, last.startswith(f"{name} said: error"))
            say(sid, last)
        elif verb == "net":
            import socket
            host, _, port = rest.partition(" ")
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(sid, last)
        elif verb == "bindport":
            # Try to take a loopback port, as a Node runtime's debugger would on SIGUSR1: `held` when something already
            # holds it (the sandbox's port holder), `free` when nothing does.
            import socket
            try:
                b = socket.socket()
                b.bind(("127.0.0.1", int(rest)))
                b.close()
                last = f"port {rest}: free"
            except OSError:
                last = f"port {rest}: held"
            say(sid, last)
    if steer_mode != "inject_silent":
        while pending_steer:
            say(sid, f"steered: {pending_steer.pop(0)}")
    # How full the conversation is, as an agent that reports it says so (usage_update).
    report = {"sessionUpdate": "usage_update", "used": 12_000 * conversation["turns"], "size": 128_000}
    if "cost" in conversation:
        report["cost"] = {"amount": conversation["cost"], "currency": conversation["unit"]}
    update(sid, report)
    said = {"usage": usage()} if run.get("turn") == run["prompts"] and run["way"] != "pi" else {}
    out({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn", **said}})
    if run.get("after") == run["prompts"]:
        update(sid, {"sessionUpdate": "session_info_update", "title": "Said late"})
        update(sid, {"sessionUpdate": "usage_update", "used": 1, "size": 128_000, "_meta": {"antigravity": {"turnUsage": usage()}}})


def commands():
    update(conversation["id"], {"sessionUpdate": "available_commands_update", "availableCommands": [
        {"name": "explain", "description": "Explain the code you point at", "input": {"hint": "what to explain"}},
        {"name": "tidy", "description": "Tidy the imports"}]})


def pi_ended():
    """As Pi's adapter: a conversation starts the launcher. When that ends with an error, its words go to standard
    error, and the answer says only that it ended."""
    launcher = os.environ.get("PI_ACP_PI_COMMAND")
    if not launcher:
        return False
    pi = subprocess.run([launcher, "--mode", "rpc", "--no-themes"], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    for line in pi.stderr.splitlines():
        sys.stderr.write(f"[pi 1] {line}\n")
    sys.stderr.flush()
    return pi.returncode != 0


def handle(msg):
    global conversation, offered, mcp_given, steer_seen
    method, mid = msg.get("method"), msg.get("id")
    if method in ("session/new", "session/load"):
        mcp_given = msg["params"].get("mcpServers", [])
        if pi_ended():
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32603, "message": "Internal error: pi process exited"}})
            return
    if method == "initialize":
        offered = msg["params"].get("clientCapabilities", {})
        if "--slow-init" in args:
            time.sleep(3)
        out({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": "--no-images" not in args},
                                                                                              "mcpCapabilities": {"http": "--mcp-http" in args, "sse": False}},
             "authMethods": [], "agentInfo": {"name": "fake-acp", "title": "Stand-in ACP agent", "version": "0.1"},
             **({"_meta": {"steering": {"supported": True}}} if "--steering" in args else {})}})
    elif method == "session/new":
        if sign_in:
            try:
                open(os.path.join(home, sign_in)).read(1)
            except OSError:
                out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32000, "message": "Authentication required"}})
                return
        conversation = {"id": "conv-" + uuid.uuid4().hex[:12], "turns": 0, "prompts": []}
        save()
        out({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": conversation["id"], **offer()}})
        commands()
    elif method == "session/load":
        sid = msg["params"]["sessionId"]
        path = os.path.join(store, sid + ".json")
        if not os.path.exists(path):
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32002, "message": f"Session not found: {sid}"}})
            return
        conversation = json.load(open(path))
        conversation["loaded"] = True
        # The earlier conversation is sent again, as the protocol asks, before the answer: every kind of piece it has.
        for n, p in enumerate(conversation["prompts"]):
            update(sid, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": p}})
            update(sid, {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "an earlier thought, sent again"}})
            update(sid, {"sessionUpdate": "plan", "entries": [{"content": "an earlier plan, sent again", "status": "completed", "priority": "medium"}]})
            update(sid, {"sessionUpdate": "tool_call", "toolCallId": f"again_{n}", "title": "an earlier call, sent again", "kind": "read", "status": "pending", "rawInput": {}})
            done(sid, f"again_{n}", "an earlier result, sent again")
            say(sid, "an earlier answer, sent again")
        if "--asks-on-load" in args:
            # What comes in the middle of it and is no repeat: how things are now, and a request of its own.
            commands()
            out({"jsonrpc": "2.0", "id": "while-loading", "method": "fs/read_text_file", "params": {"sessionId": sid, "path": "/x"}})
            read()
        out({"jsonrpc": "2.0", "id": mid, "result": offer()})
        commands()
    elif method == "session/set_config_option" and pi_model():
        pi, p = pi_model(), msg["params"]
        if p["configId"] != "thought_level" or p["value"] not in pi["levels"]:
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32602, "message": f"no such value {p['value']}"}})
            return
        conversation["level"] = p["value"]
        conversation.setdefault("set", []).append(p["value"])
        save()
        update(conversation["id"], {"sessionUpdate": "current_mode_update", "currentModeId": p["value"]})
        update(conversation["id"], {"sessionUpdate": "config_option_update", "configOptions": pi_options(pi)})
        out({"jsonrpc": "2.0", "id": mid, "result": {"configOptions": pi_options(pi)}})
    elif method == "session/set_config_option":
        p = msg["params"]
        if p["configId"] not in config or p["value"] not in [o["value"] for o in next(x for x in options() if x["id"] == p["configId"])["options"]]:
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32602, "message": f"no such value {p['value']}"}})
            return
        config[p["configId"]] = p["value"]
        sys.stderr.write(f"fake-acp: set {p['configId']} {p['value']}\n")
        out({"jsonrpc": "2.0", "id": mid, "result": {"configOptions": options()}})
    elif method in ("session/set_model", "session/set_mode") and old_lists:
        key, field = ("model", "modelId") if method == "session/set_model" else ("mode", "modeId")
        config[key] = msg["params"][field]
        sys.stderr.write(f"fake-acp: set {key} {config[key]}\n")
        out({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt":
        run_prompt(msg)
    elif method == "_session/steering":
        steer_seen += 1
        p = msg["params"]
        text = "".join(b.get("text", "") for b in p.get("prompt", []) if b.get("type") == "text")
        if steer_mode in ("inject", "inject_silent"):
            pending_steer.append(text)
            out({"jsonrpc": "2.0", "id": mid, "result": {"outcome": "injected"}})
        elif steer_mode in ("failed", "promptRequired"):
            out({"jsonrpc": "2.0", "id": mid, "result": {"outcome": steer_mode}})
        elif steer_mode == "error":
            out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32603, "message": "steering error"}})
        elif steer_mode == "never":
            pass
        elif steer_mode == "late":
            def reply_later(rid=mid, txt=text, g=steer_gate):
                while g and not os.path.exists(g):
                    time.sleep(0.05)
                pending_steer.append(txt)
                out({"jsonrpc": "2.0", "id": rid, "result": {"outcome": "injected"}})
                if g:
                    open(g + ".sent", "w").close()
            threading.Thread(target=reply_later, daemon=True).start()
    elif mid is not None:
        out({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"no method {method}"}})


while True:
    m = read()
    if m is None:
        break
    handle(m)
