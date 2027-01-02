"""What every part of the flow check (flow.py) shares: the check count and check(), the Workroom under test,
git and process helpers, the stand-ins' paths, and every other name more than one part uses. The count lives
here alone: a part calls check(); flow.py adds the counts of the parts it runs beside it to flowlib.checks."""
import contextlib, http.client, json, os, pathlib, re, select, signal, socket, sqlite3, subprocess, sys, threading, time, urllib.request, urllib.error

WORKROOM = str(pathlib.Path(sys.argv[1]).resolve())
FAKE = str(pathlib.Path(__file__).resolve().parent / "fake_claude.py")
# Workroom's own server, as the stand-ins say it: every agent but a quick chat's is given it (`messages`).
OWN_SERVER = "workroom (http http://127.0.0.1:8081/.workroom/mcp)"
# The same server as a program, for an agent that takes no remote tools.
OWN_PROGRAM = "workroom (stdio /opt/workroom/bin/workroom-tools)"
FAKE_ACP = str(pathlib.Path(__file__).resolve().parent / "fake_acp.py")


checks, failed = 0, []


def check(ok, what, detail=""):
    global checks
    checks += 1
    print(("ok     " if ok else "FAILED ") + what + (f"  [{detail}]" if detail and not ok else ""), flush=True)
    if not ok:
        failed.append(what)
    return ok


# The version of "Before you start" this program shows, as a script that accepts it must name it.
CONSENT = "12"

# How long a start may take to print the line that says where its page is.
START_LIMIT = 120
# How a start's warning begins when its trial of a sandbox inside a sandbox took too long (machine_checks.rs, UNKNOWN):
# the one warning a start may print before its first line here. It says the machine is busy, which a machine that runs
# several parts at once is, and proves nothing about Workroom.
BUSY = "Workroom could not find out whether Claude Code can run commands on this computer"
# The presses that stop something of a task, or take it out of a line.
STOPS = re.compile(r"^/api/tasks/\d+/(.+/)?(stop|out)$")

# How the lines begin that a start prints before it where a part gave it such a home: a database it has to change first,
# or a change of an agent's notes that a stop cut and that it cannot finish yet. Also where the disk is too slow for a step
# of the start itself, which then goes into the record a moment later (`recorded`). They are no warning, and are read past.
READ_PAST = ("Workroom has to change its database for this version", "Workroom keeps a copy of its database before it changes it",
             "workroom: a change of an agent's notes is not finished",
             "workroom: the record cannot be written now", "workroom: the record is written again")


class TookTooLong(BaseException):
    """A part, or one wait in it, went past its time limit. Not an Exception: a part that turns every error of one of
    its pieces into a failed check and goes on would go on past its limit too."""


@contextlib.contextmanager
def at_most(seconds, what):
    """Run the block for at most `seconds`, then raise TookTooLong from wherever it stands, a wait for a program's
    output or for a program's end included, so that the lines above the error say where that was. Only in the main
    thread, and not inside another at_most."""
    def late(_signal, _frame):
        raise TookTooLong(f"{what} did not end within {seconds:g} seconds")
    before = signal.signal(signal.SIGALRM, late)
    signal.setitimer(signal.ITIMER_REAL, seconds)
    try:
        yield
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, before)


def part_limit(seconds):
    """How long a part that takes `seconds` in CI may take before it is ended and says where it stood: many times
    that, since a machine that runs other work beside it is slower, and well below the time a whole run is given.
    FLOW_PART_LIMIT (seconds) sets another one, for a machine that is slower still."""
    asked = os.environ.get("FLOW_PART_LIMIT")
    if not asked:
        return float(min(600, max(480, 8 * seconds)))
    try:
        limit = float(asked)
    except ValueError:
        limit = 0
    if not limit > 0:
        raise SystemExit(f"FLOW_PART_LIMIT is {asked!r}: it takes a number of seconds above 0")
    return limit


