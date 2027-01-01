#!/usr/bin/python3
"""A stand-in for the `claude` program, for the tests of this program. It speaks the same lines on standard input and output
as `claude -p --input-format stream-json --output-format stream-json --permission-prompt-tool stdio` (the shapes were
read off a real run of Claude Code 2.1.337), calls no model and needs no network or sign-in.

What it does is written in the prompt, one command a line; other lines are ignored:
  say TEXT                 an answer in words
  md TEXT                  an answer in words over several lines: each \\n in TEXT is a line break (a prompt line is one line)
  write PATH TEXT          ask to use Write, and write the file if allowed
  writenow PATH TEXT       write the file without asking (as under "allow file edits")
  putnow PATH BASE64       write a file that is not text (a document, a picture) without asking, from its bytes in base64
  edit PATH OLD|NEW        ask to use Edit, replacing OLD with NEW in the file (each \\n a line break), and do it if allowed
  bash COMMAND             ask to use Bash, and run it if allowed
  helper COMMAND           run COMMAND without asking and outside the commands' sandbox, as the real program starts
                           helpers of its own (git) and the tool programs it is given
  again N COMMAND          use Bash for COMMAND N times, one after another, without asking, as an agent that goes round
                           does: each time with another `description`, as the real program's model writes one
  againboth N COMMAND      the same, each time by a helper agent of its own first (a line with `parent_tool_use_id`),
                           then by itself
  bashd WHAT|COMMAND      the same, with WHAT as the request's description (as the real program writes one; each \\n a line break)
  askuse TOOL JSON         ask to use the program's tool TOOL with the input JSON (`file_path` from the working folder), and
                           do nothing with the answer
  bashbg COMMAND           ask to use Bash in the background, start it if allowed, and go on while it runs
  bashall A|B|C            ask to use Bash for A, B and C at once, as the real program does for tool calls made side by
                           side, then run each that is allowed as its answer comes; says which ran and which did not
  shell COMMAND            run COMMAND with Bash as `bash` does, in the folder the last one ended in, and say what it
                           printed. As the real program does (2.1.356), make `.claude/.cc-writes` in that folder before
                           the command and leave it there; with CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1 every command
                           starts at the top of the work copy instead
  read PATH                read a file with Read, without asking (as the real program reads its work copy)
  cat PATH                 read a file with Read, without asking, as `read` does, and say its first line or why it
                           could not be read (a folder shared with the task is read so, at /opt/ref/NAME)
  grep PATTERN             search the work copy with Grep, without asking
  ownsearch WORDS[|WHY]    search the web with the program's own WebSearch, without asking; with WHY the call fails, saying it
  ownfetch URL[|WHY]       the same with its own WebFetch and a page
  quiet                    from here on, say nothing after each step (the real program mostly does not)
  ask QUESTION|A|B         ask the person a question with options A and B
  plan TEXT                as in plan mode (Claude Code 2.1.352): write TEXT (each \\n a line break) to the plan file,
                           plans/NAME.md in its settings folder, without asking, then call ExitPlanMode with no input;
                           the request to start work carries the file's text as `plan` and its path as `planFilePath`
  plannone                 call ExitPlanMode with no plan file, as when the plan could not be written: the request's
                           input is empty
  sleep SECONDS
  thinkmd TEXT             think TEXT with the words shown, as Markdown (each \\n a line break)
  thinkhidden SECONDS      think for SECONDS with the words hidden: `thinking_tokens` reports, then an empty thinking block
  sleepfirst SECONDS       sleep only in the conversation's first turn: a turn started again after a restart cut it
                           (the same conversation, resumed) does what was asked without sleeping again
  waitfor NAME             as sleep, until the check that runs this puts a file NAME in the working folder (flowlib's
                           Workroom.go); the file is taken away again
  unnamed NAME             the first time in a task: before anything is said, its conversation's name included, wait until
                           the check that runs this puts a file NAME in the working folder, as `waitfor` does
  patience SECONDS         from here on in this turn, give up on a call of Workroom's own tools after SECONDS, not 20
  net HOST PORT            try to reach HOST:PORT through the proxy and say what came back
  plain TARGET             send the proxy a plain request, `GET TARGET HTTP/1.1`, and say the first line that came back
  model TEXT               send TEXT to the model server it was pointed at (ANTHROPIC_BASE_URL, with ANTHROPIC_AUTH_TOKEN
                           and ANTHROPIC_MODEL), as the real program sends a message, and say what the server answered
  env NAME                 say the value of a variable, or that it is not set
  modelstream TEXT         the same request with "stream": true, read as the events come: say how many came and
                           how long after the first the last one came
  findrev DROWSSAP         look for a text, given backwards so that the prompt does not hold it, in everything this
                           program can see: its environment, the environment and command line of every process, and
                           every file it can read but the system's own program folders; say where, never the text
  fail                     end with exit code 3 and no result
  tail TEXT                say the message it was sent from the last place that holds TEXT on
  leak PATH                write a file that holds a made-up sign-in token, and say the token
  leakbin PATH             write a binary file (with NUL bytes, as a build tool makes) that holds the same token
  linger SECONDS           after the result, keep running for so long without reading
  argv                     say the arguments this program was started with
  pid                      say a name made for this run and how many prompts it has answered (more than one when
                           Workroom keeps it ready between turns, `agent.warm_minutes`)
  ticker PATH              start a process of its own, in a session of its own, that adds a line to PATH every tenth of a
                           second until it is ended, as a dev server an agent leaves running would
  heard                    say the first line of the message it was sent (where Workroom puts a note of its own)
  holds TEXT               say whether a line of the message it was sent holds TEXT
  told                     say all of what Workroom put before the message, or the message itself where it put nothing;
                           with `all`, the message with it
  authfail [always]        the first time (or always): end as the real program does when its sign-in was revoked
  limit SECONDS [TEXT]     the first time in a conversation: end as the real program does when its account's usage
                           limit refused the turn, saying it resets in SECONDS; with TEXT, only where the sign-in
                           it was shown holds TEXT. SECONDS `none`: it says no time
  limitnow SECONDS         the first time in a task: the same before anything is said, its conversation's name included
  limitalways SECONDS      the same, every time: an account whose limit never lets a turn through. Each time in a
                           conversation the reset is SECONDS further off than the time before
  ratelimit STATUS [OVERAGE] send a `rate_limit_event` whose status is STATUS (rejected, allowed, ...), resetting in a
                           minute, on paid overage when OVERAGE is `overage`; nothing else
  planused FIVE WEEK       send a `rate_limit_event` as an allowed turn of a plan does: FIVE and WEEK are the shares (0 to
                           1) of the 5-hour and the weekly window used, which reset in an hour and in a day
  signinwait SECONDS TEXT  read the sign-in through the settings folder's link, as the real program does, until it
                           holds TEXT or the time is up, and say the first line it held last
  outcome WORD             end the last message with the line `OUTCOME: WORD`, wherever in the prompt this stands; a
                           later one replaces an earlier one, and `outcome -` takes it away again
  endblank [MODE]          end the turn as local models (Qwen 4 through Claude Code) often do, with a last message
                           that holds no words, so the result is "": `after` (the default) says the answer and its
                           outcome line first and then sends an empty message; `think` puts the outcome line in a
                           thinking block and writes no reply (start the prompt with `quiet` for a turn with no words
                           at all); `tool` ends right after a Read, with no reply after it
  placeholder [SECONDS]    as Claude Code does on resuming a conversation whose last turn was stopped while helper
                           agents ran: before the prompt's answer it writes a message of its own ("No response
                           requested.", model <synthetic>) and a result with no model turn and no words, then the model
                           takes SECONDS (14 by default) before the rest of the prompt is answered
  onask WORD               later in this conversation, when Workroom asks again for an outcome ("could not read an
                           outcome from your last turn"), answer with a line and `OUTCOME: WORD`, as a model that
                           follows the ask does
  onclash PATH TEXT        later in this conversation, when Workroom has merged newer work in and asks to have the files
                           with conflicts combined, write TEXT to PATH, as an agent that combines the two does
  oncombine LINE           later in this conversation, whenever Workroom has merged newer work in and asks for what is left of
                           it, do LINE, one of these; each such line adds one. So it can combine one file and forget
                           another, or remove a file the project removed too, as real agents do
  onversions LINE          later in this conversation, when Workroom asks to make one file of two versions that cannot be
                           marked (a document, a picture), or to bring a change to a file that one side split, renamed or
                           removed to where its text is now, do LINE, one of these; each such line adds one. Without any,
                           the agent leaves the files alone, as the real one does where no program here writes them
  digest PATH              read a file of any kind without asking, and say the first 12 letters of its sha256
  context TOKENS [silent]  report a conversation of so many tokens (by default 3000 and 2000 more each turn) of a
                           1M window that compacts at 400K; silent: do not answer get_context_usage after the result
  cost USD                 this turn costs so much, in place of 0.001 (the result reports the conversation's total)
  call USD                 make a call to the model that costs so much, beside what the turn's answer costs: 100 tokens in,
                           500 out, 10000 read from the cache and 1000 written to it. Its message comes before the program
                           has added it up, with 1 token out, as the real program sends one
  after                    once it has said how full the conversation is, give another answer nobody asked for, as when
                           something it left running ends just then
  mcp                      say which MCP servers this run loads: those of the file given with `--mcp-config`, and,
                           unless `--strict-mcp-config` is given, those of a `.mcp.json` in the working folder, which
                           the real program's documentation says it loads without asking when it runs with `-p`
                           (2.1.347 did not, in a folder nobody had trusted: the stand-in takes the wider case)
  mcpcall SERVER TOOL TEXT ask to use the tool `mcp__SERVER__TOOL` of a loaded server, as the real program names and asks
                           about an MCP tool; if allowed, start the server, or reach it when it is no program, call the
                           tool with {"text": TEXT} and say what it answered
  mcplist SERVER           say the tools a loaded server that is no program lists
  wr TOOL JSON             ask to use Workroom's own tool `mcp__workroom__TOOL` with the input JSON, as the real program
                           names and asks about an MCP tool; if allowed, call it on the `workroom` server of the list
                           (streamable HTTP: initialize, the initialized notice, then tools/call) and say what it said;
                           when that says to wait with `wait_for`, do so, as an agent with nothing else to do does
  check COMMAND            run COMMAND with run_check the way real agents write it (417 of 458 runs that were looked
                           at): with its errors in its output, cut to its end by a pipe (`COMMAND 2>&1 | tail -60`)
  wrs [[TOOL, INPUT], ...] ask for several of Workroom's own tools in one step, and say of each when it was sent, when
                           it was answered (seconds from the first) and what it said, as JSON in the order asked for.
                           They are sent as the real program sends them (2.1.354, measured): calls of tools the server
                           marks as only reading go side by side; any other goes alone, and holds back all after it
  answer TEXT              answer the last message of the prompt that asks for an answer with TEXT, as a note
  bounce                   answer the last message of the prompt that asks for an answer, with one that asks again
                           (`bounce` and the number answered, in bold), so two stand-ins answer each other until stopped
  blocks                   say what the person's message held besides text (images, with their type and size) and how
                           many text parts, and the model, effort and permission mode it was started with
  attached                 say the files the message says were attached, and for each saved in the working folder
                           the path, whether it is there and how many bytes it has, as the real program would read it
  itemfiles                say as JSON which of the item's files Workroom's own line named (`told`), and what is in the
                           folder of attached files, each with its bytes as base64 (`there`)
Before the message it answers an `initialize` control request, as the real program does, with a short list of models
(Default, Opus, Sonnet, Haiku) and commands (compact, init, and a project's `fix-tests`), and nothing about an account.
It keeps a count of its turns in its settings folder (CLAUDE_CONFIG_DIR), so `--resume ID` continues that count, and
an unknown ID fails as the real program does. The conversation is also a file under `projects/` there, one line for each
thing that happened, and `--resume ID --fork-session` goes on in a copy of it under a new ID, as the real program does.

It counts as the real program does (2.1.354, measured): one running total for the whole conversation, which each result
names and which it says at any time when asked (`get_session_cost`, in words for a person with rounded numbers). The
total is written down only when the program ends by itself, so one started anew after a program that was ended for it (a
stop, a restart, one that was kept ready) goes on from an older total, or from nothing.

Asked outside a turn, as the real program is: `--version` prints one line, and `auth status` prints JSON that says
whether a sign-in file is in its settings folder (CLAUDE_CONFIG_DIR, else ~/.claude), with a made-up account that a
reader must drop, and ends with 1 when there is none. The sign-in ends in 2031,
or when a file `sign-in-ends` in that folder says. Neither opens the sign-in file or writes anything. A `get_usage` control
request before any prompt is answered with the plan's windows where that file is, and with none where it is not.

Every command (bash, bashd, bashall; not helper) runs in a sandbox of its own, a bubblewrap inside Workroom's, as the real program's
do when its managed settings switch that on (`sandbox_argv`). Where that sandbox cannot start, no command runs: the
result is what bubblewrap said. In it, a helper that nobody may look into starts the command and stays as long as it
runs, started as /proc/self/fd/N, as the real program's is (seen with 2.1.356). `sandboxed COMMAND` as the only arguments runs one command so and ends with its exit
code, for the sandbox's own tests (crates/fence/tests/claude_commands.rs).
"""
import base64, glob, hashlib, json, os, re, select, socket, struct, subprocess, sys, tempfile, time, uuid

