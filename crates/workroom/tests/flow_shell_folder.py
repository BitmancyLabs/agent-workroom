"""The flow check's `shell_folder` part, in a Workroom of its own: `flow.py WORKROOM --only shell_folder` runs it alone.
What the parts share is in flowlib.py."""
from flowlib import answer_all, check, git, new_repo, says, Workroom


# fits: crates/agent/src/kinds.rs crates/agent/src/wall.rs
# seconds: 4
def shell_folder(base, others):
    """Claude Code leaves an empty `.claude` folder where its next command starts. A project with a folder of parts,
    each of which a build takes for a part of the project, never gets one more: also after a command that ended in that
    folder, during the turn and after it, a command that lists the parts sees the project's own."""
    h = Workroom(base / "h-shell").start(); others.append(h)
    repo = new_repo(base / "repo-shell")
    for part in ("one", "two"):
        (repo / "crates" / part).mkdir(parents=True); (repo / "crates" / part / "part.txt").write_text(part)
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "parts")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    top = "$(git rev-parse --show-toplevel)"
    t = h.new_task(p, f"shell cd crates && ls -A\nshell ls -A {top}/crates\nshell pwd; ls -A {top}/crates {top}/crates/one", title="Parts", start=True)
    heard = [x for x in says(answer_all(h, t)) if x.startswith("the shell printed: ")]
    work = next((base / "h-shell" / "sessions").glob("*/work"))
    check(heard[:2] == ["the shell printed: one\ntwo"] * 2 and heard[2].startswith(f"the shell printed: {work}\n")
          and ".claude" not in heard[2],
          "a command sees only the project's own folders, also after one that ended in another folder, and starts at the top of the work copy",
          str(heard))
    check(sorted(x.name for x in (work / "crates").iterdir()) == ["one", "two"], "and nothing is left in the project's folders after the turn",
          str(sorted((work / "crates").iterdir())))
