"""The flow check's `check_ci_stretches` part, in Workrooms of its own: `flow.py WORKROOM --only check_ci_stretches` runs
it alone. What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, subprocess
from flowlib import check, git, idle, new_repo, until, WORKROOM, Workroom

# The stand-in for gh that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_again.py")
GETS = "getting the newest of the project's copy online"
ASKS = "asking the project's copy online what is there"
CLEARS = "taking away what an earlier check left online"
SENDS = "sending the work online (your push hooks run first)"
WAITS = "the work is sent; waiting for a run to begin"
RUNS_AGAIN = "Workroom was restarted before the check had ended: it runs again."


# fits: crates/workroom/src/engine/check_ci.rs crates/workroom/src/engine/check.rs crates/workroom/src/task_cli/said.rs
# seconds: 55
def check_ci_stretches(base, others):
    """Until the run of a check in the project's CI is found, its task says which stretch the check is in and since when,
    once that has lasted: a held look at the remote, a held push and a run that does not begin each show their own
    sentence, and none is left once the run is found. The check's notes keep how long each took. A quick stretch is not
    shown. A refused push keeps its words, and a restart in a stretch leaves in the notes which one it cut. A look, or the
    taking away of an old branch, that runs out of its time is passed by and noted; a push that does is named in the
    failure."""
    def room(name, env):
        remote = base / f"remote-{name}.git"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
        repo = new_repo(base / f"repo-{name}")
        git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
        url = "https://github.com/acme/widget.git"
        git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{remote}.insteadOf", url)
        git(repo, "push", "-q", "origin", "main"); git(repo, "branch", "--set-upstream-to=origin/main", "main")
        fake = base / f"fake-{name}-bin"; fake.mkdir()
        calls, state = base / f"fake-{name}-calls", base / f"fake-{name}-state"; state.mkdir()
        shutil.copy(STAND_IN, fake / "gh"); (fake / "gh").chmod(0o755)
        # git waits in the look at the remote while `hold-look` is there, and the person's push hook while `hold-push`
        # is (`hold-clear`: only where it takes a branch away); the first two say so with a file `in-...`. While
        # `hold-fetch` is there, git waits in a fetch, of a project that then knows nothing of the remote's base.
        (fake / "git").write_text(f"""#!/bin/sh
if [ "$1" = ls-remote ] && [ -e '{state}/hold-look' ]; then : > '{state}/in-look'; while [ -e '{state}/hold-look' ]; do sleep 0.05; done; fi
if [ "$1" = fetch ] && [ -e '{state}/hold-fetch' ]; then '{shutil.which("git")}' update-ref -d refs/remotes/origin/main; while [ -e '{state}/hold-fetch' ]; do sleep 0.05; done; fi
exec '{shutil.which("git")}' "$@"
"""); (fake / "git").chmod(0o755)
        hook = repo / ".git" / "hooks" / "pre-push"
        hook.write_text(f"""#!/bin/sh
