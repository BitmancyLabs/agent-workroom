"""The flow check's `venv_links` part, in a Workroom of its own: `flow.py WORKROOM --only venv_links` runs it alone.
What the parts share is in flowlib.py."""
import os, pathlib, signal
from flowlib import answer_all, check, new_repo, says, Workroom


def venv_links(base, others):
    """A program environment the agent made (a Python `.venv`: links to the system's Python and to each other) comes
    back to the task's folder whole, so the next sandbox, after Workroom restarts, gets it working; a link that leads
    out of the work copy does not come back."""
    try:
        home, repo = base / "h-venv", new_repo(base / "repo-venv")
        h = Workroom(home, {"WORKROOM_RULES_COMMANDS": "allow", "WORKROOM_RULES_EDITS": "allow"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = h.new_task(project, "\n".join([
            "bash mkdir -p env/bin env/lib && ln -s /usr/bin/python3 env/bin/python && ln -s python env/bin/python3 && ln -s lib env/lib64 && echo MADE",
            "bash ln -s /etc/hostname away.txt && ln -s ../../outside up.txt && echo LINKED",
        ]), title="Venv links", start=True)
        v = answer_all(h, t)
        wt = pathlib.Path(v["task"]["worktree"])
        made = {p: os.readlink(wt / p) if (wt / p).is_symlink() else None for p in ("env/bin/python", "env/bin/python3", "env/lib64")}
        check(made == {"env/bin/python": "/usr/bin/python3", "env/bin/python3": "python", "env/lib64": "lib"},
              "the environment's links come back to the task's folder: to the system's Python and to each other", str(made))
        away = [p for p in ("away.txt", "up.txt") if os.path.lexists(wt / p)]
        check(away == [], "a link that leads out of the work copy does not come back", str(away))

        # A new sandbox (Workroom restarted) is handed the task's folder again: the environment runs.
        h.kill(signal.SIGTERM)
        h.start()
        h.prompt(t, "bash env/bin/python3 -c 'print(6 * 7)' && echo VENV-RAN")
        v = answer_all(h, t)
        said = "\n".join(says(v)) + "\n" + "\n".join(str(e["data"]) for e in v["events"] if e["kind"] in ("tool_result", "tool"))
        check("42" in said and "VENV-RAN" in said, "after a restart the agent's environment runs in the new sandbox", said[-600:])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the venv link checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
