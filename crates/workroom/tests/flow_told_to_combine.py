"""The flow check's parts about which turns may end a combining of two versions, each in a Workroom of its own: `flow.py
WORKROOM --only told_to_combine` runs the first alone. They share the class here, what flow_agent_pause.py has, and what is
in flowlib.py."""
import json, pathlib, signal, sqlite3
from flow_agent_pause import notes, working, WORKS
from flow_agent_pause_waits import Ahead
from flow_documents import AT, BOTH, DATE, digest, PRICE, put, START
from flow_said_not_lost import piece
from flowlib import check, git, idle, new_repo, rested, says, step_yaml, until

OPEN = "the two versions of these files are not combined yet: "
UNSURE = "have no marker line left, but no turn that ended well combined them: "
# What an agent writes that was not told of the other version: whole files, with no marks.
WHOLE = "writenow a.txt whole a\nwritenow c.txt whole c\nwritenow own.txt more\n"
FILES = {"a.txt": "whole a\n", "c.txt": "whole c\n", "own.txt": "more\n"}


class Combining(Ahead):
    """One with items whose work and newer work of the project changed the same files. The step `write` starts Quick with the
    words of a prompt file, which a test changes; in `talks` a message starts it by the step's own list."""
    def __init__(self, base, others, name, **more):
        super().__init__(base, others, name, **more)
        self.made, self.on = 0, "combines"
        self.does("")
        step = lambda id, on: step_yaml(id, id.title(), "active", agent="quick", prompt="prompts/write.md", on=on, outcomes={"done": "rest"})
        self.flow("combines", step("write", WORKS), step("talks", {"comment": ["start_agent"], "turn_end": ["use_outcome"]}),
                  step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))

    def does(self, text):
        self.says_at("write", text + "\noutcome done")

    def behind(self, mine=None, theirs=None, more="", workflow=True, **also):
        """An item whose work changed the files `mine`, which the project changed too since. Its agent is to do `more`
        when it is asked to combine."""
        mine = mine or {"a.txt": "writenow a.txt task", "c.txt": "writenow c.txt task"}
        self.made += 1
        self.repo = new_repo(self.base / f"repo-{self.name}-c{self.made}")
        p = self.h.ok("POST", "/api/projects", {"path": str(self.repo)})["id"]
        lines = "\n".join(mine.values()) + more
        if workflow:
            self.does(lines)
            t = self.h.new_task(p, "Work.", title="Two versions", workflow=self.on, **also)
            self.h.move(t, "write")
            self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        else:
            t = self.h.new_task(p, lines, title="Two versions", mode="accept-edits", start=True)
            self.h.wait(t, lambda v: v["turns"] and idle(v))
        for name, data in (theirs or {name: b"project\n" for name in mine}).items():
            (self.repo / name).write_bytes(data)
        git(self.repo, "add", "-A"); git(self.repo, "commit", "-q", "-m", "newer")
        return t

    def update(self, t, until_=idle):
        n = len(self.h.task(t)["turns"])
        self.h.ok("POST", f"/api/tasks/{t}/update")
        return self.h.wait(t, lambda v: len(v["turns"]) > n and until_(v))

    def left_open(self, **more):
        """An item whose agent was asked to combine and left the files as they are."""
        t = self.behind(**more)
        v = self.update(t)
        assert v["turns"][-1]["state"] == "failed" and self.open(t), v["turns"][-1]
        return t

    def in_two_projects(self, other="login"):
        """An item whose copy of another project, named `other`, has a file with two versions, which its agent was asked to
        combine and left as it is; and that copy."""
        h, base = self.h, self.base
        repo = new_repo(base / f"repo-{self.name}-{other}")
        (repo / "b.txt").write_text("start\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "start")
        login = h.ok("POST", "/api/projects", {"path": str(repo), "name": other})["id"]
        app = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{self.name}-{other}-app")), "name": f"app of {other}"})["id"]
        h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
        self.does(f"writenow ../more/{other}/b.txt task")
        t = h.new_task(app, "Work.", title="In two projects", workflow=self.on, also=[login])
        h.move(t, "write"); h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        (repo / "b.txt").write_text("project\n"); git(repo, "commit", "-q", "-a", "-m", "newer")
        self.update(t)
        with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            copy = pathlib.Path(db.execute("SELECT worktree FROM tasks WHERE part_of = ?", (t,)).fetchone()[0])
        assert self.open(t, copy) == ["b.txt"], self.open(t, copy)
        return t, copy

    def rerun(self, t, text, until_=lambda v: rested(v)):
        """Run the step again, from wherever the item is, with an agent that is told of `text` alone: a command of its own
        takes no words of Workroom's with it."""
        return self.run_again(t, "/as-written\n" + text, until_)

    def run_again(self, t, text, until_=lambda v: rested(v)):
        """The same with a step as any other, whose agent is told of the two versions too."""
        self.does(text)
        now = self.h.task(t)
        n = len(now["turns"])
        self.h.move(t, "write", **({"again": True} if now["task"]["step"] == "write" else {}))
        return self.h.wait(t, lambda v: len(v["turns"]) > n and until_(v))

    def copy(self, t):
        return pathlib.Path(self.h.task(t)["task"]["worktree"])

    def open(self, t, copy=None):
        """The files git lists with two versions, while the merge is under way."""
        copy = copy or self.copy(t)
        merging = (copy / git(copy, "rev-parse", "--git-path", "MERGE_HEAD").strip()).exists()
        names = {x.split("\t")[1] for x in git(copy, "ls-files", "-u").splitlines()}
        return sorted(names) if merging else None

    def head(self, t):
        return git(self.copy(t), "rev-parse", "HEAD").strip()

    def nobody_combined(self, t):
        return "agent combined" not in json.dumps([self.h.task(t)["events"], self.h.entries(task=t)]).lower()

    def put_out(self, t):
        """Whether versions of the item's files are put out for its agent now."""
        return pathlib.Path(f"{self.h.home}-versions", f"t{t}").exists()

    def concluded(self, t, files, what):
        """The merge is concluded, with these files in its commit."""
        v = self.h.task(t)
        copy = self.copy(t)
        parents = git(copy, "rev-list", "--parents", "-n", "1", "HEAD").split()[1:]
        got = {name: git(copy, "show", f"HEAD:{name}") for name in files} if self.open(t) is None else None
        check(v["turns"][-1]["state"] == "done" and len(parents) == 2 and got == files, what, json.dumps([v["turns"][-1]["outcome"], got, parents, notes(v)[-4:]]))


# fits: crates/workroom/src/engine/turn/keep_work.rs crates/workroom/src/engine/turn/keep_parts.rs crates/workroom/src/engine/not_kept.rs crates/workroom/src/engine/versions.rs
# seconds: 50
def told_to_combine(base, others):
    """An agent that was told nothing of the two versions writes the files whole: the combining stays open, whatever the
    files look like, nothing of what it wrote is lost, and the next turn that is told of it ends it."""
    w = Combining(base, others, "tc")
    h = w.h

    def both_written_whole():
        t = w.left_open()
        head = w.head(t)
        v = w.rerun(t, WHOLE)
        last = v["turns"][-1]
        check(last["state"] == "failed" and OPEN + "a.txt, c.txt. Press Finish or Update" in last["outcome"] and v["task"]["step"] == "write",
              "a turn that was not told to combine ends with both files named, and its step does not go on", json.dumps(last)[:900])
        check(w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head, "the combining is open and nothing was committed", str([w.open(t), head, w.head(t)]))
        check(w.nobody_combined(t), "nowhere is it said that the agent combined them", str(notes(v)[-4:]))
        check({n: (w.copy(t) / n).read_text() for n in FILES} == FILES, "and what it wrote is in the task's copy")
        status, said = h.finish(t)
        check(status == 409 and sorted(said["api"]["combine"]["files"]) == ["a.txt", "c.txt"], "Finish asks about both", json.dumps(said)[:500])
        v = w.update(t)
        check(UNSURE + "a.txt, c.txt." in v["turns"][-1]["prompt"], "Update has the agent look at both, as no turn combined them", v["turns"][-1]["prompt"][:900])
        w.concluded(t, FILES, "that turn ends the combining, and all that the other one wrote is in its commit")
    piece("both files written whole", both_written_whole)

    def one_of_two():
        t = w.left_open()
        v = w.rerun(t, "writenow a.txt whole a")
        check(OPEN + "a.txt, c.txt." in v["turns"][-1]["outcome"] and w.open(t) == ["a.txt", "c.txt"] and w.nobody_combined(t),
              "one file written whole is not taken as combined", json.dumps([v["turns"][-1]["outcome"], w.open(t)]))
    piece("one of two files written whole", one_of_two)

    def stopped():
        t = w.left_open()
        head = w.head(t)
        w.rerun(t, WHOLE + "say written\nwaitfor go", lambda v: "written" in says(v))
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, rested)
        check(v["turns"][-1]["state"] == "stopped" and OPEN + "a.txt, c.txt." in v["turns"][-1]["outcome"] and w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head,
              "stopped, it leaves them open too", json.dumps(v["turns"][-1])[:900])
    piece("a turn that was not told, stopped", stopped)

    def killed():
        t = w.left_open()
        head = w.head(t)
        n = len(h.task(t)["turns"])
        w.rerun(t, WHOLE + "say written\nwaitfor go", lambda v: "written" in says(v))
        h.kill(); h.start()
        h.wait(t, lambda v: len(v["turns"]) == n + 2 and says(v).count("written") == 2, 60)
        check(w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head and (w.copy(t) / "a.txt").read_text() == "whole a\n",
              "Workroom is killed after it wrote: what it wrote comes back and is not committed as combined", str([w.open(t), w.head(t)]))
        h.go(t)
        v = h.wait(t, rested)
        check(v["turns"][-1]["state"] == "failed" and OPEN + "a.txt, c.txt." in v["turns"][-1]["outcome"] and w.open(t) == ["a.txt", "c.txt"],
              "nor does the turn end it that goes on with that one", json.dumps(v["turns"][-1])[:900])
        w.update(t)
        w.concluded(t, FILES, "the next turn that is told ends it, with all that was written")
    piece("a turn that was not told, killed", killed)

    def document():
        t = w.left_open(mine={"a.txt": "writenow a.txt task", "offer.docx": put("offer.docx", PRICE)}, theirs={"a.txt": b"project\n", "offer.docx": DATE})
        v = w.rerun(t, put("offer.docx", BOTH) + "\noncombine writenow a.txt both")
        check("offer.docx" in v["turns"][-1]["outcome"] and w.open(t) == ["a.txt", "offer.docx"], "a document it wrote stays open", v["turns"][-1]["outcome"])
        v = w.update(t)
        text = " ".join(notes(v))
        check(v["turns"][-1]["outcome"].startswith("Two versions wait for your choice") and w.open(t) == ["offer.docx"] and "made one file of the two" not in text,
              "a turn that is told and leaves the document alone does not make it one of both: the person is asked", json.dumps([v["turns"][-1]["outcome"], notes(v)[-5:]]))
        offered = [e for e in v["events"] if any("what the agent wrote" in g.get("says", "") for g in e["data"].get("get") or [])]
        check(offered, "and what the agent wrote can be had", str(notes(v)[-5:]))
    piece("a document", document)

    def other_project():
        t, copy = w.in_two_projects()
        v = w.rerun(t, "writenow ../more/login/b.txt whole b")
        check(v["turns"][-1]["state"] == "failed" and OPEN + "../more/login/b.txt." in v["turns"][-1]["outcome"] and w.open(t, copy) == ["b.txt"],
              "in another project of the task the file stays open too", json.dumps(v["turns"][-1])[:900])
        v = w.update(t)
        check(v["turns"][-1]["state"] == "done" and w.open(t, copy) is None and git(copy, "show", "HEAD:b.txt") == "whole b\n",
              "and the turn that is told ends it there, with what was written", json.dumps(v["turns"][-1])[:900])
    piece("a file in another project", other_project)
    h.kill(signal.SIGTERM)