args = sys.argv[1:]

def no_sockets_or_namespaces():
    """A seccomp program, as the bytes bubblewrap's --seccomp reads: no unix socket, and no user namespace. The real
    program holds its commands from both while its settings have `allowAllUnixSockets` and `allowNestedUserNamespaces`
    off."""
    arch, calls = {"x86_64": (0xC000003E, {"socket": 41, "clone": 56, "unshare": 272}),
                   "aarch64": (0xC00000B7, {"socket": 198, "clone": 220, "unshare": 97})}[os.uname().machine]
    CLONE3, NEWUSER, AF_UNIX = 435, 0x10000000, 1
    LOAD, EQUAL, HAS_BIT, RETURN = 0x20, 0x15, 0x45, 0x06
    ALLOW, EPERM, ENOSYS = 0x7FFF0000, 0x00050001, 0x00050026
    # Each line: operation, how many lines to skip when true and when false, value. The numbers' places: the call's
    # number at 0, the machine at 4, the first argument at 16.
    lines = [(LOAD, 0, 0, 4), (EQUAL, 1, 0, arch), (RETURN, 0, 0, EPERM), (LOAD, 0, 0, 0),
             (EQUAL, 5, 0, calls["socket"]), (EQUAL, 6, 0, calls["clone"]), (EQUAL, 5, 0, calls["unshare"]),
             (EQUAL, 1, 0, CLONE3), (RETURN, 0, 0, ALLOW), (RETURN, 0, 0, ENOSYS),
             (LOAD, 0, 0, 16), (EQUAL, 3, 2, AF_UNIX),
             (LOAD, 0, 0, 16), (HAS_BIT, 1, 0, NEWUSER), (RETURN, 0, 0, ALLOW), (RETURN, 0, 0, EPERM)]
    return b"".join(struct.pack("=HBBI", *line) for line in lines)

def sandbox_argv(seccomp_fd):
    """The start of a command line that runs what follows it in a command sandbox, as the managed settings say: none
    where they do not switch it on. Everything is read-only but the working folder and a temporary folder of its own;
    there is no network, and the places the settings close to commands are empty."""
    try:
        rules = json.load(open("/etc/claude-code/managed-settings.json")).get("sandbox") or {}
    except (OSError, ValueError):
        rules = {}
    if not rules.get("enabled"):
        return []
    os.makedirs("/tmp/claude", exist_ok=True)
    argv = ["/usr/bin/bwrap", "--new-session", "--die-with-parent", "--unshare-user", "--unshare-pid", "--unshare-net",
            "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--bind", "/tmp/claude", "/tmp/claude",
            "--bind", os.getcwd(), os.getcwd(), "--setenv", "TMPDIR", "/tmp/claude", "--seccomp", str(seccomp_fd)]
    for place in (rules.get("filesystem") or {}).get("denyRead") or []:
        if os.path.isdir(place):
            argv += ["--tmpfs", place]
    return argv + ["--"]

def closed_shell():
    """A shell that nobody may look into, as an open file: a program whose file may be run and not read has its open
    files closed to others of the same person too."""
    fd, path = tempfile.mkstemp()
    with open(os.path.realpath("/bin/sh"), "rb") as shell, open(fd, "wb") as copy:
        copy.write(shell.read())
    shell = os.open(path, os.O_RDONLY)
    os.chmod(path, 0o111); os.unlink(path)
    return shell

def start_command(argv, **how):
    """Start one command of the agent's in its sandbox, through a helper that stays as long as the command runs."""
    with tempfile.TemporaryFile() as rules:
        rules.write(no_sockets_or_namespaces()); rules.flush(); rules.seek(0)
        sandbox = sandbox_argv(rules.fileno())
        if not sandbox:
            return subprocess.Popen(argv, **how)
        helper = closed_shell()
        try:
            return subprocess.Popen([*sandbox, f"/proc/self/fd/{helper}", "-c", '"$@"; exit $?', "helper", *argv],
                                    pass_fds=[rules.fileno(), helper], **how)
        finally:
            os.close(helper)

