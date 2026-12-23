"""The flow check's `big_copy` part, in a Workroom of its own: `flow.py WORKROOM --only big_copy` runs it alone.
What the parts share is in flowlib.py. What may go by itself, project by project, is in `worktree`'s tests
(`tests/made_again.rs`): this part shows the steps, their order, and the way back."""
import hashlib, json, os, pathlib, re, signal, time
from flowlib import answer_all, check, git, idle, new_repo, processes_of, record_of, rested, step_yaml, workflow_yaml, Workroom

MB = 1 << 20
# What a sandbox takes here, in place of 4 GiB (a debug build reads it).
MOST = 20 * MB


def notes(v, key):
    return [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get(key) is not None]


def cargo(at, name="lib", deps=0, incremental=0):
    """A shell command that leaves in the folder `at` what cargo leaves in one, so many megabytes of it."""
    return (f"mkdir -p {at}/.fingerprint/app-1 {at}/deps {at}/incremental/app-1/s-a && echo x > {at}/.fingerprint/app-1/dep "
            f"&& echo x > {at}/.cargo-lock && echo x > {at}/app && echo x > {at}/app.d "
            f"&& head -c {deps * MB} /dev/zero > {at}/deps/{name} && head -c {incremental * MB} /dev/zero > {at}/incremental/app-1/s-a/cache.bin")


