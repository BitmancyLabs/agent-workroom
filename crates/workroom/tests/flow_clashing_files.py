"""The flow check's `clashing_files` part, in a Workroom of its own: `flow.py WORKROOM --only clashing_files` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, git
from flow_documents import Desk, put, xlsx


# seconds: 25
def clashing_files(base, others):
    """A file the last finished tasks keep having to be combined in: named on the project's page from the third task on,
    with a task that is only offered. Not a file a command writes, not one the person wants to hear no more of, and not
    one that is gone. A spreadsheet in a plain folder is one too, and its agent is told to propose first."""
    d = Desk(base, others, "clashing")
    h = d.h
    def of(p):
        h.recorded()  # what clashed is found in the record
        return h.ok("GET", f"/api/projects/{p['id']}/clashes")["clash"]

    quiet = lambda p, file: h.ok("POST", f"/api/projects/{p['id']}/clashes/quiet", {"file": file})["clash"]

    # Each task writes both lists, and so does the project meanwhile.
    folder, p = d.project({"list.txt": b"start\n", "prices.txt": b"start\n"}, False)
    seen = []
    for n in (1, 2, 3):
        t = d.task(p, f"Entry {n}", [f"writenow list.txt task {n}", f"writenow prices.txt task {n}",
                                     f"onclash list.txt both {n}", f"oncombine writenow prices.txt both {n}"])
        for name in ("list.txt", "prices.txt"):
            (folder / name).write_text(f"project {n}\n")
        git(folder, "add", "-A"); git(folder, "commit", "-q", "-m", f"newer {n}")
        d.update(t)
        status, said = h.finish(t)
        assert status == 200, said
        seen.append(of(p))
    c = seen[2] or {}
    check(seen[:2] == [None, None] and (c.get("file"), c.get("tasks"), c.get("of")) == ("list.txt", 3, 3), "from the third finished task on the file is named, and one file only", json.dumps(seen))
    check("list.txt" in c.get("title", "") and "one small file for each entry" in c.get("prompt", "") and "before I say yes" not in c.get("prompt", ""), "a task is offered that takes the file apart", json.dumps(c))

    # A file the project has written by a command does not count.
    h.ok("POST", f"/api/projects/{p['id']}/made-files", {"files": "list.txt", "command": "true"})
    made = of(p)
    h.ok("POST", f"/api/projects/{p['id']}/made-files", {"files": "", "command": ""})
    check(made and made["file"] == "prices.txt" and of(p)["file"] == "list.txt", "a file a command writes is left out", json.dumps(made))

    # Not told again: that file in that project, also after a restart.
    said = quiet(p, "list.txt")
    quiet(p, "list.txt")
    h.kill(); h.start()
    check(said and said["file"] == "prices.txt" and of(p)["file"] == "prices.txt" and [e["detail"]["file"] for e in h.entries("project.clash_quiet")] == ["list.txt"],
          "a file the person wants to hear no more of is not named again, and another one is", json.dumps([said, of(p)]))
    bad = [h.call("POST", f"/api/projects/{p['id']}/clashes/quiet", b)[0] for b in ({}, {"file": ""}, {"file": 3})] + [h.call("GET", "/api/projects/999/clashes")[0]]
    check(bad == [400, 400, 400, 404], "what names no file is refused", str(bad))
    git(folder, "rm", "-q", "prices.txt"); git(folder, "commit", "-q", "-m", "taken apart")
    check(of(p) is None, "a file that is gone is not named", json.dumps(of(p)))

    # A spreadsheet the person and the tasks both change, in a folder with no git.
    folder, p = d.project({"budget.xlsx": xlsx(["Rent", "100"])}, True)
    for n in (1, 2, 3):
        t = d.task(p, f"Month {n}", [put("budget.xlsx", xlsx(["Rent", str(n)]))])
        (folder / "budget.xlsx").write_bytes(xlsx(["Rent", f"mine {n}"]))
        status, said = h.finish(t, choices={"budget.xlsx": "agent"})
        assert status == 200, said
    c = of(p) or {}
    check((c.get("file"), c.get("tasks")) == ("budget.xlsx", 3) and "Only propose it" in c.get("prompt", "") and "command" not in c.get("prompt", ""),
          "a spreadsheet in a plain folder is named too, and its agent is to propose, not to change it", json.dumps(c))

    (folder / "budget.xlsx").unlink()
    check(of(p) is None, "taken out of the folder it is not named any more, also before Workroom saved the folder again", json.dumps(of(p)))

    # It only says so: nothing was started or made for it, and it waits for nobody.
    st = h.ok("GET", "/api/state")
    check(len(st["tasks"]) == 6 and all(t["state"] == "merged" and not t["pending"] for t in st["tasks"]) and "clash" not in json.dumps(h.ok("GET", "/api/notices")).lower(),
          "no task, turn or notice comes of it by itself", json.dumps([[t["title"], t["state"]] for t in st["tasks"]]))
