"""The flow check's `tries_shown` part, in a Workroom of its own: `flow.py WORKROOM --only tries_shown` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, subprocess
from flowlib import check, idle, new_repo, until, Workroom, WORKROOM


# fits: crates/workroom/src/engine/attempts_row.rs crates/workroom/src/engine/attempts.rs
# seconds: 15
def tries_shown(base, others):
    """Three attempts at one task are one row in every list, in the terminal's too: it stands where the attempt stands
    that needs the person most, and moves on as they do. A question of one is told once, with its number. When nothing
    goes on any more, the person can choose, and is told so once. The kept one is then a task like any other, and the
    others say what they were where discarded tasks show. A search says which attempt said a word. Another organization
    is told nothing of it."""
    cfg = base / "ts-settings" / "config.toml"; cfg.parent.mkdir(parents=True)
    h = Workroom(base / "h-tries-shown", {"WORKROOM_TEST_TRIES": "1", "WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    repo = new_repo(base / "repo-tries-shown")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
    state = lambda: h.ok("GET", "/api/state")
    notices = lambda tasks: [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] in tasks]

    def run(*args):
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=repo, text=True, capture_output=True, input="", timeout=60)
        if r.returncode:
            raise AssertionError(r.stderr)
        return r.stdout

    def give(title, prompt, n):
        made = h.ok("POST", f"/api/projects/{p}/tries", {"title": title, "prompt": prompt, "mode": "accept-edits", "attempts": [{"kind": "claude"}] * n})
        return made["id"], [a["task"] for a in made["attempts"]]

    def one_row(tasks):
        """The one row for these attempts in the state, the terminal's list and the board: its task and its words, once
        all three say the same."""
        def same():
            lists = [state()["tasks"], json.loads(run("list", "--json")),
                     [c for s in h.ok("GET", f"/api/board?project={p}")["steps"] for c in s["tasks"]]]
            rows = [[t for t in rows if t["id"] in tasks] for rows in lists]
            said = [[(t["id"], t["title"], t["try"]["words"], [a["task"] for a in t["attempts"]]) for t in of] for of in rows]
            return said[0] if said[0] == said[1] == said[2] else None
        return until(same, "the three lists to say the same")

    def comes_to(tasks, lead, words):
        """The row is that attempt's, by the title the person gave, and stands so."""
        want = [(lead, "Same work", words, tasks)]
        until(lambda: one_row(tasks) == want, f"{words}")
        return True

    def answer(task, colour):
        asked = h.wait(task, lambda v: v["permissions"])["permissions"][0]["id"]
        h.ok("POST", f"/api/permissions/{asked}/answer", {"decision": "allow", "answers": {"Which colour?": colour}})

    plain = h.new_task(p, "say hello", start=True, title="Another task")
    h.wait(plain, idle)
    before = until(lambda: (lambda s: s if s["needs_you"]["count"] == 1 else None)(state()), "the other task to wait to be read")

    # -------------------------------------------------------------------------- one asks, one works, one is done
    n, t = give("Same work", "ask Which colour?|Red|Blue\nwaitfor go\nwritenow result.txt done", 3)
    h.ok("POST", f"/api/projects/{p}/tries/{n}/start")
    for x, colour in zip(t[:2], ("vermilion", "turquoise")):
        answer(x, colour)
    h.go(t[0]); h.wait(t[0], idle)
    h.wait(t[2], lambda v: v["permissions"])
    check(comes_to(t, t[2], "3 attempts: 1 asks you, 1 working, 1 done"),
          "the state, the terminal and the board have one row for the three, the one that asks, and say how all of them stand")
    now = state()
    check(len(now["tasks"]) == len(before["tasks"]) + 1 and now["needs_you"]["count"] == before["needs_you"]["count"] + 1 and [w["task_id"] for w in now["waiting"]] == [t[2]]
          and now["waiting"][0]["title"] == "Same work (attempt 3 of 3)",
          "it is one more task and one more thing that needs the person, and the question names its attempt", json.dumps([now["needs_you"], now["waiting"]])[:900])
    row = next(x for x in now["tasks"] if x["id"] == t[2])
    check([(a["n"], a["state"], a["says"]) for a in row["attempts"]] == [(1, "idle", "done"), (2, "working", "working"), (3, "working", "asks you")],
          "the row has each attempt's number, its state and how it stands", json.dumps(row["attempts"]))
    told = [x["title"] for x in notices([t[2]]) if x["kind"] == "asks"]
    check(len(told) == 1 and "Same work (attempt 3 of 3)" in told[0], "the bell tells of its question once, and which attempt asks", str(told))
    listed, shown = run("list"), run("show", t[2])
    check(listed.count("Same work") == 1 and "3 attempts: 1 asks you, 1 working, 1 done" in listed and "Attempt 3 of 3" in shown
          and f"Attempt 1: done (task {t[0]})" in shown and f"Attempt 2: working (task {t[1]})" in shown,
          "in words the terminal says the same, and `show` names the others by number", listed + shown)

    # ------------------------------------------------------------------------------- it moves on, and can be chosen
    asked = [x["id"] for x in notices(t)]
    answer(t[2], "chartreuse")
    check(comes_to(t, t[1], "3 attempts: 2 working, 1 done"), "answered, the row is that of the first at work")
    check(state()["needs_you"]["count"] == before["needs_you"]["count"], "and nothing of it needs the person")
    h.go(t[1]); h.wait(t[1], idle)
    check(comes_to(t, t[2], "3 attempts: 1 working, 2 done") and not [x for x in notices(t) if x["id"] not in asked],
          "one that is done while another works is not told of by itself", str(notices(t)))
    h.ok("POST", f"/api/tasks/{t[2]}/stop")
    check(comes_to(t, t[0], "3 attempts: 2 done, 1 stopped; you can choose now"), "two done and one stopped: the person can choose, and the row is that of the first that is done")
    until(lambda: [x for x in notices(t) if "you can choose" in x["title"]], "the bell to say so")
    chooses = [x["title"] for x in notices(t) if x["id"] not in asked]
    check(chooses == ["Same work: you can choose which attempt to keep"] and state()["needs_you"]["count"] == before["needs_you"]["count"] + 1,
          "the bell says so once, and it counts once", str(chooses))

    # ------------------------------------------------------------------------------- a search, and who sees nothing
    hits = lambda word: [(x["task"], x["title"]) for x in h.ok("GET", f"/api/find?q={word}")["hits"]]
    check(set(hits("chartreuse")) == {(t[2], "Same work (attempt 3 of 3)")} and set(hits("vermilion")) == {(t[0], "Same work (attempt 1 of 3)")},
          "a word that only one attempt said is found, and the hit says which", str([hits("chartreuse"), hits("vermilion")]))
    h.ok("POST", "/api/orgs", {"name": "Lab"})
    lab = lambda path: h.call("GET", path, headers={"workroom-org": "lab"})
    seen = [lab(x) for x in ("/api/state", "/api/find?q=chartreuse", "/api/notices", f"/api/board?project={p}", f"/api/tasks/{t[2]}")]
    told = [json.dumps(x[1]) for x in seen]
    rows = seen[0][1]["attempts"] + seen[0][1]["tasks"]
    check(not any(word in x for x in told for word in ("Same work", "3 attempts", "ttempt 3")) and seen[1][1]["hits"] == [] and [s for s, _ in seen] == [200, 200, 200, 400, 404]
          and all(x["elsewhere"] is True and not {"title", "attempt", "try", "attempts"} & set(x) for x in rows),
          "another organization is told no title, word or number of an attempt", json.dumps([[s for s, _ in seen], rows])[:1500])

    # ----------------------------------------------------------------------------------------------- one is kept
    h.ok("POST", f"/api/projects/{p}/tries/{n}/keep", {"task": t[1]})
    until(lambda: [h.task(x)["task"]["state"] for x in t] == ["discarded", "idle", "discarded"], "the two others to be discarded")
    now = state()
    kept = [x for x in now["tasks"] if x["id"] in t]
    check([x["id"] for x in kept] == [t[1]] and "try" not in kept[0] and "attempts" not in kept[0] and kept[0]["move"]["why"] == "ready" and not [x for x in notices(t) if "you can choose" in x["title"] and not x["read_ts"]],
          "the kept one is a task like any other, ready to finish, and the bell asks for no choice any more", json.dumps(kept)[:900])
    gone = {x["id"]: x for x in json.loads(run("list", "--all", "--json")) if x["id"] in t}
    words = f"at this work. Attempt 2 was kept, task {t[1]}"
    check(sorted(gone) == t and f"Attempt 1 of 3 {words}" in gone[t[0]]["attempt"]["words"] and f"Attempt 3 of 3 {words}" in run("show", t[2]) and run("list", "--all").count(words) == 2,
          "the others are where discarded tasks are, and say what they were and which was kept", run("list", "--all"))

    # ---------------------------------------------------------------------- a budget that stops one, and none kept
    used = h.ok("GET", "/api/usage?by=org")["usage"][0]["turns"]
    n, t = give("Same work", "say hi", 2)
    h.ok("POST", "/api/budgets", {"id": "one-more", "scope": "org:default", "measure": "turns", "limit": used + 1, "period": "total"})
    h.ok("POST", f"/api/projects/{p}/tries/{n}/start")
    h.wait(t[0], idle)
    check(comes_to(t, t[0], "2 attempts: 1 could not start, 1 done; you can choose now"), "one that a budget kept from starting is said in the row")
    refused = [x for x in notices([t[1]]) if "could not start" in x["title"]]
    check(len(refused) == 1 and "Same work (attempt 2 of 2)" in refused[0]["title"] and "budget" in refused[0]["body"], "and by the bell, once, with its number and why", str(refused))
    h.ok("POST", f"/api/projects/{p}/tries/{n}/none")
    until(lambda: not [x for x in state()["tasks"] if x["id"] in t], "none of it to be in the list")
    said = until(lambda: (lambda o: o if o.count("None was kept") == 2 else None)(run("list", "--all")), "both to be discarded")
    check("Attempt 1 of 2 at this work. None was kept" in said and h.ok("GET", "/api/state")["needs_you"]["count"] == before["needs_you"]["count"] + 1,
          "none kept: both say so where discarded tasks are, and nothing of them needs the person", said)
