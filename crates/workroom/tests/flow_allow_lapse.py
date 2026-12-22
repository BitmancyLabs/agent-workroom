"""The flow check's `allow_lapse` part, in a Workroom of its own: `flow.py WORKROOM --only allow_lapse` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import check, new_repo, Workroom


# seconds: 20
def allow_lapse(base, others):
    """`rules.project_allow_days`: an "always allow" given for a project holds that many days, then lapses, the
    record says so, and the agent's next such request asks again. One given before the setting holds until taken
    back. The clock is moved by the test clock file, which the clock thread reads every second here."""
    try:
        cfg = base / "al-settings" / "config.toml"
        cfg.parent.mkdir(parents=True)
        cfg.write_text("")
        clock = base / "al-clock"
        clock.write_text("0")
        h = Workroom(base / "h-al", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
        pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-al"))})["id"]

        def asked(prompt):
            t = h.new_task(pa, prompt, title="Lapse", mode="ask", start=True)
            return t, h.wait(t, lambda v: v["permissions"] or v["task"]["state"] == "idle")

        # Before the setting: an always-allow for the project has no end, and the card offers none.
        t, v = asked("bash touch before\nsay done")
        p = v["permissions"][0]
        check(p.get("allow_days") == 0, "with no days set, the card offers the project's always-allow with no end", json.dumps(p)[:300])
        h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "project", "prefix": "touch before"})
        h.wait(t, lambda v: v["task"]["state"] == "idle")

        h.ok("POST", "/api/settings", {"key": "rules.project_allow_days", "value": "2"})
        t, v = asked("bash touch after\nsay done")
        p = v["permissions"][0]
        check(p.get("allow_days") == 2 and any(w.get("allow_days") == 2 for w in h.ok("GET", "/api/state")["waiting"]),
              "with days set, the card and the Needs-you list say how long the project's always-allow holds", json.dumps(p)[:300])
        given = time.time()
        h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow_always", "scope": "project", "prefix": "touch after"})
        h.wait(t, lambda v: v["task"]["state"] == "idle")
        answer = [e for e in h.entries("permission.answer") if e["detail"].get("prefix") == "touch after"]
        until = answer[-1]["detail"].get("until", 0) if answer else 0
        check(abs(until - (given + 2 * 86400)) < 30, "the record of the answer says when it lapses", json.dumps(answer)[-400:])
        rows = {r["prefix"]: r for r in h.ok("GET", f"/api/projects/{pa}/settings").get("allowed", [])}
        check(rows.get("touch before", {}).get("until_ts") == 0 and rows.get("touch after", {}).get("until_ts") == until,
              "the project's list says which always-allow has an end, and which holds until taken back", json.dumps(rows)[:500])

        # Within its days it holds.
        clock.write_text(str(86400))
        time.sleep(3)
        t, v = asked("bash touch after\nsay held")
        check(not v["permissions"] and v["task"]["state"] == "idle", "within its days the always-allow holds", json.dumps(v["permissions"])[:300])

        # Past them it lapses: the record says so, the list drops it, the next request asks again. The one with no end holds.
        clock.write_text(str(2 * 86400 + 60))
        end = time.time() + 20
        while time.time() < end and not h.entries("project.rule_lapsed"):
            time.sleep(0.5)
        lapsed = h.entries("project.rule_lapsed")
        check(len(lapsed) == 1 and lapsed[0]["detail"].get("prefix") == "touch after" and lapsed[0]["detail"].get("days") == 2
              and lapsed[0]["detail"].get("principal") == "clock",
              "past its days the always-allow lapses, once, and the record says which and after how many days", json.dumps(lapsed)[:500])
        rows = {r["prefix"]: r for r in h.ok("GET", f"/api/projects/{pa}/settings").get("allowed", [])}
        check(list(rows) == ["touch before"], "the project's list no longer has it; the one with no end is still there", json.dumps(rows)[:400])
        t, v = asked("bash touch after\nsay again")
        check(bool(v["permissions"]) and v["permissions"][0]["input"]["command"] == "touch after", "the next such request asks again", json.dumps(v["permissions"])[:300])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"})
        t, v = asked("bash touch before\nsay still")
        check(not v["permissions"], "the always-allow given before the setting still holds", json.dumps(v["permissions"])[:300])
    except Exception as e:
        check(False, "allow_lapse ran to its end", repr(e))