def first_line(proc, name):
    """The line in which the Workroom just started as `proc` says where its page is. A start prints it first. What
    it prints before, it has to be asked about at once: the Workroom lives on, so waiting for the end of its output
    would wait for ever, and whoever reads the run would see nothing at all. So: anything else than the warning of a
    busy machine and the lines of READ_PAST ends the start here, with the words it printed, and so does a start that does not get there in time.
    Read a byte at a time, so that every later line is still there for whoever reads `proc.stdout` after this."""
    fd, end, before, past, line, why = proc.stdout.fileno(), time.monotonic() + START_LIMIT, [], [], b"", None
    while why is None:
        left = end - time.monotonic()
        if left <= 0:
            why = f"did not print the line for its page within {START_LIMIT:g} seconds"
            break
        if not select.select([fd], [], [], min(1.0, left))[0]:
            continue
        byte = os.read(fd, 1)
        if not byte:
            why = "closed its output before the line for its page"
            break
        line += byte
        if byte != b"\n":
            continue
        text, line = line.decode(errors="replace"), b""
        if "is at http://127.0.0.1:" in text:
            if before:
                print(f"note   {name}: this start first said that the machine is busy: {' '.join(''.join(before).split())}", flush=True)
            return text
        if text.startswith(READ_PAST):
            past.append(text)
            continue
        before.append(text)
        # The warning's own lines begin with spaces; another one, or any other first line, is not let through.
        said = "".join(before)
        if not (said.startswith("workroom: warning:\n") and (len(before) == 1 or BUSY in before[1]) and all(l.startswith(" ") for l in before[1:])):
            why = "printed something else before the line for its page"
    # A moment in which it may end by itself with the rest of what it has to say; then it is stopped: it was started
    # here and nothing uses it yet.
    try:
        proc.wait(timeout=2)
        why = f"ended ({proc.returncode})"
    except subprocess.TimeoutExpired:
        proc.kill()
    held = ""
    try:
        rest = proc.communicate(timeout=10)[0] or ""
    except subprocess.TimeoutExpired as late:
        rest = late.output or ""
        rest = rest.decode(errors="replace") if isinstance(rest, bytes) else rest
        held = "; something it started still holds its output open"
    said = "".join(past + before) + line.decode(errors="replace") + rest
    raise SystemExit(f"workroom start did not come up ({name}): it {why}{held}. It printed: {said!r}{as_root(said)}")


def as_root(said):
    """What to do about a start that could not run commands where this run is root: in a container root is often
    not allowed the sandbox an ordinary user of the same container is."""
    if os.geteuid() != 0 or "can't run commands" not in said:
        return ""
    return ("\nThis run is root. In a container a sandbox often starts for an ordinary user and not for root: "
            "`scripts/as_user.sh COMMAND...` runs the tests as one (with no command, the whole flow test).")


