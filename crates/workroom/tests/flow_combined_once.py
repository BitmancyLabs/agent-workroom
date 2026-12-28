"""The flow check's `combined_once` part, in a Workroom of its own: `flow.py WORKROOM --only combined_once` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/versions.rs crates/worktree/src/clash.rs crates/workroom/src/engine/turn/keep_work.rs
from flowlib import check, idle, record_of
from flow_documents import Desk, GIT_WORDS, notes, texts

# Both tasks change both.txt; the first removes old.txt, which the second changes.
FILES = {"both.txt": b"start\n", "old.txt": b"one\n"}
FIRST = ["writenow both.txt first", "bash rm old.txt"]
SECOND = ["writenow both.txt second", "writenow old.txt two"]
COMBINED = "first and second\n"


# seconds: 35
def combined_once(base, others):
    """What the agent combined in a turn that ended well is not given to it again, whatever else the update waits for."""
    d = Desk(base, others, "once")
    for plain in (False, True):
        the_choice_ends_it(d, plain)
        both_removed_it(d, plain)
    a_marker_is_left(d)
    files_a_command_writes(d)
    chosen_before_the_agent_began(d)
    cut_by_a_restart(d)


def waiting(v):
    """The files the person was asked about last."""
    asked = [n["ask_versions"] for n in notes(v) if n.get("ask_versions")]
    return asked[-1] if asked else []


def the_choice_ends_it(d, plain):
    where = "plain folder" if plain else "git project"
    folder, p = d.project(FILES, plain)
    t = d.behind(p, FIRST, [*SECOND, "onclash both.txt first and second"])
    v = d.update(t)
    turns = len(v["turns"])
    check(v["turns"][-1]["state"] == "failed" and waiting(v) == ["old.txt"], f"{where}: the text is combined, and the person is asked about the removed file",
          str(v["turns"][-1]) + str(texts(v)[-3:]))
    said = [x for x in texts(v) if "changed both.txt too. The agent combined the two versions." in x]
    status, answer = d.choose(t, {"old.txt": "agent"})
    v = d.h.task(t)
    check(status == 200 and idle(v) and not v["task"]["line"] and len(v["turns"]) == turns and v["turns"][-1]["state"] == "done",
          f"{where}: the choice ends the update, with no further turn of the agent", str(answer)[:300] + str([x["prompt"][:200] for x in v["turns"][turns:]]))
    start = next((n for n, x in enumerate(texts(v)) if "The agent is combining" in x), 0)
    check(len(said) == 1 and start and not any(w in x.lower() for x in texts(v)[start:] for w in GIT_WORDS),
          f"{where}: the conversation says once that the text was combined, without git's words", str(texts(v)[start:]))
    status, answer = d.h.finish(t)
    check(status == 200 and (folder / "both.txt").read_text() == COMBINED and (folder / "old.txt").read_text() == "two\n",
          f"{where}: and the task finishes with what was combined and what was chosen", str(answer)[:300])


def both_removed_it(d, plain):
    where = "plain folder" if plain else "git project"
    folder, p = d.project(FILES, plain)
    t = d.behind(p, FIRST, [*SECOND, "onclash both.txt first and second", "oncombine helper rm old.txt"])
    v = d.update(t)
    said = [x for x in texts(v) if "removed old.txt. This task had changed it, and now the agent removed it here too" in x]
    check(v["turns"][-1]["state"] == "done" and waiting(v) == [] and len(said) == 1 and "The task \u201cAutumn budget\u201d" in said[0],
          f"{where}: a file the project removed and the agent removed too is not asked about, and the conversation says so",
          str(v["turns"][-1]) + str(texts(v)[-4:]))
    check(len(record_of(d.h, t, "task.version")) == 1, f"{where}: the record has it")
    status, answer = d.h.finish(t)
    check(status == 200 and not (folder / "old.txt").exists() and (folder / "both.txt").read_text() == COMBINED,
          f"{where}: it stays removed after finish", str(answer)[:300])
    d.clean_up(folder, plain)
    check(d.fetch(t, "this task's version") == b"two\n", f"{where}: what this task had changed in it can still be had")


def a_marker_is_left(d):
    """One file combined, one with a single marker line left, one not touched: only the last two go to the agent."""
    folder, p = d.project({**FILES, "part.txt": b"start\n", "not.txt": b"start\n"}, False)
    more = lambda word: [f"writenow part.txt {word}", f"writenow not.txt {word}"]
    does = ("oncombine helper if grep -q '^<<<<<<< ' part.txt; then printf 'first and second\\n' > both.txt; printf 'both\\n>>>>>>> main\\n' > part.txt; "
            "else printf 'both\\n' > part.txt; printf 'both\\n' > not.txt; fi")
    t = d.behind(p, FIRST + more("first"), [*SECOND, *more("second"), does])
    v = d.update(t)
    turns = len(v["turns"])
    outcome = v["turns"][-1]["outcome"]
    check(v["turns"][-1]["state"] == "failed" and "part.txt" in outcome and "not.txt" in outcome and "both.txt" not in outcome,
          "a turn that left one marker line is not done, and what it combined is not named", outcome)
    status, answer = d.choose(t, {"old.txt": "mine"})
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns)
    prompt = v["turns"][-1]["prompt"]
    check(status == 200 and len(v["turns"]) == turns + 1 and "these files have conflicts: not.txt, part.txt.\n" in prompt and v["turns"][-1]["state"] == "done",
          "after the choice the agent gets the file with a marker line and the one it did not touch, and no other", str(answer)[:300] + prompt)
    status, answer = d.h.finish(t)
    check(status == 200 and [(folder / n).read_text() for n in ("both.txt", "part.txt", "not.txt")] == [COMBINED, "both\n", "both\n"]
          and not (folder / "old.txt").exists(), "and all of it goes in", str(answer)[:300])


def files_a_command_writes(d):
    """They are written at the end of the turn that combines the rest: here the person's choice comes after it."""
    folder, p = d.project({**FILES, "a.txt": b"a0\n", "b.txt": b"b0\n", "out.txt": b"a0 b0\n"}, False)
    d.h.ok("POST", f"/api/projects/{p['id']}/made-files", {"files": "out.txt", "command": "echo $(cat a.txt b.txt) > out.txt"})
    t = d.behind(p, [*FIRST, "writenow a.txt a1", "writenow out.txt a1 b0"],
                 [*SECOND, "writenow b.txt b1", "writenow out.txt a0 b1", "onclash both.txt first and second"])
    turns = len(d.update(t)["turns"])
    status, answer = d.choose(t, {"old.txt": "mine"})
    v = d.h.wait(t, idle)
    check(status == 200 and len(v["turns"]) == turns and v["task"]["made_due"] == "", "a file a command writes is written again after the choice, with no turn",
          str(answer)[:300] + str(texts(v)[-4:]))
    status, answer = d.h.finish(t)
    check(status == 200 and (folder / "out.txt").read_text() == "a1 b1\n", "and is made of both sides", str(answer)[:300])


