"""The flow check's `acp_use` part, in Workrooms of its own: `flow.py WORKROOM --only acp_use` runs it alone.
What the parts share is in flowlib.py."""
import os, signal, sqlite3
from flowlib import check, FAKE_ACP, idle, new_repo, says, until, Workroom


# seconds: 14
def acp_use(base, others):
    """The tokens of agents that speak the Agent Client Protocol, each said in its program's own way: Copilot CLI's total
    since its program was started and its own lines, Antigravity CLI's total of the turn, and a program's answer that
    names the turn's. Each turn has its own, once, also in a program kept ready, in one that loads the conversation
    again, and when it is cut."""
    def part(fn):
        try:
            fn()
        except Exception as e:
            check(False, f"a part of the acp_use checks could not run to its end: {fn.__doc__}", f"{type(e).__name__}: {str(e)[:400]}")

    def rows(task):
        """A task's rows of the meter, oldest first."""
        db = sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True)
        db.row_factory = sqlite3.Row
        got = [dict(r) for r in db.execute("SELECT * FROM meter WHERE task_id = ? ORDER BY turn_id", (task,))]
        db.close()
        return got

    tokens = lambda r: (r["input_tokens"], r["output_tokens"], r["cache_read_tokens"], r["cache_write_tokens"])

    bin_dir, me = base / "use-bin", base / "use-home"
    bin_dir.mkdir(); me.mkdir()
    for name in ("copilot", "agy"):
        (bin_dir / name).symlink_to(FAKE_ACP)
    h = Workroom(base / "h-use", {"WORKROOM_CONFIG": str(base / "use-settings" / "config.toml"), "HOME": str(me),
                                  "PATH": f"{bin_dir}:{os.environ['PATH']}"}).start(); others.append(h)
    h.ok("POST", "/api/accounts", {"id": "mine", "kind": "acp", "label": "My agent", "program": FAKE_ACP})
    h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "copilot,antigravity,mine"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-use"))})["id"]

    def turns(kind, prompts, **more):
        """A task on `kind`, given the prompts one after another; its id."""
        t = h.new_task(p, prompts[0], title=f"Uses {kind}", kind=kind, start=True, **more)
        h.wait(t, idle)
        for n, words in enumerate(prompts[1:], 2):
            h.prompt(t, words)
            h.wait(t, lambda v: idle(v) and len(v["turns"]) == n)
        return t

    two = lambda way: [f"used {way} 100 10 1000\nused {way} 200 20 2000\nsay one", f"used {way} 5 6 7\nsay two\npid"]
    want = [(300, 30, 3000, 0), (5, 6, 7, 0)]

    def each_turn_its_own():
        """two turns, each in a program of its own, and then in one program kept ready"""
        for minutes in ("0", "5"):
            h.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": minutes})
            for kind, way in (("copilot", "copilot"), ("copilot", "hermes"), ("antigravity", "antigravity")):
                t = turns(kind, two(way))
                got = [tokens(r) for r in rows(t)]
                last = says(h.task(t))[-1]
                where = "in a program kept ready" if minutes == "5" else "in a program of its own"
                check(got == want and all(r["no_tokens"] == "" for r in rows(t)) and f"prompt {2 if minutes == '5' else 1} of this run" in last,
                      f"each turn has its own tokens, once, {where} (said as {way} says them)", f"{got} {last}")
                if way == "copilot":
                    check(all(r["model"] == "stand-in-gpt" for r in rows(t)), "and the model that its own lines name", str([r["model"] for r in rows(t)]))
        t = turns("antigravity", ["used antigravity 1000 100 50\nafter\nsay one", "used antigravity 7 8 9\nsay two\npid"])
        got, last = [tokens(r) for r in rows(t)], says(h.task(t))[-1]
        check(got == [(1000, 100, 50, 0), (7, 8, 9, 0)] and "prompt 2 of this run" in last,
              "what a kept program says of a turn after its answer is not taken for the next turn's", f"{got} {last}")
        t = turns("copilot", ["used copilot 100 10 1000", "say nothing of it", "used copilot 5 6 7\npid"])
        h.prompt(t, "used copilot 1 2 3"); h.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        got = [tokens(r) for r in rows(t)]
        check(got == [(100, 10, 1000, 0), (None,) * 4, (5, 6, 7, 0), (1, 2, 3, 0)],
              "a turn in a kept program that said nothing of its use changes no other turn's", str(got))
        h.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "0"})

    def too_large():
        """numbers no sum can hold: the turn is counted, and the pages and the next turn go on"""
        most = 2**63 - 1
        h.ok("POST", "/api/budgets", {"id": "many", "scope": "account:mine", "measure": "tokens", "limit": 10**15, "period": "total"})
        t = turns("mine", [f"used turn {most} {most} {most}\nsay one", f"used turn {most} {most} {most}\nsay two"])
        states = [turn["state"] for turn in h.task(t)["turns"]]
        budget = next(b for b in h.ok("GET", "/api/budgets")["budgets"] if b["id"] == "many")
        row = next(r for r in h.ok("GET", "/api/usage?by=account&since=2020-01-01")["usage"] if r["account"] == "mine")
        check(states == ["done", "done"] and 0 < budget["spent"] < 10**14 and row["turns_without_tokens"] == 0,
              "a number too large to add up stops no turn, no budget and no page", f"{states} {budget} {row}"[:900])
        h.ok("POST", "/api/budgets/many/remove", {})

    def cut():
        """a turn cut before its answer, by a stop and by a restart, keeps the requests that were made"""
        for kind, by_stop in (("copilot", True), ("antigravity", True), ("copilot", False)):
            t = h.new_task(p, f"used {kind} 100 10 1000\nused {kind} 200 20 2000\npibash sleep 120", title="Cut", kind=kind, start=True)
            until(lambda: tokens((rows(t) or [{k: None for k in ("input_tokens", "output_tokens", "cache_read_tokens", "cache_write_tokens")}])[0]) == want[0],
                  "the running turn's tokens to be counted", 20, 0.1)
            if by_stop:
                h.ok("POST", f"/api/tasks/{t}/stop")
            else:
                h.kill(signal.SIGTERM); h.start()
            h.wait(t, lambda v: idle(v) and v["turns"][0]["state"] != "running")
            r = rows(t)[0]
            check(tokens(r) == want[0] and r["no_tokens"] == "", f"a turn of {kind} cut by a {'stop' if by_stop else 'restart'} keeps what it had used",
                  str(r)[:500])
            h.prompt(t, f"used {kind} 5 6 7\nsay on")
            h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
            check(tokens(rows(t)[1]) == want[1], "and the turn after it has its own", str(rows(t)[1])[:500])

    def not_said():
        """a program Workroom does not know, which names a turn's tokens or none; and one that names none for once"""
        t = turns("mine", two("turn"))
        check([tokens(r) for r in rows(t)] == want, "the answer's `usage` of any other agent is the turn's own", str([tokens(r) for r in rows(t)]))
        r = rows(turns("mine", ["say nothing of it"]))[0]
        check(r["input_tokens"] is None and "not every program does" in r["no_tokens"], "one that names none is not known, with why", str(r)[:500])
        r = rows(turns("copilot", ["say nothing of it"]))[0]
        check(r["input_tokens"] is None and r["output_tokens"] is None and "Copilot" in r["no_tokens"] and "did not say how many" in r["no_tokens"],
              "a turn whose program names no tokens for once is not known, never 0", str(r)[:500])

    for one in (each_turn_its_own, too_large, cut, not_said):
        part(one)
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record still verifies after all of it")