SIDES = ("this task's version", "the project's version", "before both changes")
NAMED = ("this task's version", "a newer version", "before both changes")


def shown(name):
    """Where each version of a file is put for the agent: the task's, the project's and the one before both."""
    stem, end = name.rsplit(".", 1)
    return [f"{AT}/{stem} ({label}).{end}" for label in NAMED]


def reads(*paths):
    return "".join(f"\noncombine cat {path}" for path in paths)


# fits: crates/workroom/src/engine/versions.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/updating.rs
# seconds: 40
def told_to_combine_shown(base, others):
    """Asked about files that an agent which was told nothing wrote whole, the next one is led to each version of them, the
    project's too, and reads it there; beside files that have marks and beside a document. All of it goes with the merge."""
    w = Combining(base, others, "ts")
    h = w.h

    def led_to(v, name, sides=SIDES):
        """Whether the request names each of these versions of the file, and no other."""
        told = v["turns"][-1]["prompt"].split(UNSURE, 1)[-1]
        return all((f"\n- {side}: {path}\n" in told + "\n") == (side in sides) for side, path in zip(SIDES, shown(name)))

    def the_projects_side():
        t = w.left_open(mine={"README.md": "writenow README.md task", "a.txt": "writenow a.txt task"})
        w.rerun(t, "writenow README.md whole\nwritenow a.txt whole a" + reads(*shown("README.md"), *shown("a.txt")[:2]) + "\noncombine writenow README.md task and project\noncombine say read\noncombine waitfor go")
        v = w.update(t, lambda v: "read" in says(v))
        told = v["turns"][-1]["prompt"]
        check(UNSURE + "README.md, a.txt. Each may have been written by an agent that did not know of the project's version, so do not leave one because it looks whole" in told,
              "the request says why a file that looks whole is not to be left", told[:1500])
        check(led_to(v, "README.md") and led_to(v, "a.txt", SIDES[:2]), "and names each version there is, the one before both only where git has it", told[:1500])
        got = [f"cat {path}: {text}" for path, text in zip(shown("README.md") + shown("a.txt")[:2], ["task", "project", "# throwaway", "task", "project"])]
        check([s for s in says(v) if s.startswith("cat ")] == got, "what the agent reads there is the task's text, the project's and the one before both", str(says(v)[-8:]))
        check(w.put_out(t) and not git(w.copy(t), "status", "--porcelain", "-uall").count("version"), "outside the work copy, while the merge is open")
        h.go(t); h.wait(t, idle)
        w.concluded(t, {"README.md": "task and project\n", "a.txt": "whole a\n"}, "the turn ends the combining, with the project's side in it")
        check(not w.put_out(t), "and the versions are gone with it")
    piece("the project's side of a file written whole", the_projects_side)

    def beside_others():
        t = w.left_open(mine={"a.txt": "writenow a.txt task", "c.txt": "writenow c.txt task", "offer.docx": put("offer.docx", PRICE)},
                        theirs={"a.txt": b"project\n", "c.txt": b"project\n", "offer.docx": DATE})
        doc = shown("offer.docx")[:2]
        look = "".join(f"\nonversions digest {path}" for path in doc)
        w.rerun(t, "writenow a.txt whole a" + reads(shown("a.txt")[1]) + "\noncombine writenow c.txt both c" + look)
        for time in ("first", "second"):
            v = w.update(t)
            told, said = v["turns"][-1]["prompt"], says(v)
            if time == "first":
                check("these files have conflicts: c.txt.\n" in told and UNSURE + "a.txt. " in told and led_to(v, "a.txt", SIDES[:2]) and shown("c.txt")[1] not in told
                      and "cannot be marked: offer.docx. Your work copy has this task's version" in told, "a file with marks, one with none and a document are each told in their own way", told[:3000])
                check(f"cat {shown('a.txt')[1]}: project" in said, "the text's version is there beside the document's", str(said[-6:]))
            check([s for s in said if digest(DATE) in s or digest(PRICE) in s][-2:] and sum(digest(DATE) in s for s in said) == ("first", "second").index(time) + 1,
                  f"asked the {time} time, the agent reads the document's versions there", str(said[-6:]))
        check(w.open(t) == ["a.txt", "offer.docx"] and w.put_out(t), "what the agent did not touch waits, and its versions with it", str(w.open(t)))
        h.ok("POST", f"/api/tasks/{t}/versions", {"choices": {"offer.docx": "agent"}})
        h.wait(t, idle)
        check(w.open(t) is None and not w.put_out(t), "and they are gone when the person has chosen", str(w.open(t)))
    piece("beside a file with marks and a document", beside_others)

    def asked_again():
        t = w.left_open(mine={"a.txt": "writenow a.txt task"})
        for time in ("first", "second"):
            w.rerun(t, f"writenow a.txt {time}" + reads(shown("a.txt")[1]) + "\noncombine say read\noncombine waitfor go")
            n = len([s for s in says(h.task(t)) if s == "read"])
            v = w.update(t, lambda v: says(v).count("read") > n)
            check(sum(s == f"cat {shown('a.txt')[1]}: project" for s in says(v)) == n + 1, f"asked the {time} time, it reads the project's text", str(says(v)[-4:]))
            h.ok("POST", f"/api/tasks/{t}/stop"); h.wait(t, rested)
        h.ok("POST", f"/api/tasks/{t}/discard")
        until(lambda: not w.put_out(t), "the versions to go with the item")
        check(not w.put_out(t), "and nothing stays when the item is closed")
    piece("asked again after a stop", asked_again)

    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/attached.rs crates/workroom/src/engine/writer.rs crates/workroom/src/engine/composer/mod.rs