def chosen_before_the_agent_began(d):
    folder, p = d.project(FILES, False)
    t = d.behind(p, FIRST, [*SECOND, "onclash both.txt first and second"])
    busy = d.h.new_task(p, "sleep 90", title="Busy", start=True)
    d.h.wait(busy, lambda v: v["task"]["state"] == "working")
    d.settings.write_text('[machine]\nturns = "1"\n')
    turns = len(d.h.task(t)["turns"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    d.h.ok("POST", f"/api/tasks/{t}/line/out")
    status, answer = d.choose(t, {"old.txt": "mine"})
    check(status == 200 and d.h.task(t)["task"]["line"], "chosen before the agent began: the text still goes to it", str(answer)[:300])
    d.settings.write_text("")
    d.h.ok("POST", f"/api/tasks/{busy}/stop")
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns and not v["task"]["line"])
    check(len(v["turns"]) == turns + 1 and v["turns"][-1]["state"] == "done" and "these files have conflicts: both.txt.\n" in v["turns"][-1]["prompt"],
          "it combines the text in one turn, and that ends the update", str(v["turns"][-1])[:900])
    status, answer = d.h.finish(t)
    check(status == 200 and (folder / "both.txt").read_text() == COMBINED and not (folder / "old.txt").exists(), "and both go in", str(answer)[:300])


def cut_by_a_restart(d):
    """A turn that was cut combined nothing for sure, also where it left no marker, and removed nothing on purpose."""
    folder, p = d.project(FILES, False)
    t = d.behind(p, FIRST, [*SECOND, "oncombine writenow both.txt half",
                            "oncombine helper if test -e old.txt; then rm old.txt; sleep 120; else printf 'first and second\\n' > both.txt; fi"])
    turns = len(d.h.task(t)["turns"])
    seen = sum(e["kind"] == "tool_result" for e in d.h.task(t)["events"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    d.h.wait(t, lambda v: sum(e["kind"] == "tool_result" for e in v["events"]) > seen)
    d.h.kill(); d.up(cut_waits=True)
    v = d.h.wait(t, idle)
    open_now = d.h.ok("GET", f"/api/tasks/{t}/versions")["both_changed"]
    check(open_now == ["old.txt"] and len(v["turns"]) == turns + 1, "after a restart in the middle the removed file is still the person's to choose", str(open_now))
    status, answer = d.choose(t, {"old.txt": "mine"})
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns + 1)
    prompt = v["turns"][-1]["prompt"]
    check(status == 200 and v["turns"][-1]["state"] == "done" and "both.txt" in prompt, "the text the cut turn was at goes to the agent again", str(answer)[:300] + prompt)
    status, answer = d.h.finish(t)
    check(status == 200 and (folder / "both.txt").read_text() == COMBINED and not (folder / "old.txt").exists(), "and nothing half done goes in",
          str(answer)[:300])
