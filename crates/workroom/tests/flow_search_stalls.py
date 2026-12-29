"""The flow check's `search_stalls` part, in a Workroom of its own: `flow.py WORKROOM --only search_stalls` runs it
alone. What the parts share is in flowlib.py."""
# fits: crates/workroom/src/web/search.rs crates/workroom/src/engine/web.rs crates/proxy/src/web.rs crates/workroom/tests/weblib.py
import json, shutil, time
from flow_same_tools import answered, SEARCH
from flowlib import check, FAKE_ACP, idle, new_repo, says, until, Workroom
from weblib import ADVERT, FakeWeb

# How long each request of a search may take here, in seconds, in place of the real limits.
LIMIT = 1.5
WHOLE = ["initialize", "notifications/initialized", "tools/call"]


# seconds: 14
def search_stalls(base, others):
    """A search whose service gives no answer in time is made once more by itself, the same one and with the same
    service; one that was answered, whatever the answer, is not; and none is made for a turn that was stopped."""
    if not shutil.which("openssl"):
        return check(False, "this part needs the openssl program, to make a certificate for the stand-in services")
    web = FakeWeb(base / "stalls-web")
    try:
        h = Workroom(base / "h-search-stalls", {**web.env, "WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
                                                "WORKROOM_TEST_SEARCH_MS": str(int(LIMIT * 1000))}).start()
        others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-search-stalls"))})["id"]
        line = "wr web_search " + json.dumps(SEARCH)

        def search(title):
            """One search in a task of its own: what the agent said, the notes about it, the requests the service got
            and how often the person was asked."""
            before = len(web.asked)
            v, asked = answered(h, h.new_task(project, line, title=title, start=True))
            notes = [e["data"] for e in v["events"] if e["kind"] == "note" and "web search" in str(e["data"].get("text"))]
            return "\n".join(says(v)), notes, web.asked[before:], len(asked)

        methods = lambda sent: [r["body"]["method"] for r in sent]

        for stalled, first in (("initialize", WHOLE[:1]), ("tools/call", WHOLE)):
            web.stalls = [stalled]
            said, notes, sent, asked = search(f"One stall at {stalled}")
            calls = [r["body"]["params"] for r in sent if r["body"]["method"] == "tools/call"]
            check("Exa on high water" in said and not notes and asked == 1 and methods(sent) == first + WHOLE
                  and all(c == calls[0] for c in calls) and {r["host"] for r in sent} == {"mcp.exa.ai"},
                  f"a stall at {stalled} does not fail the search: the same one goes to the same service once more, and nobody is asked again",
                  json.dumps([said[-500:], notes, asked, methods(sent)]))

        web.stalls = ["initialize", "tools/call"]
        said, notes, sent, asked = search("Two stalls")
        why = "Exa (mcp.exa.ai) did not answer. The search was tried twice."
        check(why in said and len(notes) == 1 and why in notes[0]["text"] and asked == 1 and methods(sent) == WHOLE[:1] + WHOLE
              and {r["host"] for r in sent} == {"mcp.exa.ai"},
              "when both tries stall, the agent and the person are told in plain words, and there is no third",
              json.dumps([said[-500:], notes, asked, methods(sent)]))
        details = notes[0].get("output", "").splitlines() if notes else []
        check(len(details) == 2 and '"initialize"' in details[0] and '"tools/call"' in details[1]
              and not any(m in notes[0]["text"] + said for m in ("initialize", "tools/call")),
              "which request it was is in the details, and not in the sentence", json.dumps([notes, said[-500:]]))

        web.left_open = True
        said, notes, sent, asked = search("Left open")
        web.left_open = False
        check("Exa on high water" in said and not notes and methods(sent) == WHOLE,
              "an empty answer that is left open is not waited for: the first try has the results", json.dumps([said[-500:], methods(sent)]))

        for shape, when, words in ((True, "2 hours", ["The free searches are used up."]), ("in a result", "a minute", ADVERT.splitlines())):
            web.used_up = shape
            said, notes, sent, asked = search("Used up")
            web.used_up = False
            why = f"the free searches of Exa (mcp.exa.ai) are used up for the moment. Try again in {when}, or choose another service in Settings, Network"
            check(why in said and len(notes) == 1 and why in notes[0]["text"] and methods(sent) == WHOLE
                  and not any(w in heard for w in words for heard in (said, notes[0]["text"], notes[0].get("output", ""))),
                  f"a used-up limit ({shape}) is said in plain words, with the service's own nowhere, and is not tried again",
                  json.dumps([said[-900:], notes, methods(sent)]))
        web.refuses = True
        said, notes, sent, asked = search("Refused")
        web.refuses = False
        check("Exa (mcp.exa.ai) refused the search." in said and "Not this one." not in said and len(notes) == 1 and "Not this one." not in notes[0]["text"]
              and notes[0].get("output") == "It says: Not this one." and methods(sent) == WHOLE,
              "another refusal is not tried again, and the service's words are in the details, for the person alone", json.dumps([said[-500:], notes, methods(sent)]))

        before, web.stalls = len(web.asked), ["initialize"]
        t = h.new_task(project, line, title="Stopped", start=True)
        ask = h.wait(t, lambda v: v["permissions"])["permissions"][0]
        h.ok("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "allow"})
        until(lambda: len(web.asked) > before, "the first try", 20, 0.02)
        began = time.time()
        h.ok("POST", f"/api/tasks/{t}/stop")
        check(time.time() - began < LIMIT, "the stop comes while the first try waits")
        h.wait(t, idle)
        # Past the end of the first try, with time for a second to arrive.
        time.sleep(max(0, began + LIMIT + 1 - time.time()))
        check(methods(web.asked[before:]) == ["initialize"], "a turn stopped between the two tries has no second", json.dumps(methods(web.asked[before:])))
    finally:
        web.close()
