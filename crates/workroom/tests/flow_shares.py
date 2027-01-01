"""The flow check's `shares` part, in a Workroom of its own: `flow.py WORKROOM --only shares` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, shutil
from flowlib import answer_all, check, idle, new_repo, says, Workroom


# seconds: 3
def shares(base, others):
    """An agent asks to read a folder it cannot see (`ask_for_folder`); nothing is shown to it until the person picks
    the folder and allows it, on a card, for the task or for every task of the project. Then it is shown read-only at
    /opt/ref/NAME from the task's next turn, which starts by itself with a message that says where. A folder the rules
    on binds refuse cannot be shared, a share whose folder was swapped for a link is left out, and a share taken back
    is gone from the next turn. The person can share a folder unasked too. Every step is in the record."""
    h = Workroom(base / "h-shares").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-shares-a"))})["id"]
    other = new_repo(base / "fleet-tools")
    (other / "README.txt").write_text("words of the other project\n")
    h.ok("POST", "/api/projects", {"path": str(other)})
    notes = base / "shared-notes"
    notes.mkdir()
    (notes / "plan.txt").write_text("the plan in the notes\n")

    def turn(t, text):
        before = len(says(h.task(t)))
        h.prompt(t, text)
        return answer_all(h, t)["events"] and says(h.task(t))[before:]

    t = h.new_task(pa, "say ready", start=True, title="Flesh out agents")
    h.wait(t, idle)

    # The agent asks; it is told the same whatever it named, and sees nothing yet.
    said = turn(t, "wr ask_for_folder " + json.dumps({"what": "the fleet-tools repository", "why": "to match its agent fields"}))
    asks = h.ok("GET", "/api/state")["shares"]
    check(any("Asked as #" in x and "/opt/ref/" in x for x in said) and len(asks) == 1 and asks[0]["task_id"] == t
          and asks[0]["offered"] == str(other.resolve()) and asks[0]["from_title"] == "Flesh out agents"
          and h.entries("share.ask")[-1]["actor"].startswith("agent:"),
          "an agent's ask waits for the person, offering the project it named; the agent is told only that it asked",
          json.dumps([said, asks])[:800])
    said = turn(t, "cat /opt/ref/fleet-tools/README.txt")
    check(any("could not read" in x for x in said), "before the person allows it, nothing is shown", str(said))
    said = turn(t, "argv")
    check(said and "--add-dir" not in " ".join(said), "with nothing shared, no folder is added to the program's working folders", str(said)[-300:])

    # What cannot be shared is refused on the card, and the ask still waits.
    sid = asks[0]["id"]
    refused = [h.call("POST", f"/api/shares/{sid}/allow", {"folder": f}) for f in
               ["", "relative/path", str(base / "not-there"), str(h.home), str(h.home / "worktrees")]]
    check(all(s == 400 for s, _ in refused) and "data folder" in refused[3][1].get("error", "")
          and len(h.ok("GET", "/api/state")["shares"]) == 1,
          "an empty, relative or missing folder and Workroom's own data folder are refused", json.dumps(refused)[:800])

    # Allowed for this task: its next turn starts by itself and reads it, read-only.
    before = len(h.task(t)["events"])
    took = h.ok("POST", f"/api/shares/{sid}/allow", {"folder": str(other), "for": "task"})
    v = h.wait(t, lambda v: idle(v) and len(v["events"]) > before + 2)
    told = [e for e in v["events"][before:] if e["kind"] == "user" or "I shared" in json.dumps(e["data"])]
    check(took["at"] == "/opt/ref/fleet-tools" and took["told"] is True and told
          and h.ok("GET", "/api/state")["shares"] == []
          and h.entries("share.allow")[-1]["actor"] == "person"
          and h.entries("share.allow")[-1]["detail"]["folder"] == str(other.resolve()),
          "the person allows it on the card; the task is sent a message that says where, by the person, on the record",
          json.dumps([took, told])[:800])
    said = turn(t, "cat /opt/ref/fleet-tools/README.txt\nbash touch /opt/ref/fleet-tools/written\ncat /opt/ref/fleet-tools/.git/HEAD")
    check(any("words of the other project" in x for x in said) and not (other / "written").exists()
          and any("ref: refs/heads/" in x for x in said),
          "from its next turn the agent reads the folder at /opt/ref/NAME, and cannot write to it", str(said))
    listed = h.ok("GET", f"/api/tasks/{t}/shares")["shares"]
    check([(x["at"], x["scope"], x["there"]) for x in listed] == [("/opt/ref/fleet-tools", "task", True)],
          "the task's details list the folder it is shown", str(listed))

    # Another task of the project does not see a folder shared with one task; one shared with the project, it does.
    t2 = h.new_task(pa, "cat /opt/ref/fleet-tools/README.txt", start=True, title="Second")
    v2 = answer_all(h, t2)
    check(any("could not read" in x for x in says(v2)), "a folder shared with one task is not shown to another", str(says(v2)))
    st, bad = h.call("POST", "/api/shares", {"project_id": pa, "folder": os.environ.get("HOME", "/root")})
    added = h.ok("POST", "/api/shares", {"project_id": pa, "folder": str(notes), "what": "the plan"})
    said = turn(t2, "cat /opt/ref/shared-notes/plan.txt")
    proj = h.ok("GET", f"/api/projects/{pa}/shares")["shares"]
    check(st == 400 and "cannot be shared" in bad.get("error", "") and any("the plan in the notes" in x for x in said)
          and [x["at"] for x in proj] == ["/opt/ref/shared-notes"] and h.entries("share.add")[-1]["actor"] == "person",
          "a private folder of the home folder is refused; a folder the person shares with the project is shown to its tasks",
          json.dumps([st, bad, said, proj])[:800])

    # A share whose folder was swapped for a link is left out, not followed.
    shutil.rmtree(notes)
    os.symlink(h.home, notes)
    said = turn(t2, "cat /opt/ref/shared-notes/workroom.db")
    check(any("could not read" in x for x in said), "a shared folder swapped for a link elsewhere is not shown", str(said))

    # Taken back: gone from the next turn.
    h.ok("POST", f"/api/shares/{took['share']}/remove")
    said = turn(t, "cat /opt/ref/fleet-tools/README.txt")
    st, again = h.call("POST", f"/api/shares/{took['share']}/remove")
    check(any("could not read" in x for x in said) and st == 409 and h.entries("share.remove")[-1]["actor"] == "person",
          "a share the person takes back is gone from the task's next turn", str(said))

    # Allowed while a turn runs: that turn's sandbox does not hold the folder, so the message that says where waits
    # for the turn to end, is never given to it, and starts the next turn, which reads the folder.
    turn(t, "wr ask_for_folder " + json.dumps({"what": "the fleet-tools repository again", "why": "to read it"}))
    sid = h.ok("GET", "/api/state")["shares"][0]["id"]
    n, turns_before = len(h.task(t)["events"]), len(h.task(t)["turns"])
    h.prompt(t, "waitfor go\ncat README.md\nsay slept through")
    h.wait(t, lambda v: v["task"]["state"] == "working")
    h.ok("POST", f"/api/shares/{sid}/allow", {"folder": str(other), "for": "task"})
    # The allow must land while the turn waits, before its next tool call ends (where a message would go in).
    check(h.task(t)["task"]["state"] == "working" and not any("cat README.md" in x for x in says(h.task(t))),
          "the folder is allowed while the turn runs, before its next tool call", str(says(h.task(t))[-2:]))
    h.go(t)
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= turns_before + 2, secs=60)
    told = [e["data"] for e in v["events"][n:] if e["kind"] == "prompt" and "I shared" in e["data"].get("text", "")]
    check(len(told) == 1 and not told[0].get("steered") and "slept through" in says(v),
          "a folder allowed while a turn runs is said to the agent only after that turn, never into it", json.dumps(told)[:600])
    said = turn(t, "cat /opt/ref/fleet-tools/README.txt")
    check(any("words of the other project" in x for x in said), "and the next turn reads it", str(said))
    said = turn(t, "argv")
    check(any("--add-dir /opt/ref --" in x for x in said),
          "and /opt/ref is one of the program's working folders, so its file tools may read there", str(said)[-300:])
    h.ok("POST", f"/api/shares/{h.entries('share.allow')[-1]['detail']['share']}/remove")

    # Said no to: the ask goes, nothing is shown, and the agent is not sent anything.
    turn(t, "wr ask_for_folder " + json.dumps({"what": "the notes", "why": "to read the plan", "for": "project"}))
    sid = h.ok("GET", "/api/state")["shares"][0]["id"]
    n = len(h.task(t)["events"])
    h.ok("POST", f"/api/shares/{sid}/decline")
    st, late = h.call("POST", f"/api/shares/{sid}/allow", {"folder": str(other)})
    check(h.ok("GET", "/api/state")["shares"] == [] and st == 409 and h.entries("share.decline")[-1]["actor"] == "person"
          and idle(h.task(t)) and not [e for e in h.task(t)["events"][n:] if e["kind"] == "user"],
          "an ask the person says no to is gone, cannot be allowed after, and starts no turn", json.dumps(late)[:300])

    # A path the agent guesses inside a project of another organization is not offered, also when that project's folder
    # is reached through a link by now.
    h.ok("POST", "/api/orgs", {"name": "Apart"})
    away = new_repo(base / "apart-press")
    h.ok("POST", "/api/projects", {"path": str(away), "org": "apart"})
    plain = base / "of-no-project"
    plain.mkdir()

    def offered(path):
        turn(t, "wr ask_for_folder " + json.dumps({"what": "the letters", "why": "to read them", "path": str(path)}))
        ask = h.ok("GET", "/api/state")["shares"][0]
        h.ok("POST", f"/api/shares/{ask['id']}/decline")
        return ask["offered"]

    first = [offered(plain), offered(away)]
    away.rename(base / "apart-moved")
    os.symlink(base / "apart-moved", away)
    check(first == [str(plain.resolve()), ""] and offered(away) == "",
          "a guessed folder is offered, but not one of another organization's project, by its own path or through a link", str(first))