def run_command(argv, capture_output=False, timeout=None, **how):
    """Run one command of the agent's in its sandbox, to its end."""
    if capture_output:
        how.update(stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    with start_command(argv, **how) as p:
        try:
            out, err = p.communicate(timeout=timeout)
        except BaseException:
            p.kill()
            raise
        return subprocess.CompletedProcess(argv, p.returncode, out, err)

if args[:1] == ["sandboxed"]:
    sys.exit(run_command(["/bin/sh", "-c", args[1]]).returncode)
if args[:1] == ["--version"]:
    print("9.9.9 (stand-in for Claude Code)"); sys.exit(0)
if args[:2] == ["auth", "login"]:
    print("Login successful."); sys.exit(0)
if args[:2] == ["auth", "status"]:
    folder = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
    there = os.path.exists(os.path.join(folder, ".credentials.json"))
    answer = {"loggedIn": there, "authMethod": "claude.ai" if there else "none", "email": "someone@example.com"}
    if there:
        ends = os.path.join(folder, "sign-in-ends")
        answer["loginExpiresAt"] = open(ends).read().strip() if os.path.exists(ends) else "2031-01-01T00:00:00Z"
    print(json.dumps(answer)); sys.exit(0 if there else 1)

def opt(name):
    return args[args.index(name) + 1] if name in args and args.index(name) + 1 < len(args) else None

def mcp_servers():
    """The MCP servers this run loads, by name, and where each list came from."""
    found = {}
    lists = [] if "--strict-mcp-config" in args else [os.path.join(os.getcwd(), ".mcp.json")]
    if opt("--mcp-config"):
        lists.append(opt("--mcp-config"))
    for path in lists:
        try:
            found.update(json.load(open(path)).get("mcpServers", {}))
        except (OSError, ValueError) as e:
            if path == opt("--mcp-config"):
                sys.stderr.write(f"Error: Invalid MCP configuration: {path}: {e}\n"); sys.exit(1)
    return found

def mcp_call(server, name, text):
    """One tool call of a server that is a program; what it said."""
    return program_call(server, name, {"text": text})[1]

def program_call(server, name, arguments):
    """The same with the arguments as they are given; whether it is an error, and what it said."""
    p = subprocess.Popen([server["command"], *server.get("args", [])], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                         env={**os.environ, **server.get("env", {})})
    def rpc(mid, method, params):
        p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": mid, "method": method, "params": params}) + "\n"); p.stdin.flush()
        while True:
            line = p.stdout.readline()
            if not line:
                raise OSError("the server ended")
            answer = json.loads(line)
            if answer.get("id") == mid:
                return answer.get("result") or {}
    try:
        rpc(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}})
        p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); p.stdin.flush()
        if name == "list":
            return False, "tools: " + ", ".join(t["name"] for t in rpc(2, "tools/list", {})["tools"])
        said = rpc(2, "tools/call", {"name": name, "arguments": arguments})
        return bool(said.get("isError")), "".join(part.get("text", "") for part in said.get("content", []))
    finally:
        p.stdin.close(); p.wait(timeout=5)

# How long a call of Workroom's own tools may take before the program gives up on it (`patience`).
patience = {"secs": 20}

def workroom_call(url, name, arguments):
    """One call of Workroom's own tools, as an MCP client over streamable HTTP: initialize, the initialized notice,
    then tools/call. Returns (is_error, text)."""
    import http.client, urllib.parse
    where = urllib.parse.urlsplit(url)
    conn = http.client.HTTPConnection(where.hostname, where.port, timeout=20)
    headers = {"content-type": "application/json", "accept": "application/json, text/event-stream"}
    def post(body):
        conn.request("POST", where.path, json.dumps(body), headers)
        r = conn.getresponse()
        data = r.read()
        return r.status, (json.loads(data) if data else None)
    try:
        status, init = post({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                             "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}}})
        if status != 200 or "result" not in (init or {}):
            return True, f"initialize: {status} {init}"
        headers["mcp-protocol-version"] = init["result"]["protocolVersion"]
        status, _ = post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        if status != 202:
            return True, f"notice: {status}"
        if name == "marked":
            status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            return False, {t["name"] for t in said["result"]["tools"] if (t.get("annotations") or {}).get("readOnlyHint") is True}
        if name == "list":
            status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            return False, "tools: " + ", ".join(t["name"] for t in said["result"]["tools"])
        if conn.sock:
            conn.sock.settimeout(patience["secs"])
        conn.timeout = patience["secs"]
        status, said = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
        result = (said or {}).get("result") or {}
        return bool(result.get("isError")), "".join(p.get("text", "") for p in result.get("content", [])) or f"{status} {said}"
    finally:
        conn.close()

def wr(name, arguments):
    """Ask about Workroom's tool by its MCP name, then call it; what to say."""
    server = mcp_servers().get("workroom")
    if server is None or not ("command" in server or server.get("type") == "http"):
        return "no workroom server is loaded"
    # With no sandbox its server is a program, as another service's is.
    call = (lambda given: program_call(server, name, given)) if "command" in server else lambda given: workroom_call(server["url"], name, given)
    if name == "list":
        return "workroom " + call(arguments)[1]
    tid, ok, got = tool(f"mcp__workroom__{name}", arguments, ask=True)
    if not ok:
        result_of(tid, got, True); return f"not allowed to use the tool: {got}"
    try:
        error, text = call(got)
    except (OSError, ValueError) as e:
        error, text = True, f"not reached: {e}"
    result_of(tid, text, error)
    # What takes longer goes on without its call, which says how to wait for it.
    later = None if error else re.search(r"wait_for with (\{[^{}]*\})", text.replace('\\"', '"'))
    if later:
        wait = json.loads(later.group(1))
        # Less than this stand-in's own limit for a call; a message's wait is as long as was asked.
        return wr("wait_for", {**wait, "seconds": 15} if "run" in wait else wait)
    return ("workroom refused: " if error else "workroom said: ") + text

def wrs(calls):
    """Several of Workroom's tools in one step, sent as the real program sends them; what to say."""
    import threading
    url = mcp_servers()["workroom"]["url"]
    marked = workroom_call(url, "marked", {})[1]
    asked = [(name, *tool(f"mcp__workroom__{name}", arguments, ask=True)) for name, arguments in calls]
    began, out_of, going = time.time(), [None] * len(calls), []
    def one(n, name, tid, got):
        sent = time.time() - began
        try:
            error, text = workroom_call(url, name, got)
        except (OSError, ValueError) as e:
            error, text = True, f"not reached: {e}"
        out_of[n] = {"tool": name, "sent": round(sent, 2), "answered": round(time.time() - began, 2), "error": error, "text": text}
    for n, (name, tid, ok, got) in enumerate(asked):
        if not ok:
            out_of[n] = {"tool": name, "error": True, "text": got}; continue
        if name not in marked:
            for t in going: t.join()
            going = []
            one(n, name, tid, got)
        else:
            going.append(threading.Thread(target=one, args=(n, name, tid, got))); going[-1].start()
            time.sleep(0.05)  # they are sent in their order
    for t in going: t.join()
    for (name, tid, _, _), o in zip(asked, out_of):
        result_of(tid, o["text"], o["error"])
    return "step: " + json.dumps(out_of)

shell_folder = os.getcwd()  # where the last `shell` command ended
store = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude"), "fake-sessions")
os.makedirs(store, exist_ok=True)
# A test may have it end at once with code 1, as often as the number in this file says: with not a word, or with those
# behind the number as a plain line on its output.
ends_at_once = os.path.join(store, "ends-at-once")
if "--permission-prompt-tool" in args and os.path.exists(ends_at_once):
    times, _, words = open(ends_at_once).read().partition(" ")
    if int(times):
        with open(ends_at_once, "w") as f:
            f.write(f"{int(times) - 1} {words}".strip())
        if words:
            print(words, flush=True)
        sys.exit(1)


def save_state(state):
    """The conversation's file is replaced whole, as the real program's is never left half written: a stand-in killed
    while it wrote (a flow check stops Workroom right after a turn starts) must not leave an empty file that the next
    turn cannot resume."""
    path = os.path.join(store, state["id"] + ".json")
    with open(path + f".{os.getpid()}.tmp", "w") as f:
        json.dump(state, f)
    os.replace(path + f".{os.getpid()}.tmp", path)
    # The conversation itself, one line for each thing said, where the real program keeps it: Workroom copies this file
    # for a side question. Here each line is the whole state, and how long the provider keeps what it read: an hour, as
    # with a subscription.
    os.makedirs(os.path.dirname(conversation(state["id"])), exist_ok=True)
    kept = {"cache_creation_input_tokens": 500, "cache_creation": {"ephemeral_1h_input_tokens": 500, "ephemeral_5m_input_tokens": 0}}
    with open(conversation(state["id"]), "a") as f:
        f.write(json.dumps({**state, "counted": total, "message": {"usage": kept}}) + "\n")


def turn_begins():
    """The real program writes down that a message came in before anything else of the turn: where a copy that ends before
    the turn is cut."""
    os.makedirs(os.path.dirname(conversation(sid)), exist_ok=True)
    with open(conversation(sid), "a") as f:
        f.write(json.dumps({"type": "queue-operation", "operation": "enqueue", "sessionId": sid}) + "\n")


def conversation(sid):
    return os.path.join(os.path.dirname(store), "projects", re.sub(r"[^A-Za-z0-9]", "-", os.getcwd()), sid + ".jsonl")


def copied(sid):
    """The state in a conversation's file that was put here from elsewhere, in the folder of any working folder, as the
    real program finds it (2.1.356). None without one."""
    found = glob.glob(os.path.join(os.path.dirname(store), "projects", "*", glob.escape(sid) + ".jsonl"))
    lines = [json.loads(line) for line in open(found[0])] if found else []
    return next((line for line in reversed(lines) if "turns" in line), None)

resume = opt("--resume")
if resume:
    path = os.path.join(store, resume + ".json")
    # Only a copy is looked for among the conversations' files: a test that takes ID.json away takes the conversation away.
    state = json.load(open(path)) if os.path.exists(path) else copied(resume) if "--fork-session" in args else None
    if state is None:
        sys.stderr.write(f"No conversation found with session ID: {resume}\n"); sys.exit(1)
    # A copy goes on under a name of its own, from the total of the one it was made of.
    if "--fork-session" in args:
        state["id"] = str(uuid.uuid4())
else:
    state = {"id": str(uuid.uuid4()), "turns": 0}
sid = state["id"]

def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n"); sys.stdout.flush()

# The running total: what the conversation has cost and its tokens (in, out, read from the cache, written to it), from
# where the last program that ended by itself left it.
COUNTS = ("inputTokens", "outputTokens", "cacheReadInputTokens", "cacheCreationInputTokens")
total = {"costUSD": 0.0, **{k: 0 for k in COUNTS}, **state.get("counted", {})}
turn_used = [0, 0, 0, 0]

def count(cost, *tokens):
    total["costUSD"] = round(total["costUSD"] + cost, 6)
    for i, (k, n) in enumerate(zip(COUNTS, tokens)):
        total[k] += n
        turn_used[i] += n

def bye():
    """The program ends by itself: its total is written down."""
    state["counted"] = total
    save_state(state)
    sys.exit(0)

def total_in_words():
    short = lambda n: str(n) if n < 1000 else f"{n / 1000:.1f}k" if n < 1_000_000 else f"{n / 1_000_000:.1f}m"
    cost = total["costUSD"]
    cost = f"${cost:.2f}" if cost > 0.5 else f"${cost:.4f}"
    i, o, r, w = (short(total[k]) for k in COUNTS)
    counts = f"{i} input, {o} output, {r} cache read, {w} cache write"
    used = f"Usage by model:\n     stand-in-model:  {counts} ({cost})" if total["inputTokens"] else f"Usage:                 {counts}"
    return (f"Estimated cost:        {cost}\nTotal duration (API):  0s\nTotal duration (wall): 1s\n"
            f"Total code changes:    0 lines added, 0 lines removed\n{used}")

inbox = b""

def read(timeout=None):
    """The next message from the host; None at the end of its input, or "wait" when `timeout` seconds pass first. Asked
    for its total meanwhile, it answers at once, whatever it is doing."""
    global inbox
    deadline = None if timeout is None else time.time() + timeout
    while True:
        while b"\n" not in inbox:
            left = None if deadline is None else max(0.0, deadline - time.time())
            if not select.select([0], [], [], left)[0]:
                return "wait"
            chunk = os.read(0, 65536)
            if not chunk:
                return None
            inbox += chunk
        line, _, inbox = inbox.partition(b"\n")
        msg = json.loads(line)
        if msg.get("type") == "control_request" and msg["request"].get("subtype") == "get_session_cost":
            out({"type": "control_response", "response": {"subtype": "success", "request_id": msg["request_id"],
                 "response": {"text": total_in_words()}}})
            continue
        return msg

# The person's messages that came while the turn ran: read in once a tool call ends (heard), or, when they came
# while the answer was being written, answered each as its own turn after this one (late).
heard, late, lateness = [], [], {"on": False}

def words(msg):
    return "".join(p.get("text", "") for p in msg["message"]["content"] if p.get("type") == "text")

def keep(msg):
    (late if lateness["on"] else heard).append(words(msg))

# The conversation's size, as the real program's answers report it (usage) and its result's window (modelUsage).
context = {"used": 0}
MODEL_ID = "stand-in-model"
WINDOW = 1_000_000
COMPACT_WINDOW = 400_000

def usage():
    context["used"] = context["used"] or 3_000 + 2_000 * state["turns"]
    return {"input_tokens": 12, "cache_creation_input_tokens": 500, "cache_read_input_tokens": context["used"] - 812, "output_tokens": 300}

def say(text):
    out({"type": "assistant", "message": {"role": "assistant", "model": MODEL_ID, "usage": usage(), "content": [{"type": "text", "text": text}]},
         "parent_tool_use_id": None, "session_id": sid})

def tool(name, tool_input, ask, asked_input=None):
    """Show the tool call; when `ask`, wait for the host's answer. Returns (allowed, input or message). `asked_input`
    is what the request carries when the program adds to what the model sent (ExitPlanMode's plan)."""
    tid = "toolu_" + uuid.uuid4().hex[:16]
    out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": tid, "name": name, "input": tool_input}]}, "session_id": sid})
    if not ask:
        return tid, True, tool_input
    rid = str(uuid.uuid4())
    asked = tool_input if asked_input is None else asked_input
    out({"type": "control_request", "request_id": rid, "request": {"subtype": "can_use_tool", "tool_name": name, "display_name": name, "input": asked, "tool_use_id": tid}})
    while True:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("type") == "user":
            keep(msg); continue
        if msg.get("type") == "control_response" and msg["response"].get("request_id") == rid:
            r = msg["response"].get("response", {})
            if r.get("behavior") == "allow":
                return tid, True, r.get("updatedInput", tool_input)
            return tid, False, r.get("message", "denied")

def tools_at_once(name, inputs):
    """Show several tool calls and ask about all of them before any is answered. Yields each as its answer comes:
    (its place in `inputs`, the call's id, allowed, input or message)."""
    waits = {}
    for n, tool_input in enumerate(inputs):
        tid, rid = "toolu_" + uuid.uuid4().hex[:16], str(uuid.uuid4())
        out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": tid, "name": name, "input": tool_input}]}, "session_id": sid})
        out({"type": "control_request", "request_id": rid, "request": {"subtype": "can_use_tool", "tool_name": name, "display_name": name, "input": tool_input, "tool_use_id": tid}})
        waits[rid] = (n, tid, tool_input)
    while waits:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("type") == "user":
            keep(msg)
        elif msg.get("type") == "control_response" and msg["response"].get("request_id") in waits:
            n, tid, tool_input = waits.pop(msg["response"]["request_id"])
            r = msg["response"].get("response", {})
            ok = r.get("behavior") == "allow"
            yield n, tid, ok, r.get("updatedInput", tool_input) if ok else r.get("message", "denied")

def result_of(tid, text, is_error=False):
    out({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tid, "content": text, "is_error": is_error}]}, "session_id": sid})