class Workroom:
    def __init__(self, home, extra_env=None, accept=True):
        self.home, self.proc, self.url, self.accept = home, None, None, accept
        self.printed, self._said = threading.Lock(), ""  # see `how_it_is`
        self.holds_record_back = False  # a part that keeps the record from being written says so: see `recorded`
        self.program = WORKROOM  # a part that replaces the program under the running one names a copy
        self.env = {k: v for k, v in os.environ.items() if k in ("PATH", "HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "LANG")}
        # A settings file of the person who runs the checks is not read: each run names one that is not there.
        # Commands that only read (ls, cat, echo) ask here, as every command did before that rule: the checks below run
        # such commands to see what a request does. part32 checks the rule's default.
        self.env.update(WORKROOM_AGENT_PROGRAM=FAKE, WORKROOM_AGENT_LOGIN_FILE="none", WORKROOM_AGENT_EGRESS="",
                        WORKROOM_RULES_READ_COMMANDS="ask", WORKROOM_CONFIG=str(pathlib.Path(home).parent / "no-settings.toml"))
        # Each start keeps the two programs it was made from. Copied, that is more than 200 MB of a debug build for each
        # of the hundreds of starts of one run, which a slower machine's disk does not carry beside the tests themselves
        # (a start then took more than its ten seconds, a call more than thirty). So they are linked here
        # (programs.rs); the part that is about them, restart_cuts, takes this away and has them copied.
        self.env.update(WORKROOM_TEST_PROGRAMS_LINKED="1")
        # A line of an agent's program is kept with its long texts cut to their ends (engine/kept_lines.rs). The checks
        # read those lines to see that no agent was told what it must not be (`persons_kept`, flow_people.py), also in the
        # middle of a long answer, so here they are kept whole; the part that is about the cut, repeats, takes this away.
        self.env.update(WORKROOM_TEST_WHOLE_LINES="1")
        self.env.update(extra_env or {})

    def start(self, back=True, cut_waits=False):
        """Start Workroom and wait for its page. The page opens before the work of turns the last stop cut is brought
        back; with `back` this waits for that too, so that a part can read right away what a start leaves behind.

        A turn that the last stop cut starts again by itself at the first look of the clock, 5 seconds after the start. A part
        that does something in the task before that says `cut_waits`, or it has 5 seconds for it, which a busy machine
        takes longer than: the clock of this start is a day behind, so the turn's time has not come."""
        self.not_refused()
        self._said = ""
        env = dict(self.env)
        if cut_waits:
            assert "WORKROOM_TEST_CLOCK_FILE" not in env, "the part has a clock of its own: put that one back instead"
            behind = pathlib.Path(self.home).parent / f"{pathlib.Path(self.home).name}-clock"
            behind.write_text(str(-24 * 3600))
            env["WORKROOM_TEST_CLOCK_FILE"] = str(behind)
        # "Before you start" is read and accepted as a person would in a terminal, for the settings of this start.
        if self.accept:
            subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(self.home)], env=self.env, check=True,
                           capture_output=True, text=True)
        self.proc = subprocess.Popen([str(self.program), "start", "--home", str(self.home), "--port", "0"], env=env,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.url = first_line(self.proc, str(pathlib.Path(self.home).name)).split(" is at ")[1].strip().rstrip("/")
        end = time.time() + 60
        while back and time.time() < end and self.cut_work():
            time.sleep(0.05)
        return self

    def cut_work(self):
        """How many tasks' work the last stop cut is still being brought back."""
        return self.call("GET", "/api/health")[1].get("checks", {}).get("cut-work:left", [{}])[0].get("observedValue") or 0

    def call(self, method, path, body=None, headers=None):
        if path.split("?")[0] == "/api/record":
            self.recorded()
        data = None if method == "GET" else json.dumps(body or {}).encode()
        h = {"content-type": "application/json"} if method != "GET" else {}
        h.update(headers or {})
        req = urllib.request.Request(self.url + path, data=data, method=method, headers=h)
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return r.status, json.loads(r.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read() or b"{}")
        except (http.client.HTTPException, ConnectionError) as e:
            if path == "/api/restart" or not isinstance(e, ConnectionError):
                raise
            raise type(e)(f"{method} {path}: {e}; {self.how_it_is()}") from e

    def recorded(self):
        """Wait until no step is kept beside the record. Where the disk takes longer than the second that Workroom gives it,
        as on a busy machine, a step that happened is kept there and goes into the record a moment later (`recorder.rs`).
        `call` asks this before it reads the record, and a part that reads the file itself asks it too."""
        if not self.holds_record_back:
            kept = pathlib.Path(self.home) / "record" / "waiting.ndjson"
            until(lambda: not kept.exists(), "the steps kept beside the record to go into it", 30, 0.05)

    def _printed_last(self):
        fd, said = self.proc.stdout.fileno(), b""
        with self.printed:  # two calls may lose their answers at once
            while select.select([fd], [], [], 0)[0] and (more := os.read(fd, 65536)):
                said += more
            self._said += said.decode(errors="replace")
            return self._said

    def how_it_is(self):
        """For a call that got no answer: whether Workroom still runs, or how it ended. What it printed last is a line of
        its own above the failed check: a request that broke off in it (a panic) says there why."""
        try:
            how = f"Workroom ended ({self.proc.wait(timeout=0.5)})"
        except subprocess.TimeoutExpired:
            how = "Workroom still runs"
        if self.proc.stdout is None:  # a part that has it print to a file
            return how
        print(f"note   what the Workroom of {pathlib.Path(self.home).name} printed last: {self._printed_last()[-3000:]!r}", flush=True)
        return how

    def not_refused(self):
        """Fail if this Workroom aborted on a refused database call (`page_reads::fails_the_run`)."""
        if not self.proc or self.proc.poll() != -signal.SIGABRT or self.proc.stdout is None:
            return
        if "ended, as this is a test build" in self._printed_last():
            check(False, f"the Workroom of {pathlib.Path(self.home).name} refused a database call inside another", self._said[-3000:])
            self._said = ""

    def patiently(self, method, path, body=None, secs=20):
        """Ask as `call` does, and give its (status, answer). A task can look at rest a moment before its workflow has taken
        its turn's end up; what a person asks of it then is answered 409 "acting on it now; wait for it, or stop it", and a
        person waits and asks again. So does this, for that answer only, and says how long it took. A press that stops
        something (`STOPS`) is never asked again: that answer names it as the way out."""
        began, refused = time.time(), False
        while True:
            status, data = self.call(method, path, body)
            took = time.time() - began
            if refused and status == 200:
                print(f"note   {path} went through after {took:.1f} s: the task's workflow was acting on it", flush=True)
            refused = status == 409 and "acting on it now" in data.get("error", "") and not STOPS.search(path)
            if not refused or took > secs:
                return status, data
            time.sleep(0.2)

    def ok(self, method, path, body=None, secs=20):
        """Ask for what has to go through (`patiently`), and give the answer."""
        status, data = self.patiently(method, path, body, secs)
        if status != 200:
            raise AssertionError(f"{method} {path} gave {status}: {data}")
        return data

    def restart_now(self, body=None):
        """Ask for a restart that waits for nothing, and give the answer. Workroom does not replace itself before that
        answer is written (`api/restart.rs`), so a lost one is a fault."""
        return self.ok("POST", "/api/restart", body)

    def task(self, tid):
        return self.ok("GET", f"/api/tasks/{tid}")

    def new_task(self, project, prompt=None, start=False, **more):
        """Make a task on `project` (its id, or the project as the API gives it) as New task does, and give its id.
        `more` goes into the request as it is (title, mode, kind, workflow, step...); `start` starts its agent after."""
        pid = project["id"] if isinstance(project, dict) else project
        body = {"project_id": pid, **({} if prompt is None else {"prompt": prompt}), **more}
        tid = self.ok("POST", "/api/tasks", body)["id"]
        if start:
            self.ok("POST", f"/api/tasks/{tid}/start")
        return tid

    def prompt(self, tid, text, secs=20, **more):
        """Send a message to a task as its reply box does."""
        return self.ok("POST", f"/api/tasks/{tid}/prompt", {"text": text, **more}, secs)

    def move(self, tid, step, secs=20, **more):
        """Move a task to a step as the board does."""
        return self.ok("POST", f"/api/tasks/{tid}/move", {"step": step, **more}, secs)

    def go(self, tid, name="go"):
        """Let the stand-in agent of a task go on from its `waitfor NAME`."""
        turn = self.wait(tid, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")["turns"][-1]
        # The agent works in the copy its session has, not in the task's worktree.
        work = pathlib.Path(self.home) / "sessions" / f"s{turn['session_id']}" / "work"
        until(work.is_dir, f"the work copy of task {tid}'s agent")
        (work / name).write_text("")

    def finish(self, tid, secs=20, **more):
        """Finish (merge) a task as the page does: naming the commit its diff shows. Returns (status, answer)."""
        return self.patiently("POST", f"/api/tasks/{tid}/merge", {"head": self.ok("GET", f"/api/tasks/{tid}/diff")["head"], **more}, secs)

    def goes_in(self, tid, **more):
        """Finish a task just after the line had to do with it or its project, and wait until its work is in. Returns Finish's
        (status, answer). While the line still ends its look, Finish answers `in_line` and the work goes in a moment
        later: nothing is wrong, and who reads the project's files at once is too early."""
        status, said = self.finish(tid, **more)
        if status == 200 and said.get("in_line"):
            self.wait(tid, lambda v: v["task"]["state"] == "merged")
        return status, said

    def past_end(self, tid, seen, secs=10):
        """The task's view once the end of its turn is over, after the view `seen`: at once where the workflow or a check is
        at work. That a task is at rest is believed when two views in a row say so. A view reads the task first and whose
        turn it is after that, so one asked for in the moment of `ending` may show the task of that moment and, as the
        moment passed meanwhile, no sign that more follows."""
        end = time.time() + secs
        rests = lambda view: idle(view) and view["task"]["move"]["why"] != "working"
        while True:
            view = self.task(tid)
            if not ending(view) and (rests(seen) or not rests(view)):
                return view
            if time.time() > end:
                break
            seen = view
            time.sleep(0.05)
        if ending(view):
            print(f"note   task {tid} is idle, and Workroom has counted it as at work for {secs} s: the test goes on", flush=True)
        return view

    def wait(self, tid, want, secs=40):
        """Wait until `want(view)` holds; return the view. A turn that has ended is not over yet for a moment, and Workroom
        refuses, or puts in line, what is asked of the task then: that moment is waited out here, so that no test asks in
        it. What it brings may be more than was waited for (a check that began): then the view is the one before. Where it
        is the workflow that acts on the turn's end just now, and what was waited for is that it does nothing, the wait
        goes on: the view before would lack what the workflow says and does. It is given, with a note, where what was
        waited for does not come again, as the workflow has gone on past it."""
        end = time.time() + secs
        view = before = None
        while time.time() < end:
            view = self.task(tid)
            if want(view):
                now = self.past_end(tid, view) if idle(view) and not view["workflow"]["busy"] else view
                if want(now):
                    return now
                if not now["workflow"]["busy"]:
                    return view
                before = view
            time.sleep(0.1)
        if before:
            print(f"note   task {tid}: its workflow went on past what was waited for, and that did not come again in {secs} s", flush=True)
            return before
        raise AssertionError(f"timed out on task {tid}: state={view['task']['state']} note={view['task']['note']!r} "
                             f"pending={len(view['permissions'])} last={[(e['kind'], e['data']) for e in view['events'][-4:]]}")

    def entries(self, action=None, task=None, prefix=None, limit=100000, late=False):
        """The record's entries, oldest first: all of them, or a task's (`task`), of one action (`action`) or of the
        actions whose names start with `prefix`. The API gives the newest 500 unless asked for more, which would drop
        older entries without a word, so this asks for `limit`. Whether an entry had to wait (`recorded`) is left out of
        its detail but with `late`: a part that compares a whole detail does not ask that."""
        query = f"?limit={limit}" + (f"&task={task}" if task is not None else "")
        every = self.ok("GET", "/api/record" + query)["entries"]
        for e in every if not late else []:
            e["detail"].pop("late", None)
        return [e for e in every
                if (action is None or e["action"] == action) and (prefix is None or e["action"].startswith(prefix))]

    def written(self):
        """The record's entries without Workroom's own backup, for a check that something wrote nothing: the first backup
        comes by the clock some seconds after a start, so at any moment of a part."""
        return [e for e in self.entries() if e["action"] != "workroom.backup"]

    def acted(self, task, name):
        """The record's `workflow.action` entries of a task for one action of its workflow (start_agent, run_command...)."""
        return [e for e in self.entries("workflow.action", task=task) if e["detail"]["action"] == name]

    def kill(self, sig=signal.SIGKILL):
        self.proc.send_signal(sig)
        self.proc.wait(timeout=10)
        self.not_refused()


def git(cwd, *args):
    """Git as a person runs it, but with nothing going on behind it: a newer git tidies up after a commit in a process of its
    own, whose lock file in the repository comes and goes while a test compares what lies there."""
    return subprocess.run(["git", "-C", str(cwd), "-c", "maintenance.auto=false", *args], capture_output=True, text=True, check=True,
                          env={"PATH": "/usr/bin:/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null",
                               "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid"}).stdout


def hold_port(port, host="127.0.0.1"):
    """A socket that keeps `port` at `host` and never listens, so that nobody answers there until it is closed.
    One that is only free again may be given to the server of another test."""
    held = socket.socket()
    held.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)  # also right after a server was there
    held.bind((host, port))
    held.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 0)
    return held