# seconds: 50
def told_to_combine_ends(base, others):
    """A turn that was told ends the combining, however it came to begin or began again; one that was stopped does not. And
    the two ways to end it by hand work as before."""
    w = Combining(base, others, "te")
    h = w.h
    both = {"a.txt": "both a\n", "c.txt": "both c\n"}
    combines = "\noncombine writenow a.txt both a\noncombine writenow c.txt both c"
    held = combines + "\noncombine say combined\noncombine waitfor go"
    kinds = {"on a workflow": True, "on the built-in workflow": False}

    for kind, workflow in kinds.items():
        def restart():
            t = w.behind(more=held, workflow=workflow)
            head = w.head(t)
            n = len(h.task(t)["turns"])
            w.update(t, lambda v: "combined" in says(v))
            h.kill(); h.start()
            h.wait(t, lambda v: len(v["turns"]) == n + 2 and says(v).count("combined") == 2, 60)
            check(w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head, f"{kind}: a cut turn's end does not conclude it", str(w.open(t)))
            h.go(t); h.wait(t, idle)
            w.concluded(t, both, f"{kind}: the turn that a restart cut ends it when it has started again")
            check(len(h.task(t)["turns"]) == n + 2, f"{kind}: with no turn more")
        piece(f"{kind}: a restart", restart)

        def limit():
            t = w.behind(more="\noncombine limit 30" + combines, workflow=workflow)
            n = len(h.task(t)["turns"])
            w.update(t)
            h.wait(t, lambda v: v["task"].get("resumes_at"))
            w.later(3600)
            h.wait(t, lambda v: len(v["turns"]) == n + 2 and idle(v), 60)
            w.concluded(t, both, f"{kind}: so does one that its account's limit cut")
        piece(f"{kind}: a limit", limit)

    def with_the_step():
        w.later(-w.ahead); t = w.behind(more=combines)  # the clock ahead by hours, the step would begin a new conversation
        w.does("told\nsay the step")
        w.cfg.write_text(w.cfg.read_text() + '[machine]\nturns = "1"\n')
        first = w.new("say begun\nwaitfor go", "Has the place")
        w.ran(first, "begun")
        n = len(h.task(t)["turns"])
        h.move(t, "write")
        until(lambda: w.line(t), "the step's turn to wait for room")
        h.ok("POST", f"/api/tasks/{t}/update")
        h.go(first)
        v = h.wait(t, lambda v: len(v["turns"]) > n and rested(v))
        check(len(v["turns"]) == n + 1 and v["turns"][-1]["prompt"].startswith("told\nsay the step") and any("these files have conflicts: a.txt, c.txt." in s for s in says(v)),
              "the step's turn does what was asked on its way", json.dumps([v["turns"][-1]["prompt"], says(v)[-6:]])[:900])
        w.concluded(t, both, "a step's turn that takes the request's place ends it")
        w.cfg.write_text(w.cfg.read_text().replace('turns = "1"', 'turns = "4"'))
    piece("a step's turn in the place of the request", with_the_step)

    def stopped():
        t = w.behind(more=held)
        head = w.head(t)
        w.update(t, lambda v: "combined" in says(v))
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, idle)
        check(OPEN + "a.txt, c.txt." in v["turns"][-1]["outcome"] and w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head,
              "a turn that was told and was stopped leaves the files open", json.dumps(v["turns"][-1])[:600])
        v = w.update(t, working)
        check(UNSURE + "a.txt, c.txt." in v["turns"][-1]["prompt"], "and the next Update asks about them", v["turns"][-1]["prompt"][:900])
        h.go(t); h.wait(t, idle)
        w.concluded(t, both, "which ends it")
    piece("a turn that was told, stopped", stopped)

    def by_hand():
        t = w.left_open()
        h.prompt(t, "writenow a.txt both a\nwritenow c.txt both c")
        h.wait(t, lambda v: v["turns"][-1]["by"] == "person" and rested(v))
        w.concluded(t, both, "a person's message ends it")
        t = w.left_open()
        h.move(t, "talks")
        w.does("say heard")
        n = len(h.task(t)["turns"])
        h.prompt(t, "writenow a.txt both a\nwritenow c.txt both c")
        v = h.wait(t, lambda v: len(v["turns"]) > n and rested(v))
        check(v["turns"][-1]["by"].startswith("workflow:"), "in a step with a list for messages, the list starts the agent", v["turns"][-1]["by"])
        w.concluded(t, both, "and that turn ends it too")
        t = w.left_open()
        copy = w.copy(t)
        for name, text in both.items():
            (copy / name).write_text(text)
        git(copy, "add", "-A"); git(copy, "commit", "-q", "-m", "by hand")
        v = w.rerun(t, "writenow own.txt more")
        check(v["turns"][-1]["state"] == "done" and w.open(t) is None and git(copy, "show", "HEAD~1:a.txt") == "both a\n" and git(copy, "show", "HEAD:own.txt") == "more\n",
              "a person's own commit in the copy ends it, and the step's turns go on", json.dumps(v["turns"][-1])[:600])
    piece("ending it by hand", by_hand)
    h.kill(signal.SIGTERM)
