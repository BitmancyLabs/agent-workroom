"""The flow check's parts of a check that fails online, each in a Workroom of its own: `finish_online_failed` (a workflow says
where it goes), `finish_online_failed_line` (it fails in GitHub's line for merging), `finish_online_failed_agent` (no such
workflow), `finish_online_failed_twice` (what failed runs once more there first) and `finish_online_failed_nothing` (the
agent finds nothing to mend). `flow.py WORKROOM --only
finish_online_failed` runs one alone. What the parts share is in flowlib.py."""
import contextlib, json, os, pathlib, sqlite3, subprocess
from flow_finish_check_follows import owed, wait
from flowlib import WORKROOM, check, git, idle, new_repo, rested, step_yaml, until, workflow_yaml, Workroom

# The stand-in for gh and GitHub that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_pulls.py")
# What a failed job wrote there. The stand-in agent does what its line says.
LOG = "##[group]Look at the links\nwritenow {} right\n##[error]Process completed with exit code 1."


class Online:
    """A Workroom whose finished work goes online as a pull request, to a stand-in for GitHub that this walk tells what the
    checks there say. With `workflow`, one whose last step says where a failed check leads."""

    def __init__(self, base, others, name, workflow=False):
        self.there = there = base / f"{name}-github"; (there / "bin").mkdir(parents=True)
        gh = there / "bin" / "gh"
        gh.write_text(f"#!/bin/sh\nexec python3 '{STAND_IN}' '{there}' gh \"$@\"\n"); gh.chmod(0o755)
        self.repo, url = new_repo(base / f"repo-{name}"), "https://github.com/acme/widget.git"
        repo = self.repo
        git(base, "init", "-q", "--bare", "-b", "main", str(there / "online.git"))
        git(repo, "config", "user.name", "Pat"); git(repo, "config", "user.email", "pat@example.invalid")
        git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{there / 'online.git'}.insteadOf", url)
        git(repo, "push", "-q", "-u", "origin", "main")
        cfg = base / f"{name}-settings" / "config.toml"
        (cfg.parent / "prompts").mkdir(parents=True)
        (cfg.parent / "prompts" / "build.md").write_text("md I built it.\noutcome done\n")
        (cfg.parent / "prompts" / "read.md").write_text("md I read it.\noutcome approve\n")
        self.h = h = Workroom(base / f"h-{name}", {"PATH": f"{there / 'bin'}:{os.environ['PATH']}", "WORKROOM_CONFIG": str(cfg),
                                     "WORKROOM_TEST_PULL_LOOK_MS": "200"}).start(); others.append(h)
        self.p = p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo all is well", "quick": "echo looked", "when": "finish"})
        h.ok("POST", f"/api/projects/{p}/finish-by", {"online": True})
        if workflow:
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("follows", "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("build", "Building", "active", prompt="prompts/build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "read"}),
                step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "finished"}),
                step_yaml("finished", "Finished", "done", outcomes={"failed": "build"}))})

    def act(self, *args):
        subprocess.run(["python3", str(STAND_IN), str(self.there), *map(str, args)], check=True)

    def pulls(self):
        return json.loads((self.there / "pulls.json").read_text())

    def standing(self, t):
        return self.h.ok("GET", f"/api/tasks/{t}/status")["standing"]

    def made(self, line, title):
        """A task of its own agent's, with no workflow of the person's, whose work is ready."""
        t = self.h.new_task(self.p, line, title=title, mode="accept-edits", start=True)
        self.h.wait(t, lambda v: idle(v) and v["turns"])
        until(lambda: self.standing(t) == "ready", f"{title} to be ready")
        return t

    def online(self, t, goes="acme/widget"):
        """The person's Finish, and its work is online: the commit there."""
        status, said = self.h.finish(t, online=goes)
        until(lambda: self.standing(t) == "online", f"task {t} to be online: {status} {said}")
        return git(self.there / "online.git", "rev-parse", self.pulls()[0]["branch"]).strip()

    def fails(self, log):
        self.act("ran", 7, json.dumps([["Spelling", "success", ""], ["Links", "failure", log]]))
        self.act("say", 7, "checks", "FAILURE")

    def out(self, how="out"):
        """GitHub throws it out of its line, or it is turned `off` there, more than a minute after GitHub was told to merge it."""
        with contextlib.closing(sqlite3.connect(self.h.home / "workroom.db", timeout=20, isolation_level=None)) as db:
            # The stand-in writes the request down before it answers, and Workroom writes when it told GitHub after the answer.
            until(lambda: db.execute("SELECT armed != '' AND armed = sent FROM pull_requests").fetchall() == [(1,)], "Workroom to have GitHub's answer")
            self.act(how, 7, "failed_checks")
            db.execute("UPDATE pull_requests SET rules_at = rules_at - 60, since = since - 60")

    def merged(self, t):
        self.act("say", 7, "checks", "SUCCESS"); self.act("merge", 7, "squash", "ann")
        self.h.wait(t, lambda v: v["task"]["state"] == "merged")


