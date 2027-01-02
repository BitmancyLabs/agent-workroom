"""The flow check's `rest_other_login` part: an account whose sign-in is another one now does not rest for the limit of the
one before, and what waited for that rest goes on by itself. `flow.py WORKROOM --only rest_other_login` runs it alone.
What the parts share is in flowlib.py."""
import signal
from flowlib import check, idle, record_of, step_yaml, workflow_yaml
from flow_account_fallback import two_accounts


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/searcher/may.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/accounts.rs crates/workroom/src/engine/account_runs.rs
# seconds: 25
def rest_other_login(base, others):
    try:
        h, project = two_accounts(base, "other-login", others)
        rests = lambda: [(a["resting_until"], a["login_dir"] if "login_dir" in a else "") for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "b"]

        def consent():
            h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        consent()
        (base / "other-login-settings" / "agents" / "onb.md").write_text("---\nname: On B\nkind: claude\naccount: b\n---\nWork.\n")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            "step-on-b", "go",
            step_yaml("go", "Go", "active", agent="onb", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"),
        )})
        msg = h.new_task(project, "say first", title="Queued", kind="b", start=True)
        h.wait(msg, lambda v: idle(v) and v["turns"])
        cut = h.new_task(project, f"limit {5 * 24 * 3600}\nsay resumed", title="Cut", kind="b", start=True)
        h.wait(cut, lambda v: idle(v) and v["turns"])
        check(len(record_of(h, cut, "account.rest")) == 1 and rests()[0][0], "b reached its weekly limit and rests", str(rests()))
        # A message queued on a resting task, and a workflow step start held in the line for the rest.
        step = h.new_task(project, "say step-ran\noutcome done", title="Step", workflow="step-on-b")
        h.wait(step, lambda v: (v["task"].get("waits") or {}).get("for") == "limit")
        h.prompt(msg, "say after-login")
        # The person puts another sign-in, of another plan, in its place.
        said = h.ok("POST", "/api/accounts/b", {"login_dir": "~/logins/c"})
        consent()
        check("the login it names now" in said["said"], "the account has another login", str(said)[:300])
        check(not rests()[0][0], "the account no longer rests after changing its login", str(rests()))
        t = h.new_task(project, "say hello", title="On the new login", kind="b")
        status, answer = h.call("POST", f"/api/tasks/{t}/start")
        check(status == 200, "a turn starts on the new login, which has used nothing", str((status, answer.get("error"), rests())))
        # What waited for the old rest goes on by itself: the cut turn, the workflow step start, and the queued message.
        cv = h.wait(cut, lambda v: idle(v) and len(v["turns"]) == 2)
        check(cv["turns"][-1]["state"] == "done", "the cut turn went on by itself", str(cv["turns"]))
        sv = h.wait(step, lambda v: v["task"]["state"] == "done" and v["turns"])
        check(sv["turns"][-1]["state"] == "done", "the workflow step went on by itself", str(sv["turns"]))
        mv = h.wait(msg, lambda v: idle(v) and len(v["turns"]) == 2)
        check(mv["turns"][-1]["state"] == "done", "the queued turn went on by itself", str(mv["turns"]))
        # Signing in again to the same limited plan costs at most one refused turn, then rests again with the right time.
        import time
        asked_at = int(time.time())
        again = h.new_task(project, f"limit {5 * 24 * 3600}", title="Same plan", kind="b", start=True)
        h.wait(again, lambda v: idle(v) and v["turns"])
        until_at = rests()[0][0]
        check(until_at and asked_at + 5 * 24 * 3600 - 30 <= until_at <= int(time.time()) + 5 * 24 * 3600 + 30, "a turn refused on the same plan puts the account to rest again with the right time", str((asked_at, until_at)))
        # Taken away, and another account made later under the same id.
        h.ok("POST", "/api/accounts/b/remove", {"move_to": "claude"})
        h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "New", "login_dir": "~/logins/b", "offer": True})
        check(not rests()[0][0], "nor does an account made under the id of a removed one rest for that one's limit", str(rests()))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
