"""The flow check's parts about a message that waits for something else than a turn (an account's reset, a restart, the
project's made files), written to an item that waits for the person: `flow.py WORKROOM --only kept_answers` runs the first
alone. What the parts share is in flowlib.py."""
import http.client, json, pathlib, re, signal, threading, time
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, rested, says, step_yaml, until, workflow_yaml, Workroom
from flow_account_limits import Clocked, HOUR, MARGIN

WAITS = {"enter": ["wait_for_person"]}
# How an item comes to wait for the person: what its agent is asked first, and the step it is in then.
KINDS = {
    "its step says so": ("outcome ready", "ready"),
    "its step has a comment list": ("outcome talk", "talk"),
    "its agent asked": ("outcome blocked", "needs"),
    "its turn failed": ("fail", "work"),
    "it does not wait": ("outcome free", "free"),
}
WAITING = [k for k in KINDS if k != "it does not wait"]


def workflow(h, id="kept", agent=""):
    named = {"agent": agent} if agent else {}
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
        id, "work",
        step_yaml("work", "Working", "active", **named, on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                  outcomes={"ready": "ready", "talk": "talk", "blocked": "needs", "free": "free", "again": "again"}),
        step_yaml("ready", "Ready for you", "waiting", on=WAITS, outcomes={"more": "work"}),
        step_yaml("talk", "Talk", "waiting", on={**WAITS, "comment": ["start_agent"], "turn_end": ["wait_for_person"]}),
        step_yaml("needs", "Needs you", "waiting", on=WAITS),
        step_yaml("again", "Waits after each turn", "waiting", on={**WAITS, "turn_end": ["wait_for_person"]}),
        step_yaml("free", "Free", "active"), step_yaml("end", "End", "done"))})


def waits_for_you(v):
    return bool(v["workflow"]["waiting"])


def comes_to(h, t, step, waits=True):
    return h.wait(t, lambda v: idle(v) and rested(v) and v["turns"] and v["task"]["step"] == step and waits_for_you(v) == waits)


def items(h, project, before=""):
    """An item of each of KINDS, come to where it is to wait."""
    made = {k: h.new_task(project, before + first, title=k.capitalize(), workflow="kept", mode="accept-edits") for k, (first, _) in KINDS.items()}
    for k, t in made.items():
        comes_to(h, t, KINDS[k][1], k in WAITING)
    return made


def order(v):
    """Which of the person's messages each turn was for, in the order the turns began. A `comment` list tells its agent
    what was said before too, so it is the last one a turn names."""
    named = [re.findall(r"say (m\d|older)", t["prompt"]) for t in v["turns"]]
    return [n[-1] for n in named if n]


def seen(h, t, want, secs=40):
    """The item once `want(view)` holds, or as it is after `secs`: a check then says so of this item, and the others follow."""
    try:
        return h.wait(t, want, secs)
    except AssertionError:
        return h.task(t)


def all_went(h, t, want):
    """Whether every message of the item goes, in this order, and its last turn ends."""
    over = lambda v: idle(v) and rested(v) and not v["queued"] and len(order(v)) >= len(want)
    v = seen(h, t, over)
    return over(v) and order(v) == want, str((order(v), [q["text"] for q in v["queued"]], [x["state"] for x in v["turns"]]))


def waits_for(v):
    return (v["task"]["waits"] or {}).get("for")


