"""The flow check's `together_finish` part, in a Workroom of its own: `flow.py WORKROOM --only together_finish` runs it
alone. What the parts share is in flowlib.py."""
import json, pathlib, sqlite3, threading

from flowlib import check, git, idle, new_repo, says, until, Workroom


# fits: crates/workroom/src/engine/finish_parts.rs crates/workroom/src/engine/parts_*.rs crates/workroom/src/engine/whole_check.rs
# seconds: 40
def together_finish(base, others):
    """A task that changes other projects too is checked in each, brought up to date with each, and finished once: nothing
    goes in unless all of it fits, and a stop of Workroom in the middle changes nothing of that."""
    repos = {n: new_repo(base / f"tf-{n}") for n in ("app", "login")}
    # No project under git: a folder with a person's files.
    papers = base / "tf-papers"; papers.mkdir(); (papers / "list.txt").write_text("one\n")
    cut = base / "tf-cut"
    h = Workroom(base / "h-together-finish", {"WORKROOM_TEST_FINISH_CUT_FILE": str(cut)}).start(); others.append(h)
    app, login, docs = (h.ok("POST", "/api/projects", {"path": str(p), "name": n, **more})["id"] for p, n, more in (
        (repos["app"], "app", {}), (repos["login"], "login", {}), (papers, "papers", {"keep_history": True})))
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [login, docs]})
    h.ok("POST", f"/api/projects/{app}/check-command", {"command": "echo app looks; test -f a.txt", "fix_rounds": 0})
    h.ok("POST", f"/api/projects/{login}/check-command", {"command": "test -f made/ready.txt && echo login looks && grep -q good src/b.txt", "carry": ["made"]})
    (repos["login"] / ".gitignore").write_text("made/\n"); (repos["login"] / "src").mkdir(); (repos["login"] / "src" / "b.txt").write_text("before\n")
    git(repos["login"], "add", "-A"); git(repos["login"], "commit", "-q", "-m", "start")
    h.ok("POST", f"/api/projects/{login}/setup", {"command": "mkdir -p made && echo set up > made/ready.txt"})
    ran = base / "tf-ran"
    h.ok("POST", f"/api/projects/{login}/after-finish", {"command": f"echo $WORKROOM_TASK >> {ran}"})

    tip = lambda n: git(repos[n], "rev-parse", "main").strip()
    file = lambda n, f: git(repos[n], "show", f"main:{f}").strip()
    notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
    checked = lambda v: idle(v) and v["check"] and v["check"]["current"] and v["check"]["state"] != "running"
    state = lambda t: h.task(t)["task"]["state"]

    def part(t, project):
        with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            return db.execute("SELECT worktree, state, branch FROM tasks WHERE part_of = ? AND project_id = ?", (t, project)).fetchone()

    def by_hand(name, path, text):
        (repos[name] / path).write_text(text + "\n"); git(repos[name], "add", "-A"); git(repos[name], "commit", "-q", "-m", f"by hand: {text}")

    # One check of the task: each project's own, on what was changed there.
    t = h.new_task(app, "onclash ../more/login/src/b.txt good and mine\nwritenow a.txt app one\nwritenow ../more/login/src/b.txt bad", title="Sign in", mode="accept-edits",
                   also=[login, docs], start=True)
    v = h.wait(t, checked)
    c = v["check"]
    check(c["state"] == "failed" and c["why"].startswith("login: ") and "app looks" in c["output"] and "login looks" in c["output"],
          "the task's check is each project's, and fails when one does, which it names", json.dumps(c)[:600])
    check(c["output"].index("app looks") < c["output"].index("login looks"), "what failed is said last", c["output"])
    check(any("The setup of login ended with 0" in n for n in notes(v)), "the other project's setup ran on its copy", str(notes(v)[:8]))
    entry = h.entries("check.run", task=t)[-1]["detail"]
    check("login" not in json.dumps({k: entry[k] for k in ("command", "why")}) and [x["state"] for x in entry["checks"]] == ["passed", "failed"],
          "the record tells them apart by the projects' numbers", json.dumps(entry)[:500])
    before = git(v["task"]["worktree"], "rev-parse", "HEAD")
    h.prompt(t, "writenow ../more/login/src/b.txt good"); v = h.wait(t, checked)
    head = git(v["task"]["worktree"], "rev-parse", "HEAD")
    check(v["check"]["state"] == "passed" and head != before and git(v["task"]["worktree"], "show", "--name-only", "--format=", "HEAD").strip() == "",
          "work in another project alone is new work of the task: it is checked again, and passes", json.dumps(v["check"])[:400])

    # Nothing goes in where one of them does not fit.
    by_hand("login", "src/b.txt", "good for all")
    were = tip("app"), tip("login")
    s, said = h.finish(t)
    asks = said.get("api", {}).get("combine", {})
    check(s == 409 and asks.get("in") == "login" and asks["files"] == ["src/b.txt"] and 'In the project "login"' in said["error"],
          "newer work in the other project on the same lines: the Finish says where", json.dumps(said)[:500])
    check((tip("app"), tip("login")) == were and (papers / "list.txt").read_text() == "one\n" and state(t) == "idle", "and nothing went in anywhere")
    h.ok("POST", f"/api/tasks/{t}/update"); v = h.wait(t, checked)
    copy = pathlib.Path(part(t, login)[0])
    check((copy / "src/b.txt").read_text().strip() == "good and mine" and v["check"]["state"] == "passed" and git(copy, "status", "--short") == "",
          "Update has the agent combine the two there, and the check runs on that", f"{v['turns'][-1]} {json.dumps(v['check'])[:300]}")
    check(any("Update" not in n and "login has" not in n and "In login: " in n for n in notes(v)), "the conversation says in which project", str(notes(v)[-6:]))

    # What stands in the other project's folder is said with its name.
    h.prompt(t, "writenow ../more/papers/list.txt two"); h.wait(t, checked)
    (repos["login"] / "src" / "b.txt").write_text("not saved\n")
    were = tip("app"), tip("login")
    s, said = h.finish(t)
    check(s == 409 and "in the project login" in said["error"] and "src/b.txt" in said["error"] and (tip("app"), tip("login")) == were,
          "an edit in the other project's folder is in the way, and nothing goes in", json.dumps(said)[:400])
    git(repos["login"], "checkout", "--", "src/b.txt")

    # All of it.
    s, said = h.finish(t); v = h.task(t)
    check(s == 200 and "in_line" not in said and v["task"]["state"] == "merged", "finished once", json.dumps(said)[:400])
    check([file("app", "a.txt"), file("login", "src/b.txt"), (papers / "list.txt").read_text().strip()] == ["app one", "good and mine", "two"], "it is in every project")
    check(all(git(repos[n], "log", "-1", "--format=%s").strip() == f"Merge task T{t}: Sign in (Workroom)" for n in repos),
          "as one commit in each, named after the task", str([git(repos[n], "log", "-2", "--format=%s") for n in repos]))
    check(all(part(t, p)[1] == "merged" and not pathlib.Path(part(t, p)[0]).exists() for p in (login, docs)), "the copies there are gone")
    until(lambda: ran.exists() and ran.read_text().split() == [str(t)], "the other project's command after Finish")
    v = h.wait(t, lambda v: any("ended well" in n for n in notes(v)))
    check(any(n.startswith("In the project login: This project's") and "ended well" in n for n in notes(v)), "its command after Finish ran, which the task's conversation says", str(notes(v)[-4:]))
    check([e["subject"] != f"task/{t}" for e in h.entries("task.merge") if e["detail"].get("part_of") == t] == [True, True], "the record has each, in its project")

    # Taken up again, it has a copy of each once more, from what is there now; work in one alone goes in alone.
    by_hand("login", "src/new.txt", "later")
    h.prompt(t, "cat ../more/login/src/new.txt\nwritenow ../more/login/src/b.txt good twice"); v = h.wait(t, checked)
    check("later" in "\n".join(says(v)[-2:]), "written to after that, it starts from what is in each project now", str(says(v)[-2:]))
    papers_at = part(t, docs)[1]
    s, said = h.finish(t)
    check(s == 200 and state(t) == "merged" and file("login", "src/b.txt") == "good twice" and papers_at == "new" and part(t, docs)[1] == "merged",
          "and is finished again", json.dumps(said)[:300])

    # It fits the other project, and not its own.
    t = h.new_task(app, "onclash a.txt both\nwritenow a.txt mine\nwritenow ../more/login/src/c.txt login\nwritenow ../more/papers/c.txt papers", title="Own", mode="accept-edits", also=[login, docs], start=True)
    h.wait(t, checked); by_hand("app", "a.txt", "theirs"); were = tip("app"), tip("login")
    s, said = h.finish(t)
    check(s == 409 and said["api"]["combine"]["files"] == ["a.txt"] and "in" not in said["api"]["combine"] and (tip("app"), tip("login")) == were and not (papers / "c.txt").exists(),
          "newer work in its own project: nothing goes into the others", json.dumps(said)[:400])
    h.ok("POST", f"/api/tasks/{t}/update"); h.wait(t, checked)

    # In line: it waits for another project that stands still, and says for which.
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": True})
    s, said = h.finish(t); line = lambda t: h.task(t)["task"].get("finish_line") or {}
    check(s == 200 and said.get("in_line") and "login" in json.dumps(line(t)) and state(t) == "idle" and tip("login") == were[1], "it waits in line for a project that is paused", json.dumps(line(t)))
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": False}); h.wait(t, lambda v: v["task"]["state"] == "merged")
    check([file("app", "a.txt"), file("login", "src/c.txt"), (papers / "c.txt").read_text()] == ["both", "login", "papers\n"], "and goes in, everywhere, when that goes on")

    # What a person took back since is asked again before anything goes in, in line too.
    t = h.new_task(app, "writenow a.txt taken\nwritenow ../more/login/src/c.txt taken", title="Taken back", mode="accept-edits", also=[login, docs], start=True)
    h.wait(t, checked); were = tip("app"), tip("login")
    link = lambda *others: h.ok("POST", f"/api/projects/{app}/together", {"projects": list(others)})
    link(docs)
    s, said = h.finish(t); u, told = h.call("POST", f"/api/tasks/{t}/update", {})
    check(s == 409 and "may not change the project \"login\" any more" in said["error"] and u == 409 and "Not updated" in told["error"] and (tip("app"), tip("login")) == were and state(t) == "idle",
          "nothing goes into a project that may not be changed any more, nor into its own", str([s, said, u, told]))
    link(login); h.ok("POST", f"/api/projects/{login}/pause", {"paused": True}); s, said = h.finish(t); link(docs)
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": False}); v = h.wait(t, lambda v: (v["task"].get("finish_line") or {}).get("state") == "left")
    check(s == 200 and "any more" in line(t)["words"] and (tip("app"), tip("login")) == were, "one in line then leaves it, and says why", json.dumps(line(t)))
    # A project in which it changed nothing does not hold it.
    link(login); s, said = h.goes_in(t); link(login, docs)
    check(s == 200 and state(t) == "merged" and file("login", "src/c.txt") == "taken", "allowed again, it goes in, whatever is said of a project it changed nothing in", json.dumps(said)[:300])

    # Two that each change the other's project, finished at once.
    h.ok("POST", f"/api/projects/{login}/together", {"projects": [app]})
    two = [h.new_task(p, f"writenow x-{p}.txt x\nwritenow ../more/{n}/y-{p}.txt y", title="Cross", mode="accept-edits", also=[o], start=True) for p, n, o in ((app, "login", login), (login, "app", app))]
    for t in two:
        h.wait(t, checked)
    heads = [h.ok("GET", f"/api/tasks/{t}/diff")["head"] for t in two]
    threads = [threading.Thread(target=h.call, args=("POST", f"/api/tasks/{t}/merge", {"head": at})) for t, at in zip(two, heads)]
    for x in threads: x.start()
    for x in threads: x.join()
    for t in two:
        h.wait(t, lambda v: v["task"]["state"] == "merged")
    check([file("app", f"x-{app}.txt"), file("app", f"y-{login}.txt"), file("login", f"x-{login}.txt"), file("login", f"y-{app}.txt")] == ["x", "y", "x", "y"],
          "two that change each other's project both go in", str([line(t) for t in two]))

    # Work in another project alone is work to finish; a task that changed nothing anywhere is closed, and its copies go.
    t = h.new_task(app, "writenow ../more/login/src/only.txt only there", title="Only there", mode="accept-edits", also=[login], start=True)
    v = h.wait(t, lambda v: checked(v) and v["task"]["move"]["why"] != "working"); was = tip("app")
    s, said = h.call("POST", f"/api/tasks/{t}/done", {}); word = v["task"]["move"]["why"]
    check(word == "ready" and s == 409 and "changed files" in said["error"] and state(t) == "idle", "a task whose work is in another project alone is ready to finish, and is not closed as one that changed nothing",
          json.dumps([word, s, said]))
    s, said = h.finish(t)
    check(s == 200 and not said.get("closed") and said["changed"] is True and state(t) == "merged" and file("login", "src/only.txt") == "only there" and git(repos["app"], "diff", "--name-only", was, "main").strip() == "",
          "finished, its work is in that project, and no file of its own project is another", json.dumps(said)[:300])
    t = h.new_task(app, "hello", title="Only asked", mode="accept-edits", also=[login], start=True)
    # At rest, and all that follows its turn is over.
    v = h.wait(t, lambda v: idle(v) and v["task"]["move"]["why"] != "working"); there = pathlib.Path(part(t, login)[0]); were = tip("app"), tip("login")
    (there / "left.txt").write_text("not kept\n"); s, said = h.call("POST", f"/api/tasks/{t}/done", {})
    check(v["task"]["move"]["why"] == "answer" and s == 409 and "not committed" in said["error"] and there.is_dir(), "a file left in the other project's copy keeps the task open", json.dumps([v["task"]["move"]["why"], s, said]))
    (there / "left.txt").unlink(); s, said = h.finish(t)
    check(s == 200 and said.get("closed") and state(t) == "done" and not there.exists() and part(t, login)[1] == "merged" and (tip("app"), tip("login")) == were,
          "one that changed nothing in any project is closed, and its copies are gone", json.dumps([said, state(t), there.exists(), part(t, login)]))
    h.prompt(t, "writenow ../more/login/src/later.txt later"); h.wait(t, checked); s, said = h.finish(t)
    check(s == 200 and state(t) == "merged" and file("login", "src/later.txt") == "later", "written to again, it works there anew and is finished", json.dumps(said)[:300])

    # The other project's check waits for Finish: none runs after the turn, and the work goes in once it has passed.
    needs = "test -f made/ready.txt && echo login looks && grep -q good src/b.txt"
    h.ok("POST", f"/api/projects/{login}/check-command", {"command": needs, "quick": "echo looked", "carry": ["made"], "when": "finish"})
    t = h.new_task(app, "writenow ../more/login/src/late.txt late", title="Checked last", mode="accept-edits", also=[login], start=True)
    # Whether it comes first is asked before Finish, as the page does: after it the check may be over already.
    v = h.wait(t, idle); first = h.ok("GET", f"/api/tasks/{t}/diff")["check_first"]; s, said = h.finish(t)
    check(v["check"] is None and first and s == 200 and said.get("in_line") and file("login", "src/b.txt") != "",
          "where the other project's check waits for Finish, nothing goes in before it has run", json.dumps([v["check"], said])[:400])
    v = h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(v["check"]["state"] == "passed" and "login looks" in v["check"]["output"] and file("login", "src/late.txt") == "late", "it runs then, and the work goes in by itself", json.dumps(v["check"])[:300])
    h.ok("POST", f"/api/projects/{login}/check-command", {"command": needs, "quick": "", "carry": ["made"], "when": "turn"})

    # Clashing in line, its agent combines the two, and a person sees that first.
    t = h.new_task(app, "onclash ../more/login/src/b.txt good all three\nwritenow ../more/login/src/b.txt good line", title="In line", mode="accept-edits", also=[login], start=True)
    h.wait(t, checked); h.ok("POST", f"/api/projects/{login}/pause", {"paused": True}); h.finish(t); by_hand("login", "src/b.txt", "good meanwhile")
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": False})
    v = h.wait(t, lambda v: (v["task"].get("finish_line") or {}).get("kind") == "combined")
    check(file("login", "src/b.txt") == "good meanwhile" and v["task"]["state"] == "idle" and "newer work in its projects" in v["task"]["finish_line"]["words"] and any("ewer work in the project login" in n for n in notes(v)), "a clash there in line goes to its agent, and the result to the person", json.dumps([v["task"]["finish_line"], notes(v)[-8:]]))
    s, said = h.goes_in(t)
    check(s == 200 and file("login", "src/b.txt") == "good all three", "finished again, it is in", json.dumps(said)[:300])
    s, said = h.call("POST", f"/api/tasks/{t}/unkeep", {})
    check(s == 409, "it is not undone in one project alone", str(said))

    # Workroom stopped in the middle: what is in is in, once, and the rest goes in by itself.
    for n, at in enumerate(("part before", "part committed", None, "committed")):
        t = h.new_task(app, f"writenow cut-{n}.txt app\nwritenow ../more/login/cut-{n}.txt login\nwritenow ../more/papers/cut-{n}.txt papers\nwritenow ../more/login/src/b.txt good {n}",
                       title=f"Cut {n}", mode="accept-edits", also=[login, docs], start=True)
        h.wait(t, checked)
        cut.write_text(at or f"part {t}")
        try:
            h.finish(t)
        except OSError:
            pass
        h.proc.wait(20); h.start()
        h.wait(t, lambda v: v["task"]["state"] == "merged")
        is_in = [git(repos[x], "log", "--format=%s").count(f"Merge task T{t}:") for x in repos]
        check(is_in == [1, 1] and (papers / f"cut-{n}.txt").read_text() == "papers\n" and file("app", f"cut-{n}.txt") == "app" and file("login", f"cut-{n}.txt") == "login",
              f"stopped at {at or 'the next project'!r}, it is in each project once", f"{is_in} {notes(h.task(t))[-6:]}")
        # Its place in the line is given up a moment after the task says that it is in.
        with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            left = lambda: db.execute("SELECT task_id, state, still FROM finish_line WHERE state != 'in'").fetchall()
            until(lambda: not left(), "its place in the line to be given up", 10)
            check(left() == [], "and nothing of it waits any more", str(left()))
