"""The flow check's `project_controls` part, in a Workroom of its own: `flow.py WORKROOM --only project_controls` runs
it alone. What the parts share is in flowlib.py."""
import contextlib, json, sqlite3, time
from flowlib import check, idle, new_repo, until, Workroom


def project_controls(base, others):
    """What a person sets for a whole project, as a Claude project has it. New tasks: a task that chooses nothing runs
    with the project's model and thinking level, one that chooses keeps its choice, and an agent that is not offered
    is refused. Pause: the turn that runs stops, no task is made or started and no message goes until the person
    resumes it; resumed, a message goes again. Archive: the project's tasks are archived and it is held as a paused
    one; unarchive brings the project back with the tasks it took along, leaving one archived before still archived. Each change is one entry in the record."""
    h = Workroom(base / "h-controls").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-controls"))})["id"]
    other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-controls-b"))})["id"]

    # New tasks: the project's model and thinking level for a task that names none.
    st_bad, bad = h.call("POST", f"/api/projects/{p}/new-tasks", {"kind": "no-such-agent"})
    st_model, _ = h.call("POST", f"/api/projects/{p}/new-tasks", {"model": "not a model!"})
    st_none, _ = h.call("POST", f"/api/projects/{p}/new-tasks", {})
    set_ = h.ok("POST", f"/api/projects/{p}/new-tasks", {"model": "sonnet", "effort": "high"})
    plain = h.task(h.new_task(p, "say hi", title="Plain"))["task"]
    chosen = h.task(h.new_task(p, "say hi", title="Chosen", model="opus", effort="low"))["task"]
    elsewhere = h.task(h.new_task(other, "say hi", title="Elsewhere"))["task"]
    projects = {x["id"]: x for x in h.ok("GET", "/api/state")["projects"]}
    check(st_bad == 400 and "not \"no-such-agent\"" in bad.get("error", "") and st_model == 400 and st_none == 400
          and set_["task_model"] == "sonnet" and set_["task_effort"] == "high"
          and (plain["model"], plain["effort"]) == ("sonnet", "high") and (chosen["model"], chosen["effort"]) == ("opus", "low")
          and (elsewhere["model"], elsewhere["effort"]) == ("", "") and projects[p]["task_model"] == "sonnet",
          "a task that chooses nothing runs with its project's model and thinking level; one that chooses keeps its own; "
          "another project's is untouched; an agent not offered and a model that is no name are refused",
          json.dumps([st_bad, bad, st_model, st_none, set_.get("task_model"), plain["model"], chosen["model"], elsewhere["model"]])[:1200])

    # The project's agent goes first in its list, as the default a task runs when nobody chooses.
    word = projects[p]["kinds"][0]["word"]
    h.ok("POST", f"/api/projects/{p}/new-tasks", {"kind": word})
    first = h.ok("GET", "/api/state")["projects"]
    first = next(x for x in first if x["id"] == p)["kinds"][0]
    check(first["word"] == word and first.get("project") is True and first["default"] is True,
          "the project's chosen agent is first in its list of agents, marked as the project's", json.dumps(first)[:600])

    # Pause: the running turn stops; nothing starts, is made, or goes until the person resumes it.
    t = h.new_task(p, "sleep 30", start=True, title="Long")
    until(lambda: h.task(t)["task"]["state"] == "working", "the long turn to run")
    paused = h.ok("POST", f"/api/projects/{p}/pause", {})
    after = h.wait(t, lambda v: v["task"]["state"] != "working")
    st_msg, msg = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say again"})
    st_new, new = h.call("POST", "/api/tasks", {"project_id": p, "prompt": "say new", "title": "New"})
    st_elsewhere, _ = h.call("POST", "/api/tasks", {"project_id": other, "prompt": "say fine", "title": "Fine"})
    st_word, _ = h.call("POST", f"/api/projects/{p}/pause", {"paused": "false"})
    again = h.ok("POST", f"/api/projects/{p}/pause", {})
    held = next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)
    check(paused["stopped"] == [t] and after["task"]["state"] != "working" and st_msg == 409 and "is paused" in msg.get("error", "")
          and st_new == 409 and "resume it on its page" in new.get("error", "") and st_elsewhere == 200 and st_word == 400
          and again["stopped"] == [] and held["paused_ts"] > 0,
          "pausing stops the turn that runs; then no message goes and no task is made in it, while another project "
          "works; pausing again changes nothing; a word for true or false is refused",
          json.dumps([paused, after["task"]["state"], st_msg, msg, st_new, new, st_elsewhere, st_word, again])[:1500])

    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    h.prompt(t, "say back again")
    back = h.wait(t, idle)
    check(any("back again" in e["data"].get("text", "") for e in back["events"] if e["kind"] == "say"),
          "resumed, a message to a task of the project goes again", json.dumps([e["data"] for e in back["events"][-3:]])[:600])

    # Archive: its tasks are archived, it is held as a paused one; unarchive brings back the tasks it took along, not one archived before.
    # A side question moves with the project too, but is not counted or recorded among its tasks.
    side = h.ok("POST", f"/api/tasks/{t}/sides", {"text": "say aside"})["side"]
    until(lambda: not h.ok("GET", f"/api/tasks/{t}/sides/{side}")["running"], "the side question to finish")
    def raw_archived_ts(tid):
        with contextlib.closing(sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True)) as conn:
            return conn.execute("SELECT archived_ts FROM tasks WHERE id = ?", (tid,)).fetchone()[0]
    h.ok("POST", f"/api/tasks/{chosen['id']}/archive", {})
    chosen_ts = h.task(chosen["id"])["task"]["archived_ts"]
    until(lambda: int(time.time()) > chosen_ts, "the next second after archiving one task")
    archived = h.ok("POST", f"/api/projects/{p}/archive", {})
    side_archived_ts = raw_archived_ts(side)
    st_arch_new, arch_new = h.call("POST", "/api/tasks", {"project_id": p, "prompt": "say no", "title": "No"})
    st_arch_msg, _ = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say no"})
    state = h.ok("GET", "/api/state")
    mine = [x for x in state["tasks"] if x["project_id"] == p]
    along = sorted(x["id"] for x in mine if x["id"] != chosen["id"])
    back = h.ok("POST", f"/api/projects/{p}/archive", {"archived": False})
    again_back = h.ok("POST", f"/api/projects/{p}/archive", {"archived": False})
    state2 = h.ok("GET", "/api/state")
    mine2 = {x["id"]: x for x in state2["tasks"] if x["project_id"] == p}
    proj2 = next(x for x in state2["projects"] if x["id"] == p)
    arch_entries = h.entries("project.archive")
    unarch_entries = h.entries("project.unarchive")
    check(archived["tasks"] == along and all(x["archived_ts"] > 0 for x in mine) and side_archived_ts > 0
          and raw_archived_ts(side) == 0 and st_arch_new == 409 and "is archived" in arch_new.get("error", "") and st_arch_msg == 409
          and proj2["archived_ts"] == 0 and back["tasks"] == along
          and all(mine2[i]["archived_ts"] == 0 for i in along)
          and mine2[chosen["id"]]["archived_ts"] == chosen_ts
          and all(x["state"] != "working" for x in mine2.values())
          and len(arch_entries) == 1 and arch_entries[0]["detail"]["tasks"] == along
          and len(unarch_entries) == 1 and unarch_entries[0]["detail"]["tasks"] == along
          and again_back["tasks"] == [],
          "archiving archives every open task and holds the project; unarchive brings back the tasks it took along, "
          "leaves one archived before still archived, moves side questions without counting them, starts no turn, "
          "records the same tasks, and a second press does nothing",
          json.dumps([archived, back, again_back, side, side_archived_ts, st_arch_new, arch_new, st_arch_msg,
                      proj2.get("archived_ts"), arch_entries, unarch_entries])[:1500])

    chats = h.ok("GET", "/api/state").get("chats_project")
    st_chat = h.call("POST", f"/api/projects/{chats}/pause", {})[0] if chats else 409
    kinds = [e["action"] for e in h.entries(prefix="project.") if e["action"] in
             ("project.new_tasks", "project.pause", "project.resume", "project.archive", "project.unarchive")]
    pause_entry = h.entries("project.pause")[0]
    check(kinds == ["project.new_tasks", "project.new_tasks", "project.pause", "project.resume", "project.archive", "project.unarchive"]
          and pause_entry["actor"] == "person" and pause_entry["detail"]["stopped"] == [t] and st_chat in (404, 409),
          "each change is one entry in the record, by the person, with what it stopped; quick chats are not paused",
          json.dumps([kinds, pause_entry, st_chat])[:1000])