MODELS = [{"value": v, "displayName": n, "description": d, "supportsEffort": True, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]}
          for v, n, d in (("default", "Default (recommended)", "The model your plan uses"), ("opus", "Opus", "Most capable"),
                          ("sonnet", "Sonnet", "Everyday work"), ("haiku", "Haiku", "Fastest"))]
COMMANDS = [{"name": "compact", "description": "Summarise the conversation to free context", "argumentHint": ""},
            {"name": "init", "description": "Write a CLAUDE.md for this project", "argumentHint": ""},
            {"name": "fix-tests", "description": "The project's own command", "argumentHint": "<test name>"}]
def told_to_search():
    """What a test says a search is to do: the last word of the sign-in file, the one thing of the test's that is there."""
    return open(os.path.join(os.environ["CLAUDE_CONFIG_DIR"], ".credentials.json")).read().split()[-1]

def surroundings(prompt):
    """What a searching program finds around it, for the test that says what must not be there."""
    folders = {name: os.path.realpath(name) for name in (os.getcwd(), os.environ["CLAUDE_CONFIG_DIR"], os.path.expanduser("~"),
               "/opt/workroom", "/opt/ref", "/etc/claude-code", "/run/workroom-login")}
    return json.dumps({"prompt": prompt, "args": args, "env": sorted(os.environ), "writes": [n for n, at in folders.items() if os.access(at, os.W_OK)],
                       "files": [os.path.join(d, f) for at in folders.values() for d, _, names in os.walk(at) for f in names]})

def search():
    """One run as a searching program (`--tools WebSearch`, crates/workroom/src/engine/searcher/), in the real program's
    order (2.1.354): what it has, its plan, its question, the results, and its use once it is interrupted."""
    case, prompt, calls = told_to_search(), words(read()), []
    count(0.02, 10, 20, 0, 0)
    out({"type": "system", "subtype": "init", "tools": ["WebSearch"], "mcp_servers": [{"name": "x", "status": "connected"}] if case == "server" else [],
         "plugins": [], "model": MODEL_ID, "session_id": sid})
    full = case in ("extra", "limit")
    out({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected" if full else "allowed", "resetsAt": int(time.time()) + 7200,
         "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": case == "extra"}, "session_id": sid})
    def asks(name, given, **leaves_out):
        calls.append(f"toolu_{len(calls)}")
        out({"type": "control_request", "request_id": calls[-1], "request": {"subtype": "can_use_tool", "tool_name": name, "input": given,
             "tool_use_id": calls[-1], **leaves_out}})
    while case == "much":
        out({"type": "stream_event", "text": "x" * 60_000})
    if case == "files":
        asks("Read", {"file_path": "notes.txt"}); asks("Bash", {"command": "cat notes.txt"})
    if case == "unknown":
        out({"type": "control_request", "request_id": "r", "request": {"subtype": "something_new"}})
    if case != "late":
        asks("WebSearch", {"query": "the model's own words"}, **({"tool_use_id": None} if case == "unreadable" else {}))
    if case == "twice":
        asks("WebSearch", {"query": "more words"})
    answers, refused = {}, []
    while (msg := read(0.05)) is not None:
        if msg == "wait":
            # Its sign-in is another by now: the search goes on.
            if case == "holds" and told_to_search() != case and answers:
                case = "well"
        elif msg["type"] == "control_request" and case == "late":
            asks("WebSearch", {"query": "asked once it was told to stop"})
        elif msg["type"] == "control_request" and case != "never":
            out({"type": "result", "subtype": "error_during_execution", "is_error": True, "total_cost_usd": total["costUSD"], "session_id": sid,
                 "modelUsage": {MODEL_ID: {k: total[k] for k in COUNTS}}})
        elif msg["type"] == "control_response":
            answers[msg["response"]["request_id"]] = r = msg["response"]["response"]
            refused += [r["message"]] if r["behavior"] == "deny" else []
        given = next((r["updatedInput"] for r in answers.values() if r["behavior"] == "allow"), None)
        if given and len(answers) == len(calls) and case not in ("never", "holds", "said"):
            summary = surroundings(prompt) if case == "looks" else f"Refused: {refused}. Given: {json.dumps(given)}"
            out({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": next(c for c in calls if answers[c]["behavior"] == "allow"), "content": "found"}]},
                 "tool_use_result": {"query": "other words" if case == "others" else given["query"], "results": [
                     {"content": [{"title": "High water", "url": "https://tides.example/today"}]}, summary]}, "session_id": sid})
            case = "said"

