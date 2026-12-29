"""The flow check's parts about an account's usage limit, each in a Workroom of its own: `flow.py WORKROOM --only account_limits`
runs the first alone. What the parts share is in flowlib.py.

No limit here is waited out: each lasts an hour or more, and the clock that rests go by is moved past it."""
import datetime, json, pathlib, signal, time
from flowlib import check, FAKE, FAKE_ACP, idle, new_repo, record_of, says, step_yaml, until, workflow_yaml, Workroom

HOUR = 3600
# How long after a reset what waited for it goes (AFTER_RESET_SECS in rest.rs).
MARGIN = 15


class Clocked:
    """A Workroom with a project, whose clock for rests can be moved (WORKROOM_TEST_CLOCK_FILE)."""
    def __init__(self, base, others, name, hooks=None):
        self.file, self.ahead = base / f"{name}-clock", 0
        self.file.write_text("0")
        self.h = Workroom(base / f"h-{name}", {"WORKROOM_TEST_CLOCK_FILE": str(self.file), **(hooks or {})}).start(); others.append(self.h)
        self.project = self.h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"]

    def move_to(self, when):
        """The clock stands at `when` now, and goes on from there."""
        self.ahead = when - int(time.time())
        new = self.file.with_suffix(".new")
        new.write_text(str(self.ahead)); new.replace(self.file)

    def began(self, turn):
        """When a turn that started since the clock was last moved began, by that clock."""
        return turn["started_ts"] + self.ahead


# seconds: 6
def account_limits(base, others):
    """An account that reached its usage limit rests until the limit resets: no turn starts on it meanwhile, and the
    turn it cut starts again by itself afterwards."""
    try:
        w = Clocked(base, others, "limit")
        h, project = w.h, w.project
        t3 = h.new_task(project, "say first", title="Talks later", start=True)
        h.wait(t3, lambda v: idle(v) and v["turns"])
        # A refusal that a later event lifts (allowed again) is no limit: a turn that then fails for another reason
        # rests no account.
        tl = h.new_task(project, "ratelimit rejected\nratelimit allowed\nfail", title="Lifted", start=True)
        vl = h.wait(tl, lambda v: idle(v) and v["turns"])
        check(vl["turns"][-1]["state"] == "failed" and not record_of(h, tl, "account.rest")
              and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
              "a refused limit that a later event allows again, then a crash, rests no account", str(record_of(h, tl, "account.rest")))
        # Two hours: an account whose program gave no time rests for one.
        t = h.new_task(project, f"limit {2 * HOUR}\nwritenow after.txt ok", title="Cut by the limit", start=True)
        v = h.wait(t, lambda v: idle(v) and v["turns"])
        rest = record_of(h, t, "account.rest")
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        check(v["turns"][-1]["state"] == "failed" and len(rest) == 1 and rest[0]["kind"] == "five_hour"
              and rest[0]["until"] == rest[0]["said_until"] and v["turns"][-1]["started_ts"] + 2 * HOUR <= rest[0]["until"] <= time.time() + 2 * HOUR
              and any("reached its usage limit" in n and "starts this turn again" in n and "A message you send meanwhile waits for the reset and goes after it" in n
                      and "take it over sooner" not in n for n in notes),
              "a turn the account's usage limit refused says so, and the account rests until the time the program gave", str(rest) + str(notes[-2:]))
        account = rest[0]["account"]
        row = [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == account]
        check(row and row[0]["resting_until"] == rest[0]["until"] and row[0]["resting_kind"] == "five_hour",
              "the account shows until when it rests", str(row[:1]))
        t2 = h.new_task(project, "say hello", title="Waits")
        status, said = h.call("POST", f"/api/tasks/{t2}/start")
        check(status == 409 and "rests until" in said.get("error", "") and not h.task(t2)["turns"],
              "no other turn starts on the resting account, and the refusal says until when", str(said))
        q = h.ok("POST", f"/api/tasks/{t3}/prompt", {"text": "say later"})
        check(q.get("queued_now") and len(h.task(t3)["turns"]) == 1,
              "a message to an item on the resting account waits in its line instead of being refused", str(q.get("queued")))
        w.move_to(rest[0]["until"] + MARGIN)
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v))
        check(v["turns"][-1]["state"] == "done" and "usage limit" in v["turns"][-1]["prompt"]
              and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == ["after.txt"],
              "once the limit has reset, the cut turn starts again by itself and finishes the work", str([x["state"] for x in v["turns"]]))
        sent = h.entries("prompt.send", task=t)
        check(len(sent) == 2 and sent[-1]["actor"] == "person" and sent[-1]["detail"].get("after_limit") is True and sent[-1]["detail"]["resumes"],
              "the record names who asked the cut turn as who asked its start again, says it is one, and that it goes on in its conversation",
              str([(e["actor"], e["detail"].get("after_limit")) for e in sent]))
        v3 = h.wait(t3, lambda v: len(v["turns"]) == 2 and idle(v))
        check(v3["turns"][-1]["state"] == "done" and "later" in says(v3)[-1],
              "once the limit has reset, the message that waited goes by itself", str(says(v3)[-2:]))
        h.ok("POST", f"/api/tasks/{t2}/start")
        v2 = h.wait(t2, lambda v: idle(v) and v["turns"])
        check(v2["turns"][-1]["state"] == "done" and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]],
              "after the reset the account takes turns again and no longer shows as resting")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the usage limit checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


