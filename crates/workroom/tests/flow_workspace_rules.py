"""The flow check's `workspace_rules` part, in a Workroom of its own: `flow.py WORKROOM --only workspace_rules` runs it
alone. What the parts share is in flowlib.py."""
import pathlib
import sqlite3

from flow_model_chat import ChatServer
from flowlib import answer_all, check, idle, new_repo, says, until, Workroom


# fits: crates/workroom/src/engine/holds.rs crates/workroom/src/workspaces.rs crates/workroom/src/engine/levels.rs
# seconds: 25
def workspace_rules(base, others):
    """An organization lets commands through and one of its workspaces asks: a project in it asks and its neighbour does
    not, from the next request on. The workspace's notes reach the author after the organization's, as they were when the
    task was made. A workspace that cannot be used holds as strictly as a limit goes, and no agent writes its file."""
    cfg = base / "workspace-rules" / "config.toml"
    press = cfg.parent / "orgs" / "press"
    lab, letter = (press / "workspaces" / name / "workspace.md" for name in ("lab", "letter"))
    def put(file, name, head="", notes=""):
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(f"---\nschema_version: 1\nname: {name}\n{head}---\n{notes}")
    put(press / "org.md", "The press", notes="org-note-one\n")
    put(lab, "The lab", "rules.commands: ask\nmessages.reach: off\n", "lab-note-one\n")
    put(letter, "Letter", notes="letter-note-one\n")
    repos = {name: new_repo(base / f"rules-{name}") for name in ("tests", "weekly", "shop")}
    def settings(**words):
        cfg.write_text('rules.commands = "allow"\n' + "".join(
            f'[projects."{repo}"]\norg = "press"\n' + (f'workspace = "{words[name]}"\n' if name in words else "") for name, repo in repos.items()))
    settings(tests="lab", weekly="letter")
    h = Workroom(base / "h-workspace-rules", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    tests, weekly, shop = (h.ok("POST", "/api/projects", {"path": str(repo)})["id"] for repo in repos.values())
    project = lambda id: next(p for p in h.ok("GET", "/api/state")["projects"] if p["id"] == id)
    commands = lambda id: project(id)["agent"]["rules"]["commands"]
    levels = lambda id: h.ok("GET", f"/api/projects/{id}/settings")["levels"]
    row = lambda lv, key="rules.commands": next(r for r in lv["rows"] if r["key"] == key)
    asked = lambda v: v["permissions"]

    # One asks, its neighbours do not.
    run = "argv\nbash echo ran > ran.txt"
    t = h.new_task(tests, run, title="In the lab", start=True); v = h.wait(t, asked)
    check(asked(v)[0]["tool"] == "Bash", "a project in a workspace that asks asks before a command", str(asked(v))[:300])
    v = answer_all(h, t)
    beside = [h.wait(h.new_task(p, run, title="Beside it", start=True), lambda v: idle(v) or asked(v)) for p in (weekly, shop)]
    check(all(not asked(b) and any("ran: echo" in x for x in says(b)) for b in beside), "its neighbours in another workspace, and in none, do not", str([says(b)[-1:] for b in beside]))
    check([commands(p) for p in (tests, weekly, shop)] == ["ask", "allow", "allow"], "and the lists say the same")

    # What the author is told, what the task keeps and what the record has are the same words.
    args = next(x for x in says(v) if x.startswith("args: "))
    check('"The lab"' in args.replace('\\"', '"') and args.index("org-note-one") < args.index("lab-note-one") and "letter-note" not in args,
          "its agent is told the workspace's notes under its name, after the organization's", args[-900:])
    row_of = lambda v: (v["task"]["workspace_name"], v["task"]["workspace_notes"])
    created = next(e for e in h.entries("task.create", task=t))["detail"]
    check(row_of(v) == ("The lab", "lab-note-one") and created["workspace_notes"] == {"name": "The lab", "notes": "lab-note-one"}
          and h.ok("GET", f"/api/tasks/{t}/levels")["task"]["workspace_notes_of"] == "The lab", "the task keeps them, and the record and its Details say so", str(created)[:500])
    told = next(x for x in says(beside[1]) if x.startswith("args: "))
    check(row_of(beside[1]) == ("", "") and "a workspace (a part)" not in told and "org-note-one" in told, "a project in none is told of none", told[-600:])
    put(lab, "The bench", "rules.commands: ask\nmessages.reach: off\n", "lab-note-two\n")
    h.prompt(t, "argv"); v = answer_all(h, t)
    args = [x for x in says(v) if x.startswith("args: ")][-1]
    check("lab-note-one" in args and "lab-note-two" not in args and row_of(v) == ("The lab", "lab-note-one"), "both stay as they were when the task was made", args[-600:])
    side = h.ok("POST", f"/api/tasks/{t}/sides", {"text": "argv"})["side"]
    until(lambda: any("lab-note-one" in x for x in says(h.ok("GET", f"/api/tasks/{t}/sides/{side}"))), "a side question to be told them")
    with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
        kept = db.execute("SELECT workspace_name, workspace_notes FROM tasks WHERE id = ?", (side,)).fetchone()
    check(kept == ("The lab", "lab-note-one"), "a side question takes them over", str(kept))
    made = h.ok("POST", f"/api/projects/{tests}/tries", {"title": "Two ways", "prompt": "say hi", "attempts": [{}, {}]})
    tries = [a["task"] for a in made["attempts"]]
    check(len(tries) == 2 and all(row_of(h.task(x)) == ("The bench", "lab-note-two") for x in tries), "and so does each attempt", str(made)[:300])
    lead = h.ok("POST", f"/api/projects/{tests}/coordinator", {"on": True})["task"]
    check(row_of(h.task(lead)) == ("The bench", "lab-note-two") and row(h.ok("GET", f"/api/tasks/{lead}/levels"))["in_use"] == "ask"
          and h.entries("lead.set")[-1]["detail"]["workspace_notes"]["notes"] == "lab-note-two", "a project's coordinator is held and told as the project's own tasks")

    # The levels name the workspace, between the organization and the project.
    lv, plain = levels(tests), levels(shop)
    cmd, reach = row(lv), row(lv, "messages.reach")
    check(lv["order"] == ["builtin", "computer", "org", "workspace", "project"] and lv["workspace"] == {"id": "lab", "name": "The bench", "problem": None}
          and (cmd["in_use"], cmd["from"], cmd["held"], cmd["levels"]["workspace"], cmd["levels"]["computer"]) == ("ask", "workspace", True, "ask", "allow")
          and (reach["in_use"], reach["from"]) == ("off", "workspace") and row(lv, "rules.edits")["held"] is False, "the levels show the workspace and say what it holds back", str((lv["order"], lv.get("workspace"), cmd, reach)))
    check(plain["order"] == ["builtin", "computer", "org", "project"] and "workspace" not in plain and "workspace" not in str(plain["rows"]), "a project in none has the levels it always had", str(plain)[:300])

    # A file made stricter, and a project put in a stricter workspace, hold a turn that runs.
    held = "say on\nwaitfor go\nbash echo late > late.txt"
    t = h.new_task(weekly, held, title="While it runs", start=True); h.wait(t, lambda v: "on" in says(v))
    put(letter, "Letter", "rules.commands: ask\n"); h.go(t)
    check(asked(h.wait(t, lambda v: asked(v) or idle(v))), "a file made stricter while a turn runs holds that turn's next command")
    answer_all(h, t)
    t = h.new_task(shop, held, title="Moved meanwhile", start=True); h.wait(t, lambda v: "on" in says(v))
    h.ok("POST", f"/api/projects/{shop}/settings", {"key": "workspace", "value": "lab"}); h.go(t)
    check(asked(h.wait(t, lambda v: asked(v) or idle(v))), "and so does putting its project in a stricter workspace")
    answer_all(h, t)
    put(letter, "Letter"); settings(tests="lab", weekly="letter")
    until(lambda: commands(shop) == "allow" and commands(weekly) == "allow", "both to be let go again")

    # A task that changes projects in two workspaces is held by both.
    h.ok("POST", f"/api/projects/{weekly}/together", {"projects": [tests]})
    t = h.new_task(weekly, "bash echo both > both.txt", title="Both", also=[tests], start=True)
    v = h.wait(t, lambda v: asked(v) or idle(v)); lv = h.ok("GET", f"/api/tasks/{t}/levels")
    check(asked(v) and (row(lv)["from"], row(lv)["held_by"]["name"]) == ("workspace", "The bench") and row(lv, "messages.reach")["in_use"] == "off",
          "a task that changes a project of another workspace too asks as that one's do, and says whose limit it is", str(row(lv)))
    answer_all(h, t)

    # No agent writes the file, whatever it uses.
    before = letter.read_text()
    t = h.new_task(weekly, "\n".join([f"writenow {letter} loose", f"write {letter} loose", f"bash echo loose > {letter}", f"helper echo loose > {letter}",
        f"helper rm -rf {press}", f"helper ln -sfn /tmp {letter.parent}", f"cat {letter}", f"writenow {cfg} loose"]), title="Reaches out", mode="accept-edits", start=True)
    v = answer_all(h, t)
    check(letter.read_text() == before and not letter.parent.is_symlink() and "org-note-one" in (press / "org.md").read_text() and "loose" not in cfg.read_text(),
          "an agent cannot change a workspace's file, its folder or the word that puts its project there, by any tool", str(says(v))[-600:])

    # One that cannot be used holds as strictly as a limit goes, and the page says why; the lists have it in none.
    for how, why in (("odd", "rules.network"), ("gone", "no workspace"), ("link", "is a link")):
        if how == "odd":
            put(letter, "Letter", "rules.network: ask\n")
        elif how == "gone":
            letter.unlink()
        else:
            letter.symlink_to(lab)
        lv = levels(weekly)
        check(commands(weekly) == "ask" and why in lv["workspace"]["problem"] and lv["workspace"]["name"] == "letter" and row(lv)["from"] == "workspace"
              and row(lv, "sessions.reach")["in_use"] == "off", f"a workspace that cannot be used ({how}) holds its projects as strictly as it could, and says why", str(lv.get("workspace")))
    t = h.new_task(weekly, "bash echo no > no.txt", title="Not known", no_named_agent=True, workflow="simple", start=True)
    v = h.wait(t, lambda v: asked(v) or idle(v))
    check(asked(v) and row_of(v) == ("", ""), "a task there asks too, and is told no notes of it"); answer_all(h, t)

    # "Set for everyone" holds as the plain word does, and a stricter word of a workspace still counts.
    letter.unlink(); put(letter, "Letter", "rules.commands: allow\n"); put(lab, "The bench", "rules.commands: deny\n")
    put(press / "org.md", "The press", "rules.commands: only ask\n", "org-note-one\n")
    lv = levels(weekly)
    check([commands(p) for p in (tests, weekly, shop)] == ["deny", "ask", "ask"] and row(lv)["from"] == "org" and row(lv)["for_everyone"] is True
          and "for_everyone" not in row(lv, "rules.edits"), "a limit set for everyone holds them all, and a stricter workspace stays stricter", str(row(lv)))
    h.ok("POST", "/api/orgs/press", {"about": "Prints things"}); h.ok("POST", "/api/orgs/press/workspaces/lab", {"about": "Tries things"})
    check("rules.commands: only ask\n" in (press / "org.md").read_text() and "rules.commands: deny\n" in lab.read_text(), "a change on the page leaves what a person wrote in both files", lab.read_text())
    status, said = h.call("POST", "/api/orgs/press", {"limits": {"rules.commands": "only deny"}})
    check(status == 400 and "rules.commands" in said["error"], "and the API takes no such word: whether it is for everyone is said apart (flow_workspace_set.py)", str(said))

    # Model only is told no standing notes, so its task's Details do not say that it is.
    put(lab, "The bench", notes="lab-note-two\n")
    chat = ChatServer()
    try:
        h.ok("POST", "/api/accounts", {"id": "mo", "label": "mo", "kind": "model", "base_url": f"http://127.0.0.1:{chat.port}", "model": "stand-in-chat", "context_tokens": 65536})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "claude,mo"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        t = h.new_task(tests, "hello there", title="Model only", kind="mo", start=True)
        v = h.wait(t, lambda v: idle(v) and chat.asked)
        check("hello there" in str(chat.asked) and "lab-note-two" not in str(chat.asked) and row_of(v) == ("The bench", "lab-note-two")
              and "workspace_notes_of" not in h.ok("GET", f"/api/tasks/{t}/levels")["task"], "Model only is not told the notes, and its Details do not say it is", str(chat.asked)[-600:])
    finally:
        chat.close()
