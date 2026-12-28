"""The flow check's part about a choice between two versions made with `workroom task`, in a Workroom of its own: `flow.py
WORKROOM --only task_keep` runs it alone. What the parts share is in flowlib.py."""
import json, subprocess
from flow_documents import DATE, PRICE, put
from flow_one_version_first import Desk
from flow_told_to_combine import Combining
from flowlib import check, git, idle, says, WORKROOM

WAITS = "its update waits for you to choose which version of a file to keep"
DASH, EQUALS = "-b.txt", "my n=1.txt"


def run(h, *args):
    r = subprocess.run([WORKROOM, "task", *map(str, args)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]},
                       text=True, capture_output=True, stdin=subprocess.DEVNULL, timeout=120)
    return r.returncode, r.stdout, r.stderr


def waits(h, t, what):
    """All three commands say that the choice waits."""
    shown, waited, listed = run(h, "show", t), run(h, "wait", t, "--timeout", 20), run(h, "list")
    check(waited[0] == 3 and all(WAITS in said[1] for said in (shown, waited, listed)), f"{what}: show, wait and list say it, and wait ends with 3",
          json.dumps([shown, waited, listed]))
    return shown[1]


# fits: crates/workroom/src/task_cli/keep.rs crates/workroom/src/task_cli/mod.rs crates/workroom/src/task_cli/said.rs crates/workroom/src/engine/standing.rs
# seconds: 20
def task_keep(base, others):
    """An update that waits for a choice between two versions, asked for with no turn or after one that failed, is told as
    that by `workroom task`, which makes the choice too, as the page does."""
    d = Desk(base, others, "keep")
    h = d.h

    def removed():
        """A task at rest that changed two files which the project removed since, and its update, which starts no turn."""
        d.project((DASH, EQUALS))
        t = h.new_task(d.p, "writenow own.txt one", title="Two versions", mode="accept-edits", start=True)
        h.wait(t, lambda v: v["turns"] and idle(v))
        for name in (DASH, EQUALS):
            (d.copy(t) / name).write_text("task\n")
        git(d.repo, "rm", "-q", "--", DASH, EQUALS); git(d.repo, "commit", "-q", "-m", "gone")
        updated = run(h, "update", t)
        check(updated[0] == 0 and WAITS in updated[1] and len(h.task(t)["turns"]) == 1, "an update with no turn asks", str(updated))
        return t

    t = removed()
    keep = f"workroom task keep {t} -- '{DASH}=agent' '{EQUALS}=agent'"
    shown = waits(h, t, "with no turn")
    check(keep in shown and shown.count("This file is no longer in the project. This task changed it.") == 2, "show names each file and the command", shown)
    code, _, why = run(h, "finish", t)
    check(code == 1 and "Choose for each" in why and "--anyway" not in why, "a Finish is refused until then", why)
    h.prompt(t, "say begun\nwaitfor go"); h.wait(t, lambda v: "begun" in says(v))
    code, out, _ = run(h, "wait", t, "--timeout", 0)
    check(code == 4 and WAITS not in out, "while its agent works it reads as at work", out)
    h.ok("POST", f"/api/tasks/{t}/stop"); h.wait(t, idle)
    waits(h, t, "after a turn that was stopped")
    code, _, why = run(h, "keep", t, "--", f"{EQUALS}=agent")
    check(code == 2 and f"{DASH}\" has no word yet" in why and len(d.open(t)) == 2, "a file left without a word is refused, and nothing is sent", why)
    code, out, _ = run(h, "keep", t, "--json", "--", f"{DASH}=mine", f"{EQUALS}=agent")
    kept = json.loads(out)
    check(code == 0 and [k["file"] for k in kept["kept"]] == [DASH, EQUALS, None] and "newest files now" in kept["kept"][2]["text"],
          "one call keeps a version of each, and says that the update is through", out)
    check(not (d.copy(t) / DASH).exists() and (d.copy(t) / EQUALS).read_text() == "task\n" and d.open(t) == [], "as was chosen")
    code, _, why = run(h, "keep", t, "mine")
    check(code == 1 and "there is nothing to choose in this task any more" in why, "a second choice is refused in Workroom's words", why)
    page = removed()
    h.prompt(page, "say begun\nwaitfor go"); h.wait(page, lambda v: "begun" in says(v))
    h.ok("POST", f"/api/tasks/{page}/stop"); h.wait(page, idle)
    h.ok("POST", f"/api/tasks/{page}/versions", {"choices": {DASH: "mine", EQUALS: "agent"}})
    stands = [(s["standing"], s["choice_waits"], s["state"], s["note"]) for s in (h.ok("GET", f"/api/tasks/{x}/status") for x in (t, page))]
    check(stands[0] == stands[1] and not stands[0][1], "it stands as after the same choice on the page", str(stands))
    status, said = h.goes_in(t)
    code, _, why = run(h, "keep", t, "mine")
    check(status == 200 and code == 1 and "this task is finished already: there is nothing to choose in it" in why, "of a finished task it says so", f"{said} {why}")

    d.project(("notes.txt",))
    t = h.new_task(d.p, "writenow own.txt one", title="Two versions", mode="accept-edits", start=True)
    h.wait(t, lambda v: v["turns"] and idle(v))
    (d.copy(t) / "notes.txt").unlink()
    (d.repo / "notes.txt").write_text("project\n"); d.commit()
    run(h, "update", t)
    shown = waits(h, t, "where the task removed it")
    check(f"""
Its update waits for you to choose which version to keep:
  notes.txt
    The project has a newer version of this file. This task removed it.
    mine   the project's side: the file is back, with the change in it.
    agent  this task's side: the file stays removed. The project's change is then in no file.
  A changed version that is not kept can still be had from the task's conversation on the page.
  Keep, for example: workroom task keep {t} mine
""" in shown, "the whole block says whose side each word keeps", shown)

    d.project((DASH, "both.txt"))
    t = h.new_task(d.p, "writenow both.txt task", title="Two versions", mode="accept-edits", start=True)
    h.wait(t, lambda v: v["turns"] and idle(v))
    (d.copy(t) / DASH).write_text("task\n")
    (d.repo / "both.txt").write_text("project\n"); git(d.repo, "rm", "-q", "--", DASH); d.commit()
    h.ok("POST", f"/api/projects/{d.p}/pause", {})
    run(h, "update", t)
    check(d.open(t) == [DASH, "both.txt"], "one file waits for a choice and one for the agent", str(d.open(t)))
    code, out, why = run(h, "keep", t, "agent")
    check(code == 0 and "Your choice is kept. The agent has not gone on with the other files yet: the project" in out and "is paused" in out
          and d.open(t) == ["both.txt"], "a choice is kept where the agent cannot be started, and keep says both", out + why)
    h.ok("POST", f"/api/projects/{d.p}/pause", {"paused": False})
    code, out, why = run(h, "update", t)
    check(code == 0 and len(h.wait(t, idle)["turns"]) == 2, "an update has the agent go on", out + why)

    w = Combining(base, others, "keep-turn")
    t = w.left_open(mine={"offer.docx": put("offer.docx", PRICE)}, theirs={"offer.docx": DATE})
    shown = waits(w.h, t, "after a turn that was to combine them")
    check("failed" not in shown and f"task keep {t} both\n" in shown and f"combine them: workroom task update {t}\n" in shown,
          "it is no failure, and its agent can still combine them", shown)
    code, _, why = run(w.h, "finish", t)
    check(code == 1 and WAITS in why and "--anyway" not in why, "finish does not offer --anyway", why)
    code, out, _ = run(w.h, "keep", t, "both")
    check(code == 0 and "You kept both versions of offer.docx" in out and WAITS not in out and run(w.h, "wait", t, "--timeout", 20)[0] != 3,
          "one word keeps both", out)
