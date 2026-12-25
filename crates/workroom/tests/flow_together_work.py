"""The flow check's `together_work` part, in a Workroom of its own: `flow.py WORKROOM --only together_work` runs it alone.
What the parts share is in flowlib.py."""
import pathlib
import re
import sqlite3

from flowlib import check, git, idle, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/turn/keep_parts.rs crates/workroom/src/engine/parts_worktrees.rs crates/fence/src/session.rs
# seconds: 20
def together_work(base, others):
    """The agent of a task that changes other projects too works in a copy of each, and what it did is kept in each: also
    where one has a file that can't be kept, and where Workroom is killed in the middle. The other projects hold it as its
    own does."""
    repos = {n: new_repo(base / f"work-{n}") for n in ("app", "login")}
    # No project under git: a folder with a person's files.
    papers = base / "work-papers"; papers.mkdir(); (papers / "list.txt").write_text("one\n")
    cfg = base / "h-together-work.toml"
    # Every project asks for no sandbox, and this computer allows it: a task that changes several has one all the same.
    cfg.write_text('sandbox.off = "always"\nagent.sandbox = "off"\n' + "".join(f'[projects."{at}"]\nagent.egress = "{places}"\n' for at, places in (
        (repos["app"], "example.com:443, example.org:443"), (repos["login"], "example.org:443"), (papers, "example.net:443, example.org:443"))))
    env = {"WORKROOM_TEST_TOGETHER": "1", "WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_COPY_BYTES": str(4 << 20)}
    h = Workroom(base / "h-together-work", env); h.env.pop("WORKROOM_AGENT_EGRESS"); h.start(); others.append(h)
    (repos["login"] / "CLAUDE.md").write_text("login-rule-one\n"); git(repos["login"], "add", "-A"); git(repos["login"], "commit", "-q", "-m", "rules")
    app, login, docs = (h.ok("POST", "/api/projects", {"path": str(p), "name": n, **more})["id"] for p, n, more in (
        (repos["app"], "app", {}), (repos["login"], "Login & keys", {}), (papers, "papers", {"keep_history": True})))
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [login, docs]})
    h.ok("POST", f"/api/projects/{login}/check-command", {"command": "test -f src/b.txt", "fix_rounds": 0})
    t = h.new_task(app, "\n".join([
        "argv", "writenow a.txt in app", "writenow ../more/login-keys/src/b.txt in login", "writenow ../more/papers/list.txt two",
        "read ../more/login-keys/README.md", "helper cd ../more/login-keys && git log --format=%s -1 && git status --short"]),
        title="Sign in", mode="accept-edits", also=[login, docs], start=True)
    v = h.wait(t, idle)
    check(v["turns"][-1]["state"] == "done", "a task that changes two other projects does its turn", str(v["turns"][-1]))

    lines = [line for e in v["events"] for line in e["data"].get("lines", [])]
    check(any("sandbox: on: " in x and "changes other projects too" in x for x in lines), "it works in a sandbox though its project asks for none", str(lines[:6]))

    def part(project):
        with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            return db.execute("SELECT worktree, branch, head_sha, state FROM tasks WHERE part_of = ? AND project_id = ?", (t, project)).fetchone()
    of = lambda project: pathlib.Path(part(project)[0])
    show = lambda project, file: git(of(project), "show", f"HEAD:{file}").strip()
    own = pathlib.Path(v["task"]["worktree"])
    check([git(own, "show", "HEAD:a.txt").strip(), show(login, "src/b.txt"), show(docs, "list.txt")] == ["in app", "in login", "two"],
          "what it did in each is committed there")
    check(git(own, "show", "--name-only", "--format=", "HEAD").split() == ["a.txt"] and not (repos["login"] / "src").exists() and (papers / "list.txt").read_text() == "one\n",
          "and in no other, and neither project itself has changed")
    check(all(git(of(p), "rev-parse", "HEAD").strip() == part(p)[2] for p in (login, docs)) and "Sign in" in git(of(login), "log", "-1", "--format=%s"),
          "each part knows its commit, which is named after the task")
    told = next(x for x in says(v) if x.startswith("args: "))
    check("../more/login-keys: the project" in told and "login-rule-one" in told and "--add-dir ../more/login-keys" in told and "--add-dir ../more/papers" in told,
          "its agent is told where each is and what each project says of itself", told[-900:])
    check('"Login & keys", checked with `test -f src/b.txt`' in told and '"papers"\n' in told.replace("\\n", "\n"), "it is told how each of them is checked", told[:900])
    check(set(re.findall(r"\bexample\.\w+", told)) == {"example.org"}, "it reaches only what every one of these projects lets its agents reach", told[:900])
    helped = next(x for x in says(v) if x.startswith("a helper said: "))
    check("rules" in helped and "src/" in helped, "git there shows that project's history and what changed", helped)
    entries = [e for e in h.entries("work.commit") if e["detail"].get("part_of") == t]
    check(len(entries) == 2 and all(e["subject"] != f"task/{t}" for e in entries), "the record has each commit, in the project it is in", str(entries))

    # A second turn goes on in the same copies. A file that can't be kept is put back there, and the rest is kept.
    h.prompt(t, "leak ../more/login-keys/leak.txt\nwritenow ../more/login-keys/src/b.txt again\nwritenow a.txt more"); v = h.wait(t, idle)
    check(v["turns"][-1]["state"] == "failed" and "../more/login-keys/leak.txt" in v["turns"][-1]["outcome"] and not (of(login) / "leak.txt").exists(),
          "a file there that holds a sign-in token is not kept, and is named", str(v["turns"][-1]))
    check([show(login, "src/b.txt"), git(own, "show", "HEAD:a.txt").strip()] == ["again", "more"], "the rest is, in both projects")
    h.prompt(t, "told\ncat ../more/login-keys/src/b.txt"); v = h.wait(t, idle)
    heard = "\n".join(says(v)[-2:])
    check("../more/login-keys/leak.txt" in heard and "again" in heard, "the next turn hears of it, and finds its earlier work there", heard)

    # A turn that only changes the other project, and one whose copy moved on by a commit made by hand.
    (of(login) / "by-hand.txt").write_text("mine\n"); git(of(login), "add", "-A"); git(of(login), "commit", "-q", "-m", "by hand")
    before = git(own, "rev-parse", "HEAD").strip()
    h.prompt(t, "cat ../more/login-keys/by-hand.txt\nwritenow ../more/login-keys/c.txt third"); v = h.wait(t, idle)
    check("mine" in says(v)[-2] and show(login, "c.txt") == "third" and git(own, "diff", "--name-only", before, "HEAD") == "",
          "a commit made there by hand is in the next turn's copy, and work in one project alone is kept", str(says(v)[-2:]))

    # One whose work can't come back: the others are kept, and the folder that holds it is, even where the sandbox ends.
    h.prompt(t, "helper head -c 5000000 /dev/zero > ../more/papers/big.bin\nleak leak.txt\nwritenow ../more/login-keys/h.txt eighth"); v = h.wait(t, idle)
    check(v["turns"][-1]["state"] == "failed" and "the work in papers could not be brought out" in v["turns"][-1]["outcome"] and show(login, "h.txt") == "eighth",
          "work that can't be brought back is said by its project's name, and the rest is kept", str(v["turns"][-1]))
    h.prompt(t, "cat ../more/papers/list.txt"); v = h.wait(t, idle)
    aside = [p for p in (pathlib.Path(h.home) / "sessions").glob("s*-kept-*/more/papers/big.bin")]
    where = [e["data"]["text"] for e in v["events"] if "is kept in" in e["data"].get("text", "")]
    check(v["turns"][-1]["state"] == "done" and "two" in says(v)[-1] and len(aside) == 1 and str(aside[0].parents[2]) in where[-1],
          "it is set aside whole, which is said, and the next turn starts from what is kept", f"{aside} {where} {v['turns'][-1]}")

    # The same the other way round: the task's own work can't come back, and another project's holds a token.
    h.prompt(t, "helper head -c 5000000 /dev/zero > own.bin\nleak ../more/papers/leak.txt"); v = h.wait(t, idle)
    check([p.name for p in (pathlib.Path(h.home) / "sessions").glob("s*/work/own.bin")] == ["own.bin"], "nor does the task's own work go where another project's file is put back", str(v["turns"][-1]))
    h.prompt(t, "say on"); h.wait(t, idle)

    # The other project holds the task as its own does.
    h.ok("POST", f"/api/projects/{login}/settings", {"key": "rules.edits", "value": "deny"})
    h.prompt(t, "write a.txt changed"); v = h.wait(t, idle)
    check(any(x.startswith("not allowed to write a.txt") for x in says(v)), "what the other project refuses its agents is refused here", str(says(v)[-1:]))
    h.ok("POST", f"/api/projects/{login}/settings", {"key": "rules.edits", "unset": True})
    h.prompt(t, "waitfor go\nwritenow ../more/login-keys/d.txt never"); until(lambda: h.task(t)["task"]["state"] == "working", "the turn to run")
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": True}); v = h.wait(t, idle)
    s, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say no"})
    check(v["turns"][-1]["state"] == "stopped" and s == 409 and "is paused" in said["error"], "a pause of the other project stops it, and none starts", f"{v['turns'][-1]} {s} {said}")
    h.ok("POST", f"/api/projects/{login}/pause", {"paused": False})
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [docs]})
    h.wait(t, idle); s, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say no"})
    check(s == 409 and "may not change now" in said["error"], "nor when the person takes back that this project's tasks may change it", f"{s} {said}")
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [login, docs]})

    # Killed in the middle of a turn.
    n = len(h.task(t)["turns"])
    h.prompt(t, "writenow ../more/login-keys/e.txt fifth\nleak ../more/papers/leak.txt\nwritenow ../more/papers/f.txt sixth\nsleepfirst 120\nwritenow g.txt seventh")
    until(lambda: (pathlib.Path(h.home) / "sessions").glob("s*/more/papers/f.txt").__next__() if list((pathlib.Path(h.home) / "sessions").glob("s*/more/papers/f.txt")) else None, "the agent's files")
    h.kill(); h.start()
    until(lambda: h.task(t)["turns"][n]["state"] == "interrupted", "the cut turn to be brought back")
    check(show(login, "e.txt") == "fifth" and show(docs, "f.txt") == "sixth" and git(of(docs), "ls-files", "leak.txt") == "",
          "killed in the middle, what it had written in each comes back and is kept, but for the token")

    # Discarded and taken up again.
    if h.task(t)["task"]["state"] == "working":
        h.call("POST", f"/api/tasks/{t}/stop")
    h.wait(t, idle); h.ok("POST", f"/api/tasks/{t}/discard")
    check(not of(login).exists() and part(login)[3] == "discarded", "discarded, its copies there go too")
    h.prompt(t, "cat ../more/login-keys/e.txt"); v = h.wait(t, idle)
    check("fifth" in says(v)[-1] and part(login)[3] == "new", "taken up again, it has them back, with the work", str(says(v)[-1:]))

    # In a workflow's step that only tries things nothing is kept in any of them, however the turn ends.
    still = {"on": {"enter": ["wait_for_person"]}}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("try-it", "write",
        step_yaml("write", "Writing", "waiting", **still, outcomes={"go": "try"}),
        step_yaml("try", "Trying", "waiting", access="try", **still, outcomes={"go": "end"}), step_yaml("end", "End", "done"))})
    t = h.new_task(app, "writenow a.txt kept\nwritenow ../more/login-keys/kept.txt kept", title="Try", mode="accept-edits", also=[login, docs], workflow="try-it")
    # Its workflow enters the first step by itself, and a Start in that moment is refused.
    h.wait(t, rested); h.ok("POST", f"/api/tasks/{t}/start"); v = h.wait(t, rested)
    own = pathlib.Path(v["task"]["worktree"])
    all_of = lambda: [(git(at, "rev-parse", "HEAD"), git(at, "status", "--short"), sorted(p.name for p in at.iterdir())) for at in (own, of(login), of(docs))]
    left = lambda: [str(p) for p in pathlib.Path(h.home).rglob("tried*")]
    was, tries = all_of(), "writenow tried.txt x\nwritenow ../more/login-keys/tried.txt x\nwritenow ../more/login-keys/kept.txt tried\nwritenow ../more/papers/tried.txt x\n"
    h.move(t, "try"); h.wait(t, rested)
    h.prompt(t, tries + "cat ../more/login-keys/kept.txt"); v = h.wait(t, rested)
    check(show(login, "kept.txt") == "kept" and v["turns"][-1]["access"] == "try" and "tried" in says(v)[-1] and "wrote" in "".join(says(v)[-4:]) and all_of() == was and left() == [],
          "a turn that tries things may write in each of them, and nothing of it is kept in any", str([v["turns"][-1], says(v)[-4:], all_of(), was, left()]))
    h.prompt(t, "cat ../more/login-keys/kept.txt\nhelper ls ../more/papers ../more/login-keys"); v = h.wait(t, rested)
    check(says(v)[-2].endswith("kept") and "list.txt" in says(v)[-1] and "tried.txt" not in says(v)[-1], "the next one starts from the work as it is, there too", str(says(v)[-2:]))
    h.prompt(t, tries + "say under way\nwaitfor go\nsay on"); h.wait(t, lambda v: "under way" in says(v))
    held = left()
    h.kill(); h.start(); v = h.wait(t, lambda v: rested(v) or "under way" in says(v)[-1:])
    until(lambda: all_of() == was and True, "the works as they were")
    if not rested(v):
        h.call("POST", f"/api/tasks/{t}/stop"); h.wait(t, rested)
    check(len(held) == 3 and all_of() == was and left() == [], "nor when Workroom is killed in the middle of it", str([held, all_of(), was, left()]))