def went_its_way(h, kind, t, words):
    """What the messages set off: the step's list, with an entry in the record for each, or a turn of the item's agent."""
    told = [e["detail"]["text"].split("\n")[0] for e in h.entries("task.comment", task=t)]
    by = [e["detail"]["by"] for e in h.acted(t, "start_agent")]
    lists = kind == "its step has a comment list"
    check(order(h.task(t)) == words and told == ([f"say {w}" for w in words] if lists else []) and by.count("comment") == (len(words) if lists else 0),
          "each ran the step's comment list" if lists else f"each began a turn of the item's agent, where {kind}", f"{told} {by}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/waits.rs crates/workroom/src/engine/rest.rs
# seconds: 30
def kept_answers(base, others):
    """Messages written while an account rests, to items that wait for the person: they go by themselves after the reset,
    in the order written, and one written just after the reset goes behind them. One written while a turn ran does not."""
    try:
        w = Clocked(base, others, "kept")
        h, p = w.h, w.project
        workflow(h)
        made = items(h, p)
        # A message written while a turn ran, in an item that then waits: the person looks at the result first.
        held = {step: h.new_task(p, f"waitfor go\noutcome {step}", title=f"Held in {step}", workflow="kept") for step in ("ready", "again")}
        for step, t in held.items():
            h.wait(t, lambda v: v["task"]["state"] == "working" and v["turns"])
            h.prompt(t, "say older")
            h.go(t)
            comes_to(h, t, step)
        cut = h.new_task(p, f"limit {2 * HOUR}\noutcome ready", title="Cut by the limit", workflow="kept")
        until(lambda: h.entries("account.rest", task=cut), "the account to rest")
        reset = h.entries("account.rest", task=cut)[0]["detail"]["until"]
        h.wait(cut, idle)
        check(all(waits_for(h.task(t)) is None and len(h.task(t)["queued"]) == 1 for t in held.values()),
              "of a message held for you to look first, nothing says that it goes by itself")

        # m1 stands at its `waitfor`, so that the item can be looked at while its turn runs.
        for k, t in made.items():
            h.prompt(t, "say m1\nwaitfor go"); h.prompt(t, "say m2")
        for t in (*held.values(), cut):
            h.prompt(t, "say m1")
        said = {k: waits_for(h.task(t)) for k, t in made.items()}
        check(set(said.values()) == {"limit"}, "a message that waits for the reset is told as what the item waits for, also where it waits for you", str(said))

        w.move_to(reset + 2)
        time.sleep(3)  # the clock is looked at each second: what would start too early has the time to
        early = {k: order(h.task(t)) for k, t in made.items()}
        check(not any(early.values()), "none goes before the margin after the reset", str(early))
        for t in made.values():
            h.prompt(t, "say m3")
        w.move_to(reset + MARGIN)
        for k, t in made.items():
            v = seen(h, t, lambda v: v["task"]["state"] == "working" and order(v))
            check(order(v) == ["m1"] and not waits_for_you(v), f"after the reset the first goes by itself where {k}, and answers the wait", str(order(v)))
        stop = threading.Event()

        def lets_go():
            """A list tells its agent m1 again with each message, `waitfor go` too, so the item is let go on as often."""
            while not stop.wait(0.2):
                for t in made.values():
                    v = h.task(t)
                    if v["turns"][-1]["state"] == "running":
                        try:
                            (pathlib.Path(h.home) / "sessions" / f"s{v['turns'][-1]['session_id']}" / "work" / "go").write_text("")
                        except OSError:
                            pass  # its turn has just ended
        going = threading.Thread(target=lets_go, daemon=True); going.start()
        for k, t in made.items():
            ok, detail = all_went(h, t, ["m1", "m2", "m3"])
            check(ok, f"they go in the order written, the one written just after the reset last, where {k}", detail)
            went_its_way(h, k, t, ["m1", "m2", "m3"])
        stop.set(); going.join()

        ok, detail = all_went(h, held["ready"], ["m1", "older"])
        check(ok, "a promised message goes past one that is held for you, which is next once the item waits for you no more", detail)
        v = h.wait(held["again"], lambda v: order(v) and idle(v) and rested(v) and waits_for_you(v))
        time.sleep(2)
        v = h.task(held["again"])
        check(order(v) == ["m1"] and [q["text"] for q in v["queued"]] == ["say older"] and waits_for(v) is None and waits_for_you(v),
              "where the item waits for you again, the held one still stands there, and the item says that it waits for you", str((order(v), v["queued"], v["task"]["waits"])))
        v = h.wait(cut, lambda v: idle(v) and rested(v) and order(v))
        check([x["state"] for x in v["turns"]] == ["failed", "done", "done"] and order(v) == ["m1"] and not v["queued"],
              "one written while a cut turn was still to go on goes after that turn, also where it ends in a step that waits for you", str([(x["state"], x["prompt"][:60]) for x in v["turns"]]))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of messages kept for a reset could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/waits.rs crates/workroom/src/engine/restart.rs
# seconds: 20
def kept_answers_restart(base, others):
    """The same for messages written while Workroom waits to restart."""
    try:
        clock = base / "kept-r-clock"; clock.write_text("0")
        h = Workroom(base / "h-kept-r", {"WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
        p, q = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-kept-r{n}"))})["id"] for n in (1, 2))
        workflow(h)
        made = items(h, p)
        h.ok("POST", f"/api/projects/{q}/check-command", {"command": GATE})
        checked = h.new_task(q, "writenow a.txt a", title="Checked", mode="accept-edits", start=True)
        at_gate(h, "c*")
        run = h.ok("GET", "/api/restart")["run"]
        h.ok("POST", "/api/restart")
        for t in made.values():
            h.prompt(t, "say m1"); h.prompt(t, "say m2")
        said = {k: (waits_for(h.task(t)), order(h.task(t))) for k, t in made.items()}
        check(all(s == ("restart", []) for s in said.values()), "a message that waits for the restart is told as what the item waits for, also where it waits for you", str(said))
        open_gate(h, "c*")

        def up():
            try:
                return h.call("GET", "/api/restart")[1]["run"] != run
            except (OSError, http.client.HTTPException):  # not up yet, or it closed in the middle of an answer
                return False
        until(up, "Workroom to have started again", 60, 0.1)
        for k, t in made.items():
            ok, detail = all_went(h, t, ["m1", "m2"])
            check(ok, f"after the restart both go by themselves, in their order, where {k}", detail)
            went_its_way(h, k, t, ["m1", "m2"])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of messages kept for a restart could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/made.rs
# seconds: 25
def kept_answers_made(base, others):
    """The same for messages written while the project's made files are written again."""
    try:
        h = Workroom(base / "h-kept-m", {"WORKROOM_MACHINE_COMMAND_MEMORY": "0"}).start(); others.append(h)
        repo = new_repo(base / "repo-kept-m")
        (repo / "out.txt").write_text("0\n"); git(repo, "add", "-A"); git(repo, "commit", "-qm", "made")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{p}/made-files", {"files": "out.txt", "command": f"{GATE}; echo made > out.txt"})
        workflow(h)
        made = items(h, p, before="writenow out.txt mine\n")
        (repo / "out.txt").write_text("theirs\n"); git(repo, "commit", "-qam", "theirs")
        for k, t in made.items():
            update = threading.Thread(target=lambda: h.call("POST", f"/api/tasks/{t}/update"), daemon=True)
            update.start()
            at_gate(h, f"m{t}", "setups")
            h.prompt(t, "say m1"); h.prompt(t, "say m2")
            before = order(h.task(t))
            open_gate(h, f"m{t}", "setups")
            update.join(60)
            ok, detail = all_went(h, t, ["m1", "m2"])
            check(ok and not before, f"once the files are made both go by themselves, in their order, where {k}", detail)
            went_its_way(h, k, t, ["m1", "m2"])
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of messages kept while files are made could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/agent_stop.rs
# seconds: 20
def kept_answers_held(base, others):
    """What holds an item holds such a message too: a pause of its agent, a paused project, "Before you start". Once that
    is lifted they go by themselves, with one written meanwhile behind them."""
    try:
        w = Clocked(base, others, "kept-h")
        h = w.h
        h.ok("POST", "/api/orgs/default/agents", {"name": "Careful", "kind": "claude", "instructions": "short"})
        workflow(h); workflow(h, "careful", "careful")
        other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-kept-h2"))})["id"]
        agent = h.new_task(w.project, "outcome again", title="Its agent is paused", workflow="careful", agent="careful")
        project = h.new_task(other, "outcome again", title="Its project is paused", workflow="kept")
        consent = h.new_task(w.project, "outcome again", title="Before you start", workflow="kept")
        three = (agent, project, consent)
        for t in three:
            comes_to(h, t, "again")
        cut = h.new_task(w.project, f"limit {2 * HOUR}", title="Cut by the limit", start=True)
        until(lambda: h.entries("account.rest", task=cut), "the account to rest")
        for t in three:
            h.prompt(t, "say m1"); h.prompt(t, "say m2")
        h.ok("POST", "/api/orgs/default/agents/careful/pause", {"how": "finish"})
        h.ok("POST", f"/api/projects/{other}/pause", {})
        h.ok("POST", "/api/settings", {"key": "rules.other_tools", "value": "allow"})
        for t in (project, consent):
            h.prompt(t, "say m3")
        w.move_to(h.entries("account.rest", task=cut)[0]["detail"]["until"] + MARGIN)
        time.sleep(3)  # the clock is looked at each second: what would start has the time to
        went = [order(h.task(t)) for t in three]
        check(h.ok("GET", "/api/consent")["accepted"] is False and went == [[], [], []] and len(h.task(consent)["queued"]) == 3,
              "while \"Before you start\" is not accepted none goes after the reset", str(went))

        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        ok, detail = all_went(h, consent, ["m1", "m2", "m3"])
        check(ok, "accepted, they go by themselves in their order, the one written meanwhile last", detail)

        until(lambda: (h.task(agent)["task"]["line"] or {}).get("for") == "paused", "the message to wait for its paused agent")
        h.prompt(agent, "say m3")
        refused = h.call("POST", f"/api/tasks/{project}/prompt", {"text": "say m4"})
        time.sleep(2)
        went = [order(h.task(t)) for t in (agent, project)]
        check(went == [[], []], "a paused agent and a paused project hold theirs still", str(went))
        check(refused[0] == 409 and "is paused" in refused[1]["error"] and len(h.task(project)["queued"]) == 3,
              "a message to an item of a paused project is refused, as before", str(refused))

        h.ok("POST", "/api/orgs/default/agents/careful/resume", {"how": "all"})
        ok, detail = all_went(h, agent, ["m1", "m2", "m3"])
        check(ok, "once the agent is started again they go by themselves in their order, the one written meanwhile last", detail)
        h.ok("POST", f"/api/projects/{other}/pause", {"paused": False})
        ok, detail = all_went(h, project, ["m1", "m2", "m3"])
        check(ok, "once the project is resumed they go by themselves in their order, the one written meanwhile last", detail)
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of kept messages that something holds could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 15
def kept_answers_moved(base, others):
    """The item is moved, or an outcome chosen, while a message waits for the reset: the step's start waits for it too and
    goes first, with the words of that choice, and the message goes behind it, once. And one that a budget refuses goes
    back to the box, with the one written behind it."""
    try:
        w = Clocked(base, others, "kept-v", {"WORKROOM_CONFIG": str(base / "kept-v.toml")})
        h, p = w.h, w.project
        workflow(h)
        moved, chosen = (h.new_task(p, "outcome ready", title=title, workflow="kept") for title in ("Moved", "Chosen"))
        spent = h.new_task(p, "say ready", title="Spent", start=True)
        for t in (moved, chosen):
            comes_to(h, t, "ready")
        for n in (2, 3):
            h.wait(spent, lambda v: idle(v) and len(v["turns"]) == n - 1)
            h.prompt(spent, "say more")
        h.wait(spent, lambda v: idle(v) and len(v["turns"]) == 3)
        h.ok("POST", "/api/budgets", {"id": "few", "scope": "item", "measure": "turns", "limit": 3, "period": "month", "tz": "UTC"})
        cut = h.new_task(p, f"limit {2 * HOUR}", title="Cut by the limit", start=True)
        until(lambda: h.entries("account.rest", task=cut), "the account to rest")
        for t in (moved, chosen):
            h.prompt(t, "say m1\ntold")
        h.prompt(spent, "say m1")
        words = "look at the blue one\ntold\nsay looked\noutcome ready"  # an outcome's line comes with the last words said once more
        h.move(moved, "work", message=words)
        h.ok("POST", f"/api/tasks/{chosen}/outcome", {"word": "more", "message": words})
        for t in (moved, chosen):
            until(lambda: h.entries("turn.line", task=t), "the step's start to wait in the line")
            v = h.task(t)
            check(v["task"]["step"] == "work" and idle(v) and not waits_for_you(v) and order(v) == [] and len(v["turns"]) == 1 and len(v["queued"]) == 1 and waits_for(v) == "limit",
                  "a step that starts its agent waits while the account rests, and the message still waits", str((v["queued"], v["task"]["waits"])))

        reset = h.entries("account.rest", task=cut)[0]["detail"]["until"]
        w.move_to(reset + 2)
        h.prompt(spent, "say m2")
        check([q["text"] for q in h.task(spent)["queued"]] == ["say m1", "say m2"], "one written just after the reset waits behind the first")
        w.move_to(reset + MARGIN)
        for how, t in (("moved", moved), ("sent on by an outcome", chosen)):
            ok, detail = all_went(h, t, ["m1"])
            time.sleep(2)
            v = h.task(t)
            told = [s for s in says(v) if s.startswith("told: ")]
            check(ok and order(v) == ["m1"] and len(v["turns"]) == 3 and "say m1" in v["turns"][2]["prompt"]
                  and [s.count("look at the blue one") for s in told] == [1, 0],
                  f"after the reset the step of an item that was {how} starts once, with the words of that choice, and the message goes once behind it", detail + str(told))
        v = h.wait(spent, lambda v: not v["queued"])
        back = [e["data"]["text_back"] for e in v["events"] if e["kind"] == "note" and e["data"].get("text_back")]
        check(back == ["say m1", "say m2"] and len(v["turns"]) == 3, "one that a budget refuses goes back to the box, and so does the one behind it", str(back))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of kept messages and a move could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn/after.rs
# seconds: 15
def kept_answers_both(base, others):
    """Two messages wait while a turn runs. At its end two calls look for what goes next, the turn's own and the one of each
    second, and both see the item idle. The first is held there until the other has sent the first message: it then has the
    second in hand, which stays where it is and goes after that turn."""
    try:
        hold = base / "kept-b-hold"
        h = Workroom(base / "h-kept-b", {"WORKROOM_TEST_SEND_HOLD": str(hold)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-kept-b"))})["id"]
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
            "both", "work", step_yaml("work", "Working", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"free": "free", "hears": "hears"}),
            step_yaml("free", "Free", "active"), step_yaml("hears", "Hears", "active", on={"comment": ["start_agent"]}), step_yaml("end", "End", "done"))})
        for step, how in (("free", "a message begins a turn"), ("hears", "a message sets off the step's list")):
            t = h.new_task(p, f"outcome {step}", title=how.capitalize(), workflow="both")
            comes_to(h, t, step, False)
            h.prompt(t, "waitfor zero")
            h.wait(t, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
            h.prompt(t, "say m1\nwaitfor one"); h.prompt(t, "say m2")
            hold.write_text("")
            h.go(t, "zero")
            until(lambda: hold.read_text() == "waits", "one of the two calls to be held")
            h.wait(t, lambda v: len(v["turns"]) == 3 and v["turns"][-1]["state"] == "running")
            hold.unlink()
            time.sleep(1.5)  # the call that was held goes on: what it would do wrong has the time to happen
            v = h.task(t)
            back = lambda v: [e["data"]["text_back"] for e in v["events"] if e["kind"] == "note" and e["data"].get("text_back")]
            check(order(v) == ["m1"] and [q["text"] for q in v["queued"]] == ["say m2"] and not back(v) and not waits_for_you(v),
                  f"where {how}, one whose item began a turn meanwhile stays in the line", str((order(v), v["queued"], back(v), v["workflow"])))
            work = pathlib.Path(h.home) / "sessions" / f"s{v['turns'][-1]['session_id']}" / "work"

            def over():
                """A list tells its agent the earlier messages again, `waitfor` too, so each turn is let go on from all."""
                if work.is_dir():
                    (work / "zero").write_text(""), (work / "one").write_text("")
                v = h.task(t)
                return len(v["turns"]) == 4 and idle(v) and rested(v)
            end = time.time() + 40
            while not over() and time.time() < end:  # the check below says so of this item, and the other follows
                time.sleep(0.1)
            v = h.task(t)
            check(order(v) == ["m1", "m2"] and not v["queued"] and not back(v), f"and goes after that turn, where {how}", str((order(v), v["queued"], back(v))))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of two calls that send at once could not run to their end", f"{type(e).__name__}: {str(e)[:500]}")
