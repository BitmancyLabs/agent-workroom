"""The flow check's `cut_use` part, in Workrooms of its own: `flow.py WORKROOM --only cut_use` runs it alone.
What the parts share is in flowlib.py."""
import signal, sqlite3
from flowlib import check, FAKE_ACP, idle, new_repo, processes_of, turn_end, until, Workroom


# Two calls to the model, and then a tool that takes long: Workroom asks for the total again a second after the last
# message, so both calls are counted long before the turn is cut.
CUT = "call 0.4\ncall 0.3\nsleepfirst 120\nsay {}"
near = lambda a, b: a is not None and abs(a - b) < 0.006  # the program says a total above $0.50 to the cent


# seconds: 12
def cut_use(base, others):
    """What a turn used is counted while its calls go by, so a turn that is cut (by a restart of Workroom or by the
    person's stop) keeps it, everywhere it is shown and against a budget; and a turn whose program started anew, and
    so counts from an older total or from nothing, is counted in full."""
    def part(fn):
        try:
            fn()
        except Exception as e:
            check(False, f"a part of the cut_use checks could not run to its end: {fn.__doc__}", f"{type(e).__name__}: {str(e)[:400]}")

    def meter(h, task):
        """A task's rows of the meter, oldest first."""
        db = sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True)
        db.row_factory = sqlite3.Row
        rows = [dict(r) for r in db.execute("SELECT * FROM meter WHERE task_id = ? ORDER BY turn_id", (task,))]
        db.close()
        return rows

    tokens = lambda r: (r["input_tokens"], r["output_tokens"], r["cache_read_tokens"], r["cache_write_tokens"])

    h = Workroom(base / "h-cu", {"WORKROOM_CONFIG": str(base / "cu-settings" / "config.toml")}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cu"))})["id"]
    budget = lambda: next(b for b in h.ok("GET", "/api/budgets")["budgets"] if b["id"] == "team")
    usage = lambda: h.ok("GET", "/api/usage?by=account&since=2020-01-01")["usage"][0]

    def counted(task):
        """The use of a task's first turn, once both of its calls are in the meter."""
        until(lambda: near((meter(h, task) or [{"cost_usd": None}])[0]["cost_usd"], 0.7), "the running turn's use to be counted", 20, 0.1)

    def cut():
        """a turn cut midway, by a restart and by a stop, keeps what it had used, and a budget counts it"""
        h.ok("POST", "/api/budgets", {"id": "team", "scope": "org:default", "measure": "usd", "limit": 1.2, "period": "month", "tz": "UTC"})
        t = h.new_task(p, CUT.format("stopped is done"), title="Stopped", start=True)
        counted(t)
        v = h.task(t)
        check(v["turns"][0]["state"] == "running" and near(v["turns"][0]["cost_usd"], 0.7) and near(budget()["spent"], 0.7) and near(usage()["cost_usd"], 0.7),
              "a turn's use is counted while it runs: on the turn, against the budget, for the account", f"{v['turns'][0]} {budget()} {usage()}"[:700])
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, idle)
        r = meter(h, t)[0]
        check(v["turns"][0]["state"] in ("stopped", "interrupted", "failed") and near(v["turns"][0]["cost_usd"], 0.7) and near(r["cost_usd"], 0.7)
              and tokens(r) == (200, 1000, 20_000, 2000) and r["no_cost"] == "" and r["no_tokens"] == "" and r["model"] == "stand-in-model",
              "a turn a person stopped keeps the cost, the tokens and the model of the calls it had made", f"{v['turns'][0]} {r}"[:700])
        end = turn_end(h, t)["usage"]
        check(near(end["cost_usd"], 0.7) and end["output_tokens"] == 1000, "the record's entry of its end holds them", str(end))

        t = h.new_task(p, CUT.format("restarted is done"), title="Restarted", start=True)
        counted(t)
        h.kill(signal.SIGTERM); h.start()
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 1 and v["turns"][0]["state"] != "running")
        r = meter(h, t)[0]
        check(v["turns"][0]["state"] == "interrupted" and near(v["turns"][0]["cost_usd"], 0.7) and near(r["cost_usd"], 0.7)
              and tokens(r) == (200, 1000, 20_000, 2000) and r["no_cost"] == "" and r["model"] == "stand-in-model",
              "a turn a restart cut keeps the cost, the tokens and the model of the calls it had made", f"{v['turns'][0]} {r}"[:700])
        back = [e["detail"] for e in h.entries("workroom.recover", task=t)]
        check(len(back) == 1 and near(back[0]["usage"]["cost_usd"], 0.7), "the record says at the start after it what it had used", str(back)[:500])
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say more"})
        b, u = budget(), usage()
        check(status == 409 and "the budget for the organization Default" in said.get("error", "") and near(b["spent"], 1.4) and b["state"] == "stopped" and b["unmeasured"] == []
              and near(u["cost_usd"], 1.4) and u["turns_without_cost"] == 0,
              "both cut turns count against the budget, which refuses the next turn once they have used it up", f"{status} {said} {b} {u}"[:700])

    def unknown():
        """a turn cut before its program had said anything is not known, never 0"""
        t = h.new_task(p, "bash make it", title="Nothing said", kind="quiet", start=True)
        h.wait(t, lambda v: v["permissions"])  # its question waits, and the turn with it
        h.ok("POST", f"/api/tasks/{t}/stop")
        v = h.wait(t, idle)
        r = meter(h, t)[0]
        check(r["cost_usd"] is None and r["input_tokens"] is None and r["no_cost"] != "" and r["no_tokens"] != "" and v["turns"][0]["cost_usd"] is None,
              "a stopped turn whose program says no use is not known, with the reason, and never 0", f"{r} {v['turns'][0]}"[:600])

    def anew():
        """a turn whose program was started anew is counted in full, though its total begins again"""
        h.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "5"})
        t = h.new_task(p, "say one\ncost 2.07", title="Anew", start=True)
        h.wait(t, idle)
        # Workroom is started again, which kills the program it kept ready: that one never wrote its total down, so the
        # next one counts from nothing. The turns end with totals of $2.07, $2.56 and $3.06.
        check(any("fake_claude" in cmd for _, cmd in processes_of(h.home, h)), "the program is kept ready between turns", str(processes_of(h.home, h))[:300])
        h.kill(signal.SIGTERM); h.start()
        for n, words in ((2, "say two\ncost 2.56"), (3, "say three\ncost 0.5")):
            h.prompt(t, words)
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == n)
        rows, want = meter(h, t), (2.07, 2.56, 0.5)
        check(all(map(near, [r["cost_usd"] for r in rows], want)) and all(map(near, [x["cost_usd"] for x in v["turns"]], want))
              and [tokens(r) for r in rows] == [(12, 300, 2188, 500)] * 3,
              "the first turn of a program that counts from nothing again is counted in full ($2.56, not the $0.49 above the last total), and the one after it by itself",
              str([(r["cost_usd"], tokens(r)) for r in rows]) + str([(x["state"], x["outcome"]) for x in v["turns"]])[:300])
        total = h.ok("GET", "/api/usage?by=item&since=2020-01-01")["usage"]
        check(any(x["item"] == t and near(x["cost_usd"], 5.13) for x in total), "and the task's total is the sum of its turns", str(total)[:400])
        h.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "0"})

    part(cut)
    h.call("POST", "/api/budgets/team/remove")
    h.ok("POST", "/api/accounts", {"id": "quiet", "kind": "acp", "label": "Says no use", "program": FAKE_ACP})
    h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "quiet"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    for one in (unknown, anew):
        part(one)
    check(h.ok("GET", "/api/record/verify?fresh=1")["ok"], "the record still verifies after all of it")