# fits: crates/workroom/src/engine/rest.rs
# seconds: 6
def two_cut_on_one_account(base, others):
    """Two items cut on one account, the second with a later reset: the first waits for that one, and both start
    again."""
    try:
        w = Clocked(base, others, "limit2")
        h = w.h
        late = h.new_task(w.project, f"waitfor go\nlimit {3 * HOUR}\nwritenow late.txt ok", title="Cut later", start=True)
        h.wait(late, lambda v: v["task"]["state"] == "working")
        early = h.new_task(w.project, f"limit {2 * HOUR}\nwritenow early.txt ok", title="Cut first", start=True)
        h.wait(early, lambda v: idle(v) and v["turns"])
        h.go(late)
        h.wait(late, lambda v: idle(v) and v["turns"])
        first, last = (record_of(h, t, "account.rest")[0]["until"] for t in (early, late))
        # Past the first reset alone. The look at the clock that finds the first one due moves it to the later reset.
        w.move_to(first + MARGIN)
        h.wait(early, lambda v: (v["task"]["resumes_at"] or 0) >= last)
        w.move_to(last + MARGIN)
        h.wait(late, lambda v: len(v["turns"]) == 2)
        h.go(late)  # the turn started again asks the same once more
        for t, file in ((early, "early.txt"), (late, "late.txt")):
            v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v))
            notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
            check(v["turns"][-1]["state"] == "done" and [f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff")["files"]] == [file]
                  and first < last <= w.began(v["turns"][-1]) and not any("could not start again" in n for n in notes),
                  f"an item cut on an account that another item's limit then rested longer starts again after the later reset ({file})",
                  str([(x["state"], x["started_ts"]) for x in v["turns"]]) + str((first, last, w.ahead)) + str(notes[-3:]))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of two items cut on one account could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/composer/queue.rs
# seconds: 6
def cut_twice(base, others):
    """An account whose limit never lets the turn through: the cut turn starts again once, and not again, with the
    request as it first was. A message written while the account rests after that goes by itself after the reset,
    though the item's last turn failed, and not before the margin after the reset."""
    try:
        w = Clocked(base, others, "limit3")
        h, asked = w.h, f"limitalways {2 * HOUR}\nsay never"
        t = h.new_task(w.project, asked, title="Always limited", start=True)
        h.wait(t, lambda v: idle(v) and v["turns"])
        w.move_to(record_of(h, t, "account.rest")[0]["until"] + MARGIN)
        h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v))
        q = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say after the reset"})
        v = h.task(t)
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        check([x["state"] for x in v["turns"]] == ["failed", "failed"] and v["task"]["resumes_at"] is None
              and any("does not start this turn a third time" in n for n in notes),
              "a turn that was started again after a limit and is cut again is not started again a second time",
              str([x["state"] for x in v["turns"]]) + str(notes[-2:]))
        check(v["turns"][1]["prompt"].count("The request was:") == 1 and v["turns"][1]["prompt"].endswith(asked),
              "the start again asks the request as it first was, not wrapped twice", v["turns"][1]["prompt"][:400])
        check(q.get("queued_now") and len(v["turns"]) == 2, "a message written while the account rests waits", str(q.get("queued")))
        # Past the reset, and three seconds before the margin is over.
        rest = record_of(h, t, "account.rest")[-1]
        w.move_to(rest["until"] + MARGIN - 3)
        v = h.wait(t, lambda v: len(v["turns"]) == 3 and idle(v))
        check(v["turns"][2]["state"] == "done" and "after the reset" in says(v)[-1] and w.began(v["turns"][2]) >= rest["until"] + MARGIN,
              "the message that waited for the reset goes by itself after it, 15 seconds on, though the item's last turn failed",
              str([(x["state"], x["started_ts"]) for x in v["turns"]]) + str((rest["until"], w.ahead)))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of a turn cut twice could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


