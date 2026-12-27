"""The flow check's parts about a turn that is cut before its agent has named a conversation, each in a Workroom of its own:
`flow.py WORKROOM --only cut_before` runs the first alone. The next turn starts whole then: with the request's own words, what
was attached, and other agents' messages. They share the class of flow_agent_pause.py, and what is in flowlib.py."""
import contextlib, json, signal, sqlite3, time
from flow_agent_pause import beside, notes, Pausing, WORKS
from flow_attachments import b64, PNG
from flowlib import check, idle, says, step_yaml, until

# What a turn is told that goes on from a cut one. None of it is so where the agent had not begun.
GOES_ON = ("o on from where you were", "What you had written so far was kept", "was cut")
PDF = b"%PDF-1.7\n1 0 obj\n\x00\x01 not text\nendobj\n%%EOF\n"
FILES = [{"name": "shot.png", "type": "image/png", "data": PNG}, {"name": "notes.txt", "text": "remember-this"},
         {"name": "report.pdf", "type": "application/pdf", "data": b64(PDF)}]


class Cut(Pausing):
    """The same with a second account, and ways to stand a turn where its agent has not begun."""
    def __init__(self, base, others, name, holds=(), env=None):
        me = base / f"{name}-home"
        for login in (me / ".claude", me / "logins" / "b"):
            login.mkdir(parents=True)
            (login / ".credentials.json").write_text("sign-in\n")
        super().__init__(base, others, name, ("WRITTEN_HOLD", *holds), env={"HOME": str(me), "WORKROOM_AGENT_LOGIN_FILE": "", **(env or {})},
                         settings='[agent]\nkinds = "claude,b"\n[accounts.b]\nkind = "claude"\nlabel = "Second"\nlogin_dir = "~/logins/b"\n')

    def rows(self, sql, *values):
        with contextlib.closing(sqlite3.connect(self.h.home / "workroom.db", timeout=30)) as c:
            got = c.execute(sql, values).fetchall()
            c.commit()
            return got

    def given(self, turn):
        """The messages that a turn's agent was sent, each as its text and how many pictures it had."""
        sent = [json.loads(b)["message"]["content"] for (b,) in self.rows("SELECT body FROM frames WHERE turn_id = ? AND dir = 'out' ORDER BY id", turn) if '"type":"user"' in b]
        return [("".join(p.get("text", "") for p in m), sum(p["type"] == "image" for p in m)) for m in sent]

    def new_talk(self, title):
        """A task at rest whose agent's next turn begins a new conversation: the person moved it to another account."""
        t = self.new("say ready", title, agent=None)
        self.h.wait(t, lambda v: idle(v) and "ready" in says(v))
        self.h.ok("POST", f"/api/tasks/{t}/runs-as", {"runs_as": "b"})
        return t

    def unnamed(self, t, name="go"):
        """Wait until the stand-in of the task has its prompt and has not named its conversation (its `unnamed NAME`)."""
        sid = until(lambda: self.rows("SELECT id FROM sessions WHERE task_id = ?", t), "the task's session")[-1][0]
        until(lambda: list(self.h.home.glob(f"login/s{sid}/**/unnamed-{name}")), "the agent to have its prompt")

    def tell(self, to, text, **more):
        """Another agent's message to a task."""
        t = self.new("quiet\nwr send_message " + json.dumps({"to": to, "text": text, **more}), "Asks", agent="quick")
        self.h.wait(t, lambda v: idle(v) and any("workroom said" in s for s in says(v)))
        return t

    def cut(self, sig=signal.SIGKILL):
        self.h.kill(sig)
        self.hold["WRITTEN_HOLD"].unlink(missing_ok=True)
        self.h.start()

    def after(self, t, n, secs=60):
        """The task at rest after its turn number `n`, and what that turn's agent was given in its first message."""
        v = self.turns(t, n, secs)
        return v, self.given(v["turns"][-1]["id"])[0]


def whole(text, *words):
    """Each of the words is in the text once, and nothing says that the turn goes on."""
    return all(text.count(w) == 1 for w in words) and not any(w in text for w in GOES_ON)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/messages/deliver.rs crates/workroom/src/engine/recover.rs
