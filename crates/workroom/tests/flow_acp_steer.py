"""The flow check's `acp_steer` part, in a Workroom of its own: `flow.py WORKROOM --only acp_steer` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/acp_steer.rs crates/workroom/src/engine/acp.rs crates/workroom/src/engine/session.rs crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/turn/finish.rs
import contextlib, pathlib, signal, sqlite3, time
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, until, Workroom


def wait_perm(h, task_id, which):
    v = h.wait(task_id, lambda v: any(p["tool"] == "acp:execute" and which in p["input"].get("command", "") for p in v["permissions"]))
    return next(p for p in v["permissions"] if p["tool"] == "acp:execute" and which in p["input"].get("command", ""))


def answer_no(h, task_id, which, message):
    p = wait_perm(h, task_id, which)
    h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "deny", "message": message})
    return p["id"]


def prompts(v):
    return [e["data"] for e in v["events"] if e["kind"] == "prompt"]


def answers(v):
    return [e["data"] for e in v["events"] if e["kind"] == "answer" and e["data"].get("decision") == "deny"]


def work_of(h, v):
    sid = v["turns"][-1]["session_id"]
    return pathlib.Path(h.home) / "sessions" / f"s{sid}" / "work"


def frames(h, what, secs=10):
    """The raw lines kept so far, once one of them holds `what` (Workroom may keep them still on its way out)."""
    def lines():
        with contextlib.closing(sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True)) as conn:
            return [r[0] for r in conn.execute("SELECT body FROM frames ORDER BY id")]
    return until(lambda: [x for x in lines() if "_session/steering" in x and what in x], f"a kept line with {what[:30]}", secs)


# seconds: 45
def acp_steer(base, others):
    """Words given with a no reach an ACP agent that takes steering in the running turn; otherwise several noes of one
    turn go together as one message."""
    def part(fn):
        try:
            fn()
        except Exception as e:
            check(False, f"a part of the ACP steering checks could not run to its end: {fn.__doc__}", f"{type(e).__name__}: {str(e)[:300]}")

    def start_one(name, extra_args, settings=None):
        home, repo = base / f"h-{name}", new_repo(base / f"repo-{name}")
        env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
               "WORKROOM_AGENT_ARGS": f"acp {extra_args}".strip(), "WORKROOM_AGENT_EGRESS": "",
               "WORKROOM_CONFIG": str(base / f"{name}-settings" / "config.toml")}
        if settings:
            env.update(settings)
        h = Workroom(home, env).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        return h, project

    # Steering-capable Workroom shared by most cases.
    sh, sproj = start_one("steer", "--steering", {"WORKROOM_TEST_MINUTE_SECS": "20"})
    # Non-steering Workroom.
    nh, nproj = start_one("nosteer", "")

    def injected():
        """takes steering, "injected" """
        t = sh.new_task(sproj, "steermode inject\nbash echo first\nbash echo second", title="Steer injected", start=True)
        answer_no(sh, t, "first", "/skip the first")
        answer_no(sh, t, "second", "skip the second")
        v = sh.wait(t, idle, secs=60)
        p = prompts(v)
        steered = [x for x in p if x.get("steered")]
        said = "\n".join(says(v))
        check(len(v["turns"]) == 1 and not v["queued"] and len(steered) == 2
              and steered[0]["text"] == "About the request I said no to (echo first): /skip the first"
              and steered[1]["text"] == "About the request I said no to (echo second): skip the second"
              and "steered: About the request I said no to (echo first): /skip the first" in said
              and "steered: About the request I said no to (echo second): skip the second" in said
              and len(record_of(sh, t, "prompt.steer")) == 2,
              'takes steering, "injected": both words go into the running turn once (including slash prefix), 0 turns after',
              f"turns={len(v['turns'])} steered={steered} said={said[-400:]}")

    def not_injected():
        """takes steering, "failed", "promptRequired" or an error"""
        for mode in ("failed", "promptRequired", "error"):
            t = sh.new_task(sproj, f"steermode {mode}\nbash echo first\nbash echo second", title=f"Steer {mode}", start=True)
            answer_no(sh, t, "first", f"{mode} one")
            answer_no(sh, t, "second", f"{mode} two")
            v = sh.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
            p = prompts(v)
            ans = answers(v)
            check(len(v["turns"]) == 2 and len(p) == 2 and not any(x.get("steered") for x in p)
                  and all(a.get("goes_next") is True for a in ans)
                  and f"{mode} one" in p[1]["text"] and f"{mode} two" in p[1]["text"]
                  and p[1]["text"].index(f"{mode} one") < p[1]["text"].index(f"{mode} two")
                  and not record_of(sh, t, "prompt.steer"),
                  f'takes steering, "{mode}": answer says goes_next and 1 turn follows with both noes',
                  f"turns={len(v['turns'])} prompts={p} ans={ans}")

    def late_injected():
        """takes steering, no answer within 2 s, then "injected" """
        t = sh.new_task(sproj, "steermode late\nsteergate steer-go\nbash echo first\nwaitfor go", title="Steer late", start=True)
        t0 = time.monotonic()
        answer_no(sh, t, "first", "late words")
        waited = time.monotonic() - t0
        v = sh.wait(t, lambda v: answers(v) and v["queued"], secs=20)
        check(waited >= 1.8 and len(v["queued"]) == 1 and "late words" in v["queued"][0]["text"],
              'takes steering, late "injected": words stay in the line after the 2 s wait',
              f"waited={waited:.2f}s queued={v['queued']}")
        sh.go(t, "steer-go")
        v = sh.wait(t, lambda v: not v["queued"] and any(x.get("steered") for x in prompts(v)), secs=20)
        sh.go(t, "go")
        v = sh.wait(t, idle, secs=60)
        steered = [x for x in prompts(v) if x.get("steered")]
        check(len(v["turns"]) == 1 and len(steered) == 1 and "late words" in steered[0]["text"]
              and "steered: About the request I said no to (echo first): late words" in "\n".join(says(v)),
              'takes steering, no answer within 2 s, then "injected": taken out and shown as steered, 0 turns after',
              f"turns={len(v['turns'])} steered={steered}")

    def never_answered():
        """takes steering, never an answer"""
        t = sh.new_task(sproj, "steermode never\nbash echo first", title="Steer never", start=True)
        answer_no(sh, t, "first", "never answered words")
        v = sh.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        p = prompts(v)
        check(len(v["turns"]) == 2 and not any(x.get("steered") for x in p)
              and answers(v)[0].get("goes_next") is True
              and "never answered words" in p[1]["text"],
              "takes steering, never an answer: words stay waiting and go in 1 turn after",
              f"turns={len(v['turns'])} prompts={p}")

    def without_steering_two_noes():
        """does not take steering, two noes with words"""
        t = nh.new_task(nproj, "bash echo first\nbash echo second", title="Two noes no steer", start=True)
        answer_no(nh, t, "first", "skip the first")
        v = nh.wait(t, lambda v: len(v["queued"]) == 1, secs=20)
        answer_no(nh, t, "second", "skip the second")
        v = nh.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        p = prompts(v)
        check(len(v["turns"]) == 2 and len(p) == 2
              and "echo first" in p[1]["text"] and "skip the first" in p[1]["text"]
              and "echo second" in p[1]["text"] and "skip the second" in p[1]["text"]
              and p[1]["text"].index("skip the first") < p[1]["text"].index("skip the second"),
              "does not take steering, two noes with words: 1 turn follows with both in order said",
              f"turns={len(v['turns'])} prompts={p}")

    def without_steering_message_between():
        """does not take steering, two noes with a person's message between them"""
        t = nh.new_task(nproj, "bash echo first\nbash echo second", title="Noes with between", start=True)
        answer_no(nh, t, "first", "skip first")
        nh.wait(t, lambda v: len(v["queued"]) == 1, secs=20)
        nh.prompt(t, "my own follow-up")
        nh.wait(t, lambda v: len(v["queued"]) == 2, secs=20)
        answer_no(nh, t, "second", "skip second")
        v = nh.wait(t, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        p = prompts(v)
        check(len(v["turns"]) == 3 and len(p) == 3
              and "skip first" in p[1]["text"] and "skip second" in p[1]["text"]
              and "my own follow-up" not in p[1]["text"]
              and p[2]["text"] == "my own follow-up",
              "with a message between two noes: 2 turns follow, the joined noes first then the person's message",
              f"turns={len(v['turns'])} prompts={p}")

    def no_without_words_or_yes():
        """no without words, or a yes"""
        t = sh.new_task(sproj, "steermode inject\nbash echo first\nbash echo second\nsteercount", title="Yes and empty no", start=True)
        p1 = wait_perm(sh, t, "first")
        sh.ok("POST", f"/api/permissions/{p1['id']}/answer", {"decision": "allow"})
        p2 = wait_perm(sh, t, "second")
        sh.ok("POST", f"/api/permissions/{p2['id']}/answer", {"decision": "deny", "message": ""})
        v = sh.wait(t, idle, secs=60)
        said = "\n".join(says(v))
        check(len(v["turns"]) == 1 and not v["queued"]
              and "steer_seen: 0" in said and not any(x.get("steered") for x in prompts(v)),
              "no without words or a yes: nothing queued, 0 turns after, no steering sent",
              f"turns={len(v['turns'])} said={said[-300:]}")

    def taken_back_before_injected():
        """the person took the waiting message back before "injected" came"""
        t = sh.new_task(sproj, "steermode late\nsteergate take-go\nbash echo first\nwaitfor go", title="Taken back", start=True)
        answer_no(sh, t, "first", "take me back")
        v = sh.wait(t, lambda v: answers(v) and v["queued"], secs=20)
        qid = v["queued"][0]["id"]
        sh.ok("POST", f"/api/tasks/{t}/queued/{qid}/drop")
        work = work_of(sh, v)
        sh.go(t, "take-go")
        until(lambda: (work / "take-go.sent").exists(), "fake_acp to send late injected reply", 10)
        sh.go(t, "go")
        v = sh.wait(t, idle, secs=60)
        check(len(v["turns"]) == 1 and not v["queued"]
              and not any(x.get("steered") for x in prompts(v))
              and not record_of(sh, t, "prompt.steer"),
              'taken back before "injected" came: nothing queued, not shown as a message of the turn, 0 turns after',
              f"turns={len(v['turns'])} prompts={prompts(v)}")

    def send_now_on_waiting():
        """"Send now" on the waiting message"""
        t = nh.new_task(nproj, "bash echo first\nbash echo second\nwaitfor go", title="Send now", start=True)
        answer_no(nh, t, "first", "stay grouped")
        nh.wait(t, lambda v: len(v["queued"]) == 1, secs=20)
        answer_no(nh, t, "second", "go right now")
        v = nh.wait(t, lambda v: len(v["queued"]) == 2, secs=20)
        second_qid = v["queued"][1]["id"]
        nh.ok("POST", f"/api/tasks/{t}/queued/{second_qid}/now")
        v = nh.wait(t, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        p = prompts(v)
        # "Send now" sends the second row on its own (first); the first row goes separately in the next turn.
        check(len(v["turns"]) == 3
              and "go right now" in p[1]["text"] and "stay grouped" not in p[1]["text"]
              and "stay grouped" in p[2]["text"] and "go right now" not in p[2]["text"]
              and not v["queued"],
              '"Send now" on a waiting refusal note sends that row on its own, separate from the other',
              f"turns={len(v['turns'])} prompts={p} queued={v['queued']}")

    def warm_program_steers():
        """program kept from the turn before"""
        sh.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "1"})
        t = sh.new_task(sproj, "pid\nsteermode inject", title="Warm steer", start=True)
        sh.wait(t, idle, secs=60)
        sh.prompt(t, "pid\nbash echo warm-check")
        answer_no(sh, t, "warm-check", "warm steered note")
        v = sh.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        said = "\n".join(says(v))
        steered = [x for x in prompts(v) if x.get("steered")]
        check("prompt 2 of this run" in said and len(v["turns"]) == 2 and len(steered) == 1
              and "warm steered note" in steered[0]["text"]
              and "steered: About the request I said no to (echo warm-check): warm steered note" in said,
              "program kept from the turn before still takes steering without a new initialize, 0 turns after",
              f"turns={len(v['turns'])} steered={steered} said={said[-400:]}")
        sh.ok("POST", "/api/settings", {"key": "agent.warm_minutes", "value": "0"})

    def stop_after_inject_warns():
        """Stop after "injected" before the agent sent words or thought"""
        t = sh.new_task(sproj, "steermode inject_silent\nbash echo first\nwaitfor never-created", title="Stop silent", start=True)
        answer_no(sh, t, "first", "may be dropped")
        sh.wait(t, lambda v: any(x.get("steered") for x in prompts(v)), secs=20)
        sh.ok("POST", f"/api/tasks/{t}/stop")
        v = sh.wait(t, idle, secs=60)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("stopped before it may have read your words with the no" in n for n in notes),
              "Stop after injected with no words or thought warns the person",
              str(notes))

    def edited_before_late_injected():
        """the person edited the waiting message before a late "injected" came"""
        t = sh.new_task(sproj, "steermode late\nsteergate edit-go\nbash echo first\nwaitfor go", title="Edited before late", start=True)
        answer_no(sh, t, "first", "original words")
        v = sh.wait(t, lambda v: answers(v) and v["queued"], secs=20)
        qid = v["queued"][0]["id"]
        sh.ok("POST", f"/api/tasks/{t}/queued/{qid}/edit", {"text": "About the request I said no to (echo first): edited words"})
        work = work_of(sh, v)
        sh.go(t, "edit-go")
        until(lambda: (work / "edit-go.sent").exists(), "fake_acp to send late injected reply", 10)
        sh.go(t, "go")
        v = sh.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        p = prompts(v)
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(len(v["turns"]) == 2 and not v["queued"]
              and not any(x.get("steered") for x in p)
              and not record_of(sh, t, "prompt.steer")
              and "edited words" in p[1]["text"]
              and any("The agent has the first words you gave with the no. What you changed them to goes to it as your next message." in n for n in notes),
              'edited before late "injected": edited words stay and go in 1 turn after, nothing steered, note shown',
              f"turns={len(v['turns'])} prompts={p} notes={notes}")

    def key_in_the_words():
        """the words of a no hold a key"""
        t = sh.new_task(sproj, "steermode inject\nbash echo first", title="Steer key", start=True)
        # Put together from two pieces, so that no file holds a whole one.
        key = "gh" + "p_" + "0123456789" * 3 + "AbCdef"
        # The person sent it on after the notice of a key (flow_key_notice.py), as "key_anyway" does.
        p = wait_perm(sh, t, "first")
        sh.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "deny", "key_anyway": True, "message": f"skip the first, {key} please"})
        v = sh.wait(t, idle, secs=60)
        said = "\n".join(says(v))
        steered = "\n".join(x["text"] for x in prompts(v) if x.get("steered"))
        # The one kept steering line of this case: its words are the only ones with a comma after "skip the first"
        # (the "injected" case above keeps a "/skip the first" line too, and has no comma).
        line = frames(sh, "skip the first, ")[0]
        check(key not in line and "skip the first" in line and "please" in line
              and "steered: About the request I said no to (echo first): skip the first, " in said
              and key in steered,
              "the words of a no hold a key: the kept line has none but keeps the other words, and the agent is given them",
              f"said={said[-300:]} steered={steered[-200:]} line={line[-200:]}")

    for fn in (injected, key_in_the_words, not_injected, late_injected, never_answered, without_steering_two_noes,
               without_steering_message_between, no_without_words_or_yes, taken_back_before_injected,
               edited_before_late_injected, send_now_on_waiting, warm_program_steers, stop_after_inject_warns):
        part(fn)
    sh.kill(signal.SIGTERM)
    nh.kill(signal.SIGTERM)