def listens(pid, port):
    """The addresses at which the process `pid` itself listens on `port`, as /proc/net/tcp writes them. Asking the port
    would not tell: when it has been given back, the server of another test may be there."""
    at = {}
    for table in ("/proc/net/tcp", "/proc/net/tcp6"):
        try:
            rows = [line.split() for line in pathlib.Path(table).read_text().splitlines()[1:]]
        except FileNotFoundError:  # a system without IPv6
            continue
        at.update({f"socket:[{r[9]}]": r[1].split(":")[0] for r in rows if r[3] == "0A" and int(r[1].split(":")[1], 16) == port})
    found = set()
    for fd in pathlib.Path(f"/proc/{pid}/fd").iterdir():
        try:
            found.add(at.get(os.readlink(fd)))
        except FileNotFoundError:  # closed meanwhile
            pass
    return sorted(found - {None})


def said_of_ready(h, t, waiting=False):
    """What the conversation of task `t` says of the ready-made build. That a run waited for its copy is left out unless
    asked for with `waiting`: it is said only where the copy takes the run longer than two seconds, as on a busy computer."""
    said = [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]
    return [x for x in said if waiting or not x.endswith("It waits for this task's copy of the project's ready-made build.")]


def processes_of(home, server=None):
    """Every process on this machine whose command line names this run's home folder (its fences and agents),
    but for the Workroom that serves it, when one is named."""
    found = []
    # The home folder as a whole name: one run's home ("h2") must not match another's that starts with it ("h25").
    named = re.compile(re.escape(str(home)) + r"(?=[/\s=:\0]|$)")
    for d in pathlib.Path("/proc").iterdir():
        if not d.name.isdigit() or int(d.name) in (os.getpid(), server and server.proc.pid):
            continue
        try:
            cmd = (d / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
        except OSError:
            continue
        # The agent inside a fence does not have the home folder in its command line (it is started as
        # /opt/workroom/agent/...), but its environment names its settings folder under the home.
        try:
            env = (d / "environ").read_bytes().decode(errors="replace")
        except OSError:
            env = ""
        if named.search(cmd) or named.search(env):
            found.append((int(d.name), cmd[:160]))
    return found


def children_of(server):
    """The command lines of the programs this Workroom has started itself and that run now, as the agents it asks what
    they offer are."""
    found = []
    for d in pathlib.Path("/proc").iterdir():
        try:
            if d.name.isdigit() and f"\nPPid:\t{server.proc.pid}\n" in (d / "status").read_text(errors="replace"):
                found.append((d / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace"))
        except OSError:
            continue
    return found


def says(view):
    return [e["data"].get("text", "") for e in view["events"] if e["kind"] == "say"]


def idle(view):
    return view["task"]["state"] == "idle"


def ending(view):
    """The task's row says `idle`, and what follows its turn (its check, its workflow, a message that waits) has not
    begun: Workroom still counts it as at work, and nothing in the view says at what."""
    task = view["task"]
    return (task["state"] == "idle" and task["move"]["why"] == "working" and not view["workflow"]["busy"]
            and all((view[c] or {}).get("state") != "running" for c in ("check", "quick_check")))


def rested(view):
    """The task's workflow is doing nothing on it: no list of actions, no command, no turn it started."""
    return not view["workflow"]["busy"] and view["task"]["state"] != "working"


def whole_entries(record):
    """The entries of a record's file, read beside a Workroom that may be writing: what stands after the last line's end is
    an entry that is being written, or one that a kill cut off."""
    return [json.loads(line) for line in record.read_bytes().split(b"\n")[:-1] if line]


def persons_kept(base):
    """Every step of a person, in the record of every Workroom of this run, is kept with who did it (`person_id`), and it
    is somebody that Workroom's database has."""
    records = []
    # Not `rglob`: a Workroom that still runs may be making its backup, and a folder that goes meanwhile ends that.
    for folder, folders, files in os.walk(base):
        folders[:] = [name for name in folders if name != "backups"]
        if os.path.basename(folder) == "record" and "ledger.ndjson" in files:
            records.append(pathlib.Path(folder) / "ledger.ndjson")
    for record in sorted(records):
        db = record.parents[1] / "workroom.db"
        steps = [e for e in whole_entries(record) if "person" in (e["actor"], e["detail"].get("principal"))]
        if not steps or not db.is_file():
            continue
        with contextlib.closing(sqlite3.connect(f"file:{db}?mode=ro", uri=True)) as conn:
            people = {row[0] for row in conn.execute("SELECT id FROM people")}
            # A command that wrote a step before the first start made the people's table alone.
            frames = conn.execute("SELECT 1 FROM sqlite_master WHERE name = 'frames'").fetchone()
            told = frames and conn.execute(
                "SELECT count(*) FROM frames f JOIN people p ON instr(f.body, p.id)").fetchone()[0]
        nobody = sorted({e["action"] for e in steps if e["detail"].get("person_id") not in people})
        check(not nobody, f"every step of a person in {record.parents[1].name}'s record says which person", nobody)
        with contextlib.closing(sqlite3.connect(f"file:{db}?mode=ro", uri=True)) as conn:
            uids = {f"{kind}/{n}": uid for kind in ("task", "project") if frames
                    for n, uid in conn.execute(f"SELECT id, uid FROM {kind}s")}
            if frames:
                uids["workroom"] = conn.execute("SELECT uid FROM workroom").fetchone()[0]
            shown = [n for n, uid in uids.items() if conn.execute(
                "SELECT 1 FROM frames WHERE instr(body, ?) LIMIT 1", (uid,)).fetchone()]
        named = [e for e in whole_entries(record) if e["subject"] in uids]
        wrong = sorted({e["action"] for e in named if e["detail"].get("uid") != uids[e["subject"]]})
        check(not wrong, f"each step on a task, a project or Workroom in {record.parents[1].name}'s record names the id it has everywhere", wrong)
        check(not shown, f"no agent of {record.parents[1].name} was shown an id that is for other computers", shown)
        check(not told, f"no agent of {record.parents[1].name} was told a person's id", told)


def report(base):
    print(f"flow: {checks - len(failed)} of {checks} checks held" + ("" if not failed else f"; FAILED: {failed}"))
    return 1 if failed else 0


def own_address():
    """This machine's address on its network, for what is not at the loopback. Nothing is sent. None: it has no such
    address, as in a task. A part that asks for it says `# with a network too: ...` above itself (scripts/as_in_a_task.py)."""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))
            at = s.getsockname()[0]
    except OSError:
        return None
    return None if at.startswith("127.") else at


def new_repo(path):
    path.mkdir()
    git(path, "init", "-q", "-b", "main")
    (path / "README.md").write_text("# throwaway\n")
    git(path, "add", "-A"); git(path, "commit", "-q", "-m", "first")
    return path


def record_of(h, task, action):
    return [e["detail"] for e in h.entries(action, task=task)]


def turn_end(h, task):
    """The record's entry of the end of the task's last turn. When the record is not free within a second, as on a busy
    machine, the entry is written a moment after the task is at rest."""
    last = h.task(task)["turns"][-1]["id"]
    return until(lambda: [d for d in record_of(h, task, "turn.end") if d["turn"] == last], f"the end of turn {last} in the record", 20)[-1]


def until(fn, what, secs=40, every=0.2):
    """Ask `fn()` until it gives something true, and return that; after `secs` seconds fail as Workroom.wait does,
    naming `what` and the last answer."""
    end = time.time() + secs
    got = None
    while time.time() < end:
        got = fn()
        if got:
            return got
        time.sleep(every)
    raise AssertionError(f"timed out waiting for {what}: last {str(got)[:300]}")


# A command that goes on until the check that runs this lets it (`open_gate`), in place of a sleep.
GATE = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go"


def at_gate(h, run="*", where="checks"):
    """The work folder of the command that waits at GATE now, once there is one: in the check sandbox `run` (`a12` for a
    command task 12's agent runs, `c3` for check 3 of the project's own, by default the only one), or `where` else
    Workroom runs commands (`made`)."""
    return until(lambda: list((pathlib.Path(h.home) / where).glob(f"{run}/work/at-gate")), f"a command in {where} to begin")[0].parent


def open_gate(h, run="*", where="checks"):
    """Let that command go on."""
    (at_gate(h, run, where) / "go").write_text("")


def open_gates_until(h, done, what, secs=40):
    """Let every command go on that comes to GATE, until `done`. For a run that takes the place of one that was ended at
    its gate (newer work, a restart): the ended one leaves its file in the same folder, and one opening could go to that."""
    def look():
        if done():
            return True
        for gate in (pathlib.Path(h.home) / "checks").glob("*/work/at-gate"):
            try:
                (gate.parent / "go").write_text("")
            except OSError:
                pass  # the folder of the ended run was taken away meanwhile
        return False
    until(look, what, secs)


def answer_all(h, tid, decision="allow", **more):
    """Answer every request of a task until it is at rest; return the view."""
    end = time.time() + 60
    while time.time() < end:
        v = h.task(tid)
        if v["permissions"]:
            h.call("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": decision, **more})
        elif idle(v):
            # A message that waits is taken as the turn before it ends: that task is not at rest.
            v = h.past_end(tid, v)
            if idle(v) and not v["permissions"]:
                return v
        time.sleep(0.05)
    raise AssertionError(f"task {tid} did not come to rest")