# seconds: 35
def cut_before(base, others):
    """Another agent's message whose turn a restart cuts before the agent began reaches the next one whole and once: one that
    started the turn, cut at both moments, and one that went along with the person's first message."""
    w = Cut(base, others, "cb")
    h = w.h
    held, unnamed, along = (w.new_talk(name) for name in ("Held", "Unnamed", "Along"))

    # As the turn is written, before its program starts.
    asks = w.new("say up\nwaitfor go\nwr send_message " + json.dumps({"to": held, "text": "say word-held", "needs_reply": True}), "Asks", agent="quick")
    w.ran(asks, "up")
    w.hold["WRITTEN_HOLD"].write_text("")
    h.go(asks)
    w.held_at("WRITTEN_HOLD")
    # The turn that asked is cut with it and would ask again: it is not what this is about.
    w.rows("UPDATE turns SET ended_why = 'over', state = 'failed' WHERE session_id = (SELECT id FROM sessions WHERE task_id = ?)", asks)
    w.cut()
    v, (text, _) = w.after(held, 3)
    check(whole(text, "say word-held") and "word-held" in says(v), "a message whose turn was cut as it was written is in the next turn whole, and once", text[-1500:])
    check(any("had not begun" in n for n in notes(v)) and not any("brought back" in n for n in notes(v)), "the task says that the agent had not begun", json.dumps(notes(v)[-5:]))

    # With the agent's program there, which has not named its conversation.
    w.tell(unnamed, "unnamed go\nsay word-unnamed", needs_reply=True)
    w.unnamed(unnamed)
    w.cut()
    v, (text, _) = w.after(unnamed, 3)
    check(whole(text, "say word-unnamed") and "word-unnamed" in says(v), "nor is one lost whose agent had the prompt and no conversation yet", text[-1500:])
    box = h.ok("GET", f"/api/tasks/{unnamed}/messages")
    check(box["waiting"] == 0 and [m["state"] for m in box["messages"]].count("delivered") == 1, "it counts as delivered, once", json.dumps(box)[:600])

    w.tell(along, "say word-along")
    h.prompt(along, "unnamed go\nsay word-own", attachments=FILES[:2])
    w.unnamed(along)
    w.cut()
    v, (text, pictures) = w.after(along, 3)
    check(whole(text, "say word-along", "say word-own", "remember-this") and pictures == 1, "one that waited and went along with the person's message is there with that message", text[-1500:])

    time.sleep(2)  # no second turn is to start for any of them
    check([len(h.task(t)["turns"]) for t in (held, unnamed, along)] == [3, 3, 3], "and each of them started one new turn")
    check(w.rows("SELECT * FROM workflow_kept WHERE kind = 'turn_whole'") == [], "nothing of it is kept once the turns are over")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/recover.rs
