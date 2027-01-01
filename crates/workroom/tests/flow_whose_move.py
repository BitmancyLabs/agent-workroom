"""The flow check's `whose_move` part, in a Workroom of its own: `flow.py WORKROOM --only whose_move` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, sqlite3, subprocess
from flowlib import answer_all, check, GATE, open_gates_until, git, idle, new_repo, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# fits: crates/workroom/src/engine/whose_move.rs crates/workroom/src/engine/maker.rs crates/workroom/src/engine/done.rs crates/workroom/src/engine/at_once.rs crates/workroom/src/engine/actions/closing.rs crates/workroom/src/engine/leads.rs crates/workroom/src/task_cli/said.rs
# seconds: 45
def whose_move(base, others):
    """Ten tasks at rest, of which two need the person: only those two are counted and told as theirs, in the state the
    page reads and in `workroom task list`, and the other eight stand apart with who they wait for. A maker that has
    gone quiet, or that gives a task over, makes it the person's, and it says why. A task that changed no file is not
    ready to finish: whoever drives it can end it, nothing is merged, its answer stays, and a message opens it again.
    A person's workflow ends such a task itself; a coordinator ends only its own."""
    repo = new_repo(base / "repo-move")
    home = base / "h-move"
    h = Workroom(home).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})
    pid = project["id"]
    env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}

    def run(*args, driver=None):
        named = {**env, "WORKROOM_DRIVER": driver} if driver else env
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=named, cwd=repo, text=True, capture_output=True, input="", timeout=120)
        return r.returncode, r.stdout, r.stderr

    def start(prompt, title, **more):
        code, out, err = run("start", prompt, "--title", title, "--json", **more)
        if code:
            raise AssertionError(err)
        return json.loads(out)["id"]

    def state():
        st = h.ok("GET", "/api/state")
        return st["needs_you"], {t["id"]: t["move"] for t in st["tasks"]}

    def told(tid):
        return [n["title"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == tid]

    def long_ago(tid, name, secs=5 * 3600):
        """As if the task had come to rest, and its maker been heard of, that long ago."""
        with sqlite3.connect(home / "workroom.db", timeout=30) as db:
            db.execute("UPDATE events SET ts = ts - ? WHERE task_id = ?", (secs, tid))
            db.execute("UPDATE tasks SET driver_ts = driver_ts - ? WHERE id = ?", (secs, tid))
            db.execute("UPDATE drivers SET seen_ts = seen_ts - ? WHERE name = ?", (secs, name))

    # ---------------------------------------------------------------------------------------------- the ten tasks
    changed = h.new_task(pid, "writenow price.txt 1", start=True, title="Price list")
    asked = h.new_task(pid, "say It is the disk.", start=True, title="Why so slow")
    reviews = [start(f"say Review {i} is done.", f"Review {i}", driver="review-script") for i in range(5)]
    named = start("say Counted.", "Orders", driver="night-build")
    nameless = start("writenow data.txt 1", "Test data")
    failed = start("fail", "Broken", driver="night-build")
    theirs = [*reviews, named, nameless, failed]
    for tid in [changed, asked, *theirs]:
        h.wait(tid, lambda v: idle(v) and v["turns"])
    needs, moves = until(lambda: (lambda s: s if len(s[0]["tasks"]) + len(s[0]["others"]) == 10 else None)(state()), "ten tasks at rest")
    check(needs["count"] == 2 and sorted(needs["tasks"]) == [changed, asked] and sorted(needs["others"]) == sorted(theirs),
          "of ten tasks at rest, the two that need the person are counted, and the other eight stand apart", json.dumps(needs))
    check([(moves[t]["why"], moves[t]["level"]) for t in (changed, asked)] == [("ready", "turn"), ("answer", "read")],
          "one has work to finish, the other an answer to read, which weighs less", json.dumps([moves[changed], moves[asked]]))
    check({moves[t]["words"] for t in reviews} == {"waiting for review-script"} and moves[nameless]["words"] == "waiting for a script"
          and moves[failed]["words"] == "waiting for night-build" and all(moves[t]["seen"] for t in theirs),
          "each of the others says who it waits for, and when that one was last heard of", json.dumps([moves[t] for t in theirs])[:900])
    out = run("list")[1]
    mine, rest = out.partition("Waiting for someone else (8)")[::2]
    check("Waiting for you (2)" in mine and "Price list" in mine and "Why so slow" in mine and "Review 0" not in mine
          and all(f"Review {i}" in rest for i in range(5)) and "waiting for review-script" in rest and "for you" not in rest,
          "`workroom task list` says the same two and the same eight", out)
    until(lambda: told(changed) and told(asked), "the bell to tell of both")
    check(told(asked) == ["Why so slow: its answer is ready to read"] and not any(told(t) for t in theirs),
          "the bell tells the person of their two, and of none of the others", json.dumps([told(t) for t in (changed, asked, *theirs)]))

    # -------------------------------------------------------------------------------- quiet, heard again, given over
    long_ago(named, "night-build")
    needs, moves = state()
    check(named in needs["tasks"] and moves[named]["quiet"] and moves[named]["words"] == "night-build has not looked since"
          and failed in needs["others"] and set(reviews) <= set(needs["others"]),
          "a task whose maker went quiet is the person's, and says that this is why", json.dumps([needs, moves[named]]))
    out = run("list")[1]
    check("night-build has not looked since" in out.partition("Waiting for someone else")[0], "and the list says so too", out)
    run("list", driver="night-build")
    check(named in state()[0]["others"], "any command under its name shows the maker is there: the task is its own again", json.dumps(state()[0]))
    code, _, err = run("hand-over", named, "--why", "two orders look wrong", driver="night-build")
    needs, moves = state()
    check(code == 0 and named in needs["tasks"] and "night-build gave it to you: two orders look wrong" == moves[named]["words"]
          and "Orders is yours now" in told(named) and h.entries("task.hand_over", task=named)[-1]["detail"]["by"] != "person",
          "a maker gives a task to the person with why, the bell tells of it, and the record says who did", err + json.dumps([moves[named], told(named)]))

    # ------------------------------------------------------------------------------------- ended with nothing to bring in
    before = git(repo, "rev-parse", "HEAD")
    no = run("done", changed)
    check(no[0] == 1 and "changed files" in no[2] and h.task(changed)["task"]["state"] == "idle",
          "a task that changed files is not ended as one with nothing to bring in", json.dumps(no))
    by_hand = pathlib.Path(h.task(reviews[1])["task"]["worktree"]) / "notes.txt"
    by_hand.write_text("mine\n")
    code, _, err = run("done", reviews[1], driver="review-script")
    check(code == 1 and "not committed" in err and by_hand.exists(), "nor is one with a file in its folder that no commit holds", err)
    folder = pathlib.Path(h.task(reviews[0])["task"]["worktree"])
    code, out, err = run("done", reviews[0], "--json", driver="review-script")
    after = json.loads(out or "{}")
    entry = h.entries("task.done", task=reviews[0])
    check(code == 0 and after["standing"] == "done" and "Review 0 is done." in after["last_reply"]["text"]
          and git(repo, "rev-parse", "HEAD") == before and not folder.exists(),
          "its maker ends a task that changed nothing: nothing is merged and its answer stays", err + out[:500])
    check(len(entry) == 1 and "review-script" in json.dumps(entry[0]["detail"]) and reviews[0] not in state()[0]["others"],
          "the record says who ended it, and it waits for nobody", json.dumps(entry))
    h.ok("POST", f"/api/tasks/{asked}/done", {})
    check(asked not in state()[0]["tasks"] and "nothing to bring in" in run("list", "--all")[1] and h.call("POST", f"/api/tasks/{asked}/done", {})[0] == 409,
          "the person ends theirs the same way, once", run("list", "--all")[1])
    h.finish(changed)
    ends = run("list", "--all")[1]
    line = lambda title: next(x for x in ends.splitlines() if title in x)
    check("in the project" in line("Price list") and "nothing to bring in" in line("Why so slow"),
          "the two endings say what became of the work, each in its own words", ends)
    h.prompt(asked, "say Still the disk.")
    v = h.wait(asked, lambda v: idle(v) and "Still the disk." in says(v))
    # A turn that has ended is followed by a moment in which the task still counts as at work.
    until(lambda: asked in state()[0]["tasks"], "the task to be the person's again")
    check((pathlib.Path(v["task"]["worktree"]) / "price.txt").exists(), "a message opens it again, from the project as it is now", json.dumps(v["task"])[:400])

    # --------------------------------------------------------------------- Finish, and the line of finished work
    scripts, persons = (start(f"writenow {f} 1", title, driver="review-script") for f, title in (("s.txt", "By script"), ("p.txt", "By person")))
    for tid in (scripts, persons):
        h.wait(tid, lambda v: idle(v) and v["turns"])
    h.ok("POST", f"/api/projects/{pid}/check-command", {"command": f"{GATE}; exit 1", "fix_rounds": 0})
    for tid in (scripts, persons):
        h.ok("POST", f"/api/tasks/{tid}/check")
        until(lambda: (h.task(tid)["check"] or {}).get("state") == "running", "the check to run")
    stood = [run("finish", scripts, driver="review-script")[0], h.finish(persons)[1].get("in_line")]
    before = git(repo, "rev-parse", "HEAD")
    code, out, err = run("finish", reviews[2], "--json", driver="review-script")
    after = json.loads(out or "{}")
    needs, moves = state()
    places = [h.task(t)["task"]["finish_line"] for t in (scripts, persons, reviews[2])]
    check(stood == [0, True] and code == 0 and after["standing"] == "done" and after["merge_commit"] is None and after["finish_line"] is None
          and git(repo, "rev-parse", "HEAD") == before and len(h.entries("task.done", task=reviews[2])) == 1 and not h.entries("task.merge", task=reviews[2]),
          "Finish closes a task that changed nothing at once, with others in the line: it takes no place there, and nothing is merged", err + json.dumps([stood, after])[:600])
    check([p and p["state"] for p in places] == ["waits", "waits", None] and not {scripts, persons} & {*needs["tasks"], *needs["others"]},
          "those in the line keep their places, and wait for nobody while they go by themselves", json.dumps([places, needs]))
    gone = lambda tid: (h.task(tid)["task"]["finish_line"] or {}).get("state") == "left"
    open_gates_until(h, lambda: gone(scripts) and gone(persons), "both checks to fail")
    needs, moves = until(lambda: (lambda s: s if persons in s[0]["tasks"] and scripts in s[0]["others"] else None)(state()), "both sent back")
    check(moves[scripts]["words"] == "waiting for review-script" and moves[persons]["who"] == "you",
          "one that is sent back out of the line is for whoever finished it: the script's its own, the person's theirs", json.dumps([moves[scripts], moves[persons]]))
    h.ok("POST", f"/api/projects/{pid}/check-command", {"command": ""})

    # ------------------------------------------------------------------------------- a workflow's last step, a coordinator
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("own", "work", step_yaml("work", "Work", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: end"]}),
                                                                       step_yaml("end", "End", "done"))})
    h.ok("POST", f"/api/projects/{pid}/settings", {"key": "workflow", "value": "own"})
    looked, wrote = start("say Looked.", "Look"), start("writenow w.txt 1", "Write")
    h.wait(looked, lambda v: v["task"]["state"] == "done")
    h.wait(wrote, lambda v: idle(v) and v["task"]["step"] == "end")
    actor = h.entries("task.done", task=looked)[0]["actor"]
    check(actor == "workflow:default/own" and h.task(wrote)["task"]["state"] == "idle" and "Looked." in says(h.task(looked)),
          "a workflow whose last step is reached with nothing changed ends the task; one with work waits for its Finish", actor)
    h.ok("POST", f"/api/projects/{pid}/settings", {"key": "workflow", "value": ""})

    lead = h.ok("POST", f"/api/projects/{pid}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def wr(name, args):
        n = len(says(h.task(lead)))
        h.prompt(lead, f"wr {name} {json.dumps(args)}")
        return " ".join(says(answer_all(h, lead))[n:])

    wr("start_task", {"title": "Its own", "prompt": "say Found it."})
    own = until(lambda: next((t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Its own"), None), "the coordinator's task")
    h.wait(own, idle)
    refused, closed = wr("end_task", {"task": asked}), wr("end_task", {"task": own})
    entry = h.entries("task.done", task=own)
    check("not yours to close" in refused and h.task(asked)["task"]["state"] == "idle" and "nothing to bring in" in closed
          and h.task(own)["task"]["state"] == "done" and entry[0]["actor"].startswith("agent:"),
          "a coordinator ends a task it started itself, never the person's, and the record says it did", json.dumps([refused, closed, entry])[:900])
