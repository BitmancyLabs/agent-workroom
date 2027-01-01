"""The flow check's `finish_online` part, in a Workroom of its own: `flow.py WORKROOM --only finish_online` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, shlex, subprocess
from flowlib import check, git, idle, new_repo, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM

# The stand-in for gh and GitHub that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_pulls.py")


# fits: crates/workroom/src/engine/finish_pull.rs crates/workroom/src/engine/pull_rules.rs crates/workroom/src/engine/pull_follow.rs crates/workroom/src/task_cli/*
# seconds: 25
def finish_online(base, others):
    """A project whose finished work goes online as a pull request. From the command line a Finish first says what would
    be sent and where, and sends nothing. Sent, the project here stays as it is, the next task is not held up by it, and
    a restart changes nothing. Merged there by somebody, while Workroom was not running even, the work comes into the
    project, the command after Finish runs, and `task wait` ends."""
    there = base / "fo-github"; (there / "bin").mkdir(parents=True)
    gh = there / "bin" / "gh"
    gh.write_text(f"#!/bin/sh\nexec python3 '{STAND_IN}' '{there}' gh \"$@\"\n"); gh.chmod(0o755)
    act = lambda *args: subprocess.run(["python3", str(STAND_IN), str(there), *map(str, args)], check=True)
    pulls = lambda: json.loads((there / "pulls.json").read_text()) if (there / "pulls.json").exists() else []
    repo, url = new_repo(base / "repo-fo"), "https://github.com/acme/widget.git"
    git(base, "init", "-q", "--bare", "-b", "main", str(there / "online.git"))
    git(repo, "config", "user.name", "Pat"); git(repo, "config", "user.email", "pat@example.invalid")
    git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{there / 'online.git'}.insteadOf", url)
    git(repo, "push", "-q", "-u", "origin", "main")
    h = Workroom(base / "h-fo", {"PATH": f"{there / 'bin'}:{os.environ['PATH']}", "WORKROOM_MACHINE_COMMANDS": "1",
                                 "WORKROOM_TEST_PULL_LOOK_MS": "200"}).start(); others.append(h)
    env = {**h.env, "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}

    def run(*args):
        port = h.url.rsplit(":", 1)[1]
        p = subprocess.run([WORKROOM, "task", *map(str, args), "--port", port], env=env, cwd=base, text=True,
                           stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
        return p.returncode, p.stdout + p.stderr

    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    sees = h.ok("GET", f"/api/projects/{project}/finish-by")
    check(sees == {"online": False, "rules": False, "hold": "", "can": "github", "repo": "acme/widget", "base": "main"}, "a project with a copy on GitHub can, and does not", str(sees))
    h.ok("POST", f"/api/projects/{project}/finish-by", {"online": True})
    h.ok("POST", f"/api/projects/{project}/after-finish", {"command": f"cat letter.txt >> '{base}/fo-after'"})

    standing = lambda t: h.ok("GET", f"/api/tasks/{t}/status")["standing"]

    def works(title, file, first=""):
        t = h.new_task(project, f"{first}writenow {file} {title.lower()}", title=title, mode="accept-edits", start=True)
        h.wait(t, lambda v: idle(v) and v["turns"])
        # What follows its turn may go on for a moment: until that is over the command line says that it is not ready.
        until(lambda: standing(t) == "ready", f"{title} to be ready to finish")
        return t

    letter, bill = works("Letter", "letter.txt"), works("Bill", "bill.txt")
    before = git(repo, "rev-parse", "main")

    # Its agent drafts what the pull request says; that alone sends nothing.
    def drafts(t, title, text):
        turns = len(h.ok("GET", f"/api/tasks/{t}")["turns"])
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "wr pull_request_text " + json.dumps({"title": title, "text": text})})
        h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns)
        until(lambda: standing(t) == "ready", "the task to be ready again")  # as in `works`

    drafts(letter, "docs: a letter", "First words")
    code, said = run("finish", letter)
    first = h.ok("GET", f"/api/tasks/{letter}/diff")["online"]["says"]["draft"]
    drafts(letter, "docs: write the letter", "## Why\nAsked by @claude.")
    code, said = run("finish", letter)
    diff = h.ok("GET", f"/api/tasks/{letter}/diff"); head = diff["head"]
    check("Its agent drafted these words:\n  | docs: write the letter\n  |\n  | ## Why\n  | Asked by `@claude`.\n" in said, "the command line shows what its agent had the pull request say, with no name that would be told", said)
    command = f"workroom task finish {letter} --head {head} --online acme/widget --draft {diff['online']['says']['draft']}"
    check(code == 3 and "Nothing is sent yet" in said and command in said and pulls() == [], "on the command line a Finish says first what it would send, and where", f"{code} {said}")
    status, said = h.finish(letter)
    check(status == 409 and "goes online now" in said["error"] and pulls() == [], "a request that does not name where it goes is refused", str(said))
    code, said = run("finish", letter, "--head", head, "--online", "somebody/else")
    check(code == 1 and pulls() == [], "and so is one that names another place", f"{code} {said}")
    code, said = run("finish", letter, "--head", head, "--online", "acme/widget", "--draft", first)
    check(code == 1 and "changed since you looked" in said and pulls() == [], "and one that names words which are not the newest", f"{code} {said}")
    code, said = run("finish", letter, "--head", head, "--draft", first)
    check(code == 2 and pulls() == [], "words for a pull request need the place it is opened at", f"{code} {said}")
    code, said = run(*command.split()[2:])
    until(lambda: standing(letter) == "online", "the letter to be online")
    check(code == 0 and [(p["title"], p["body"]) for p in pulls()] == [("docs: write the letter", "## Why\nAsked by `@claude`.")] and git(repo, "rev-parse", "main") == before
          and not (repo / "letter.txt").exists(), "sent, it is one pull request, and the project here is as it was", f"{code} {said}")
    code, said = run("wait", letter, "--timeout", "1")
    check(code == 4 and "Waits online" in said and pulls()[0]["url"] in said, "its status says that it waits online, and where", f"{code} {said}")

    # It holds nobody up: the next one is sent beside it, and goes in first.
    status, said = h.finish(bill, online="acme/widget")
    until(lambda: standing(bill) == "online", "the bill to be online beside it")
    act("merge", pulls()[1]["number"], "squash", "ann")
    h.wait(bill, lambda v: v["task"]["state"] == "merged")
    check((repo / "bill.txt").exists() and not (repo / "letter.txt").exists() and standing(letter) == "online", "the one that is merged first is in first, and the other waits on")

    # Merged while Workroom is away: stopped once the bill's command after Finish has ended, or how it ended is not known.
    until(lambda: list((base / "h-fo").glob(f"**/after-finish/t{bill}-*/result")), "the command after Finish of the bill to end")
    h.kill()
    act("merge", pulls()[0]["number"], "merge", "ann")
    h.start()
    # The command after Finish did not end well for the bill: what is merged since waits for the person to say what now.
    until(lambda: standing(letter) == "online_back", "the letter to wait for the person")
    held = h.task(letter)["task"]["finish_line"]
    check("merged online" in held["words"].lower() and "did not go well for" in held["why"] and held["waits_for"] == "ended" and held["still"]
          and letter in h.ok("GET", "/api/state")["needs_you"]["tasks"] and not (repo / "letter.txt").exists(),
          "merged while Workroom was not running, it waits for a command after Finish that did not end well, and says so", json.dumps(held))
    h.ok("POST", f"/api/tasks/{letter}/finish-line/go-on", {"run": held["waits_run"]})
    code, said = run("wait", letter, "--timeout", "60")
    until(lambda: h.entries("task.after_finish", task=letter), "the command after Finish to end")
    check(code == 0 and (repo / "letter.txt").exists() and (base / "fo-after").read_text().strip().endswith("letter"),
          "let go on, it is in the project, and the command after Finish has run on it", f"{code} {said}")
    tips = [git(repo, "rev-parse", ref) for ref in ("main", "origin/main")]
    check(tips[0] == tips[1], "the project here is the version online, with nothing of its own", str(tips))
    sent = [e["actor"] for e in h.entries("task.pull_request")]
    check(sent == ["person", "person"] and len(h.entries("task.merge", task=letter)) == 1, "the record has who sent each, and one entry of each going in", str(sent))

    # GitHub merges it once its rules are met: said before it is sent, and told to GitHub though Workroom was stopped.
    # From here on the sign-in of gh may only look there, and the one git has for the repository may do the rest.
    (there / "key").write_text("what-git-signs-in-with")
    git(repo, "config", "credential.helper", "!f() { echo username=pat; echo password=what-git-signs-in-with; }; f")
    sees = h.ok("POST", f"/api/projects/{project}/finish-by", {"online": True, "rules": True})
    check(sees["finish_key"] == "git" and sees["finish_merge"] == "rules", "where the sign-in of gh may not, git's for that repository is used, and the setting says so", str(sees))
    note = works("Note", "note.txt")
    code, said = run("finish", note)
    diff = h.ok("GET", f"/api/tasks/{note}/diff"); head = diff["head"]
    check(f"item T{note}: a program sent this change for" in said and "a person read" not in said and "a person read this change" in diff["online"]["says"]["text"],
          "words that nobody wrote say that a program sends them, and to the page that a person does", f"{said} {diff['online']}")
    command = f"workroom task finish {note} --head {head} --online acme/widget:rules"
    check(code == 3 and "GitHub merges it there by itself once" in said and command + " --draft " in said, "on the command line a Finish says that GitHub merges it by itself", f"{code} {said}")
    status, said = h.finish(note, online="acme/widget")
    check(status == 409 and "GitHub merges once its rules are met" in said["error"], "a request that says somebody merges it is refused", str(said))
    (there / "state").write_text("BLOCKED")
    (there / "down").write_text("no route to host\tpr merge")
    # The draft is saved with the command alone, one line of it changed, and given back on the commit that `show` said.
    drafts(note, "docs: Pat's note", "## Why\nFirst line\n\nLast line")
    sent, words = len(pulls()), base / "fo-words.md"
    shown = run("show", note)[1].split("  Commit:  ")[1].splitlines()[0]
    code, said = run("finish", note, *shown.split(), "--save-draft", words)
    check(code == 3 and shown == f"--head {head}" and words.read_text() == "## Why\nFirst line\n\nLast line\n" and len(pulls()) == sent, "the draft is saved as it is on the commit `show` names, and nothing is sent", f"{shown} {code} {said}")
    words.write_text(words.read_text().replace("First line", "Of my own"))
    again = run("finish", note, "--save-draft", words)
    check(again[0] == 1 and "Of my own" in words.read_text(), "a file that is there keeps its words", str(again))
    code, said = run(*shlex.split(said.splitlines()[-1])[2:])
    until(lambda: standing(note) == "online", "the note to be online")
    check((pulls()[-1]["title"], pulls()[-1]["body"]) == ("docs: Pat's note", "## Why\nOf my own\n\nLast line"), "given back by the command it printed, the pull request has the title and the changed text", f"{code} {said}")
    h.kill(); (there / "down").unlink(); h.start()
    until(lambda: pulls()[-1].get("auto"), "GitHub to be told after the start")
    asked = [json.loads(line) for line in (there / "log").read_text().splitlines()]
    check(pulls()[-1]["auto"] == "squash" and not (repo / "note.txt").exists() and not any("--admin" in a for a in asked), "stopped before GitHub was told, it is told after the start, and never past a rule")
    act("met", pulls()[-1]["number"])
    code, said = run("wait", note, "--timeout", "60")
    check(code == 0 and (repo / "note.txt").exists(), "its rules met, GitHub merges it, and the task is finished", f"{code} {said}")

    # Files a person merges all the same: an agent is told of them at its start, and again once the list changed; a task
    # that is ready says that it waits for a person for one of them, and one that changed none says nothing of it.
    told = lambda t: "\n".join(says(h.task(t)))
    hold = lambda *lines: h.ok("POST", f"/api/projects/{project}/finish-by", {"online": True, "rules": True, "hold": "\n".join(lines)})
    asked = works("Early", "early.txt", "argv\n")
    check("merged by a person" not in told(asked), "with no such file named, an agent hears nothing of it")
    hold("prices.csv", "contracts/")
    price, plain = works("Price", "prices.csv", "argv\n"), works("Plain", "other.txt")
    check("prices.csv" in told(price).split("merged by a person")[1] and "contracts/" in told(price), "an agent is told which files a person merges", told(price)[-900:])
    words = "a person merges it online, because it changes prices.csv"
    (shown, waited), other = (run("show", price), run("wait", price)), run("show", plain)
    check(shown[0] == waited[0] == 0 and words in shown[1] and words in waited[1] and "ready for you to finish" in shown[1], "`task show` and `task wait` say that a person merges it, and for which file", str((shown, waited)))
    check("ready for you to finish" in other[1] and "person merges" not in other[1], "one that changed no such file says nothing of it", other[1])
    # Sent, it says so too: while its checks run there nothing is to be done, and once they passed it is the person's.
    head = h.ok("GET", f"/api/tasks/{price}/diff")["head"]
    code, said = run("finish", price, "--head", head, "--online", "acme/widget")
    held = words.replace("a person", "A person", 1)
    check(code == 0 and held in said and "It goes in by itself" not in said, "what Finish answers says who merges it online", f"{code} {said}")
    until(lambda: standing(price) == "online", "the price to be online")
    number = pulls()[-1]["number"]; act("say", number, "checks", "PENDING")
    code, said = run("wait", price, "--timeout", "1")
    check(code == 4 and "Waits online" in said and held in said and pulls()[-1]["url"] in said, "while its checks run online, a wait goes on and says who merges it", f"{code} {said}")
    act("say", number, "checks", "SUCCESS")
    (code, said), shown = run("wait", price, "--timeout", "60"), run("show", price)[1]
    mine = "Waits for a person to merge it online, because it changes prices.csv."
    check(code == 3 and mine in said and mine in shown and pulls()[-1]["url"] in said, "once they passed it waits for the person, and a wait ends with 3", f"{code} {said} {shown}")
    code, said = run("finish", price, "--anyway")
    check(code == 1 and "a person merges it there" in said and pulls()[-1]["url"] in said and "--anyway" not in said, "a Finish leaves it to that person, and says where", f"{code} {said}")
    noted = [e["data"].get("text", "") for e in h.task(price)["events"] if e["kind"] == "note"]
    needs = h.ok("GET", "/api/state")["needs_you"]
    check(price in needs["tasks"] and any(held in n for n in noted), "it is among what needs the person, and the conversation says who merges it", f"{needs} {noted}")
    # The last step of a workflow waits for the person: Finish is theirs to press there too.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("read", "work",
        step_yaml("work", "Work", "active"),
        step_yaml("approve", "Approve", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}),
        step_yaml("end", "End", "done"))})
    step = h.new_task(project, "writenow prices.csv 14", title="In a step", mode="accept-edits", workflow="read", start=True)
    h.wait(step, lambda v: idle(v) and v["turns"]); h.move(step, "approve")
    until(lambda: standing(step) == "decide", "the step that waits for the person")
    shown, waited = run("show", step), run("wait", step)
    check(waited[0] == 3 and words in shown[1] and words in waited[1], "one that waits for the person in its workflow says it too", str((shown, waited)))
    hold("budget.csv")
    h.prompt(price, "argv"); h.wait(price, lambda v: idle(v) and len(v["turns"]) == 2)
    check("budget.csv" in told(price).rsplit("merged by a person", 1)[1], "in a conversation that goes on, its agent is told the list as it is now", told(price)[-900:])
