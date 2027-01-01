"""The flow check's `budget_changed` part: a budget that was changed warns by its new limit, and turns allowed past what it
counted before are none past what it counts now. `flow.py WORKROOM --only budget_changed` runs it alone."""
# fits: crates/workroom/src/budgets/held.rs crates/workroom/src/budgets/mod.rs crates/workroom/src/engine/budgets.rs
import signal
from flowlib import check, idle, new_repo, until, Workroom


# seconds: 8
def budget_changed(base, others):
    try:
        cfg = base / "bc-settings" / "config.toml"
        h = Workroom(base / "h-bc", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-bc"))})["id"]
        t = h.new_task(project, "say one", title="Talks", start=True)
        h.wait(t, lambda v: idle(v) and len(v["turns"]) == 1)
        turns = [1]

        def say():
            status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "say more"})
            if status == 200:
                turns[0] += 1
                h.wait(t, lambda v: idle(v) and len(v["turns"]) == turns[0])
            return status
        # Raised after its warning, it is used past the mark of the new limit too.
        h.ok("POST", "/api/budgets", {"id": "raised", "scope": "org:default", "measure": "turns", "limit": 2, "period": "total", "warn_at": 50})
        say()
        check(len(h.entries("budget.warn")) == 1, "past its mark it warns (1 of 2)", "")
        h.ok("POST", "/api/budgets/raised", {"limit": 6})
        say(); say()
        say()
        check([e["detail"]["limit"] for e in h.entries("budget.warn")] == [2, 6], "raised, it warns past the mark of its new limit (4 of 6, then the next turn)",
              str([(e["detail"]["spent"], e["detail"]["limit"]) for e in h.entries("budget.warn")]) + f" now {[(b['spent'], b['limit'], b['state']) for b in h.ok('GET', '/api/budgets')['budgets']]}")
        # Put back under what was used and raised again: neither limit warns a second time.
        h.ok("POST", "/api/budgets/raised", {"limit": 2})
        h.ok("POST", "/api/budgets/raised", {"limit": 6})
        said = say()
        check(said == 200 and len(h.entries("budget.warn")) == 2, "a limit that warned does not warn again when it is put back", str((said, len(h.entries("budget.warn")))))
        h.ok("POST", "/api/budgets/raised/remove")
        # Turns allowed past the budget of one account, which then is made to count the whole organization.
        h.ok("POST", "/api/budgets", {"id": "moved", "scope": "account:claude", "measure": "turns", "limit": 1, "period": "total"})
        h.ok("POST", "/api/budgets/moved/allow", {"turns": 50})
        h.ok("POST", "/api/budgets/moved", {"scope": "org:default", "measure": "tokens", "limit": 1})
        b = h.ok("GET", "/api/budgets")["budgets"][0]
        status = say()
        check(status == 409, "a turn past the limit of what it counts now is refused: nobody allowed one past that",
              str((status, b["scope"], b["spent"], b["limit"], b["state"], b["allowed_turns_left"])))
        # The same by hand, in the settings file.
        h.ok("POST", "/api/budgets/moved", {"scope": "account:claude", "measure": "turns", "limit": 1})
        allowed = lambda: h.ok("GET", "/api/budgets")["budgets"][0]["allowed_turns_left"]
        check(allowed() == 50, "made to count the account again, it has the turns allowed past that", str(allowed()))
        cfg.write_text(cfg.read_text().replace('"account:claude"', '"item"'))
        until(lambda: h.ok("GET", "/api/budgets")["budgets"][0]["scope"] == "item", "the file read again")
        cfg.write_text(cfg.read_text().replace('"item"', '"org:default"'))
        until(lambda: h.ok("GET", "/api/budgets")["budgets"][0]["scope"] == "org:default", "the file read again")
        check(allowed() == 0 and say() == 409, "changed in the file by hand, it has none either", str(allowed()))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