# seconds: 40
def cut_before_files(base, others):
    """A new task's picture, text file and other file, cut by a kill and by a clean stop, at both moments. One whose agent
    has a conversation goes on in it as ever, and so does one of which nothing was kept."""
    w = Cut(base, others, "cf")
    h = w.h
    for sig, how in ((signal.SIGKILL, "a kill"), (signal.SIGTERM, "a clean stop")):
        t = w.new("say own-words", f"Written, {how}", start=False, attachments=FILES)
        w.hold["WRITTEN_HOLD"].write_text("")
        started = beside(lambda: h.call("POST", f"/api/tasks/{t}/start"))
        w.held_at("WRITTEN_HOLD")
        w.cut(sig)
        with contextlib.suppress(AssertionError):
            started()  # its answer went with the Workroom that was to give it
        u = w.new("unnamed go\nsay own-words", f"Unnamed, {how}", attachments=FILES)
        w.unnamed(u)
        kept = w.rows("SELECT data FROM workflow_kept WHERE task_id = ? AND kind = 'turn_whole'", u)
        check(len(kept) == 1 and PNG not in kept[0][0] and "remember-this" not in kept[0][0], f"what is kept of a turn has no second copy of its files ({how})", str(kept)[:600])
        w.cut(sig)
        for at, task in (("as it was written", t), ("before its conversation", u)):
            v, (text, pictures) = w.after(task, 2)
            check(whole(text, "say own-words", "remember-this", "report.pdf, saved in your working folder at .workroom/attachments/report.pdf") and pictures == 1 and "report-2" not in text,
                  f"cut by {how} {at}, a turn starts again with its picture, its text and its file", f"{pictures} {text[-1500:]}")
            check(any("had not begun" in n for n in notes(v)) and not any("brought back" in n or "goes on with the turn" in n for n in notes(v)), f"and nothing says that it goes on ({how}, {at})", json.dumps(notes(v)[-5:]))

    # In its conversation: as before.
    t = w.new("say begun\nsleepfirst 60\nsay ended", "Has a conversation", attachments=FILES)
    w.ran(t, "begun")
    check(w.rows("SELECT 1 FROM workflow_kept WHERE task_id = ? AND kind = 'turn_whole'", t) == [], "once the conversation is named nothing of the turn is kept")
    w.cut()
    v, (text, pictures) = w.after(t, 2)
    asked = "What you had written so far was kept. Go on from where you were: look at what is already done before you do a step again. The request was:\n\nsay begun"
    check(text.count(asked) == 1 and pictures == 0 and "remember-this" not in text and any("brought back" in n for n in notes(v)), "a turn whose agent has a conversation goes on in it with the words it always had", text[-1500:])

    # Written by a Workroom that kept nothing of it.
    t = w.new("unnamed go\nsay own-words", "From before", attachments=FILES)
    w.unnamed(t)
    w.rows("DELETE FROM workflow_kept WHERE kind = 'turn_whole'")
    w.cut()
    v, (text, _) = w.after(t, 2)
    check("Go on from where you were" in text and text.count("say own-words") == 1, "a turn of which nothing was kept goes on as before", text[-1500:])

    # What is kept of another turn is not used.
    t = w.new("unnamed go\nsay own-words", "Of another turn")
    w.unnamed(t)
    w.rows("UPDATE workflow_kept SET data = json_set(data, '$.turn', 0) WHERE kind = 'turn_whole'")
    w.cut()
    v, (text, _) = w.after(t, 2)
    check("Go on from where you were" in text, "nor is what was kept of another turn taken for it", text[-1500:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/agent_stop.rs
# seconds: 25
def cut_before_paused(base, others):
    """The same where a pause ends the turn, also with a restart in the middle of that; and a step's agent that had just taken
    the task over is told so again."""
    w = Cut(base, others, "cp", ("ENDING_HOLD",))
    h = w.h
    for restart in (False, True):
        name = "restart" if restart else "pause"
        u = w.new(f"unnamed go\nsay own-{name}", f"Paused, {name}", start=False, attachments=FILES)
        w.pause()
        h.call("POST", f"/api/tasks/{u}/start")
        w.held(u)
        w.tell(u, f"say along-{name}")
        w.again()
        w.unnamed(u)
        if restart:
            w.hold["ENDING_HOLD"].write_text("")
            pressed = beside(w.pause)
            w.held_at("ENDING_HOLD")
            w.cut()
            w.hold["ENDING_HOLD"].unlink()
            with contextlib.suppress(AssertionError):
                pressed()
        else:
            w.pause()
        w.held(u)
        w.again()
        v, (text, pictures) = w.after(u, 2)
        check(whole(text, f"say own-{name}", f"say along-{name}", "remember-this") and pictures == 1 and "The person paused you" not in text,
              f"a turn that a pause stopped before it had begun has its words, files and messages after Start again ({name})", f"{pictures} {text[-1500:]}")

    # The second step starts nobody itself: the person's message there is its agent's first.
    (w.root / "prompts" / "first.md").write_text("say first-ran\noutcome done\n")
    w.flow("two", step_yaml("one", "One", "active", agent="quick", prompt="prompts/first.md", on=WORKS, outcomes={"done": "two"}),
           step_yaml("two", "Two", "active", agent="careful"))
    t = h.new_task(w.p, "The thing to do.", title="Handed on", workflow="two")
    h.move(t, "one")
    h.wait(t, lambda v: v["task"]["step"] == "two" and idle(v), 60)
    h.prompt(t, "unnamed go\nsay second-ran")
    w.unnamed(t)
    w.cut()
    v, (text, _) = w.after(t, 3)
    check(whole(text, "Another agent worked on this item before you", "The thing to do.", "say second-ran"), "a step's agent is told again what it takes over", text[-1500:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/turn/stream.rs
# seconds: 25
def cut_before_door(base, others):
    """Until its agent has named its conversation a turn takes no message, neither another agent's nor one the person sends
    now. Both go in then, in the order they came; where the turn is cut first, each reaches the turn after, once."""
    w = Cut(base, others, "cd")
    h = w.h
    for cut in (False, True):
        t = w.new("unnamed go\nsay up\nwaitfor on\nsay finished", "Cut" if cut else "Runs on")
        w.unnamed(t)
        w.tell(t, "say from-agent", needs_reply=True)
        time.sleep(1.1)  # the messages' times are whole seconds
        q = h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say from-person"})["queued_now"]
        h.ok("POST", f"/api/tasks/{t}/queued/{q}/now")
        time.sleep(1)  # nothing is to go in, or to stop the turn
        v = h.task(t)
        first = v["turns"][0]["id"]
        check([x["state"] for x in v["turns"]] == ["running"] and len(w.given(first)) == 1 and len(v["queued"]) == 1 and h.ok("GET", f"/api/tasks/{t}/messages")["waiting"] == 1,
              f"an agent with no conversation yet is given no message, and works on ({cut=})", json.dumps([v["turns"], v["queued"]])[:900])
        if cut:
            w.cut()
        else:
            h.go(t)
        n = 2 if cut else 1
        h.wait(t, lambda v: len(v["turns"]) == n and "up" in says(v))
        turn = h.task(t)["turns"][-1]["id"]
        sent = lambda: [text for text, _ in w.given(turn)]
        until(lambda: any("say from-person" in s for s in sent()), "the person's message to go in")
        h.go(t, "on")
        v = h.wait(t, lambda v: idle(v) and "finished" in says(v))
        every = "\n".join(sent())
        check(every.count("say from-agent") == every.count("say from-person") == 1 and every.index("say from-agent") < every.index("say from-person"),
              f"each goes into the turn once, in the order they came ({cut=})", every[-1500:])
        check(len(v["turns"]) == n and len(w.given(first)) == (1 if cut else 3), f"and no other turn has any of it ({cut=})", str(len(v["turns"])))
    h.kill(signal.SIGTERM)