# seconds: 17
def big_copy(base, others):
    """An agent's builds make its task's copy of the project bigger than a sandbox takes. The next message, an update
    and the end of a turn each make it smaller in steps and go through: caches first, and nothing else when that is
    enough; then whole build folders, the biggest first, moved aside and put back at a press. Where that is not enough,
    or the disk is short of room, the person is told what is big, and a part they name is deleted. An agent whose
    run_check is refused for it is told what it can delete."""
    home, repo = base / "h-big-copy", new_repo(base / "repo-big-copy")
    (repo / ".gitignore").write_text("target/\nnode_modules/\ndata/\nbin/\n.env\n")
    (repo / "Cargo.toml").write_text("[package]\n")
    (repo / "java").mkdir(); (repo / "java/pom.xml").write_text("<project/>\n")
    (repo / "net").mkdir(); (repo / "net/app.csproj").write_text("<Project/>\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a project that is built")
    plenty = str(1 << 50)
    h = Workroom(home, {"WORKROOM_TEST_COPY_BYTES": str(MOST), "WORKROOM_TEST_FREE_BYTES": plenty}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def again():
        """Workroom starts again, so the next turn needs a new sandbox, filled from the task's copy."""
        h.kill(signal.SIGTERM); h.start()

    def turn(t, text):
        n = len(h.task(t)["turns"])
        h.prompt(t, text)
        answer_all(h, t)
        return h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    def gone_within(path, secs=20):
        end = time.time() + secs
        while path.exists() and time.time() < end:
            time.sleep(0.2)
        return not path.exists()

    t = h.new_task(project, "writenow own.txt mine\nwritenow both.txt task-side", title="Builds a lot", mode="accept-edits", start=True)
    wt = pathlib.Path(h.wait(t, idle)["task"]["worktree"])
    aside = home / "set-aside" / f"t{t}"
    turn(t, "bash mkdir -p data node_modules/p target && echo measured > data/results.csv && echo x > node_modules/p/i.js && echo KEY=1 > .env && echo mine > target/notes.md")
    mine = ("own.txt", "data/results.csv", "node_modules/p/i.js", ".env", "target/notes.md")
    kept = lambda: all((wt / f).is_file() for f in mine)

    # Step 1 is enough: the caches go, also those of a build folder with another name, and no more.
    turn(t, "bash " + cargo("target/mt/debug", deps=1, incremental=12))
    v = turn(t, "bash " + cargo("target/debug", deps=4) + f" && mkdir -p java/target/classes && head -c {6 * MB} /dev/zero > java/target/classes/A.class")
    size = sum(f.stat().st_size for f in wt.rglob("*") if f.is_file())
    check(size > MOST and kept() and not notes(v, "cleared"), "an agent's builds fill its task's copy past what a sandbox takes", str(size))
    again()
    status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "cat own.txt"})
    check(status == 200, "the next message gets through all the same", f"{status} {said}"[:400])
    v = h.wait(t, idle)
    told = notes(v, "cleared")
    check(v["turns"][-1]["state"] == "done" and any("cat own.txt: mine" in str(e["data"]) for e in v["events"]),
          "and the agent answers it, with its work there", str(v["turns"][-1]))
    check(len(told) == 1 and "target/mt/debug/incremental" in told[0]["cleared"] and all(p.endswith("/incremental") for p in told[0]["cleared"])
          and not told[0]["set_aside"] and "deleted files that only made the next build quicker: target/mt/debug/incremental/ (12 MB)" in told[0]["text"],
          "clearing stops after the caches when that is enough, and the conversation says what went", str(told))
    check(kept() and (wt / "target/mt/debug/deps/lib").is_file() and (wt / "target/debug/deps/lib").is_file()
          and (wt / "java/target/classes/A.class").is_file() and not aside.exists(),
          "every build folder stays then", str(list((wt / "target").iterdir())))
    rec = record_of(h, t, "work.cleared")
    check(len(rec) == 1 and rec[0]["paths"] == told[0]["cleared"] and rec[0]["bytes"] == 12 * MB and rec[0]["kept"] == [], "the record says so too", str(rec))

    # Step 2: the biggest build folder is moved aside, and the next one is not touched once the copy fits. An update
    # that both sides changed a file for needs its sandbox at once.
    turn(t, "bash " + cargo("target/debug", "more", deps=11))
    (repo / "both.txt").write_text("main-side\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "on main")
    status, said = h.call("POST", f"/api/tasks/{t}/update")
    check(status == 200, "Update gets through a copy that is too big", f"{status} {said}"[:400])
    v = h.wait(t, idle)
    turn(t, "writenow both.txt both sides")
    told = notes(v, "cleared")
    items = told[-1]["set_aside"]
    check(len(told) == 2 and [(x["path"], x["size"]) for x in items] == [("target/debug", "15 MB")] and "moved old build files out of it: target/debug/ (15 MB)" in told[-1]["text"]
          and "kept for one day" in told[-1]["text"], "only the biggest build folder goes, and the conversation says that it is kept", str(told[-1]))
    check(kept() and not (wt / "target/debug").exists() and (wt / "java/target/classes/A.class").is_file() and (wt / "target/mt/debug/deps/lib").is_file(),
          "notes in target/, the other build folders and all else stay", str(list((wt / "target").iterdir())))
    held = aside / items[0]["id"] / "folder"
    check((held / "deps/more").stat().st_size == 11 * MB, "it is moved out of the copy, not deleted", str(held))

    # Putting it back: not when the copy would be too big again, nor over something else.
    back = lambda body: h.call("POST", f"/api/tasks/{t}/put-back", body)
    status, said = back({"id": items[0]["id"]})
    check(status == 409 and "too big for the agent again (2" in said["error"] and held.is_dir() and not (wt / "target/debug").exists(),
          "a put-back that would make the copy too big again says so and changes nothing", f"{status} {said}")
    (wt / "java/target/classes/A.class").unlink()
    (wt / "target/debug").mkdir()
    status, said = back({"id": items[0]["id"]})
    check(status == 409 and "something else is at target/debug now" in said["error"] and held.is_dir() and not list((wt / "target/debug").iterdir()),
          "nor does it put it over something else", f"{status} {said}")
    (wt / "target/debug").rmdir()
    bad = [back(b)[0] for b in ({}, {"id": "../1"}, {"id": "17"})]
    status, said = back({"id": items[0]["id"]})
    check(bad == [400, 400, 409] and status == 200 and (wt / "target/debug/deps/more").stat().st_size == 11 * MB and (wt / "target/debug/app").is_file() and not held.exists(),
          "pressed when there is room for it, it is back as it was", f"{bad} {status} {said}")
    who = h.entries("work.put_back", task=t)
    check(len(who) == 1 and who[0]["actor"] == "person" and notes(h.task(t), "put_back")[-1]["put_back"] == items[0]["id"], "the record and the conversation say who did it", str(who))

    # A turn that builds more than can be taken back: its work comes back, its build is kept aside. Then the day ends.
    v = turn(t, "writenow same-turn.txt kept\nbash " + cargo("target/debug", "huge", deps=30))
    items = notes(v, "cleared")[-1]["set_aside"]
    check(v["turns"][-1]["state"] == "done" and (wt / "same-turn.txt").is_file() and not (wt / "target/debug").exists() and [x["path"] for x in items] == ["target/debug"]
          and "same-turn.txt" in git(repo, "ls-tree", "-r", "--name-only", v["task"]["branch"]),
          "a turn whose build is too big to take back brings back and commits its work", f"{v['turns'][-1]} {items}")
    old = str(time.time_ns() - (24 * 3600 + 60) * 10**9)
    os.rename(aside / items[0]["id"], aside / old)
    check(gone_within(aside / old), "what was moved aside is deleted after a day", str(list(aside.parent.rglob("*"))[:5]))
    status, said = back({"id": items[0]["id"]})
    check(status == 409 and "not kept any more" in said["error"], "and then it cannot be put back", f"{status} {said}")

    # A disk short of room: no whole folder goes by itself, the person decides.
    turn(t, "bash " + cargo("target/debug", deps=11))
    turn(t, "bash " + cargo("target/debug", "more", deps=11))
    h.env["WORKROOM_TEST_FREE_BYTES"] = str(100 * MB)
    again()
    status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say hello again"})
    big = notes(h.task(t), "too_big")
    check(status == 409 and "The disk is short of room" in big[-1]["output"] and [(x["path"], x["kind"]) for x in big[-1]["too_big"]] == [("target", "mixed")]
          and (wt / "target/debug/deps/more").is_file() and not aside.exists(),
          "with the disk short of room no build folder is moved or deleted: it is offered", f"{status} {said} {big[-1:]}")
    h.env["WORKROOM_TEST_FREE_BYTES"] = plenty

    # Nothing left that may go by itself: a recording, installed packages, a .NET app's own database.
    (wt / "target/debug/deps/lib").unlink(); (wt / "target/debug/deps/more").unlink()
    for file, mb in (("data/recording.raw", 12), ("net/bin/Debug/app.db", 5), ("node_modules/p/big.js", 7)):
        (wt / file).parent.mkdir(parents=True, exist_ok=True); (wt / file).write_bytes(bytes(mb * MB))
    again()
    status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say hello once more"})
    v = h.task(t)
    big = notes(v, "too_big")[-1]
    check(status == 409 and "this task's copy of your project is too big (2" in said.get("error", "") and idle(v),
          "a copy that is too big with nothing left that may go is refused in plain words", f"{status} {said}")
    offered = [(x["path"], x["shown"], x["size"], x["kind"]) for x in big["too_big"]]
    check([o for o in offered if o[0] != "target"] == [("data", "data/", "12 MB", "other"), ("node_modules", "node_modules/", "7 MB", "downloads"), ("net/bin", "net/bin/", "5 MB", "mixed")]
          and all((wt / f).is_file() for f in ("data/recording.raw", "net/bin/Debug/app.db", "node_modules/p/big.js")),
          "the conversation says what is big, why it is asked, and deletes nothing by itself", str(big))
    bad = [h.call("POST", f"/api/tasks/{t}/clear", b)[0] for b in ({}, {"path": "own.txt"}, {"path": "../" + wt.name}, {"path": ".git"}, {"path": "data/recording.raw"})]
    check(bad == [400, 409, 409, 409, 409] and kept(), "only what was offered can be deleted: no work, nothing outside the copy", str(bad))
    got = h.ok("POST", f"/api/tasks/{t}/clear", {"path": "data"})
    who = h.entries("work.cleared", task=t)[-1]
    check(got["fits"] is True and not (wt / "data").exists() and (wt / "own.txt").is_file() and who["actor"] == "person",
          "what the person names is deleted, and the record says they did it", f"{got} {who}")
    v = turn(t, "cat own.txt")
    check(v["turns"][-1]["state"] == "done", "and the message gets through then", str(v["turns"][-1]))

    # An agent's own run_check, in the middle of its turn: nothing is cleared, and it is told what it can delete.
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true"})
    u = h.new_task(project, "writenow u.txt u", title="Checks a lot", mode="accept-edits", start=True)
    h.wait(u, idle)
    run = "wr run_check " + json.dumps({"command": "echo it ran"})
    v = turn(u, "bash " + cargo("target/mt/debug", deps=2, incremental=22) + f"\n{run}\nbash rm -r target/mt/debug/incremental && echo cleared\n{run}")
    tried = record_of(h, u, "check.tried")
    check([x["state"] for x in tried] == ["error", "passed"] and "Caches that only make the next build quicker: target/mt/debug/incremental/ (22 MB)" in tried[0]["why"]
          and "target/mt/debug/ (24 MB)" in tried[0]["why"] and not notes(v, "cleared"),
          "a run_check refused for its size tells the agent which build folders are big; once it deleted one, it runs", json.dumps(tried)[:900])
    said = [str(e["data"].get("text", "")) for e in v["events"] if e["kind"] == "say"]
    check(any("Delete what you do not need there yourself" in s for s in said), "the agent itself is told so", json.dumps(said)[-900:])

    # The other way to a result: a run that waits behind a slow one is answered with its number, and its result comes
    # with wait_for. The refusal is in that answer too, whole.
    ask = lambda tool, **args: "wrs " + json.dumps([[tool, args]])
    v = turn(u, "\n".join((ask("run_check", command="sleep 10"), "bash " + cargo("target/mt/debug", deps=2, incremental=22), ask("run_check", command="echo it ran late"),
                           ask("wait_for", run=4, seconds=30), "bash rm -r target/mt/debug/incremental && echo cleared", ask("run_check", command="echo it ran late"))))
    slow, queued, late, again_ran = [json.loads(e["data"]["text"].removeprefix("step: "))[0]["text"] for e in v["events"]
                                     if e["kind"] == "say" and str(e["data"].get("text", "")).startswith("step: ")]
    check("Run 3 is not over yet" in slow and "Run 4 waits in line" in queued and "too big" not in queued, "a run behind a slow one is answered before it is made", f"{slow} {queued}")
    check("your work copy is too big for the check's sandbox" in late and "Caches that only make the next build quicker: target/mt/debug/incremental/ (22 MB)" in late
          and "target/mt/debug/ (24 MB)" in late and "Delete what you do not need there yourself" in late and not notes(v, "cleared"),
          "refused for its size, it says which build folders are big in the answer to wait_for as well", late)
    check("passed (it ended with 0)" in again_ran and [x["state"] for x in record_of(h, u, "check.tried")][2:] == ["passed", "error", "passed"],
          "once the agent deleted one, it runs", again_ran)

    # What was moved aside goes with the end of its task.
    v = turn(u, "bash " + cargo("target/debug", "huge", deps=30))
    held = home / "set-aside" / f"t{u}"
    there = held.is_dir()
    h.ok("POST", f"/api/tasks/{u}/discard")
    check(there and gone_within(held), "what was moved aside is deleted when its task ends", str(there))

    # The project's own committed files are too big: what the person is told to do works here too.
    (repo / "film.mov").write_bytes(bytes(21 * MB)); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a film")
    f = h.new_task(project, "say started", title="Has a film")
    status, said = h.call("POST", f"/api/tasks/{f}/start")
    big = notes(h.task(f), "too_big")[-1]
    check(status == 409 and big["too_big"] == [] and "film.mov (21 MB)" in big["ways"][0] and "press “Start the agent” again" in big["ways"][0]
          and "commit that on main" in big["output"], "a project whose own files are too big is told to take them out, and how", f"{status} {said} {big}")
    git(repo, "rm", "-q", "film.mov"); git(repo, "commit", "-q", "-m", "the film is elsewhere now")
    status, said = h.call("POST", f"/api/tasks/{f}/start")
    v = h.wait(f, idle) if status == 200 else h.task(f)
    check(status == 200 and v["turns"][-1]["state"] == "done" and not (pathlib.Path(v["task"]["worktree"]) / "film.mov").exists()
          and v["task"]["base_sha"] == git(repo, "rev-parse", "main").strip(), "done so, Start goes through", f"{status} {said}")

    everyday_folder(base, others)
    a_workflows_command(base, others)


# What someone who only has a folder of files is never told outside Details.
STRANGE = re.compile(r"\b(git|commit\w*|branch|merge\w*|repository|worktree|sandbox\w*|cache\w*|build output|limit)\b", re.I)


def everyday_folder(base, others):
    """A folder of videos and spreadsheets, whose history Workroom keeps, of somebody who writes no code. Nothing of
    theirs is cleared, whatever a folder is called; they are told in everyday words what to do, and each thing they are
    told to do works."""
    home, folder, away = base / "h-big-folder", base / "Marketing", base / "Moved out"
    away.mkdir()
    for file, mb in (("Videos/launch.mp4", 12), ("build/clip.mov", 5), ("bin/voice.wav", 4), ("shop/target/plan.key", 2), ("target/audience.pdf", 1), ("shop/prices.xlsx", 1)):
        (folder / file).parent.mkdir(parents=True, exist_ok=True); (folder / file).write_bytes(os.urandom(mb * MB))
    (folder / "brief.txt").write_text("spring\n")
    theirs = lambda: {str(f.relative_to(folder)): hashlib.sha256(f.read_bytes()).hexdigest() for f in folder.rglob("*") if f.is_file()}
    before = theirs()
    h = Workroom(home, {"WORKROOM_TEST_COPY_BYTES": str(MOST), "WORKROOM_TEST_FREE_BYTES": str(1 << 50)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]

    def plain(*texts):
        return not any(STRANGE.search(t) or str(home) in t for t in texts)

    def told(t):
        big = notes(h.task(t), "too_big")[-1]
        return big, [big["text"], big["lead"], *big["ways"]]

    t = h.new_task(p, "writenow plan.txt ours", title="Spring plan", mode="accept-edits")
    status, said = h.call("POST", f"/api/tasks/{t}/start")
    big, words = told(t)
    wt = pathlib.Path(h.task(t)["task"]["worktree"])
    check(status == 409 and h.task(t)["task"]["state"] == "new" and "It is 25 MB, and 20 MB is the most an agent can work with. None of your own files were changed." in big["lead"]
          and "Videos/ (12 MB), build/ (5 MB) and bin/ (4 MB)" in big["ways"][0] and "files is the most" not in big["text"], "a folder of big files is told what is too big and what to do", f"{status} {said} {big}")
    check(plain(said["error"], *words) and str(wt) in big["output"], "in everyday words, with the technical part under Details", f"{said} {words} {big['output']}")
    check(theirs() == before and not notes(h.task(t), "cleared") and big["too_big"] == [] and not (home / "set-aside").exists()
          and all((wt / f).stat().st_size == (folder / f).stat().st_size for f in before),
          "nothing of theirs is cleared, in their folder or in the copy, whatever a folder is called", str(sorted(before)))
    tries = [h.call("POST", f"/api/tasks/{t}/clear", {"path": x})[0] for x in ("Videos", "build", "bin", "target", "shop/target")]
    check(tries == [409] * 5 and theirs() == before, "nor can it be removed by a request", str(tries))

    # Told: move big files out, press Start the agent again.
    (folder / "Videos").rename(away / "Videos")
    status, said = h.call("POST", f"/api/tasks/{t}/start")
    v = h.wait(t, idle) if status == 200 else h.task(t)
    check(status == 200 and v["turns"][-1]["state"] == "done" and not (wt / "Videos").exists() and (wt / "build/clip.mov").is_file() and (wt / "plan.txt").is_file(),
          "with the big files moved out, Start the agent works", f"{status} {said}")

    def message(text):
        n = len(h.task(t)["turns"])
        got = h.call("POST", f"/api/tasks/{t}/prompt", {"text": text})
        if got[0] == 200:
            answer_all(h, t)
            h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
        return got

    # Told: remove what the task made.
    message(f"bash mkdir -p film && head -c {6 * MB} /dev/zero > film/cut.mov")
    (folder / "photos").mkdir(); (folder / "photos/team.raw").write_bytes(os.urandom(3 * MB))
    h.ok("POST", f"/api/tasks/{t}/update")
    status, said = message("say hello")
    big, words = told(t)
    check(status == 409 and [(x["path"], x["kind"], x["in_folder"]) for x in big["too_big"]] == [("film", "made", False)]
          and big["ways"] == ["Remove what this task does not need with the buttons below, then send your message again."] and plain(said["error"], *words),
          "what the agent made is offered, and said to be in no folder of theirs", f"{status} {said} {big}")
    got = h.ok("POST", f"/api/tasks/{t}/clear", {"path": "film"})
    note = notes(h.task(t), "cleared")[-1]["text"]
    status, said = message("say hello")
    check(got["fits"] and plain(note) and status == 200 and not (wt / "film").exists() and (wt / "plan.txt").is_file() and (wt / "photos/team.raw").is_file()
          and git(wt, "status", "--porcelain").strip() == "", "removed, the message goes through, and all else is there", f"{got} {note} {status} {said}")

    # Told: move big files out, Bring in my newest files, send the message again.
    (away / "Videos").rename(folder / "Videos")
    h.ok("POST", f"/api/tasks/{t}/update")
    status, said = message("say hello")
    big, words = told(t)
    check(status == 409 and "press “Bring in my newest files” in this task's details, and send your message again" in big["ways"][0] and plain(said["error"], *words),
          "a task that goes on is told where to press", f"{status} {said} {big}")
    (folder / "Videos").rename(away / "Videos")
    h.ok("POST", f"/api/tasks/{t}/update")
    status, said = message("say hello")
    check(status == 200 and not (wt / "Videos").exists(), "and that works", f"{status} {said}")
    (away / "Videos").rename(folder / "Videos")

    # Told: add only the folder the task needs.
    status, small = h.call("POST", "/api/projects", {"path": str(folder / "shop"), "keep_history": True})
    u = h.new_task(small["id"], "writenow offer.txt ours", title="Shop only", mode="accept-edits", start=True) if status == 200 else None
    v = h.wait(u, idle) if u else {}
    check(status == 200 and v["turns"][-1]["state"] == "done" and (pathlib.Path(v["task"]["worktree"]) / "prices.xlsx").is_file(), "a smaller folder inside it works as a project of its own", f"{status} {small}")

    # An agent that makes more than can be brought into the task.
    def too_much(name):
        message(f"writenow {name}.txt mine\nbash mkdir -p renders && head -c {21 * MB} /dev/zero > renders/long.mov")
        v = h.task(t)
        return v["turns"][-1], [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("warn")][-1]

    def program_ended(secs=10):
        end = time.time() + secs
        while processes_of(home, h) and time.time() < end:
            time.sleep(0.2)
        return processes_of(home, h) == []

    last, note = too_much("kept")
    check(last["state"] == "failed" and "renders/ (21 MB)" in note["text"] and plain(note["text"], last["outcome"]) and "sandbox" in note["output"],
          "work too big to be brought into the task is said in everyday words", f"{last} {note}")
    check("Nothing is deleted." in note["text"] and "If Workroom restarts first" in note["text"] and "the agent starts without this work, and Workroom keeps it in a folder and says which" in note["text"]
          and len(note["text"]) < 600, "it says when the agent has that work, and what becomes of it otherwise", note["text"])
    ended = program_ended()
    status, said = message("bash rm -r renders")
    check(ended and status == 200 and (wt / "kept.txt").is_file() and not (wt / "renders").exists(),
          "the agent's program has ended, and the next message still finds the work: asked to remove the big part, the agent does, and the rest comes in", f"{ended} {status} {said}")

    # A new sandbox: after a restart, and after newer files came in. The agent starts without that work, which is whole
    # in the folder the conversation names.
    def newer_files():
        (folder / "Videos").rename(away / "Videos")
        (folder / "brief.txt").write_text("summer\n")
        h.ok("POST", f"/api/tasks/{t}/update")

    def restart():
        h.kill(signal.SIGTERM); h.start()

    for name, between in (("restarted", restart), ("newer", newer_files)):
        before_it = set((home / "sessions").glob("s*-kept-*"))
        too_much(name)
        between()
        status, said = message(f"bash ls renders {name}.txt || echo they are not here")
        v = h.task(t)
        aside = [a / "work" for a in set((home / "sessions").glob("s*-kept-*")) - before_it]
        named = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "is kept in" in e["data"].get("text", "")]
        check(status == 200 and len(aside) == 1 and (aside[0] / f"{name}.txt").read_text().strip() == "mine" and (aside[0] / "renders/long.mov").stat().st_size == 21 * MB
              and str(aside[0]) in named[-1] and any("they are not here" in str(e["data"]) for e in v["events"] if e["kind"] == "tool_result")
              and not (wt / f"{name}.txt").exists() and (wt / "kept.txt").is_file(),
              f"{name}: the agent starts without that work, which is whole in the folder the conversation names", f"{status} {said} {aside} {named} {v['events'][-6:]}")
    (folder / "brief.txt").write_text("spring\n"); (away / "Videos").rename(folder / "Videos")
    now = theirs(); now.pop("photos/team.raw")
    check(now == before, "after all of it their folder is as they left it", str(set(now) ^ set(before)))


def a_workflows_command(base, others):
    """What a workflow's command built is kept for the item's next one, and grows with each. Past what a sandbox takes it
    goes, and the command runs on the commit alone: the item does not stop for it."""
    cfg = base / "big-command-settings" / "config.toml"
    h = Workroom(base / "h-big-command", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_COPY_BYTES": str(MOST), "WORKROOM_TEST_FREE_BYTES": str(1 << 50)}).start(); others.append(h)
    repo = new_repo(base / "repo-big-command")
    (repo / ".gitignore").write_text("target/\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "what a build leaves is left out")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    builds = f"mkdir -p target && head -c {9 * MB} /dev/zero > target/$(date +%s%N) && echo kept $(ls target | wc -l)"
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("builds", "make",
        step_yaml("make", "Making", "active", on={"enter": ["start_agent"]}),
        step_yaml("run", "Running", "active", on={"enter": [f"run_command: {{ run: {json.dumps(['bash', '-c', builds])}, timeout: 60 }}"]}),
        step_yaml("end", "End", "done"))})
    t = h.new_task(p, "writenow a.txt hi", title="Builds in its workflow", workflow="builds")
    h.wait(t, lambda v: rested(v) and v["turns"])
    for n in range(1, 6):
        h.move(t, "run", **({"again": True} if n > 1 else {}))
        h.wait(t, lambda v: rested(v) and len(h.acted(t, "run_command")) == n)
    ran = [e["data"] for e in h.task(t)["events"] if e["kind"] == "workflow" and e["data"]["action"] == "run_command" and e["data"]["result"] != "running"]
    kept = [int(m[1]) if (m := re.search(r"^kept (\d+)$", d["output"], re.M)) else None for d in ran]
    fresh = ["the build output kept from this item's earlier commands had grown" in d["output"].lower() for d in ran]
    check([d["result"] for d in ran] == ["ok"] * 5 and kept[:2] == [1, 2] and fresh.count(True) == 1 and kept[fresh.index(True)] == 1,
          "a workflow's command whose kept build output outgrew the sandbox runs on the commit alone, and says so", f"{kept} {fresh} {[(d['result'], d['why']) for d in ran]}")