# fits: crates/workroom/src/engine/rest.rs
# seconds: 6
def cut_on_its_chain(base, others):
    """A cut turn that was given a message from another agent starts again on that message's chain: what it sends
    then is one hop further along it, not the first of a new chain."""
    try:
        w = Clocked(base, others, "limit4")
        h = w.h
        x = h.new_task(w.project, "say ready", title="Sender", start=True)
        y = h.new_task(w.project, "say ready", title="Cut with a note", start=True)
        h.wait(x, lambda v: idle(v) and v["turns"]); h.wait(y, lambda v: idle(v) and v["turns"])
        h.ok("POST", f"/api/tasks/{x}/prompt", {"text": f'wr send_message {{"to": {y}, "text": "say the note"}}'})
        h.wait(x, lambda v: idle(v) and len(v["turns"]) == 2)
        note = [m for m in h.ok("GET", f"/api/tasks/{y}/messages")["messages"] if m["from_task"] == x]
        h.ok("POST", f"/api/tasks/{y}/prompt", {"text": f"limit {2 * HOUR}\n" + f'wr send_message {{"to": {x}, "text": "say back"}}'})
        h.wait(y, lambda v: idle(v) and len(v["turns"]) == 2)
        w.move_to(record_of(h, y, "account.rest")[0]["until"] + MARGIN)
        v = h.wait(y, lambda v: len(v["turns"]) == 3 and idle(v))
        back = [m for m in h.ok("GET", f"/api/tasks/{x}/messages")["messages"] if m["from_task"] == y]
        check(note and back and back[0]["chain"] == note[0]["chain"] and back[0]["hop"] == 1,
              "what a turn started again after a limit sends goes on along the cut turn's chain of messages, one hop further",
              json.dumps(note)[:300] + json.dumps(back)[:300] + str([t["state"] for t in v["turns"]]))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of a cut turn's chain could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