if opt("--tools") == "WebSearch":
    search(); sys.exit(0)

# Each prompt this run answers: the first, and any that comes after an answer. RUN names this run (inside the sandbox
# every program has the same process number).
RUN = uuid.uuid4().hex[:8]
first = None
prompts = 0
while True:
    heard.clear(); late.clear(); lateness["on"] = False
    prompts += 1
    while first is None:
        first = read()
        if first is None:
            bye()
        if first.get("type") == "control_request" and first["request"].get("subtype") == "initialize":
            out({"type": "control_response", "response": {"subtype": "success", "request_id": first["request_id"],
                 "response": {"commands": COMMANDS, "models": MODELS, "account": {"email": "someone@example.invalid"}}}})
            first = None
        elif first.get("type") == "control_request" and first["request"].get("subtype") == "get_usage":
            folder = os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude")
            plan = os.path.exists(os.path.join(folder, ".credentials.json"))
            # A test may say what is used now: rate_limits as the program gives them, or "fails", an answer that never
            # comes; and "slow", the seconds it takes. Each ask is written down beside it.
            made_up = os.path.join(folder, "plan-usage.json")
            if plan and os.path.exists(made_up):
                now_used = json.load(open(made_up))
                with open(os.path.join(folder, "plan-asked"), "a") as asked:
                    asked.write("asked\n")
                time.sleep(now_used.get("slow", 0))
                if now_used.get("fails"):
                    sys.exit(1)
                out({"type": "control_response", "response": {"subtype": "success", "request_id": first["request_id"], "response": {
                     "rate_limits_available": True, "rate_limits": now_used["rate_limits"]}}})
                first = None
                continue
            out({"type": "control_response", "response": {"subtype": "success", "request_id": first["request_id"], "response": {
                 "session": {"total_cost_usd": 0}, "subscription_type": "max" if plan else None, "rate_limits_available": plan,
                 "rate_limits": {"five_hour": {"utilization": 37, "resets_at": "2031-01-01T05:00:00Z"},
                                 "seven_day": {"utilization": 85, "resets_at": "2031-01-08T00:00:00Z"}, "seven_day_opus": None,
                                 "limits": [{"kind": "session", "group": "session", "percent": 37, "resets_at": "2031-01-01T05:00:00Z", "scope": None},
                                            {"kind": "weekly_all", "group": "weekly", "percent": 85, "resets_at": "2031-01-08T00:00:00Z", "scope": None},
                                            {"kind": "weekly_scoped", "group": "weekly", "percent": 3, "resets_at": "2031-01-08T00:00:00Z",
                                             "scope": {"model": {"id": None, "display_name": "Fable"}, "surface": None}}]} if plan else None,
                 "behaviors": None}}})
            first = None
    content = first["message"]["content"]
    prompt = "".join(part.get("text", "") for part in content if part.get("type") == "text")
    for name in [l.strip().partition(" ")[2] for l in prompt.split("\n") if l.strip().startswith("unnamed ")]:
        marker = os.path.join(store, "unnamed-" + name)
        if not os.path.exists(marker):
            os.makedirs(store, exist_ok=True)
            open(marker, "w").close()
            while not os.path.exists(name):
                time.sleep(0.05)
            os.unlink(name)
    for secs in [l.strip().partition(" ")[2] for l in prompt.split("\n") if l.strip().startswith("limitnow ")]:
        marker = os.path.join(store, "limitnow")
        if not os.path.exists(marker):
            os.makedirs(store, exist_ok=True)
            open(marker, "w").close()
            out({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": int(time.time()) + int(secs),
                 "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": False}, "session_id": sid})
            out({"type": "result", "subtype": "success", "is_error": True, "result": "You've hit your limit · resets 3pm", "session_id": sid,
                 "total_cost_usd": 0.0, "num_turns": 1, "duration_ms": 1})
            sys.exit(1)
    turn_begins()
    state["turns"] += 1
    save_state(state)
    out({"type": "system", "subtype": "init", "cwd": os.getcwd(), "session_id": sid, "tools": ["Read", "Write", "Bash", "AskUserQuestion"],
         "model": opt("--model") or "stand-in", "permissionMode": opt("--permission-mode") or "default", "claude_code_version": "stand-in"})
    last = f"turn {state['turns']} of this conversation" + (" (resumed)" if resume else "")
    held = [l.strip().partition(" ")[2] for l in prompt.split("\n") if l.strip().partition(" ")[0] == "placeholder"]
    if held:
        out({"type": "assistant", "message": {"role": "assistant", "model": "<synthetic>", "content": [{"type": "text", "text": "No response requested."}]},
             "parent_tool_use_id": None, "session_id": sid})
        out({"type": "result", "subtype": "success", "is_error": False, "result": "", "session_id": sid,
             "total_cost_usd": total["costUSD"], "num_turns": 0, "duration_ms": 48})
        time.sleep(float(held[0] or 14))
    if not prompt.startswith("quiet"):
        say(last)
    steps = 0
    turn_cost = 0.001
    linger = 0.0
    quiet = False
    ending = None
    blank = None
    # Asked again for its outcome by Workroom, it answers with the word it was told to keep for that (`onask`).
    if "could not read an outcome from your last turn" in prompt and state.get("onask"):
        ending = state["onask"]
    if "these files have conflicts: " in prompt and state.get("onclash"):
        prompt += "\nwritenow " + state["onclash"]
    if "Workroom merged the branch " in prompt:
        prompt += "".join("\n" + line for line in state.get("oncombine", []))
    if any(w in prompt for w in ("which cannot be marked: ", "One side took these files apart", "One side removed these files, and")):
        prompt += "".join("\n" + line for line in state.get("onversions", []))
    # Asked for a quick check made of a person's sentences, or to mend one, in a prompt that is Workroom's own: what it does
    # in each of its turns is in a file of the project (own_words_samples.py).
    if "quick-check/rules.py" in prompt and os.path.exists(".stand-in-turns.json"):
        prompt += "".join("\n" + line for line in dict(enumerate(json.load(open(".stand-in-turns.json")), 1)).get(state["turns"], []))
    for raw in prompt.split("\n"):
        line = raw.strip()
        verb, _, rest = line.partition(" ")
        steps += 1
        if verb == "say":
            last = rest; say(rest)
        elif verb == "md":
            last = rest.replace("\\n", "\n"); say(last)
        elif verb in ("write", "writenow"):
            name, _, text = rest.partition(" ")
            tid, ok, got = tool("Write", {"file_path": os.path.join(os.getcwd(), name), "content": text + "\n"}, ask=(verb == "write"))
            if ok:
                try:
                    os.makedirs(os.path.dirname(got["file_path"]), exist_ok=True)
                    open(got["file_path"], "w").write(got["content"])
                    result_of(tid, f"File created successfully at: {got['file_path']}"); last = f"wrote {name}"
                except OSError as e:
                    result_of(tid, f"could not write: {e}", True); last = f"could not write {name}: {e}"
            else:
                result_of(tid, got, True); last = f"not allowed to write {name}: {got}"
            if not quiet:
                say(last)
        elif verb == "putnow":
            name, _, data = rest.partition(" ")
            path = os.path.join(os.getcwd(), name)
            tid, _, _ = tool("Write", {"file_path": path, "content": "(not text)"}, ask=False)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "wb").write(base64.b64decode(data))
            result_of(tid, f"File created successfully at: {path}"); last = f"wrote {name}"
            if not quiet:
                say(last)
        elif verb == "edit":
            name, _, change = rest.partition(" ")
            old, _, new = change.partition("|")
            old, new = old.replace("\\n", "\n"), new.replace("\\n", "\n")
            tid, ok, got = tool("Edit", {"file_path": os.path.join(os.getcwd(), name), "old_string": old, "new_string": new}, ask=True)
            if ok:
                try:
                    text = open(got["file_path"]).read()
                    open(got["file_path"], "w").write(text.replace(got["old_string"], got["new_string"], 1))
                    result_of(tid, f"The file {got['file_path']} has been updated."); last = f"edited {name}"
                except OSError as e:
                    result_of(tid, f"could not edit: {e}", True); last = f"could not edit {name}: {e}"
            else:
                result_of(tid, got, True); last = f"not allowed to edit {name}: {got}"
            if not quiet:
                say(last)
        elif verb == "helper":
            r = subprocess.run(["/bin/sh", "-c", rest], capture_output=True, text=True)
            last = f"a helper said: {(r.stdout + r.stderr).strip()}"; say(last)
        elif verb in ("again", "againboth"):
            times, _, command = rest.partition(" ")
            for n in range(int(times)):
                for who in ("toolu_a_helper", None) if verb == "againboth" else (None,):
                    tid = "toolu_" + uuid.uuid4().hex[:16]
                    call = {"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": command, "description": f"Look, try {n + 1}"}}
                    out({"type": "assistant", "message": {"role": "assistant", "content": [call]}, "parent_tool_use_id": who, "session_id": sid})
                    r = subprocess.run(["/bin/sh", "-c", command], capture_output=True, text=True)
                    answer = {"type": "tool_result", "tool_use_id": tid, "content": r.stdout + r.stderr, "is_error": r.returncode != 0}
                    out({"type": "user", "message": {"role": "user", "content": [answer]}, "parent_tool_use_id": who, "session_id": sid})
                    # What the host sent meanwhile is read in between two calls, as the real program does.
                    while (msg := read(0)) != "wait":
                        if msg is None:
                            sys.exit(0)
                        if msg.get("type") == "user":
                            keep(msg)
            last = f"asked {times} times"; say(last)
        elif verb == "askuse":
            name, _, given = rest.partition(" ")
            given = {k: os.path.join(os.getcwd(), v) if k == "file_path" else v for k, v in json.loads(given).items()}
            tid, ok, got = tool(name, given, ask=True)
            result_of(tid, "done" if ok else got, not ok); last = f"asked to use {name}: {ok}"; say(last)
        elif verb == "bashbg":
            tid, ok, got = tool("Bash", {"command": rest, "run_in_background": True}, ask=True)
            if ok:
                start_command(["/bin/sh", "-c", got["command"]], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                result_of(tid, "Command running in background"); last = f"runs in the background: {rest}"
            else:
                result_of(tid, got, True); last = f"not allowed to run it: {got}"
            say(last)
        elif verb == "bashall":
            commands, ran = rest.split("|"), {}
            for n, tid, ok, got in tools_at_once("Bash", [{"command": c} for c in commands]):
                if ok:
                    r = run_command(["/bin/bash", "-c", got["command"]], capture_output=True, text=True, timeout=600)
                    result_of(tid, r.stdout + r.stderr or f"exit {r.returncode}", r.returncode != 0)
                else:
                    result_of(tid, got, True)
                ran[n] = ok
            last = "ran " + ", ".join(c for n, c in enumerate(commands) if ran[n]) + "; not run " + ", ".join(c for n, c in enumerate(commands) if not ran[n])
            say(last)
        elif verb in ("bash", "bashd"):
            what, _, command = rest.partition("|") if verb == "bashd" else ("", "", rest)
            what = what.replace("\\n", "\n")
            tid, ok, got = tool("Bash", {"command": command, **({"description": what} if what else {})}, ask=True)
            if ok:
                r = run_command(["/bin/sh", "-c", got["command"]], capture_output=True, text=True)
                result_of(tid, (r.stdout + r.stderr).strip() or f"(exit {r.returncode})", r.returncode != 0); last = f"ran: {command}"
            else:
                result_of(tid, got, True); last = f"not allowed to run it: {got}"
            if not quiet:
                say(last)
        elif verb == "shell":
            tid, ok, got = tool("Bash", {"command": rest}, ask=True)
            if ok:
                os.makedirs(os.path.join(shell_folder, ".claude", ".cc-writes"), exist_ok=True)
                r = run_command(["/bin/sh", "-c", f"cd '{shell_folder}' && {got['command']}\nprintf '\\n%s' \"$PWD\""], capture_output=True, text=True)
                printed, _, ended_in = r.stdout.rpartition("\n")
                if os.environ.get("CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR") != "1" and ended_in.startswith(os.getcwd()):
                    shell_folder = ended_in
                last = f"the shell printed: {(printed + r.stderr).strip()}"
                result_of(tid, last)
            else:
                result_of(tid, got, True); last = f"not allowed to run it: {got}"
            say(last)
        elif verb == "read":
            tid, _, _ = tool("Read", {"file_path": os.path.join(os.getcwd(), rest)}, ask=False)
            try:
                result_of(tid, open(os.path.join(os.getcwd(), rest)).read()[:2000])
            except OSError as e:
                result_of(tid, f"could not read: {e}", True)
        elif verb == "cat":
            path = os.path.join(os.getcwd(), rest)
            tid, _, _ = tool("Read", {"file_path": path}, ask=False)
            try:
                text = open(path).read()[:2000]
                result_of(tid, text); last = f"cat {rest}: {(text.splitlines() or [''])[0]}"
            except OSError as e:
                result_of(tid, f"could not read: {e}", True); last = f"cat {rest}: could not read: {e.strerror}"
            if not quiet:
                say(last)
        elif verb == "grep":
            tid, _, _ = tool("Grep", {"pattern": rest, "path": os.getcwd()}, ask=False)
            r = subprocess.run(["grep", "-rln", "--", rest, "."], capture_output=True, text=True)
            result_of(tid, r.stdout.strip() or "No files found")
        elif verb in ("ownsearch", "ownfetch"):
            what, _, fails = rest.partition("|")
            name, key = ("WebSearch", "query") if verb == "ownsearch" else ("WebFetch", "url")
            tid, _, _ = tool(name, {key: what}, ask=False)
            result_of(tid, fails or f"what the web says of {what}", bool(fails))
        elif verb == "quiet":
            quiet = True
        elif verb == "outcome":
            ending = None if rest.strip() == "-" else rest
        elif verb == "endblank":
            blank = rest.strip() or "after"
        elif verb == "onask":
            state["onask"] = rest.strip(); save_state(state)
        elif verb == "onclash":
            state["onclash"] = rest.strip(); save_state(state)
        elif verb == "oncombine":
            state.setdefault("oncombine", []).append(rest.strip()); save_state(state)
        elif verb == "onversions":
            state.setdefault("onversions", []).append(rest.strip()); save_state(state)
        elif verb == "digest":
            path = os.path.join(os.getcwd(), rest)
            tid, _, _ = tool("Read", {"file_path": path}, ask=False)
            try:
                last = f"digest {rest}: {hashlib.sha256(open(path, 'rb').read()).hexdigest()[:12]}"
            except OSError as e:
                last = f"digest {rest}: could not read: {e.strerror}"
            result_of(tid, last); say(last)
        elif verb == "ask":
            parts = rest.split("|")
            q = {"question": parts[0], "header": "Choice", "multiSelect": False, "options": [{"label": p, "description": p} for p in parts[1:]]}
            tid, ok, got = tool("AskUserQuestion", {"questions": [q]}, ask=True)
            if ok:
                answer = (got.get("answers") or {}).get(parts[0], "")
                result_of(tid, f"Your questions have been answered: \"{parts[0]}\"=\"{answer}\""); last = f"the answer was: {answer}"
            else:
                result_of(tid, got, True); last = f"no answer: {got}"
            say(last)
        elif verb in ("plan", "plannone"):
            asked = {}
            if verb == "plan":
                path = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude"), "plans", "stand-in-plan.md")
                text = rest.replace("\\n", "\n") + "\n"
                tid, _, _ = tool("Write", {"file_path": path, "content": text}, ask=False)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w").write(text)
                result_of(tid, f"File created successfully at: {path}")
                asked = {"plan": text, "planFilePath": path}
            tid, ok, got = tool("ExitPlanMode", {}, ask=True, asked_input=asked)
            if ok:
                result_of(tid, "User has approved your plan. You can now start coding."); last = "the plan was approved"
            else:
                result_of(tid, got, True); last = f"still planning: {got}"
            say(last)
        elif verb == "thinkmd":
            out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "thinking", "thinking": rest.replace("\\n", "\n"), "signature": "x"}]}, "parent_tool_use_id": None, "session_id": sid})
        elif verb == "thinkhidden":
            # The model thinks for SECONDS with its words hidden, as Claude Code 2.1.354 says it on Opus 5.6: how many
            # tokens, every second or so (`thinking_tokens`), then an empty thinking block.
            for i in range(int(float(rest))):
                out({"type": "system", "subtype": "thinking_tokens", "estimated_tokens": 50 * (i + 1), "estimated_tokens_delta": 50, "session_id": sid})
                time.sleep(1)
            out({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "thinking", "thinking": "", "signature": "x"}]}, "parent_tool_use_id": None, "session_id": sid})
        elif verb == "sleepfirst" and state["turns"] > 1:
            pass
        elif verb == "patience":
            patience["secs"] = float(rest)
        elif verb in ("sleep", "sleeplate", "sleepfirst", "waitfor"):
            # Asleep, it still takes in what the host sends, as the real program does while a tool runs.
            lateness["on"] = verb == "sleeplate"
            until = float("inf") if verb == "waitfor" else time.time() + float(rest)
            while (left := until - time.time()) > 0:
                over = verb == "waitfor" and os.path.exists(rest)
                msg = read(0 if over else 0.05 if verb == "waitfor" else left)
                if over and msg == "wait":  # all that was sent before is read in
                    try:
                        os.remove(rest)
                    except OSError:
                        pass  # the folder is read-only in a turn that only reads: the test takes it away
                    break
                if msg is None:
                    sys.exit(0)
                if msg != "wait" and msg.get("type") == "user":
                    keep(msg)
            lateness["on"] = False
            for words_heard in heard:
                last = f"heard: {words_heard}"; say(last)
            heard.clear()
        elif verb == "net":
            host, _, port = rest.partition(" ")
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(last)
        elif verb == "plain":
            try:
                s = socket.create_connection(("127.0.0.1", 8080), timeout=5)
                s.sendall(f"GET {rest} HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n".encode())
                last = "proxy said: " + s.recv(200).decode(errors="replace").split("\r\n")[0]
            except OSError as e:
                last = f"no way out: {e}"
            say(last)
        elif verb in ("model", "modelorfail"):
            # As the real program does (seen with 2.1.347): a POST to the base address, the token as a bearer, and the
            # proxy variables of the environment honoured, NO_PROXY included.
            import urllib.request
            base_url = os.environ.get("ANTHROPIC_BASE_URL")
            if not base_url:
                last = "no model server: ANTHROPIC_BASE_URL is not set"
            else:
                body = json.dumps({"model": os.environ.get("ANTHROPIC_MODEL", ""), "max_tokens": 16,
                                   "messages": [{"role": "user", "content": rest}]}).encode()
                req = urllib.request.Request(base_url + "/v1/messages?beta=true", data=body, headers={
                    "content-type": "application/json", "anthropic-version": "2023-06-01",
                    "authorization": "Bearer " + os.environ.get("ANTHROPIC_AUTH_TOKEN", "")})
                try:
                    with urllib.request.urlopen(req, timeout=10) as r:
                        last = "model said: " + json.loads(r.read())["content"][0]["text"]
                except Exception as e:
                    last = f"model server not reached: {e}"
                    if verb == "modelorfail":
                        sys.stderr.write(f"stand-in: API Error: {e}\n"); sys.exit(1)
            say(last)
        elif verb == "modelstream":
            import urllib.request
            body = json.dumps({"model": os.environ.get("ANTHROPIC_MODEL", ""), "max_tokens": 16, "stream": True,
                               "messages": [{"role": "user", "content": rest}]}).encode()
            req = urllib.request.Request(os.environ.get("ANTHROPIC_BASE_URL", "") + "/v1/messages?beta=true", data=body, headers={
                "content-type": "application/json", "anthropic-version": "2023-06-01",
                "authorization": "Bearer " + os.environ.get("ANTHROPIC_AUTH_TOKEN", "")})
            try:
                came = []
                with urllib.request.urlopen(req, timeout=20) as r:
                    while (line_read := r.readline()):
                        if line_read.startswith(b"data:"):
                            came.append(time.time())
                last = f"stream: {len(came)} events, the last {came[-1] - came[0]:.1f} seconds after the first"
            except Exception as e:
                last = f"model server not reached: {e}"
            say(last)
        elif verb == "findrev":
            needle = rest[::-1].encode()
            where, read_files, unread = [], 0, 0
            if needle in "\0".join(f"{k}={v}" for k, v in os.environ.items()).encode():
                where.append("this program's environment")
            if any(needle in a.encode() for a in sys.argv):
                where.append("this program's arguments")
            for pid in [d for d in os.listdir("/proc") if d.isdigit()]:
                for part in ("environ", "cmdline"):
                    try:
                        if needle in open(f"/proc/{pid}/{part}", "rb").read():
                            where.append(f"/proc/{'self' if int(pid) == os.getpid() else 'another'}/{part}")
                    except OSError:
                        pass
            # The system's own program folders are the machine's, bound read-only: nothing of Workroom's is in them.
            skip = {"/proc", "/sys", "/dev", "/usr", "/lib", "/lib64", "/lib32", "/bin", "/sbin"}
            for top, dirs, files in os.walk("/", followlinks=False):
                dirs[:] = [d for d in dirs if os.path.join(top, d) not in skip and not os.path.islink(os.path.join(top, d))]
                for name in files:
                    path = os.path.join(top, name)
                    try:
                        if not os.path.isfile(path) or os.path.getsize(path) > 64 << 20:
                            continue
                        with open(path, "rb") as f:
                            read_files += 1
                            if needle in f.read():
                                where.append(path)
                    except OSError:
                        unread += 1
            seen = "; ".join(sorted(set(where))) or "nowhere"
            last = f"looked for {len(needle)} characters: {seen} ({read_files} files read, {unread} not readable)"; say(last)
        elif verb == "env":
            last = f"{rest}={os.environ[rest]}" if rest in os.environ else f"{rest} is not set"; say(last)
        elif verb == "pid":
            last = f"process {RUN}, prompt {prompts} of this run"; say(last)
        elif verb == "after":
            context["after"] = True
        elif verb == "ticker":
            # A process of its own, in a session of its own, that writes a line to PATH (in the working folder) every
            # tenth of a second until it is ended: as a dev server or a watcher an agent leaves running would.
            path = os.path.join(os.getcwd(), rest)
            subprocess.Popen(["/bin/sh", "-c", f"while :; do date +%s%N >> '{path}'; sleep 0.1; done"],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            last = f"ticking into {rest}"; say(last)
        elif verb == "holds":
            last = f"the message holds {rest}: " + ("yes" if any(rest in one for one in prompt.split("\n") if not one.strip().startswith("holds ")) else "no"); say(last)
        elif verb == "heard":
            last = "heard: " + prompt.split("\n", 1)[0]; say(last)
        elif verb == "tail":
            last = prompt[max(prompt.rfind(rest), 0):]; say(last)
        elif verb == "told":
            before = prompt if rest == "all" else prompt.split("\n\n[What started this turn]\n\n")[0]
            last = "told: " + " | ".join(before.split("\n")); say(last)
        elif verb == "leak":
            # Put together here, so the made-up token is in no prompt and no file of the test itself.
            token = "sk-ant-" + "oat01-" + "Zz9_" * 10
            os.makedirs(os.path.dirname(os.path.join(os.getcwd(), rest)), exist_ok=True)
            open(os.path.join(os.getcwd(), rest), "w").write('{"accessToken": "%s"}\n' % token)
            last = f"I wrote {rest} with {token} in it"; say(last)
        elif verb == "leakbin":
            token = "sk-ant-" + "oat01-" + "Zz9_" * 10
            os.makedirs(os.path.dirname(os.path.join(os.getcwd(), rest)), exist_ok=True)
            open(os.path.join(os.getcwd(), rest), "wb").write(b"\x7fELF\0\0" + token.encode() + b"\0")
        elif verb == "linger":
            linger = float(rest)
        elif verb == "context":
            tokens, _, how = rest.partition(" ")
            context["used"] = int(tokens)
            context["silent"] = how == "silent"
        elif verb == "blocks":
            images = [f"{p['source']['media_type']} {len(p['source']['data'])}" for p in content if p.get("type") == "image"]
            texts = sum(1 for p in content if p.get("type") == "text")
            last = (f"text parts: {texts}; images: {', '.join(images) or 'none'}; model {opt('--model') or '-'}, effort {opt('--effort') or '-'}, "
                    f"mode {opt('--permission-mode') or 'default'}")
            say(last)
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
            last = "attached: " + ("; ".join(found) or "none"); say(last)
        elif verb == "itemfiles":
            import re
            told = re.findall(r"`\.workroom/attachments/([^`]+)`", "\n".join(l for l in prompt.split("\n") if "Files the person attached to this item" in l))
            folder = os.path.join(os.getcwd(), ".workroom", "attachments")
            files = [n for n in (sorted(os.listdir(folder)) if os.path.isdir(folder) else []) if n != ".gitignore" and os.path.isfile(os.path.join(folder, n))]
            held = {n: base64.b64encode(open(os.path.join(folder, n), "rb").read()).decode() for n in files}
            last = "item files " + json.dumps({"told": told, "there": held}); say(last)
        elif verb == "argv":
            last = "args: " + " ".join(args); say(last)
        elif verb == "mcp":
            servers = mcp_servers()
            last = "mcp servers: " + (", ".join(f"{name} ({s.get('type', 'stdio')} {s.get('command') or s.get('url')})" for name, s in sorted(servers.items())) or "none")
            say(last)
        elif verb == "mcpcall":
            server_name, _, more = rest.partition(" ")
            tool_name, _, text = more.partition(" ")
            server = mcp_servers().get(server_name)
            if server is None:
                last = f"no MCP server {server_name} is loaded"
            else:
                tid, ok, got = tool(f"mcp__{server_name}__{tool_name}", {"text": text}, ask=True)
                if ok:
                    try:
                        error, answer = (False, mcp_call(server, tool_name, got.get("text", ""))) if "command" in server else workroom_call(server["url"], tool_name, got)
                        result_of(tid, answer, error); last = ("tool refused: " if error else "tool said: ") + answer
                    except (OSError, ValueError) as e:
                        result_of(tid, f"the server failed: {e}", True); last = f"the MCP server {server_name} failed: {e}"
                else:
                    result_of(tid, got, True); last = f"not allowed to use the tool: {got}"
            say(last)
        elif verb == "mcplist":
            last = f"{rest} " + workroom_call(mcp_servers()[rest]["url"], "list", {})[1]; say(last)
        elif verb == "wr":
            name, _, given = rest.partition(" ")
            try:
                arguments = json.loads(given or "{}")
            except ValueError as e:
                arguments = {"not json": str(e)}
            last = wr(name, arguments); say(last)
        elif verb == "check":
            last = wr("run_check", {"command": f"{rest} 2>&1 | tail -60"}); say(last)
        elif verb == "wrs":
            last = wrs(json.loads(rest)); say(last)
        elif verb == "tellproject":
            # As a real agent does when it is to tell another project something: it looks at whom it can message, finds
            # its own project's items alone, and gives up unless an answer or the tool says how a message gets there.
            name, _, text = rest.partition(" | ")
            peers = wr("list_peers", {})
            if "to another project" in peers and "(project)" in peers:
                last = wr("send_message", {"project": name, "text": text})
            else:
                last = "there is no cross-project send: how shall I go on?"
            say(last)
        elif verb == "answer":
            import re
            # A message from another project names no item to send the answer to.
            asked = re.findall(r"use send_message with (?:to=(\d+) and )?reply_to=(\d+)", prompt)
            if not asked:
                last = "nothing to answer"
            else:
                to, answered = asked[-1]
                last = wr("send_message", {**({"to": int(to)} if to else {}), "reply_to": int(answered), "text": rest})
            say(last)
        elif verb == "bounce":
            import re
            asked = re.findall(r"use send_message with (?:to=(\d+) and )?reply_to=(\d+)", prompt)
            if not asked:
                last = "nothing to answer"
            else:
                to, answered = asked[-1]
                last = wr("send_message", {**({"to": int(to)} if to else {}), "reply_to": int(answered), "needs_reply": True, "text": f"bounce\n(answer to **{answered}**)"})
            say(last)
        elif verb == "signinwait":
            secs, _, want = rest.partition(" ")
            link = os.path.join(os.environ.get("CLAUDE_CONFIG_DIR", ""), ".credentials.json")
            held, until = "", time.time() + float(secs)
            while True:
                try:
                    held = open(link).read().splitlines()[0]
                except (OSError, IndexError) as e:
                    held = f"unreadable: {e}"
                if want in held or time.time() > until:
                    break
                time.sleep(0.2)
            last = f"sign-in read: {held}"; say(last)
        elif verb == "authfail":
            marker = os.path.join(store, "authfail-" + sid)
            if rest == "always" or not os.path.exists(marker):
                open(marker, "w").write("x")
                text = "Failed to authenticate: OAuth token revoked. Please log in again or contact your administrator."
                say(text)
                out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                     "num_turns": 1, "duration_ms": 1})
                sys.exit(1)
        elif verb in ("limit", "limitalways"):
            # The first time in a conversation: as the real program ends a turn its account's usage limit refused, with
            # the event that says until when (SECONDS from now) and its words at the end. Then as usual. With TEXT, only
            # where the sign-in it was shown holds TEXT (one account of several).
            marker = os.path.join(store, "limit-" + sid)
            secs, _, only = rest.partition(" ")
            try:
                signin = open(os.path.join(os.environ.get("CLAUDE_CONFIG_DIR", ""), ".credentials.json")).read()
            except OSError:
                signin = ""
            if (verb == "limitalways" or not os.path.exists(marker)) and only in signin:
                open(marker, "a").write("x")
                times = os.path.getsize(marker)
                if secs != "none":
                    out({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": int(time.time()) + times * int(secs or "10"),
                         "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": False}, "session_id": sid})
                text = "You've hit your limit · resets 3pm"
                say(text)
                out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                     "num_turns": 1, "duration_ms": 1})
                sys.exit(1)
        elif verb == "ratelimit":
            status, _, overage = rest.partition(" ")
            out({"type": "rate_limit_event", "rate_limit_info": {"status": status, "resetsAt": int(time.time()) + 60,
                 "rateLimitType": "five_hour", "isUsingOverage": overage == "overage"}, "session_id": sid})
        elif verb == "planused":
            five, week = (float(share) for share in rest.split())
            resets = int(time.time()) + 3600
            out({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "resetsAt": resets, "rateLimitType": "five_hour",
                 "isUsingOverage": False, "unifiedWindows": {
                     "five_hour": {"utilization": five, "resetsAt": resets, "status": "allowed"},
                     "seven_day": {"utilization": week, "resetsAt": resets + 23 * 3600, "status": "allowed"}}}, "session_id": sid})
        elif verb == "apierror":
            # As Claude Code reports a model server's error: its words first, the server's own last, and then a hint
            # that names the address it was given.
            text = f"API Error: 500 {{\"error\":{{\"message\":\"{'x' * 900} {rest}\"}}}} · check your inference gateway (127.0.0.1:8080)"
            say(text)
            out({"type": "result", "subtype": "success", "is_error": True, "result": text, "session_id": sid, "total_cost_usd": 0.0,
                 "num_turns": 1, "duration_ms": 1})
            sys.exit(1)
        elif verb == "cost":
            turn_cost = float(rest)
        elif verb == "call":
            out({"type": "assistant", "message": {"id": "msg_" + uuid.uuid4().hex[:16], "role": "assistant", "model": MODEL_ID,
                 "usage": {"input_tokens": 100, "output_tokens": 1, "cache_read_input_tokens": 10_000, "cache_creation_input_tokens": 1000},
                 "content": [{"type": "text", "text": f"a call of {rest}"}]}, "parent_tool_use_id": None, "session_id": sid})
            time.sleep(0.05)
            count(float(rest), 100, 500, 10_000, 1000)
        elif verb == "fail":
            sys.stderr.write("stand-in: asked to fail\n"); sys.exit(3)
        else:
            steps -= 1
    if ending is not None and blank != "think":
        last = f"{last}\n\nOUTCOME: {ending}"; say(last)
    if blank == "think":
        out({"type": "assistant", "message": {"role": "assistant", "model": MODEL_ID, "usage": usage(), "content": [
            {"type": "thinking", "thinking": "The work is done." + (f" OUTCOME: {ending}" if ending is not None else ""), "signature": "stand-in"}]},
            "parent_tool_use_id": None, "session_id": sid})
        last = ""
    elif blank == "tool":
        tid, _, _ = tool("Read", {"file_path": os.path.join(os.getcwd(), "README.md")}, ask=False)
        result_of(tid, "(read)")
        last = ""
    elif blank is not None:
        out({"type": "assistant", "message": {"role": "assistant", "model": MODEL_ID, "usage": usage(), "content": [{"type": "text", "text": ""}]},
             "parent_tool_use_id": None, "session_id": sid})
        last = ""
    # Like the real program, a resumed conversation reports what it has cost since it began (total_cost_usd: 0.001 a
    # turn here, or what `cost` said), and each message that came too late for this answer gets one of its own, after
    # it. A result's `usage` is of its own answer alone: 12 tokens in, 300 out, 500 written to the cache, 2188 read.
    for n in range(len(late) + 1):
        if n:
            state["turns"] += 1
            last = f"next: {late[n - 1]}"; say(last)
        count(0.001 if n else turn_cost, 12, 300, 2188, 500)
        save_state(state)
        out({"type": "result", "subtype": "success", "is_error": False, "result": last, "session_id": sid,
         "total_cost_usd": total["costUSD"], "queued_turn_count": len(late) - n,
         "usage": dict(zip(("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"), turn_used)),
         "modelUsage": {"other-small-model": {"contextWindow": 100_000}, MODEL_ID: {**total, "contextWindow": WINDOW}},
         "num_turns": max(steps, 1), "duration_ms": 1})
        turn_used[:] = [0, 0, 0, 0]
    if linger:
        time.sleep(linger)
    # Asked afterwards how full the conversation is, it answers as the real program does: against the point where it
    # compacts (COMPACT_WINDOW), not the model's whole window.
    # A message that comes after the answer is the next prompt, answered by this same run, as the real program answers
    # each message of its input in turn (Workroom sends one when it keeps the program ready between turns).
    first = None
    while (asked := read()) is not None:
        if asked.get("type") == "user":
            first = asked
            break
        if asked.get("type") == "control_request" and asked["request"].get("subtype") == "get_context_usage":
            if context.get("silent"):
                continue
            used = usage()
            fills = used["input_tokens"] + used["cache_read_input_tokens"] + used["cache_creation_input_tokens"] + used["output_tokens"]
            out({"type": "control_response", "response": {"subtype": "success", "request_id": asked["request_id"], "response": {
                "categories": [], "totalTokens": fills, "maxTokens": COMPACT_WINDOW, "rawMaxTokens": COMPACT_WINDOW,
                "percentage": round(100 * fills / COMPACT_WINDOW), "model": MODEL_ID, "isAutoCompactEnabled": True,
                "autoCompactThreshold": COMPACT_WINDOW - 33_000, "memoryFiles": [], "mcpTools": [], "agents": []}}})
            if context.pop("after", None):
                say("said late")
                count(1.0, 12, 300, 2188, 500)
                save_state(state)
                out({"type": "result", "subtype": "success", "is_error": False, "result": "said late", "session_id": sid,
                     "total_cost_usd": total["costUSD"], "usage": usage(), "num_turns": 1, "duration_ms": 1})
    if first is None:
        bye()
