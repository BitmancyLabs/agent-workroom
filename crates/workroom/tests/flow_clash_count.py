"""The flow check's `clash_count` part, in a Workroom of its own: `flow.py WORKROOM --only clash_count` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/worktree/src/before_update.rs crates/worktree/src/online.rs crates/workroom/src/task_cli/said.rs
import json, subprocess
from flowlib import check, git, idle, WORKROOM
from flow_documents import BOTH, DATE, Desk, PRICE, put, START

NOTHING = {"newer": False, "count": 0, "files": [], "more": False}


# seconds: 25
def clash_count(base, others):
    """How many files of a task clash with the newest version of its project, before anyone presses Update: in a repository
    and in a plain folder, where what the person changed counts at once. Not a file a command writes, not what fits, and
    nothing once the task is updated or finished. Asking starts nothing, saves nothing and is in no record."""
    d = Desk(base, others, "clash-count")
    h = d.h
    now = lambda t: h.ok("GET", f"/api/tasks/{t}/clashes")
    names = lambda t: (now(t)["newer"], now(t)["count"], now(t)["files"])
    lines = lambda n, said: "".join(f"{said if i == n else f'line {i}'}\n" for i in range(9)).encode()

    def shown(t):
        r = subprocess.run([WORKROOM, "task", "show", str(t)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]}, text=True, capture_output=True, timeout=60)
        return next((l.strip() for l in r.stdout.splitlines() if "Clashes:" in l), r.stderr)

    # A repository: a text both changed in one place, a document, a text changed in two places, and a built file.
    start = {"list.txt": lines(4, "start"), "offer.docx": START, "terms.txt": lines(99, ""), "built.txt": b"start\n"}
    folder, p = d.project(start, False)
    h.ok("POST", f"/api/projects/{p['id']}/made-files", {"files": "built.txt", "command": "true"})
    t = d.task(p, "Winter offer", [put("list.txt", lines(4, "task")), put("offer.docx", PRICE), put("terms.txt", lines(1, "task")), put("built.txt", b"task\n")])
    before = now(t)
    for name, data in {"list.txt": lines(4, "newer"), "offer.docx": DATE, "terms.txt": lines(7, "newer"), "built.txt": b"newer\n"}.items():
        (folder / name).write_bytes(data)
    unsaved = now(t)
    git(folder, "add", "-A"); git(folder, "commit", "-q", "-m", "newer")
    had = (len(h.task(t)["events"]), len(h.written()), git(folder, "count-objects", "-v"))
    first, again = now(t), now(t)
    check(before == unsaved == NOTHING, "with nothing newer in the project nothing is said", json.dumps([before, unsaved]))
    check(first == again == {"newer": True, "count": 2, "files": ["list.txt", "offer.docx"], "more": False},
          "what both changed in one place, and a document both changed, count; what fits and what a command writes do not", json.dumps([first, again]))
    check(shown(t) == "Clashes: 2 files with the project's newest version: list.txt, offer.docx", "on the command line too", shown(t))
    check(had == (len(h.task(t)["events"]), len(h.written()), git(folder, "count-objects", "-v")) and idle(h.task(t)), "asking starts nothing, saves nothing and leaves no word", str(had))

    h.ok("POST", f"/api/projects/{p['id']}/made-files", {"files": "", "command": ""})
    check(names(t) == (True, 3, ["built.txt", "list.txt", "offer.docx"]), "a file no command writes any more counts", json.dumps(now(t)))
    v = d.update(t)
    met = next(e["detail"]["conflicts"] for e in h.entries("task.update"))
    check(sorted(met) == ["built.txt", "list.txt", "offer.docx"] and now(t) == NOTHING, "an update meets the same files, and nothing is said while they are combined", json.dumps([met, now(t), v["task"]["note"]]))

    # A plain folder: what the person changes there counts though nothing saved it.
    folder, p = d.project({"offer.docx": START, "menu.txt": lines(4, "start")}, True)
    t = d.task(p, "Spring menu", [put("offer.docx", PRICE), put("menu.txt", lines(1, "task"))])
    before = now(t)
    (folder / "menu.txt").write_bytes(lines(7, "mine"))
    fits, said = names(t), shown(t)
    (folder / "offer.docx").write_bytes(DATE)
    clash = names(t)
    saved = len(h.entries("folder.save"))
    check(before == NOTHING and fits == (True, 0, []) and said == "Clashes: none with the project's newest version" and clash == (True, 1, ["offer.docx"]),
          "in a plain folder a change of the person's counts at once", json.dumps([before, fits, said, clash]))
    (folder / "offer.docx").write_bytes(PRICE)
    same = names(t)
    (folder / "offer.docx").write_bytes(BOTH)
    check(same == (True, 0, []) and names(t) == clash and len(h.entries("folder.save")) == saved, "and again when they change it back, with nothing saved for it", json.dumps([same, names(t)]))
    (folder / "offer.docx").write_bytes(START)
    status, done = h.finish(t)
    check(status == 200 and now(t) == NOTHING, "of a finished task nothing is said", json.dumps([done, now(t)])[:400])

    chat = h.ok("POST", "/api/chats", {"prompt": "say hello"})
    check(now(chat["id"]) == NOTHING and h.call("GET", "/api/tasks/9999/clashes")[0] == 404, "nor of a quick chat", json.dumps(now(chat["id"])))
