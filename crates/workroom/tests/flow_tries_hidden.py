"""The flow check's `tries_hidden` part, in a Workroom of its own: `flow.py WORKROOM --only tries_hidden` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, subprocess
from flowlib import check, idle, new_repo, until, Workroom, WORKROOM

# Every name by which who does an attempt could be known: the agent's, its model's, the account's, and the other one's.
NAMES = ("Zelda", "zelda", "sonnet", "Second plan", "haiku", "7.25")


# fits: crates/workroom/src/engine/attempts_hidden.rs crates/workroom/src/engine/tries.rs crates/workroom/src/engine/attempts_row.rs crates/workroom/src/engine/attempts_view.rs crates/workroom/src/engine/notices.rs crates/workroom/src/task_cli/said.rs
# seconds: 30
def tries_hidden(base, others):
    """One task for a named agent and for another account, hidden until the choice: the page's answer, the lists, the bell,
    a search and the terminal name nobody, from the start over a question, a limit and a restart to the choice, which
    names all. The order is drawn. What the person must act on is named. Shown is shown for good. Without `hide` all is as
    it was."""
    me, cfg = base / "th-home", base / "th-settings" / "config.toml"
    (me / "logins" / "b").mkdir(parents=True)
    (me / "logins" / "b" / ".credentials.json").write_text("sign-in of b\n")
    (cfg.parent / "agents").mkdir(parents=True)
    (cfg.parent / "agents" / "zelda.md").write_text("---\nname: Zelda\nkind: claude\nmodel: sonnet\n---\nBe kind.\n")
    h = Workroom(base / "h-th", {"WORKROOM_CONFIG": str(cfg), "HOME": str(me)}).start(); others.append(h)
    repo = new_repo(base / "repo-th")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

    def run(*args):
        env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=repo, text=True, capture_output=True, input="", timeout=60)
        if r.returncode:
            raise AssertionError(r.stderr)
        return r.stdout

    def give(prompt, **more):
        made = h.ok("POST", f"/api/projects/{p}/tries", {"title": "Same work", "prompt": prompt, "mode": "accept-edits",
                    "attempts": [{"agent": "zelda"}, {"kind": "b", "model": "haiku"}], **more})
        return made, [a["task"] for a in made["attempts"]]

    page = lambda made: h.ok("GET", f"/api/projects/{p}/tries/{made['id']}")
    ours = lambda rows, t: [x for x in rows if (x.get("task_id") or x.get("id")) in t]
    # By the full task, which the state's `attempts` go on having: whose attempt is it?
    on_b = lambda t: next(x for x in t if h.task(x)["task"]["kind"] == "b")

    def told(t, made):
        """Everything a person is shown of these attempts without opening one, as text."""
        state = h.ok("GET", "/api/state")
        return {"page": json.dumps(page(made)), "list": json.dumps(ours(state["tasks"], t)), "waiting": json.dumps(ours(state["waiting"], t)),
                "bell": json.dumps(ours(h.ok("GET", "/api/notices")["notices"], t)),
                "board": json.dumps([c for s in h.ok("GET", f"/api/board?project={p}")["steps"] for c in s["tasks"] if c["id"] in t]),
                "search": json.dumps([x for x in h.ok("GET", "/api/find?q=vermilion")["hits"] if x["task"] in t]),
                "terminal": run("list") + run("list", "--json") + "".join(run("show", x) for x in t)}

    def nobody_named(t, made, when):
        # The person's own words ask the stand-in for its cost, and are shown.
        found = {where: [n for n in NAMES if n in text.replace("cost 7.25", "")] for where, text in told(t, made).items()}
        view = page(made)
        row = ours(h.ok("GET", "/api/state")["tasks"], t)[0]
        check(not any(found.values()) and view["hidden"] is True and row["hidden"] is True and row["kind"] is None and row["model"] is None
              and all(a["agent"] is None and a["used"] is None for a in view["attempts"]),
              f"{when}: the page's answer, the lists, the bell, a search and the terminal name no agent, account, model or use", json.dumps([found, row])[:1500])

    # ------------------------------------------------------------------------------------------ made, and the order
    status, said = h.call("POST", f"/api/projects/{p}/tries", {"title": "t", "prompt": "p", "hide": "yes", "attempts": [{"kind": "claude"}] * 2})
    check(status == 400 and "hide is true or false" in said["error"], "hide is true or false, else it is refused in plain words", str(said))
    drawn = [give("say hi", hide=True) for _ in range(20)]
    of_form = lambda t: [h.task(x)["task"]["named_agent"] for x in t] == ["zelda", ""]
    orders = [of_form(t) for _, t in drawn]
    # Twenty draws of two are all alike once in half a million runs.
    check(len(set(orders)) == 2, "the order is drawn: some are as the form had them, and some are not", str(orders))
    check(all(t == sorted(t) and [a["place"] for a in made["attempts"]] == [1, 2] for made, t in drawn), "and nothing in the answer says the form's, not the tasks' numbers either")
    open_, _ = give("say hi")
    view = page(open_)
    check(view["hidden"] is False and [(a["agent"]["named"], a["agent"]["runs_as"]) for a in view["attempts"]] == [("Zelda", "claude"), ("", "b")] and all(a["used"] for a in view["attempts"]),
          "without it all is as it was: the form's order, with who does each", json.dumps(view["attempts"])[:900])
    for made, _ in drawn[1:]:
        h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/none")
    h.ok("POST", f"/api/projects/{p}/tries/{open_['id']}/none")

    # ------------------------------------------------------------------------- it asks, works, and meets its limit
    made, t = give("ask Which colour?|Red|Blue\nwaitfor go\nlimit 900 sign-in of b\ncost 7.25\nwritenow r.txt done", hide=True)
    h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/start")
    for x in t:
        h.wait(x, lambda v: v["permissions"])
    until(lambda: len([n for n in ours(h.ok("GET", "/api/notices")["notices"], t) if n["kind"] == "asks"]) == 2, "the bell to tell of both questions")
    nobody_named(t, made, "while both ask")
    check([len(a["asks"]) for a in page(made)["attempts"]] == [1, 1] and "shown after you choose" in run("show", t[0]), "their questions are on the page of the work, and the terminal says when it is told")
    bells = ours(h.ok("GET", "/api/notices")["notices"], t)
    check(all(n["hidden"] is True and n["open"].startswith(f"attempts/{p}/{made['id']}?attempt=") for n in bells), "what the bell tells of opens the work's page, not the attempt's own", json.dumps(bells)[:900])
    for x in t:
        asked = h.task(x)["permissions"][0]["id"]
        h.ok("POST", f"/api/permissions/{asked}/answer", {"decision": "allow", "answers": {"Which colour?": "vermilion"}})
    b = on_b(t)
    n = t.index(b)
    other = t[1 - n]
    for x in t:
        h.go(x)
    h.wait(other, idle)
    until(lambda: "usage limit" in (page(made)["attempts"][n]["note"] or ""), "the limit to be said")
    nobody_named(t, made, "while one stands still at its limit")
    note = page(made)["attempts"][n]["note"]
    check(note.startswith("Its account reached its usage limit"), "what went wrong is said of 'its account'", note)
    before = [x["task"] for x in page(made)["attempts"]]
    h.kill(); h.start()
    check([x["task"] for x in page(made)["attempts"]] == before == t, "after a restart the order is the same")
    nobody_named(t, made, "after a restart")

    # ------------------------------------------------------------------------------------------------- the choice
    h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/keep", {"task": other})
    until(lambda: h.task(b)["task"]["state"] == "discarded", "the other to be discarded")
    view = page(made)
    kept = view["attempts"][1 - n]
    check(view["hidden"] is False and view["was_hidden"] is True and kept["agent"]["named"] == "Zelda" and kept["used"]["cost_usd"] == 7.25
          and view["attempts"][n]["agent"]["runs_as"] == "b", "the choice names all of them, and says what each used", json.dumps(view["attempts"])[:1200])
    row = ours(h.ok("GET", "/api/state")["tasks"], t)
    check([x["id"] for x in row] == [other] and "hidden" not in row[0] and row[0]["model"] == "sonnet", "and the kept one's row is that of any task", json.dumps(row)[:600])

    # ------------------------------------------------------------------------- what the person must act on is named
    made, t = give("authfail always", hide=True)
    h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/start")
    # The other account rests at its limit, so the one that begins is the named agent's.
    n = 1 - t.index(on_b(t))
    h.wait(t[n], lambda v: idle(v) and v["turns"])
    account = view["attempts"][view["attempts"].index(kept)]["agent"]["runs_as_name"]
    one = page(made)["attempts"][n]
    check(account in one["last_turn"]["outcome"] and "og in again" in one["last_turn"]["outcome"] and one["agent"] is None and not any(x in json.dumps(one) for x in NAMES),
          "an account that has to be signed in to is named, and nothing else of who does it", json.dumps(one)[:1500])

    # ---------------------------------------------------------------------------------- shown, and never hidden again
    made, t = drawn[0]
    for _ in range(2):
        shown = h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/show")
        check(shown["hidden"] is False and shown["was_hidden"] is False, "shown on the person's word, before the choice, and asked twice it stays so")
    check(all(a["agent"] and a["used"] for a in page(made)["attempts"]) and [a["task"] for a in page(made)["attempts"]] == t, "with who does each, in the order that was drawn")
    record = h.entries("try.show")
    check(len(record) == 1 and record[0]["actor"] == "person", "the record says once that the person had it shown", json.dumps(record))