def _agy_stand_in(base, name, usage_file, asked_file=None):
    """A single stand-in `agy` file bound into the sandbox: answers plan commands and runs fake_acp.py for turns."""
    bin_dir = base / f"{name}-bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    fake_acp = pathlib.Path(FAKE_ACP).read_text().replace('"fast"', '"gemini-3-pro"')
    record = f"    open({str(asked_file)!r}, 'a').write('asked\\n')\n" if asked_file else ""
    shim = (
        "import sys\n"
        "if sys.argv[1:] == ['--version']:\n"
        "    print('agy 1.6.4 (stand-in)'); raise SystemExit(0)\n"
        "if sys.argv[1:] == ['login', '--status']:\n"
        "    raise SystemExit(0)\n"
        "if sys.argv[1:] == ['usage', '--json']:\n"
        + record
        + f"    print(open({str(usage_file)!r}).read(), end=''); raise SystemExit(0)\n"
    )
    nl = fake_acp.index("\n")
    prog = bin_dir / "agy"
    prog.write_text(fake_acp[: nl + 1] + shim + fake_acp[nl + 1 :])
    prog.chmod(0o755)
    return prog


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/acp.rs crates/workroom/src/engine/kept_for_me.rs
# seconds: 10
def antigravity_limits(base, others):
    """An Antigravity CLI turn that ends with a quota warning line after a tool call rests the account until the
    plan's reset time, does not ask for an outcome, holds other work on the account while another account runs, and
    goes on once in the same conversation after the reset."""
    try:
        reset_ts = int(time.time()) + 2 * HOUR
        reset_iso = datetime.datetime.fromtimestamp(reset_ts, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        usage_file = base / "agy-usage.json"
        usage_file.write_text(json.dumps({
            "command": {"name": "usage", "data": {"groups": [
                {"display_name": "Gemini Models", "buckets": [
                    {"bucket_id": "g-5h", "window": "5h", "remaining_fraction": 0.005, "reset_time": reset_iso}
                ]}
            ]}}
        }))
        asked_file = base / "agy-asked"
        asked_file.write_text("")
        prog = _agy_stand_in(base, "agy-limit", usage_file, asked_file)
        me = base / "person"
        other_login = me / "other-claude"
        other_login.mkdir(parents=True, exist_ok=True)
        (other_login / ".credentials.json").write_text("stand-in sign-in\n")
        agy_token = me / ".gemini" / "antigravity-cli" / "antigravity-oauth-token"
        agy_token.parent.mkdir(parents=True, exist_ok=True)
        agy_token.write_text("stand-in token\n")
        cfg = base / "agy-limit-cfg" / "config.toml"
        cfg.parent.mkdir(parents=True, exist_ok=True)
        cfg.write_text(
            f'[agent]\nkind = "antigravity"\nkinds = "antigravity,other"\n\n'
            f'[accounts.other]\nkind = "claude"\nprogram = "{FAKE}"\nlogin_dir = "{other_login}"\n'
        )
        hooks = {
            "HOME": str(me),
            "WORKROOM_AGENT_KIND": "antigravity",
            "WORKROOM_AGENT_PROGRAM": str(prog),
            "WORKROOM_AGENT_ARGS": "acp",
            "WORKROOM_AGENT_LOGIN_FILE": str(agy_token),
            "WORKROOM_AGENT_EGRESS": "",
            "WORKROOM_CONFIG": str(cfg),
        }
        w = Clocked(base, others, "agylimit", hooks)
        h, project = w.h, w.project
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("agy-flow", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("work", "Work", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "passed"}),
            step_yaml("passed", "Passed", "done"))})
        warning = "⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 2h47m42s."
        prompt = f"getweb https://example.com\nagylimit {warning}\nsay OUTCOME: done"
        t = h.new_task(project, prompt, title="Cut Antigravity", workflow="agy-flow")
        h.ok("POST", f"/api/tasks/{t}/move", {"step": "work"})
        v = h.wait(t, lambda v: idle(v) and v["turns"])
        rest = record_of(h, t, "account.rest")
        notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        results = [e["data"] for e in v["events"] if e["kind"] == "result"]
        status = h.ok("GET", f"/api/tasks/{t}/status")
        row = [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == rest[0]["account"]]
        check(v["turns"][-1]["state"] == "failed" and len(v["turns"]) == 1
              and len(rest) == 1 and rest[0]["kind"] == "Gemini, 5-hour" and rest[0]["until"] == reset_ts
              and v["task"]["step"] == "work"
              and asked_file.read_text().count("asked") >= 1
              and any("reached its usage limit (Gemini, 5-hour)" in n and "rests until" in n for n in notes),
              "an Antigravity quota line asks the plan anew, rests the account until its reset, and does not ask for an outcome",
              str((rest, v["task"]["step"], asked_file.read_text(), row[0].get("usage") if row else None, row[0].get("version") if row else None)))
        last_reply = (status.get("last_reply") or {}).get("text") or ""
        check("⚠" not in last_reply and not any("⚠" in (r.get("text") or "") for r in results),
              "the warning line is not shown as the agent's last reply or as the turn's result",
              str((last_reply, results)))
        check(row and row[0]["resting_until"] == reset_ts and row[0]["resting_kind"] == "Gemini, 5-hour",
              "the Antigravity account shows until when it rests and which limit", str(row[:1]))
        t2 = h.new_task(project, "say hello", title="Waits on Antigravity")
        st, said = h.call("POST", f"/api/tasks/{t2}/start")
        check(st == 409 and "rests until" in said.get("error", "") and not h.task(t2)["turns"],
              "a second task on the resting Antigravity account waits", str(said))
        t3 = h.new_task(project, "say other ran", title="Runs on other", kind="other", start=True)
        v3 = h.wait(t3, lambda v: idle(v) and v["turns"])
        check(v3["turns"][-1]["state"] == "done", "a task on another account runs while Antigravity rests", str(v3["turns"]))
        w.move_to(reset_ts + MARGIN)
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and v["task"]["step"] == "passed" and v["task"]["state"] == "done")
        sent = h.entries("prompt.send", task=t)
        check(v["turns"][-1]["state"] == "done" and len(v["sessions"]) == 1
              and sent[-1]["detail"].get("after_limit") is True and sent[-1]["detail"]["resumes"],
              "after the reset the cut Antigravity turn goes on once in the same conversation and moves the item on",
              str(([x["state"] for x in v["turns"]], v["task"]["step"], sent[-1]["detail"])))
        h.kill(signal.SIGTERM)
    except Exception as e:
        detail = getattr(e, "stderr", None) or str(e)
        check(False, "the Antigravity usage limit checks could not run to their end", f"{type(e).__name__}: {detail[:500]}")


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/acp.rs
# seconds: 6
def antigravity_stop_while_asking_plan(base, others):
    """If the person stops an Antigravity turn while its plan is being asked, the turn ends stopped by the person,
    no account rests, and nothing goes on by itself after the reset."""
    try:
        reset_ts = int(time.time()) + 2 * HOUR
        reset_iso = datetime.datetime.fromtimestamp(reset_ts, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        usage_file = base / "agy-stop-usage.json"
        usage_file.write_text(json.dumps({
            "command": {"name": "usage", "data": {"groups": [
                {"display_name": "Gemini Models", "buckets": [
                    {"bucket_id": "g-5h", "window": "5h", "remaining_fraction": 0.005, "reset_time": reset_iso}
                ]}
            ]}}
        }))
        hold = base / "plan-hold"
        hold.write_text("")
        prog = _agy_stand_in(base, "agy-stop", usage_file)
        agy_token = base / "stop-person" / ".gemini" / "antigravity-cli" / "antigravity-oauth-token"
        agy_token.parent.mkdir(parents=True, exist_ok=True)
        agy_token.write_text("stand-in token\n")
        hooks = {
            "HOME": str(base / "stop-person"),
            "WORKROOM_AGENT_KIND": "antigravity",
            "WORKROOM_AGENT_PROGRAM": str(prog),
            "WORKROOM_AGENT_ARGS": "acp",
            "WORKROOM_AGENT_LOGIN_FILE": str(agy_token),
            "WORKROOM_AGENT_EGRESS": "",
            "WORKROOM_CONFIG": str(base / "agy-stop-cfg" / "config.toml"),
            "WORKROOM_TEST_PLAN_HOLD": str(hold),
        }
        w = Clocked(base, others, "agystop", hooks)
        h, project = w.h, w.project
        warning = "⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 2h47m42s."
        t = h.new_task(project, f"getweb https://example.com\nagylimit {warning}\nsay done", title="Stopped while asking plan", start=True)
        until(lambda: hold.exists() and hold.read_text() == "waits", "Workroom to hold after asking the plan", 30)
        h.ok("POST", f"/api/tasks/{t}/stop")
        hold.unlink()
        v = h.wait(t, lambda v: idle(v) and v["turns"])
        status = h.ok("GET", f"/api/tasks/{t}/status")
        last_reply = (status.get("last_reply") or {}).get("text") or ""
        results = [e["data"] for e in v["events"] if e["kind"] == "result"]
        check(v["turns"][-1]["state"] == "stopped" and not record_of(h, t, "account.rest")
              and not [a for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]]
              and v["task"]["resumes_at"] is None,
              "stopping while the plan is asked ends the turn stopped by the person with no rest",
              str((v["turns"][-1]["state"], record_of(h, t, "account.rest"), v["task"]["resumes_at"])))
        check("⚠" not in last_reply and not any("⚠" in (r.get("text") or "") for r in results),
              "the warning line is not shown as the agent's last reply or as the turn's result after a stop",
              str((last_reply, results)))
        w.move_to(reset_ts + MARGIN)
        time.sleep(0.5)
        check(len(h.task(t)["turns"]) == 1, "nothing goes on by itself after the reset when the person stopped the turn")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the stop-while-asking-plan check could not run to its end", f"{type(e).__name__}: {str(e)[:300]}")
