"""A rehearsal of the update: a data folder that an older Workroom wrote, opened by the new one, and the way back.

    python3 tests/install/update_rehearsal.py --old PROGRAM --old-tests FOLDER --new PROGRAM
    python3 tests/install/update_rehearsal.py --list      # the commits to rehearse from (older_builds.txt)

FOLDER is crates/workroom/tests of the old program's own commit: each side is spoken to with the helpers of its own
time. They read the program from the command line as they are imported, so each side is a process of its own. When a
check fails the exit code is 1, and the data folder is left and named. FLOW_FOLDER says where it is made (/var/tmp)."""
import argparse
import contextlib
import json
import os
import pathlib
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
TESTS = HERE.parents[1] / "crates" / "workroom" / "tests"
# How many seconds one side may take: many times what it needs.
LIMIT = 300
failed = []


def check(ok, what, seen=""):
    seen = " ".join(str(seen).split())
    print(("ok     " if ok else "FAILED ") + what + (f"  [{seen[:600]}]" if seen else ""), flush=True)
    if not ok:
        failed.append(what)


def older_builds(text):
    """The lines of older_builds.txt: (commit, database version, why)."""
    found = []
    for n, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        m = re.fullmatch(r"([0-9a-f]{64}) (\d+) (\S.*)", line)
        if not m:
            raise ValueError(f"line {n} is not `COMMIT VERSION WHY` with the commit's 64 characters: {line!r}")
        found.append((m[1], int(m[2]), m[3]))
    if not found:
        raise ValueError("it names no commit")
    return found


class TookTooLong(BaseException):
    """Not an Exception, so that no `tried` takes it for one failed check and goes on."""


@contextlib.contextmanager
def tried(what):
    """What goes wrong inside is a failed check with its words, and the checks after it still run."""
    try:
        yield
    except (Exception, SystemExit) as e:
        check(False, what, f"{type(e).__name__}: {e} {getattr(e, 'stderr', None) or ''}")