if [ -e '{state}/hold-push' ]; then : > '{state}/in-push'; while [ -e '{state}/hold-push' ]; do sleep 0.05; done; fi
if [ -e '{state}/hold-clear' ] && grep -q '(delete)'; then while [ -e '{state}/hold-clear' ]; do sleep 0.05; done; fi
if [ -e '{state}/refuse-push' ]; then echo 'push-check: refused' >&2; exit 1; fi
"""); hook.chmod(0o755)
        h = Workroom(base / f"h-{name}", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                                    "FAKE_GH_LOG": str(calls), "FAKE_GH_STATE": str(state),
                                                    "WORKROOM_MACHINE_COMMANDS": "1", "WORKROOM_TEST_CI_LOOK_MS": "100", **env}).start()
        others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "fix_rounds": 0, "in_ci": True})
        return h, project, state

    def begin(h, project, title, says="waits"):
        return h.new_task(project, f"writenow calc.txt {says}", title=title, mode="accept-edits", start=True)

    def over(h, t):
        until(lambda: (h.task(t)["check"] or {}).get("state") in ("passed", "failed", "error"), "the check to end", 60, 0.05)
        return h.task(t)["check"]

    why = lambda h, t: (h.task(t)["check"] or {}).get("why") or ""
    show = lambda h, t: subprocess.run([WORKROOM, "task", "show", str(t)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]}, capture_output=True, text=True).stdout
    since = lambda words: re.escape(words) + r", since \d{4}-\d\d-\d\d \d\d:\d\d"
    took = lambda words: r"(?m)^\[Workroom\] \d+ s: " + re.escape(words) + r"\.$"

    # ------------------------------------------------------------------ each held stretch shows its own sentence
    h, project, state = room("ci-stretches", {"WORKROOM_TEST_CI_SHOWN_MS": "300"})
    for held in ("hold-look", "hold-push", "wait"):
        (state / held).write_text("")
    t = begin(h, project, "Held in each stretch")
    for held, words in (("hold-look", ASKS), ("hold-push", SENDS), ("wait", WAITS)):
        until(lambda: why(h, t).startswith(words), f"the task to say: {words}", 60, 0.05)
        now, said = h.task(t)["check"], show(h, t)
        check(now["state"] == "running" and re.match(since(words), now["why"]) and re.search(since(words), said),
              f"a check held there says so, with the time it began, on the task and in `task show`: {words}", json.dumps([now, said]))
        (state / held).unlink()
    end = over(h, t)
    check(end["state"] == "passed" and end["why"] == "" and all(re.search(took(w), end["output"]) for w in (ASKS, SENDS, WAITS)),
          "let go, the check goes on to its end, says none of it any more, and its notes keep how long each took", end["output"][:900])

    # Once its run is found, a check that still runs says nothing of the stretches before.
    (state / "hold").write_text("")
    t = begin(h, project, "Its run is found", "held")
    # The look after the one that found the run: what that one found has been told by then.
    pushed = lambda: git(base / "remote-ci-stretches.git", "for-each-ref", "--format=%(objectname)", f"refs/heads/workroom-check/t{t}").strip()
    until(lambda: pushed() and (base / "fake-ci-stretches-calls").read_text().count(f"{pushed()}/check-runs") >= 2,
          "the check's run to be found", 60, 0.05)
    check(why(h, t) == "", "while the found run goes, the task says nothing of a stretch before it", why(h, t))
    (state / "hold").unlink()
    over(h, t)

    # One that is stopped before its run is found keeps how long that was waited for.
    (state / "wait").write_text("")
    t = begin(h, project, "Stopped while it waits")
    until(lambda: why(h, t).startswith(WAITS), "the wait for a run", 60, 0.05)
    h.ok("POST", f"/api/tasks/{t}/check/stop")
    end = over(h, t)
    (state / "wait").unlink()
    check(end["why"] == "a person stopped it" and all(re.search(took(w), end["output"]) for w in (ASKS, SENDS, WAITS)),
          "a check stopped while it waits for a run keeps in its notes how long each stretch took", json.dumps(end)[:900])

    # ------------------------------------------------------------------ an old branch is taken away first
    (state / "hold-look").write_text("")
    t = begin(h, project, "Something is left there")
    until(lambda: why(h, t).startswith(ASKS), "the look at the remote", 60, 0.05)
    git(base / "repo-ci-stretches", "push", "-q", "origin", f"main:refs/heads/workroom-check/t{t}")
    (state / "hold-push").write_text("")
    (state / "hold-look").unlink()
    until(lambda: why(h, t).startswith(CLEARS), "the task to say that the old branch is taken away", 60, 0.05)
    (state / "hold-push").unlink()
    end = over(h, t)
    check(end["state"] == "passed" and re.search(took(CLEARS), end["output"]),
          "what an earlier check left is taken away in a stretch of its own, which the task and the notes name", end["output"][:900])

    # ------------------------------------------------------------------ the push is refused by the person's hook
    (state / "refuse-push").write_text("")
    t = begin(h, project, "Refused")
    end = over(h, t)
    (state / "refuse-push").unlink()
    check(end["state"] == "error" and "given up" not in end["why"] and "since" not in end["why"] and "push-check: refused" in end["output"]
          and re.search(took(SENDS), end["output"]),
          "a push the person's hook refuses keeps its words, and the notes have the stretch and its time", json.dumps(end)[:900])

    # ------------------------------------------------------------------ a restart in a stretch
    # In the look, not in the push: a push that a restart left behind may still arrive, and is then read on.
    (state / "hold-look").write_text("")
    t = begin(h, project, "Cut while it asks")
    until(lambda: why(h, t).startswith(ASKS), "the held look", 60, 0.05)
    first = h.task(t)["check"]["id"]
    before = h.call("GET", "/api/restart")[1]["run"]
    h.restart_now({"now": True})

    def up():
        try:
            return h.call("GET", "/api/restart")[1]["run"] != before and h.task(t)["check"]["id"] != first
        except Exception:  # not up yet, or it closed in the middle of an answer
            return False
    until(up, "the check to begin again after the restart", 60, 0.1)
    (state / "hold-look").unlink()
    end = over(h, t)
    notes = [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]
    check(notes.count(RUNS_AGAIN) == 1 and end["state"] == "passed"
          and re.search(r"A restart cut the check before this one while it was " + since(ASKS), end["output"]),
          "after a restart in a stretch the check runs again and its task says so; its notes keep which stretch was cut",
          json.dumps([notes, end["output"][:600]]))

    # ------------------------------------------------------------------ a stretch that is not long enough
    h, project, state = room("ci-quick", {"WORKROOM_TEST_CI_SHOWN_MS": "600000"})
    (state / "hold-look").write_text("")
    t = begin(h, project, "Quick")
    until((state / "in-look").exists, "the look at the remote", 60, 0.05)
    now, said = h.task(t)["check"], show(h, t)
    (state / "hold-look").unlink()
    end = over(h, t)
    check(now["state"] == "running" and now["why"] == "" and now["output"] == "" and ASKS not in said and end["state"] == "passed" and re.search(took(ASKS), end["output"]),
          "a stretch that has not lasted long enough is not shown, nor handed to the page as the check's output, and the notes keep its time all the same", json.dumps([now, said]))

    # ------------------------------------------------------------------ a look that runs out is passed by, and noted
    gave_up = lambda words: r"given up after \d+ s: " + re.escape(words)
    noted = lambda words: r"(?m)^\[Workroom\] " + gave_up(words) + r"\.$"
    h, project, state = room("ci-limit", {"WORKROOM_TEST_CI_SHOWN_MS": "300", "WORKROOM_TEST_CI_CALL_MS": "5000"})
    (state / "hold-look").write_text("")
    t = begin(h, project, "The look never ends")
    until(lambda: why(h, t).startswith(ASKS), "the task to show the held look", 60, 0.05)
    end = over(h, t)
    (state / "hold-look").unlink()
    check(end["state"] == "passed" and re.search(noted(ASKS), end["output"]) and re.search(took(SENDS), end["output"]),
          "a look that runs out of its time is passed by: the check sends the work and passes, and its notes say that the "
          "look was given up and after how long", end["output"][:900])

    # So is the taking away of an old branch. What is left there then refuses the push, in the words of a refused push.
    # Made before: there are 5 seconds from here on until the look is given up.
    other = git(base / "repo-ci-limit", "commit-tree", "HEAD^{tree}", "-m", "something else").strip()
    (state / "hold-clear").write_text("")
    (state / "hold-look").write_text("")
    t = begin(h, project, "The old branch stays")
    until(lambda: why(h, t).startswith(ASKS), "the held look", 60, 0.05)
    git(base / "repo-ci-limit", "push", "-q", "origin", f"{other}:refs/heads/workroom-check/t{t}")
    (state / "hold-look").unlink()
    end = over(h, t)
    (state / "hold-clear").unlink()
    check(end["state"] == "error" and "could not be sent" in end["why"] and "given up" not in end["why"]
          and re.search(noted(CLEARS), end["output"]) and re.search(took(SENDS), end["output"]),
          "the taking away of an old branch that runs out is passed by and noted too: the check goes on to send the work",
          json.dumps(end)[:900])

    # ------------------------------------------------------------------ a push that runs out ends the check
    (state / "hold-push").write_text("")
    t = begin(h, project, "The push never ends")
    end = over(h, t)
    (state / "hold-push").unlink()
    check(end["state"] == "error" and re.fullmatch(gave_up(SENDS), end["why"]),
          "a push that runs out of its time is the check's failure, which names it and how long it was waited for", json.dumps(end)[:600])

    # ------------------------------------------------------------------ a check that ends early keeps its notes
    # The project has never fetched its base, and the fetch runs out: there is no commit to put the work on.
    (state / "hold-fetch").write_text("")
    t = begin(h, project, "The fetch never ends")
    end = over(h, t)
    (state / "hold-fetch").unlink()
    check(end["state"] == "error" and "the commit to push for the check could not be made" in end["why"]
          and re.search(noted(GETS), end["output"]) and "fetch it once in the project folder" in end["output"],
          "a check that cannot go on because a fetch ran out says in its notes that the fetch was given up, and after how long",
          json.dumps(end)[:900])