def notes(v):
    return [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]


def told(v):
    """What its agent was told of a check that failed online."""
    return [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and "A check failed online" in e["data"]["text"]]


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/pull_follow.rs crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 30
def finish_online_failed(base, others):
    """On a workflow whose last step says where `failed` leads, an item whose check failed online goes there with the failed
    job's lines, what its agent mends is read again, and the next Finish adds to the same pull request."""
    w = Online(base, others, "of", workflow=True); h, p = w.h, w.p
    way = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]
    t = h.new_task(p, "writenow page.txt wrong", title="Page", workflow="follows", mode="accept-edits")
    h.move(t, "build")
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    first = w.online(t)
    check(h.task(t)["task"]["step"] == "finished", "work that waits online is still in its step")
    begun = wait(h, t)
    w.fails(LOG.format("page.txt"))
    until(lambda: len(way(t)) >= 6, "the item to go where failed leads, and through its steps")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    check(way(t)[3:] == ["build", "read", "finished"] and len(told(v)) == 1, "it goes where `failed` leads, once, and what is mended is read again", json.dumps([way(t), told(v)])[:1500])
    words = told(v)[0]
    check("writenow page.txt right" in words and "`echo all is well` passed on this same work" in words and "Links" not in words,
          "its agent gets the failed job's lines, and that the check at Finish passed, and no name from there", words)
    said = notes(v)
    check("A check failed online: Links." in said and "Moved from Finished to Building by the workflow (failed), because a check failed online." in said,
          "its conversation says which check failed, and where the item went", json.dumps(said))
    check(not h.ok("GET", f"/api/tasks/{t}")["task"]["finish_line"]["still"], "it stands as work with something newer than what is online")
    waits, url = [begun(), wait(h, t)()], w.pulls()[0]["url"]
    check(all(owed(said, t, "a check failed online") and url in said[1] and "Links" not in said[1] for said in waits),
          "a wait begun before the failure and one after the mend say that the Finish did not go in, and where, and no name from there", str(waits))
    w.act("say", 7, "checks", "PENDING")
    second = w.online(t)
    begun = wait(h, t)
    check(second != first and len(w.pulls()) == 1 and git(w.there / "online.git", "show", f"{second}:page.txt").strip() == "right", "the next Finish adds what was mended to the same pull request")
    w.merged(t)
    check((w.repo / "page.txt").read_text().strip() == "right" and begun()[0] == 0, "and merged there, it is in the project, and a wait ends well")


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/pull_rules.rs crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 30
def finish_online_failed_line(base, others):
    """Thrown out of GitHub's line for merging a second time, an item goes where `failed` leads with the lines of that run,
    and what its agent mends goes in with the next Finish."""
    w = Online(base, others, "ofl", workflow=True); h = w.h
    (w.there / "state").write_text("BLOCKED")
    h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True, "rules": True})
    t = h.new_task(w.p, "writenow page.txt wrong", title="Page", workflow="follows", mode="accept-edits")
    h.move(t, "build")
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    told_to = lambda: (w.there / "log").read_text().count('"--auto"')
    first = w.online(t, "acme/widget:rules")
    until(lambda: told_to() == 1, "GitHub to be told to merge it")
    jobs = json.dumps([["Links", "failure", LOG.format("page.txt")]])
    w.act("line", 7, "main", jobs); w.out()
    until(lambda: told_to() == 2, "it to join the line once more")
    check(not told(h.task(t)), "the first time its agent gets nothing")
    begun = wait(h, t)
    w.act("line", 7, "main", jobs); w.out()
    until(lambda: told(h.task(t)), "its agent to get what failed in the line")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "finished")
    words = told(v)[0]
    check(len(told(v)) == 1 and "writenow page.txt right" in words and "GitHub's line for merging" in words and "An Update brings that version" in words and "Links" not in words,
          "its agent gets the lines of that run once, where they come from, and no name from there", words)
    said = begun()
    check(owed(said, t, "a check failed online"), "a wait begun before says that the Finish did not go in", str(said))
    second = w.online(t, "acme/widget:rules")
    until(lambda: w.pulls()[0]["auto"], "GitHub to be told to merge what was mended")
    begun = wait(h, t)
    w.act("met", 7)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(first != second and (w.repo / "page.txt").read_text().strip() == "right" and begun()[0] == 0, "and what it mended goes in")


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/pull_follow.rs crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 30
def finish_online_failed_agent(base, others):
    """On no such workflow the agent of the task gets what failed online, in place."""
    w = Online(base, others, "ofa"); h = w.h
    t = w.made("writenow list.txt wrong", "List")
    w.online(t); w.fails(LOG.format("list.txt"))
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    check(len(told(v)) == 1 and "this is time 1" in told(v)[0] and any("sent what failed online to the agent to fix (1 of 2 in a row" in s for s in notes(v)),
          "with no such workflow the task's own agent gets it, within the project's rounds", json.dumps(notes(v)))
    said = wait(h, t)()
    check(owed(said, t, "a check failed online"), "and a wait says that its Finish did not go in", str(said))
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say more"})
    h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
    check(wait(h, t)()[0] == 0, "the person's own message ends that")
    w.act("say", 7, "checks", "PENDING")
    w.online(t)
    w.merged(t)
    check((w.repo / "list.txt").read_text().strip() == "right" and len(w.pulls()) == 1, "what it mended went into the same pull request, and into the project")


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/check_ci.rs crates/workroom/src/engine/pull_follow.rs
# seconds: 30
def finish_online_failed_twice(base, others):
    """In a project that has what failed run once more: one that fails both times goes to the agent with the lines of the
    second time, and one that passes then goes in. A wait begun before the failure waits through both times."""
    w = Online(base, others, "oft"); h = w.h
    # On only while the work is online: Finish has its own check run here.
    once_more = lambda on: h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": "echo all is well", "quick": "echo looked", "when": "finish", "in_ci": on, "ci_again": on})
    asks = lambda: (w.there / "log").read_text().count("rerun-failed-jobs")
    chance = "the machine there had no answer\n##[error]Process completed with exit code 1."

    def second(end, log, says):
        # The whole first, as a look may come between the two.
        w.act("say", 7, "checks", says); w.act("again", 7, json.dumps([["Spelling", "success", ""], ["Links", end, log]]))

    t = w.made("writenow page.txt wrong", "Page")
    w.online(t); once_more(True)
    begun = wait(h, t)
    w.fails(chance)
    until(lambda: asks() == 1, "GitHub to be asked to run it once more")
    second("", "", "PENDING")
    until(lambda: "runs once more there" in json.dumps(h.task(t)["task"]["finish_line"]), "the task to say so")
    shown = subprocess.run([WORKROOM, "task", "show", str(t), "--port", h.url.rsplit(":", 1)[1]], env=h.env, capture_output=True, text=True).stdout
    check("runs once more there" in shown and w.standing(t) == "online" and not told(h.task(t)), "while it runs once more the task says so, waits online, and its agent has nothing", shown)
    second("failure", LOG.format("page.txt"), "FAILURE")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    check(len(told(v)) == 1 and "writenow page.txt right" in told(v)[0] and "had no answer" not in told(v)[0], "failed again, its agent gets the lines of the second time", json.dumps(told(v)))
    said = begun()
    check(owed(said, t, "a check failed online"), "and only then the wait ends", str(said))
    once_more(False); w.act("say", 7, "checks", "PENDING")
    w.online(t); once_more(True)
    begun = wait(h, t)
    w.fails(chance)
    until(lambda: asks() == 2, "GitHub to be asked once for the new commit")
    second("success", "", "SUCCESS")
    until(lambda: any("passed only the second time" in s for s in notes(h.task(t))), "the conversation to say so")
    w.merged(t)
    v = h.task(t)
    check(begun()[0] == 0 and len(told(v)) == 1 and asks() == 2 and len([s for s in notes(v) if "passed only the second time" in s]) == 1,
          "one that passes the second time goes in, which is said once, and the wait ends well", json.dumps(notes(v)))


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/pull_follow.rs crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/check_fix.rs
# seconds: 40
def finish_online_failed_nothing(base, others):
    """Where its agent finds nothing of its own to mend the person has it, and no restart sends it again."""
    w = Online(base, others, "ofn"); h = w.h
    t = w.made("writenow note.txt fine", "Note")
    w.online(t); w.fails("the link checker is out of order\n##[error]Process completed with exit code 1.")
    h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    until(lambda: w.standing(t) == "online_back", "the note to be the person's")
    place = h.task(t)["task"]["finish_line"]
    check(t in h.ok("GET", "/api/state")["needs_you"]["tasks"] and "What failed there: Links. Its conversation says who got that" in place["why"], "where its agent changes nothing, the person has it, and reads which check failed", json.dumps(place))
    h.kill(); h.start()
    looks = lambda: (w.there / "log").read_text().count("pullRequest(number: 7)")
    before = looks()
    until(lambda: looks() > before + 3, "GitHub to be asked again after the start")
    check(len(told(h.task(t))) == 1 and w.standing(t) == "online_back", "after a restart it is not sent again")