def step_yaml(id, name, category, **more):
    """One step of a workflow file, for the checks below."""
    lines = [f"  - id: {id}", f"    name: {name}", f"    category: {category}"]
    for key, value in more.items():
        if key == "on":
            lines.append("    on:")
            for trigger, actions in value.items():
                lines += [f"      {trigger}:"] + [f"        - {action}" for action in actions]
        elif key == "outcomes":
            lines.append("    outcomes:")
            lines += [f"      {word}: {to}" for word, to in value.items()]
        else:
            lines.append(f"    {key}: {json.dumps(value) if isinstance(value, bool) else value}")
    return "\n".join(lines) + "\n"


def workflow_yaml(id, start, *steps):
    return f"schema: 1\nid: {id}\nname: {id}\nstart: {start}\n\nsteps:\n" + "\n".join(steps)


class ModelServer:
    """A stand-in for a model server of the person's own that speaks Anthropic's Messages API over plain HTTP, as
    llama.cpp's server does: `GET /v1/models` and `POST /v1/messages`. It calls no model, and keeps what it was asked.
    `GET /props` says whether its model reads pictures, as llama.cpp's does, once `vision` is set (True or False), and
    how many requests it answers at once and the room each gets, once `slots` is set (`total_slots` and
    `default_generation_settings.n_ctx`, `room`); those asks are kept apart, in `props_asked`. Once `password` is set, it
    answers 401 to every request without `Authorization: Bearer PASSWORD`, and what it serves is in `served`. It can be
    turned off and on again at its port (`down`, `up`); while `loading` it answers 503 to everything; the next `falls`
    questions bring it down, unanswered; and while `hangs`, it hangs up on a question and says nothing to the rest. `host`: the address it listens at."""
    def __init__(self, host="127.0.0.1"):
        import http.server
        asked = self.asked = []
        props = self.props_asked = []
        me = self
        self.vision = None
        self.slots, self.room = None, 131072
        self.password = None
        served = self.served = []
        self.loading, self.falls, self.hangs = False, 0, threading.Event()
        self.goes_on, self.met = threading.Event(), 0
        self.template, self.levels, self.chats = None, None, []

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def answer(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0))
                sent = json.loads(body) if body else {}
                me.met += 1
                if me.hangs.is_set():
                    if self.command == "GET":
                        me.goes_on.wait(30)
                    self.close_connection = True
                    return
                if self.command == "POST" and me.falls:
                    me.falls -= 1
                    me.down()
                    self.close_connection = True
                    return
                if me.loading:
                    data = b'{"error": {"code": 503, "message": "Loading model", "type": "unavailable_error"}}'
                    self.send_response(503)
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                if me.password is not None and self.headers.get("authorization") != f"Bearer {me.password}":
                    asked.append({"method": self.command, "path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}, "model": sent.get("model")})
                    data = b'{"error": "Unauthorized"}'
                    self.send_response(401)
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                served.append(f"{self.command} {self.path}")
                thought = me.of_thinking(self.command, self.path.split("?")[0], sent)
                if thought:
                    data = json.dumps(thought[1]).encode()
                    self.send_response(thought[0])
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                if self.command == "GET" and self.path.split("?")[0] == "/props":
                    props.append(self.path)
                    out = None
                    if me.vision is not None or me.slots is not None:
                        out = {"model_alias": "stand-in-qwen"}
                    if me.vision is not None:
                        out["modalities"] = {"vision": me.vision, "audio": False}
                    if me.slots is not None:
                        out["total_slots"] = me.slots
                        out["default_generation_settings"] = {"n_ctx": me.room}
                    data = json.dumps(out or {"error": {"code": 404, "message": "File Not Found"}}).encode()
                    self.send_response(200 if out else 404)
                    self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                    self.end_headers(); self.wfile.write(data)
                    return
                asked.append({"method": self.command, "path": self.path, "headers": {k.lower(): v for k, v in self.headers.items()}, "model": sent.get("model")})
                if self.command == "GET" and self.path == "/v1/models":
                    out = {"data": [{"id": "stand-in-qwen", "type": "model"}], "has_more": False}
                elif self.command == "POST" and self.path.split("?")[0] == "/v1/messages":
                    out = {"id": "msg_stand_in", "type": "message", "role": "assistant", "model": sent.get("model"),
                           "content": [{"type": "text", "text": f"pong from {sent.get('model')}"}], "stop_reason": "end_turn",
                           "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
                else:
                    out = None
                data = json.dumps(out or {"type": "error", "error": {"type": "not_found_error", "message": "no such path"}}).encode()
                self.send_response(200 if out else 404)
                self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                self.end_headers(); self.wfile.write(data)
            do_GET = do_POST = answer

        self.at = lambda port: http.server.ThreadingHTTPServer((host, port), Handler)
        self.httpd, self.port, self.held, self.host = None, 0, None, host
        self.up()

    def of_thinking(self, method, path, sent):
        """The status and the answer of a server whose model has a chat template that knows of thinking, or None. Once
        `template` is set, a function of `enable_thinking` and `reasoning_effort` that gives the prompt, or raises
        ValueError for a level it does not know, it puts prompts together and answers chats with the prompt, which it
        keeps in `chats` with the request: as vLLM does, or as llama.cpp's once `levels` is a list, the one in its props."""
        if not self.template:
            return None
        if method == "GET":
            if path == "/v1/models" and self.levels is None:
                return 200, {"data": [{"id": "stand-in-qwen", "max_model_len": 65536}]}
            if path == "/props" and self.levels is not None:
                return 200, {"total_slots": 1, "is_sleeping": False, "chat_template": "{{ enable_thinking }}",
                             "chat_template_caps": {"reasoning_effort_levels": self.levels}}
            return None
        if path not in ("/tokenize" if self.levels is None else "/apply-template", "/v1/chat/completions"):
            return None
        kwargs = sent.get("chat_template_kwargs") or {}
        try:
            prompt = self.template(kwargs.get("enable_thinking"), kwargs.get("reasoning_effort"))
        except ValueError as e:
            return 400, {"error": {"message": str(e)}}
        if path == "/tokenize":
            return 200, {"count": len(prompt), "tokens": list(prompt.encode())}
        if path == "/apply-template":
            return 200, {"prompt": prompt}
        self.chats.append({"prompt": prompt, "sent": sent})
        return 200, {"choices": [{"message": {"role": "assistant", "content": prompt}, "finish_reason": "stop"}]}

    def up(self):
        if self.held:
            self.held.close(); self.held = None
        self.httpd = self.at(self.port)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def down(self):
        """Off, and its port is kept, so that nobody answers there until it is `up` again."""
        if self.httpd:
            self.httpd.shutdown(); self.httpd.server_close()
            self.httpd, self.held = None, hold_port(self.port, self.host)

    def close(self):
        if self.httpd:
            self.httpd.shutdown(); self.httpd.server_close(); self.httpd = None
        if self.held:
            self.held.close(); self.held = None