class Side:
    """One program with the data folder, spoken to with `lib`, the flowlib.py of its own commit."""

    def __init__(self, lib, folder):
        self.lib, self.folder, self.home = lib, folder, folder / "home"
        self.kept = folder / "old-side.json"
        self.h = lib.Workroom(self.home)

    def run(self, *words):
        r = subprocess.run([self.lib.WORKROOM, *words, "--home", str(self.home)], env=self.h.env, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def begin(self):
        code, said = self.run("consent", "accept", self.lib.CONSENT)
        check(code == 0, f"\"Before you start\" is accepted with the number {self.lib.CONSENT}", said if code else "")
        self.h.start()
        status, health = self.h.call("GET", "/api/health")
        bad = {k: v for k, v in health.get("checks", {}).items() if v[0].get("status") == "fail"}
        check(status == 200 and not bad, "it opens the data folder and is healthy", f"{status} {bad or ''}")

    def stop(self):
        self.h.proc.send_signal(signal.SIGTERM)
        self.h.proc.wait(60)

    def version(self):
        """The database's version, read while Workroom runs, so that this reader leaves its files as they are."""
        with contextlib.closing(sqlite3.connect(self.home / "workroom.db")) as c:
            return c.execute("PRAGMA user_version").fetchone()[0]

    def copies(self):
        return sorted(p.name for p in (self.home / "database-copies").glob("*.db"))

    def seen(self, task):
        """A task's title and state, and its words: what it was made with, which is all that one not started has, then
        what was said in it."""
        v = self.h.task(task)
        return {"id": task, "title": v["task"]["title"], "state": v["task"]["state"],
                "words": [["made with", v["task"]["prompt"]]]
                + [[e["kind"], e["data"].get("text", "")] for e in v["events"] if e["kind"] in ("prompt", "say")]}

    def as_they_were(self, old):
        """The four tasks are as the old side left them. Of the one with the open question only the turn was cut: it may
        have ended, or go on and ask anew, but nothing waits for an answer to the question from before."""
        for name, was in old["tasks"].items():
            with tried(f"the task \"{name}\" is there"):
                now, cut = self.seen(was["id"]), name == "Open question"
                check(now["title"] == was["title"] and (cut or now["state"] == was["state"]),
                      f"the task \"{name}\" has its title and state", f"{now['title']}: {now['state']}, was {was['state']}")
                words = now["words"][:len(was["words"])] if cut else now["words"]
                check(words == was["words"], f"the task \"{name}\" has all its words",
                      f"{len(words)} of {len(was['words'])}" + ("" if words == was["words"] else f": {words}, was {was['words']}"))
        with tried("the open question no longer waits"):
            task = old["tasks"]["Open question"]["id"]
            asks = [p["id"] for p in self.h.task(task)["permissions"]]
            asks += [w["permission_id"] for w in self.h.ok("GET", "/api/state")["waiting"]]
            check(old["question"] not in asks, "nothing waits for an answer to the question from before", f"question {old['question']}, now open {asks}")
            v = self.lib.answer_all(self.h, task)
            check(v["task"]["state"] == "idle", "its task is at rest, or goes on and comes to rest", v["task"]["state"])

    def old(self):
        with tried("the old side writes its data folder"):
            self.begin()
            lib, h = self.lib, self.h
            project = h.ok("POST", "/api/projects", {"path": str(lib.new_repo(self.folder / "repo"))})["id"]
            make = lambda title, prompt, start=True: h.new_task(project, prompt, title=title, start=start)
            tasks = {"Finished": make("Finished", "write finished.txt one")}
            lib.answer_all(h, tasks["Finished"])
            lib.until(lambda: h.finish(tasks["Finished"])[0] == 200, "Finish to go through")
            h.wait(tasks["Finished"], lambda v: v["task"]["state"] == "merged")
            tasks["At rest"] = make("At rest", "write rest.txt one")
            lib.answer_all(h, tasks["At rest"])
            tasks["Not started"] = make("Not started", "say first answer", start=False)
            tasks["Open question"] = make("Open question", "bash echo hi")
            asked = h.wait(tasks["Open question"], lambda v: v["permissions"])["permissions"][0]["id"]
            old = {"tasks": {name: self.seen(t) for name, t in tasks.items()}, "question": asked,
                   "version": self.version(), "copies": self.copies()}
            h.kill()
            # A line that the kill cut in the middle is no entry.
            record = (self.home / "record" / "ledger.ndjson").read_bytes()
            (self.folder / "record-before.ndjson").write_bytes(record[:record.rfind(b"\n") + 1])
            self.kept.write_text(json.dumps(old, indent=1))
            check(all(t["words"][0][1] and (len(t["words"]) > 1 or name == "Not started") for name, t in old["tasks"].items()) and record,
                  "the old side made four tasks and was killed", {n: t["state"] for n, t in old["tasks"].items()})

    def new(self):
        old, h, lib = json.loads(self.kept.read_text()), self.h, self.lib
        self.begin()
        self.as_they_were(old)
        made, now, was = [], None, old["version"]
        with tried("the copy of the database"):
            now = self.version()
            made = [c for c in self.copies() if c not in old["copies"]]
            # A start also copies when it only adds a table or a column, which changes no version: the record says so.
            said = [c for e in h.entries("database.change") if (c := e["detail"]["copy"]) not in old["copies"]]
            seen = f"version {was}, now {now}; copies {made}, in the record {said}"
            if now != was:
                check(len(made) == 1 and made[0].endswith(f"-v{was}.db") and said == made, "a copy of the database was kept where its version changed", seen)
            else:
                check(made == said, "no copy of the database was kept without a change", seen)
        rest, first = (old["tasks"][name]["id"] for name in ("At rest", "Not started"))
        with tried("a follow-up works"):
            h.ok("POST", f"/api/tasks/{rest}/prompt", {"text": "say went on"})
            h.wait(rest, lambda v: lib.idle(v) and "went on" in lib.says(v))
            check(True, "a follow-up works")
        with tried("Finish works"):
            status, said = h.goes_in(rest)
            check(status == 200 and (self.folder / "repo" / "rest.txt").exists(), "Finish works", status if status == 200 else said)
        with tried("a first start works"):
            h.ok("POST", f"/api/tasks/{first}/start")
            h.wait(first, lambda v: lib.idle(v) and "first answer" in lib.says(v))
            check(True, "a first start works")
        self.stop()
        with tried("the record is intact"):
            code, said = self.run("record", "verify")
            check(code == 0, "`workroom record verify` says that the record is intact", said)
            before = (self.folder / "record-before.ndjson").read_bytes()
            now_in_it = (self.home / "record" / "ledger.ndjson").read_bytes()
            check(before and now_in_it.startswith(before), "every entry that the old side wrote is still in it", f"{len(before.splitlines())} entries")
        if not made:
            check(now == was, "the way back is not needed: the database was not changed" if now == was else "the way back needs a copy, and there is none")
            return
        code, said = self.run("database", "put-back", made[0], "--yes")
        check(code == 0, "`workroom database put-back` goes back to the copy", said)
        if code == 0:
            (self.folder / "went-back").touch()

    def back(self):
        old = json.loads(self.kept.read_text())
        self.begin()
        check(self.version() == old["version"], "the database has the old version again", old["version"])
        self.as_they_were(old)
        self.stop()


def side(which, program, tests, folder):
    sys.argv = [sys.argv[0], program]
    sys.path.insert(0, tests)
    import flowlib

    def late(_signal, _frame):
        raise TookTooLong(f"it did not end within {LIMIT} seconds")
    signal.signal(signal.SIGALRM, late)
    signal.alarm(LIMIT)
    one = Side(flowlib, pathlib.Path(folder))
    what = f"the {which} side goes to its end"
    try:
        with tried(what):
            getattr(one, which)()
    except TookTooLong as e:
        check(False, what, e)
    finally:
        signal.alarm(0)
        if one.h.proc and one.h.proc.poll() is None:
            one.h.kill()
    return 1 if failed else 0


def rehearse(old, old_tests, new):
    # A short name: the sockets that Workroom makes in its data folder must have paths of under 108 characters.
    folder = pathlib.Path(tempfile.mkdtemp(prefix="update-", dir=os.environ.get("FLOW_FOLDER") or "/var/tmp")).resolve()

    def went_well(which, program, tests):
        print(f"--- {which}: {program}", flush=True)
        return subprocess.run([sys.executable, __file__, "--side", which, program, tests, str(folder)]).returncode == 0
    well = went_well("old", old, old_tests)
    if well:
        well = went_well("new", new, str(TESTS))
        if (folder / "went-back").exists():
            well = went_well("back", old, old_tests) and well
    if not well:
        print(f"update_rehearsal: FAILED; the data folder is left in {folder}")
        return 1
    shutil.rmtree(folder, ignore_errors=True)
    print("update_rehearsal: every check held")
    return 0


def main():
    if sys.argv[1:2] == ["--side"]:
        return side(*sys.argv[2:])
    p = argparse.ArgumentParser(description="Rehearse the update from an older Workroom, and the way back.")
    p.add_argument("--list", action="store_true", help="print the commits to rehearse from, one on a line")
    for name in ("--old", "--old-tests", "--new"):
        p.add_argument(name, type=lambda path: str(pathlib.Path(path).resolve(strict=True)))
    a = p.parse_args()
    if a.list:
        try:
            print("\n".join(commit for commit, _, _ in older_builds((HERE / "older_builds.txt").read_text())))
        except ValueError as e:
            raise SystemExit(f"older_builds.txt: {e}")
        return 0
    if not (a.old and a.old_tests and a.new):
        p.error("it takes --old, --old-tests and --new, or --list")
    return rehearse(a.old, a.old_tests, a.new)


if __name__ == "__main__":
    sys.exit(main())
