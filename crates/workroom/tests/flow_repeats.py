"""The flow check's `repeats` part, in a Workroom of its own: `flow.py WORKROOM --only repeats` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, sqlite3, time
from flowlib import check, FAKE_ACP, idle, new_repo, says, until, Workroom

PIECES = ("user_message_chunk", "agent_message_chunk", "agent_thought_chunk", "tool_call", "tool_call_update", "plan")


# seconds: 40
def repeats(base, others):
    """What an agent sends again while a conversation loads is not stored; what earlier versions stored of it is
    cleared once, after the page is open, and its space given back to the disk."""
    try:
        home, repo = base / "h-repeats", new_repo(base / "repo-repeats")
        env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp --asks-on-load",
               "WORKROOM_AGENT_WARM_MINUTES": "0", "WORKROOM_TEST_MINUTE_SECS": "3", "WORKROOM_TEST_WHOLE_LINES": "",
               "WORKROOM_CONFIG": str(base / "repeats-settings" / "config.toml")}
        file = home / "workroom.db"
        h = Workroom(home, env).start(); others.append(h)

        def rows(sql, *args):
            con = sqlite3.connect(file, timeout=20)
            try:
                return con.execute(sql, args).fetchall()
            finally:
                con.close()

        def kind(body):
            v = json.loads(body)
            return v.get("params", {}).get("update", {}).get("sessionUpdate") or v.get("method") or f"answer {v['id']}"

        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = h.new_task(project, "say the first answer", title="Loads", start=True)
        h.wait(t, idle)
        h.prompt(t, "say what does session/load do")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        first, second = v["turns"][0]["id"], v["turns"][1]["id"]
        lines = [(d, kind(b)) for d, b in rows("SELECT dir, body FROM frames WHERE turn_id = ? ORDER BY id", second)]
        load, answer = lines.index(("out", "session/load")), lines.index(("in", "answer 2"))
        between = lines[load + 1:answer]
        check(between == [("in", "available_commands_update"), ("in", "fs/read_text_file"), ("out", "answer while-loading")],
              "while a conversation loads, what the agent sends again is not stored; the request, its answer and what is no repeat are", str(lines))
        check(("in", "agent_message_chunk") in lines[answer:] and any(k == "agent_message_chunk" for _, k in
              [(d, kind(b)) for d, b in rows("SELECT dir, body FROM frames WHERE turn_id = ? AND dir = 'in'", first)])
              and "what does session/load do" in "\n".join(says(v)),
              "what is said after the load, and the first turn, are stored as before", str(lines[answer:]))
        h.kill(signal.SIGTERM)

        # The database as an earlier version left it: the repeats of two loads, one of which never got its answer.
        sid = v["sessions"][0]["id"]
        piece = lambda k, text: json.dumps({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "c", "update": {
            "sessionUpdate": k, "content": {"type": "text", "text": text}}}})
        ask = json.dumps({"jsonrpc": "2.0", "id": 2, "method": "session/load", "params": {"sessionId": "c"}})
        con = sqlite3.connect(file)
        con.execute("DELETE FROM upkeep") if con.execute("SELECT 1 FROM sqlite_master WHERE name = 'upkeep'").fetchone() else None
        put = lambda turn, d, body: con.execute("INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?, ?, ?, ?, ?)",
                                                (int(time.time()), sid, turn, d, body)).lastrowid
        keep = [put(9001, "out", ask)]
        for n in range(3000):
            put(9001, "in", piece(PIECES[n % 6], "old " * 2500))
            if n == 1500:
                keep.append(put(9001, "in", json.dumps({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {}})))
        keep.append(put(9001, "in", json.dumps({"jsonrpc": "2.0", "id": 2, "result": {}})))
        keep.append(put(9001, "in", piece("agent_message_chunk", "new")))
        keep.append(put(9002, "out", ask))
        keep.append(put(9002, "in", piece("agent_message_chunk", "no answer came")))
        keep.append(put(9003, "out", json.dumps({"jsonrpc": "2.0", "id": 4, "method": "session/prompt", "params": {"prompt": [{"type": "text", "text": ask}]}})))
        keep.append(put(9003, "in", piece("agent_message_chunk", "an answer to it")))
        keep.append(put(9003, "in", json.dumps({"jsonrpc": "2.0", "id": 4, "result": {"stopReason": "end_turn"}})))
        con.commit()
        con.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        con.close()
        big = file.stat().st_size

        h2 = Workroom(home, env).start(); others.append(h2)
        kept = lambda: [r[0] for r in rows("SELECT id FROM frames WHERE turn_id > 9000 ORDER BY id")]
        check(len(kept()) == 3000 + len(keep), "the page is open before anything is cleared", str(len(kept())))
        # A deploy copies the database: one long read of another program.
        copy = sqlite3.connect(file, isolation_level=None)
        copy.execute("BEGIN"); copy.execute("SELECT COUNT(*) FROM tasks").fetchone()
        said = lambda action: [e["detail"] for e in h2.entries(action)]
        cleared = until(lambda: said("workroom.clear_repeats"), "the repeats to be cleared", 60, 0.2)
        check(kept() == keep, "the repeats of the answered load go; a permission request in it, a load with no answer and a text that names session/load stay",
              f"{len(kept())} {keep}")
        check(cleared and cleared[0]["lines"] == 3000 and cleared[0]["bytes"] > 3000 * 10000, "the record says how much was cleared", str(cleared))
        time.sleep(12)
        check(not said("workroom.give_space_back") and file.stat().st_size >= big, "the space is not given back while another program copies the database")
        copy.execute("COMMIT"); copy.close()
        given = until(lambda: said("workroom.give_space_back"), "the space to be given back", 60, 0.2)
        small = file.stat().st_size
        check(given and small < big / 5 and given[0]["after"] == small, "after it, the space goes back to the disk, and the record says how much", f"{given} {big} {small}")
        check(rows("PRAGMA integrity_check") == [("ok",)] and kept() == keep, "the database is whole, with every other line")
        # A long answer: the agent sends it in two halves, each a long text in its line.
        long = " ".join(f"word{n}" for n in range(5000))
        h2.prompt(t, f"say on it goes {long} to its end")
        v = h2.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(v["turns"][-1]["state"] == "done" and "on it goes" in "\n".join(says(v)), "the conversation goes on", str(says(v))[-200:])
        parts = [json.loads(b)["params"]["update"]["content"]["text"] for (b,) in
                 rows("SELECT body FROM frames WHERE turn_id = ? AND dir = 'in' AND body LIKE '%agent_message_chunk%' ORDER BY id", v["turns"][-1]["id"])]
        halves = [x for x in parts if "word" in x]
        check(f"on it goes {long} to its end" in "\n".join(says(v)) and len(halves) == 2 and all(len(x) < 5000 and "bytes not shown" in x for x in halves)
              and halves[0].startswith("on it goes word0 word1 ") and halves[1].rstrip().endswith("word4999 to its end"),
              "a long answer is whole in the conversation, and the line kept of each half has its beginning and its end",
              str([(len(x), x[:40], x[-40:]) for x in halves]))
        sent = rows("SELECT body FROM frames WHERE turn_id = ? AND dir = 'out' AND body LIKE '%session/prompt%'", v["turns"][-1]["id"])
        check(len(sent) == 1 and long in sent[0][0], "what Workroom sent is kept whole", str(len(sent)))
        h2.kill(signal.SIGTERM)

        h3 = Workroom(home, env).start(); others.append(h3)
        time.sleep(12)
        check(len(h3.entries("workroom.clear_repeats")) == 1 and len(h3.entries("workroom.give_space_back")) == 1, "it is done once, not at every start")
        h3.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of repeated lines could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
