"""The flow check's `antigravity_words` part, in a Workroom of its own: `flow.py WORKROOM --only antigravity_words` runs
it alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, Workroom


# fits: crates/agent/src/rules/command.rs
# seconds: 6
def antigravity_words(base, others):
    """Antigravity CLI asks to run commands, as the stand-in sends them (`CommandLine`). Allowed by the words offered, the
    next one like it goes by itself; another command asks, and so does one that only reads."""
    env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp",
           "WORKROOM_AGENT_EGRESS": "", "WORKROOM_CONFIG": str(base / "settings-agy" / "config.toml")}
    h = Workroom(base / "h-agy", env).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-agy"))})["id"]
    lines = ["touch a", "touch a b", "mkdir c", "ls", "ls && touch a d"]
    t = h.new_task(p, "\n".join(f"agybash try it|{line}" for line in lines), title="By its words", mode="ask", start=True)

    def asked(line):
        v = h.wait(t, lambda v: v["permissions"])
        ask = v["permissions"][0]
        check(ask["input"].get("CommandLine") == line, f"`{line}` asks", json.dumps(ask)[:400])
        return ask

    answer = lambda ask, **body: h.call("POST", f"/api/permissions/{ask['id']}/answer", body)
    ask = asked("touch a")
    check(ask["prefixes"] == ["touch a"] and ask["still_asks"] == [], "the words of the command are offered", json.dumps(ask)[:400])
    status, said = answer(ask, decision="allow_always", scope="task", prefix="mkdir")
    check(status == 400 and "does not start with" in said["error"], "words it does not start with are refused", str(said))
    answer(ask, decision="allow_always", scope="task", prefix=ask["prefix"])
    ask = asked("mkdir c")
    gone = [d["what"] for d in record_of(h, t, "permission.rule") if d["decision"] == "allow"]
    check(gone == ["touch a b"], "the next command that starts with the words went ahead by itself, and no other", str(gone))
    answer(ask, decision="deny")
    answer(asked("ls"), decision="allow")
    answer(asked("ls && touch a d"), decision="deny")
    v = h.wait(t, idle)
    check("ran: touch a b" in "\n".join(says(v)), "and it ran", str(says(v))[-300:])
