"""The flow check's parts about a check that waits while files of the task have two versions open, each in a Workroom of its
own: `flow.py WORKROOM --only one_version_first` runs the first alone. What the parts share is in flowlib.py."""
import json, pathlib, signal, subprocess
from flow_agent_pause import notes
from flow_told_to_combine import Combining
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, open_gates_until, says, step_yaml, until, workflow_yaml, Workroom

# Finds something in the work of the turn that opened the files, until they are one: a check that ran would be sent on.
LOOK = 'if test -e more.txt && {{ test -e gone.txt || ! test -e {0}; }}; then echo "not whole"; exit 1; fi'
MARKS = "grep -n '^<<<<<<<' *.txt && exit 1; echo looked"
KINDS = ("quick", "full")
CALLED = {"quick": "The quick check", "full": "The check"}


class Desk:
    """Projects whose check after a turn is the quick one or the full one, and their tasks."""
    def __init__(self, base, others, name, **env):
        self.base, self.name, self.made = base, name, 0
        self.h = Workroom(base / f"h-{name}", env).start(); others.append(self.h)

    def project(self, files=(), **settings):
        self.made += 1
        self.repo = new_repo(self.base / f"repo-{self.name}-{self.made}")
        for file in files:
            (self.repo / file).write_text("start\n")
        git(self.repo, "add", "-A"); git(self.repo, "commit", "-q", "--allow-empty", "-m", "files")
        self.p = self.h.ok("POST", "/api/projects", {"path": str(self.repo)})["id"]
        if settings:
            self.h.ok("POST", f"/api/projects/{self.p}/check-command", settings)

    def of(self, kind, command, files=()):
        self.project(files, **({"command": "echo all", "quick": command, "when": "finish"} if kind == "quick" else {"command": command}))

    def task(self, *files, checked=True):
        """A task that wrote these files, which the project has changed too since."""
        t = self.h.new_task(self.p, "\n".join(f"writenow {f} task" for f in files), title="Two versions", mode="accept-edits", start=True)
        self.h.wait(t, lambda v: v["turns"] and idle(v))
        if checked:
            until(lambda: self.ended(t) == ["nothing"] or self.ended(t) == ["passed"], "the check of the first turn")
        for f in files:
            (self.repo / f).write_text("project\n")
        self.commit()
        return t

    def commit(self):
        git(self.repo, "add", "-A"); git(self.repo, "commit", "-q", "-m", "newer")

    def copy(self, t):
        return pathlib.Path(self.h.task(t)["task"]["worktree"])

    def head(self, t):
        return git(self.copy(t), "rev-parse", "HEAD").strip()

    def open(self, t):
        return sorted({x.split("\t")[1] for x in git(self.copy(t), "ls-files", "-u").splitlines()})

    def data(self, t, kind, key):
        return [e["data"][key] for e in self.h.task(t)["events"] if e["kind"] == kind and e["data"].get(key)]

    def starts(self, t):
        """How many checks of either kind began, but for those the agent asked for."""
        return (self.data(t, "check", "state") + self.data(t, "note", "check_quick")).count("running")

    def ended(self, t):
        return [s for s in self.data(t, "check", "state") + self.data(t, "note", "check_quick") if s not in ("running", "room", "waiting")]

    def sent(self, t):
        """What a check had sent to the agent."""
        return [e["data"]["text"] for e in self.h.task(t)["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom" and "check" in e["data"]["text"]]

    def why(self, t):
        return [x for x in notes(self.h.task(t)) if " until there is one version of " in x]

    def turn(self, t, text, rests=True):
        """A message, its turn, and all that follows that turn; not `rests`: a check goes on after it."""
        n = len(self.h.task(t)["turns"])
        self.h.prompt(t, text)
        self.h.wait(t, lambda v: len(v["turns"]) > n and idle(v))
        if rests:
            self.h.ok("GET", f"/api/tasks/{t}/status?wait=20")

    def again(self):
        self.h.kill(signal.SIGTERM); self.h.start()


def opened(copy):
    """Bring the project's newest files into a task's copy while Workroom is stopped, as an Update that a stop cut leaves it."""
    merged = subprocess.run(["git", "-c", "user.name=a", "-c", "user.email=a@example.com", "merge", "main"], cwd=copy, capture_output=True, text=True)
    assert merged.returncode == 1, merged


def words(kind, files):
    return f"{CALLED[kind]} waits until there is one version of {files}: two are open now."


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/quick_after.rs crates/workroom/src/engine/whole_check.rs crates/workroom/src/engine/versions.rs
# seconds: 40
def one_version_first(base, others):
    """New work and the newest version come in one turn, and one file is left with two versions, with marks in it or with
    none (the project removed it): neither kind of check begins, and the agent is sent nothing of one. The task says why
    once, also after another turn and a restart. The check runs on what a turn or the person's choice made of it. One that
    the person or the agent asks for runs meanwhile."""
    d = Desk(base, others, "one-version")
    h = d.h
    for kind in KINDS:
        for file, how in (("both.txt", "a turn"), ("gone.txt", "the person's choice")):
            marked = file == "both.txt"
            what = f"{kind} check, {'a file with marks' if marked else 'a file without'}"
            d.of(kind, LOOK.format("whole.txt" if marked else "more.txt"), () if marked else (file,))
            if marked:
                t = d.task(file)
            else:
                t = h.new_task(d.p, f"writenow {file} task", title="Removed there", mode="accept-edits", start=True)
                until(lambda: d.ended(t) in (["nothing"], ["passed"]), "the check of the first turn")
                (d.repo / file).unlink(); d.commit()
            d.turn(t, "writenow more.txt x\nwr bring_in_newest {}")
            until(lambda: d.why(t), "the task to say why no check runs")
            check(d.open(t) == [file] and d.starts(t) == 1 and d.why(t) == [words(kind, file)], f"{what}: none begins while it is open, and the task says why",
                  json.dumps([d.open(t), d.starts(t), d.why(t), notes(h.task(t))[-5:]]))
            d.turn(t, "say an answer")
            d.again()
            d.turn(t, "say another")
            check(d.open(t) == [file] and d.starts(t) == 1 and len(d.why(t)) == 1 and d.sent(t) == [],
                  f"{what}: nor after more turns and a restart, nothing is sent to the agent, and why is not said again", json.dumps([d.starts(t), d.why(t), d.sent(t)])[:1500])
            asked = 0
            if kind == "quick" and marked:
                h.ok("POST", f"/api/tasks/{t}/check")
                until(lambda: "passed" in d.ended(t), "the check the person asked for")
                d.turn(t, 'wr run_check {"command": "echo ran-$((40 + 2))"}')
                asked = 1
                check(d.starts(t) == 2 and any("ran-42" in x for x in says(h.task(t))), "one the person asks for and one the agent asks for run while it is open", str(says(h.task(t))[-2:])[:1500])
            before = d.head(t)
            if marked:
                d.turn(t, "writenow both.txt both\nwritenow whole.txt x")
            else:
                h.ok("POST", f"/api/tasks/{t}/versions", {"choices": {file: "mine"}})
            until(lambda: d.ended(t)[-1:] == ["nothing" if kind == "quick" else "passed"] and d.starts(t) == 2 + asked, f"the check after {how}")
            v = h.task(t)
            last = v["quick_check"] if kind == "quick" else v["check"]
            check(d.head(t) != before and last["head"] == d.head(t) and d.open(t) == [] and d.sent(t) == [] and len(d.why(t)) == 1,
                  f"{what}: once {how} made one of the two, the check runs on that commit", json.dumps([last, d.head(t), d.why(t)])[:1200])


# fits: crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/updating.rs crates/workroom/src/engine/quick_after.rs crates/workroom/src/engine/check.rs
# seconds: 15
def one_version_first_update(base, others):
    """Update pressed while the quick check runs, which reads the folder that has the marks now: it is ended, and its note
    says why. It does not begin anew after the turn that leaves the file open. Given up, the work is as it was, and as that
    check said nothing of it, one runs."""
    d = Desk(base, others, "one-version-update")
    h = d.h
    d.of("quick", f"{GATE}; {MARKS}")
    t = d.task("both.txt", checked=False)
    at_gate(h, "a*")
    head = d.head(t)
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    d.turn(t, "say an answer")
    ended = "The quick check of this work was ended: it waits until there is one version of both.txt: two are open now."
    check(d.open(t) == ["both.txt"] and d.why(t) == [ended] and d.starts(t) == 1 and d.ended(t) == ["dropped"] and d.sent(t) == [],
          "an Update that leaves a file open ends the quick check that runs, says why once, and none begins anew", json.dumps([d.open(t), d.why(t), d.ended(t), d.sent(t)])[:1500])
    copy = d.copy(t)
    h.kill(signal.SIGTERM); git(copy, "merge", "--abort"); h.start()
    d.h.prompt(t, "say given-up")
    until(lambda: d.starts(t) == 2, "the check of the work as it was")
    open_gate(h, "a*")
    until(lambda: d.ended(t) == ["dropped", "nothing"], "that check to end")
    check(d.head(t) == head and h.task(t)["quick_check"]["head"] == head, "with the update given up, the check runs on the commit from before", json.dumps(h.task(t)["quick_check"])[:600])

    # A full check goes on, as it reads the commit: nothing says beside it that the check waits.
    d.of("full", f"{GATE}; echo looked")
    t = d.task("both.txt", checked=False)
    at_gate(h, "c*")
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    d.turn(t, "say an answer", rests=False)
    beside = d.why(t)
    open_gate(h, "c*")
    until(lambda: d.ended(t) == ["passed"], "the full check to end")
    h.ok("GET", f"/api/tasks/{t}/status?wait=20")
    d.turn(t, "say another")
    d.turn(t, "say a third")
    check(d.open(t) == ["both.txt"] and beside == [] and d.why(t) == [words("full", "both.txt")] and d.starts(t) == 1,
          "a full check that runs as an Update opens a file goes on, and only a turn's end after it says, once, that the check waits", json.dumps([beside, d.why(t), d.starts(t)]))


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/opening.rs
# seconds: 25
def one_version_first_restart(base, others):
    """A stop of Workroom cuts a check, and files have two versions by the next start. One that Workroom began after a turn
    does not run again, and the task names the first three files. It runs once they are one, or given up. One that the
    person asked for runs again."""
    d = Desk(base, others, "one-version-restart")
    h = d.h
    files = [f"{x}.txt" for x in "abcde"]
    for kind in KINDS:
        run = "a*" if kind == "quick" else "c*"
        for how in ("made one", "given up"):
            d.of(kind, f"{GATE}; {MARKS}")
            t = d.task(*files, checked=False)
            at_gate(h, run)
            copy, head = d.copy(t), d.head(t)
            h.kill()
            opened(copy)
            h.start()
            until(lambda: d.why(t), "the task to say why no check runs")
            d.turn(t, "say an answer")
            check(d.open(t) == files and d.starts(t) == 1 and d.why(t) == [words(kind, "a.txt, b.txt, c.txt and 2 more")] and d.sent(t) == [],
                  f"{kind} check, cut by a stop: it does not run again while files are open, and the task says why once", json.dumps([d.open(t), d.starts(t), d.why(t)]))
            if how == "made one":
                d.h.prompt(t, "\n".join(f"writenow {f} both" for f in files))
            else:
                h.kill(signal.SIGTERM); git(copy, "merge", "--abort"); h.start()
                d.h.prompt(t, "say given-up")
            until(lambda: d.starts(t) == 2, f"the check of the files {how}")
            open_gate(h, run)
            until(lambda: d.ended(t)[-1:] == ["nothing" if kind == "quick" else "passed"], "that check to end")
            check((d.head(t) == head) == (how == "given up") and h.task(t)["quick_check" if kind == "quick" else "check"]["head"] == d.head(t),
                  f"{kind} check, cut by a stop: once they are {how}, it runs", json.dumps([head, d.head(t)]))

    # The person's own, asked for while files are open.
    d.project(command=f"{GATE}; {MARKS}", when="asked")
    t = d.task("a.txt", checked=False)
    d.turn(t, "wr bring_in_newest {}")
    h.ok("POST", f"/api/tasks/{t}/check")
    at_gate(h, "c*")
    h.kill(); h.start()
    until(lambda: d.starts(t) == 2, "the person's check to run again")
    open_gates_until(h, lambda: "passed" in d.ended(t), "that check to end")
    check(d.open(t) == ["a.txt"] and d.why(t) == [], "the person's own check that a stop cut runs again while a file is open, and nothing says that it waits", str(d.why(t)))


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/actions/quick_step.rs crates/workroom/src/engine/actions/project_check.rs
# seconds: 15
def one_version_first_step(base, others):
    """A step of a workflow waits for the check that Workroom began after the turn before it. A stop cuts that check, and a
    file has two versions by the next start: the step still gets its answer, from either kind of check."""
    cfg = base / "step-settings" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "build.md").write_text("writenow a.txt task\noutcome done\n")
    d = Desk(base, others, "one-version-step", WORKROOM_CONFIG=str(cfg))
    h = d.h

    def waiting(kind):
        """An item whose step waits for a check that runs, behind newer work of the project."""
        d.of(kind, f"{GATE}; echo looked")
        t = h.new_task(d.p, "Work.", title="Waits", workflow=f"waits-{kind}", mode="accept-edits")
        if not h.task(t)["workflow"]["busy"]:
            h.move(t, "build", again=True)
        h.wait(t, lambda v: v["task"]["step"] == "test" and d.starts(t) == 1)
        at_gate(h, "a*" if kind == "quick" else "c*")
        (d.repo / "a.txt").write_text("project\n"); d.commit()
        return t

    for kind in KINDS:
        does, good, bad = ("run_quick_check", "nothing-found", "found") if kind == "quick" else ("run_check", "ok", "failed")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(f"waits-{kind}", "build",
            step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "test"}),
            step_yaml("test", "Testing", "active", on={"enter": [does]}, outcomes={good: "ready", bad: "ready"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "finished"}),
            step_yaml("finished", "Finished", "done"))})
        t = waiting(kind)
        copy = d.copy(t)
        h.kill()
        opened(copy)
        h.start()
        until(lambda: d.starts(t) == 2, "the check that the step waits for to run again")
        open_gates_until(h, lambda: h.task(t)["task"]["step"] == "ready", "the step to have its answer")
        check(d.open(t) == ["a.txt"] and d.starts(t) == 2 and d.why(t) == [], f"{kind} check: one that a step waits for runs again after a stop while a file is open, and the step goes on",
              json.dumps([d.open(t), notes(h.task(t))[-5:]]))

    # An Update opens the file while the step's quick check runs.
    t = waiting("quick")
    n = len(h.task(t)["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    d.turn(t, "say an answer", rests=False)
    beside = d.open(t), d.why(t), d.starts(t), d.ended(t)
    open_gate(h, "a*")
    h.wait(t, lambda v: v["task"]["step"] == "ready")
    d.turn(t, "say another")
    d.turn(t, "say a third")
    check(beside == (["a.txt"], [], 1, []) and d.why(t) == [words("quick", "a.txt")] and d.starts(t) == 1 and d.ended(t) == ["nothing"],
          "an Update leaves the quick check that a step waits for, and only a turn's end after it says, once, that the quick check waits", json.dumps([beside, d.why(t), d.ended(t), notes(h.task(t))[-6:]]))


# fits: crates/workroom/src/engine/whole_check.rs crates/workroom/src/engine/check.rs
# seconds: 25
def one_version_first_elsewhere(base, others):
    """A file open only in the task's copy of another project: the full check, which is about that copy too, waits; the
    quick check, of the task's own project, runs. Where no check runs by itself, nothing says that one waits."""
    w = Combining(base, others, "oo")
    h = w.h
    for kind in KINDS:
        t, copy = w.in_two_projects(f"login-{kind}")
        ids = {p["name"]: p["id"] for p in h.ok("GET", "/api/state")["projects"]}
        set_ = {"command": "echo all", **({"quick": "echo looked", "when": "finish"} if kind == "quick" else {})}
        for name in (f"login-{kind}", f"app of login-{kind}"):
            h.ok("POST", f"/api/projects/{ids[name]}/check-command", set_)
        d = Desk.__new__(Desk); d.h = h
        n = len(h.task(t)["turns"])
        h.prompt(t, "writenow own.txt more")
        h.wait(t, lambda v: len(v["turns"]) > n and idle(v))
        if kind == "quick":
            until(lambda: d.ended(t) == ["nothing"], "the quick check")
            check(w.open(t, copy) == ["b.txt"] and d.why(t) == [], "a file open only in the copy of another project: the quick check of the task's own project runs", json.dumps(d.why(t)))
        else:
            until(lambda: d.why(t), "the task to say why no check runs")
            check(w.open(t, copy) == ["b.txt"] and d.starts(t) == 0 and d.why(t) == [words(kind, "b.txt in login-full")], "and the full check, which looks at that copy too, waits", json.dumps([d.starts(t), d.why(t)]))
    h.kill(signal.SIGTERM)

    d = Desk(base, others, "one-version-none")
    for settings in ({"command": "echo all", "when": "asked"}, {}):
        d.project(**settings)
        t = d.task("both.txt", checked=False)
        d.turn(t, "writenow more.txt x\nwr bring_in_newest {}")
        d.h.wait(t, lambda v: len(v["turns"]) == 3 and idle(v))
        d.turn(t, "say an answer")
        check(d.open(t) == ["both.txt"] and d.why(t) == [] and d.starts(t) == 0,
              f"in a project {'whose check runs only when asked' if settings else 'with no check'}, nothing is said of one", json.dumps(d.why(t)))
