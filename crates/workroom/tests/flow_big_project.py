"""The flow check's `big_project` part, in a Workroom of its own: `flow.py WORKROOM --only big_project` runs it alone.
What the parts share is in flowlib.py. A copy that is too big is `big_copy`'s."""
# fits: crates/workroom/src/copy_size.rs crates/workroom/src/engine/sandbox_room.rs crates/workroom/src/engine/big_copy.rs
import json, os, pathlib, signal
from flowlib import answer_all, check, git, idle, new_repo, Workroom

MB = 1 << 20
# The room beside a project's own files, in place of 4 GiB (a debug build reads it).
BESIDE = 6 * MB


# seconds: 14
def big_project(base, others):
    """An agent and a check work in a project whose own files are more than the room there is beside them, and what a turn
    adds counts as the project's own once it is in. Builds beyond that room are cleared, unless the person allows more.
    Where the disk has no room for such a copy, the task says so before one is made."""
    home, repo = base / "h-big-project", new_repo(base / "repo-big-project")
    (repo / ".gitignore").write_text("target/\n")
    (repo / "Cargo.toml").write_text("[package]\n")
    (repo / "film.mov").write_bytes(os.urandom(15 * MB))
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a big project")
    h = Workroom(home, {"WORKROOM_TEST_COPY_BESIDE_BYTES": str(BESIDE), "WORKROOM_TEST_FREE_BYTES": str(1 << 50)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "test -s film.mov && echo 1 passed", "fix_rounds": 0})
    notes = lambda v, key: [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get(key) is not None]
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]

    def again():
        h.kill(signal.SIGTERM); h.start()

    def turn(t, text):
        n = len(h.task(t)["turns"])
        h.prompt(t, text)
        answer_all(h, t)
        return h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    t = h.new_task(project, "writenow a.txt one", title="In a big project", mode="accept-edits", start=True)
    v = h.wait(t, lambda v: idle(v) and checks(v), secs=60)
    wt = pathlib.Path(v["task"]["worktree"])
    check(v["turns"][-1]["state"] == "done" and (wt / "a.txt").is_file() and checks(v)[-1]["state"] == "passed" and not notes(v, "too_big"),
          "an agent and a check work in a project bigger than the room beside it", json.dumps(checks(v))[:400])

    # What changes in the second turn is more than what the sandbox was made for, 15 MB and 6: the first turn's file is
    # the project's own by then.
    turn(t, f"bash head -c {5 * MB} /dev/urandom > one.bin")
    v = turn(t, f"bash for f in film.mov one.bin two.bin; do head -c {5 * MB} /dev/urandom > $f.new && mv $f.new $f; done; head -c {15 * MB} /dev/urandom > film.mov")
    sizes = {n: (wt / n).stat().st_size // MB if (wt / n).exists() else None for n in ("film.mov", "one.bin", "two.bin")}
    check(sizes == {"film.mov": 15, "one.bin": 5, "two.bin": 5} and not notes(v, "error"),
          "what a turn brought in is the project's own for the next, so all of it comes back", str(sizes))

    build = f"mkdir -p target/debug/.fingerprint/app-1 target/debug/deps target/debug/incremental/app-1/s-a && echo x > target/debug/.fingerprint/app-1/dep && echo x > target/debug/.cargo-lock && head -c {4 * MB} /dev/zero > target/debug/incremental/app-1/s-a/cache.bin"
    turn(t, "bash " + build + f" && head -c {4 * MB} /dev/zero > target/debug/deps/lib")
    again()
    cleared = notes(turn(t, "cat a.txt"), "cleared")
    check(cleared and cleared[-1]["cleared"] == ["target/debug/incremental"], "builds beyond the room beside it are cleared, the caches first", json.dumps(cleared)[:400])

    h.ok("POST", "/api/settings", {"key": "machine.copy_size", "value": "1"})
    turn(t, "bash " + build)
    again()
    v = turn(t, "cat a.txt")
    check(len(notes(v, "cleared")) == len(cleared) and (wt / "target/debug/incremental/app-1/s-a/cache.bin").is_file(),
          "a size the person set holds the builds as well", json.dumps(notes(v, "cleared"))[:400])

    h.env["WORKROOM_TEST_FREE_BYTES"] = str(1024 * MB)
    again()
    late = h.new_task(project, "writenow b.txt two", title="No room", mode="accept-edits")
    status, said = h.call("POST", f"/api/tasks/{late}/start")
    check(status == 409 and "which is 15 MB, and the disk with Workroom's data has too little room" in said["error"] and not (home / "worktrees" / f"t{late}").exists(),
          "with no room on the disk for the copy, the task says so and none is made", f"{status} {said}")
    n = len(h.task(t)["turns"])
    status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "cat a.txt"})
    shares = status == 200  # A disk whose files share blocks (Btrfs, XFS) has room for the sandbox's copy all the same.
    if shares:
        h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    check(shares or status == 409 and "which is 25 MB, and the disk with Workroom's data has too little room" in said["error"],
          "nor is a sandbox filled that the disk has no room for", f"{status} {said}")
