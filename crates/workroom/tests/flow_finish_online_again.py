"""The flow check's `finish_online_again` part, in a Workroom of its own: `flow.py WORKROOM --only finish_online_again` runs
it alone. What the parts share is in flowlib.py."""
import json, subprocess
from flow_finish_online_failed import Online, told
from flowlib import check, idle, until, WORKROOM


# fits: crates/workroom/src/task_cli/* crates/workroom/src/engine/pull_rules.rs
# seconds: 20
def finish_online_again(base, others):
    """Work thrown out of GitHub's line for good, whose agent found nothing to mend: `workroom task finish` says what takes
    it on, has GitHub merge it again, and finishes it anew once its pull request was closed."""
    w = Online(base, others, "oga"); h = w.h
    (w.there / "state").write_text("BLOCKED")
    h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True, "rules": True})
    t = w.made("writenow note.txt fine", "Note")
    kind = lambda: (h.task(t)["task"]["finish_line"] or {}).get("kind")
    told_to = lambda: (w.there / "log").read_text().count('"--auto"')

    def run(what, *args):
        r = subprocess.run([WORKROOM, "task", what, str(t), *args, "--port", h.url.rsplit(":", 1)[1]], env=h.env, text=True,
                           stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
        return r.returncode, r.stdout + r.stderr

    w.online(t, "acme/widget:rules")
    jobs = json.dumps([["Links", "failure", "the link checker is out of order\n##[error]Process completed with exit code 1."]])
    for n in (1, 2):
        until(lambda: told_to() == n, "GitHub to be told to merge it")
        w.act("line", 7, "main", jobs); w.out()
    h.wait(t, lambda v: told(v) and idle(v) and len(v["turns"]) == 2)
    until(lambda: w.standing(t) == "online_back" and kind() == "off", "the note to be the person's")

    w.act("say", 7, "mergeStateStatus", "DIRTY"); until(lambda: kind() == "clash", "the clash")
    code, said = run("finish", "--anyway")
    check(code == 1 and f"workroom task update {t}, then workroom task finish {t}" in said and "--anyway" not in said, "one that clashes online is refused, and what to do is named", f"{code} {said}")
    w.act("say", 7, "mergeStateStatus", "BLOCKED"); until(lambda: kind() == "off", "the clash to be over")

    url, head = w.pulls()[0]["url"], h.ok("GET", f"/api/tasks/{t}/status")["head"]
    command = f"workroom task finish {t} --head {head} --online acme/widget:rules\n"
    for args in ([], ["--anyway"], ["--head", "0" * 40, "--online", "acme/widget:rules"]):
        code, said = run("finish", *args)
        check(code == 3 and url in said and said.endswith(command) and told_to() == 2, "a Finish first says what GitHub would be told, and tells it nothing", f"{code} {said}")
    (waited, said), shown = run("wait"), run("show")[1]
    check(waited == 3 and all(f"Take it on: workroom task finish {t}\n" in s for s in (said, shown)), "`show` and `wait` name the way on", said + shown)
    for rules, hold, why in ((False, "", "somebody merges this project's work online now"), (True, "note.txt", "it changes note.txt, which a person merges")):
        h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True, "rules": rules, "hold": hold})
        code, said = run("finish")
        check(code == 1 and "GitHub was not told to merge the pull request of task" in said and why in said and "--online" not in said, "where a person merges it now, it offers nothing that Workroom would refuse", f"{code} {said}")
    h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True, "rules": True, "hold": ""})
    (base / "words.md").write_text("Words of my own\n")
    code, said = run("finish", "--head", head, "--online", "acme/widget:rules", "--title", "Mine", "--text-file", str(base / "words.md"))
    check(code == 3 and said.startswith("The pull request is open already, so the title and the text you gave are not used there.\n") and said.endswith(command)
          and kind() == "off" and told_to() == 2, "a title for a pull request that is open is said to be unused, and nothing is sent", f"{code} {said}")
    code, said = run("finish", "--head", head, "--online", "acme/widget:rules")
    check(code == 0 and "GitHub is told to merge" in said and url in said, "called with what that names, it has GitHub merge it again", f"{code} {said}")
    until(lambda: told_to() == 3 and w.pulls()[0]["auto"] and w.standing(t) == "online", "the task to go on online")

    # Turned off there, and the project is paused: GitHub is told once it is resumed.
    w.out("off"); until(lambda: kind() == "off", "it to be turned off there")
    h.ok("POST", f"/api/projects/{w.p}/pause", {})
    code, said = run("finish", "--head", head, "--online", "acme/widget:rules")
    check(code == 0 and said.startswith("Nothing was told to GitHub yet, as the project is paused. Once you resume it,") and url in said
          and "GitHub is told" not in said and told_to() == 3, "in a paused project it says that GitHub was told nothing yet", f"{code} {said}")
    h.ok("POST", f"/api/projects/{w.p}/pause", {"paused": False})
    until(lambda: told_to() == 4 and w.pulls()[0]["auto"], "GitHub to be told once the project is resumed")
    code, said = run("finish")
    check(code == 1 and "waiting to be merged there" in said and "--anyway" not in said, "one that waits online is refused, with no word of --anyway", f"{code} {said}")

    w.act("close", 7); until(lambda: kind() == "closed", "the pull request to be closed")
    code, said = run("finish")
    check(code == 3 and "opens a pull request on acme/widget" in said, "one that was closed is finished as any other", f"{code} {said}")
    (w.there / "online.git").rename(w.there / "away.git")
    run("finish", "--head", head, "--online", "acme/widget:rules")
    until(lambda: h.task(t)["task"]["finish_line"]["state"] == "left", "it to leave the line, as nothing online can be fetched")
    (w.there / "away.git").rename(w.there / "online.git")
    (code, said), shown = run("finish"), run("show")[1]
    check(code == 3 and "opens a pull request on acme/widget" in said and f"Take it on: workroom task finish {t}\n" in shown, "and so it is again once that Finish left the line", f"{code} {said} {shown}")
    code, said = run("finish", "--head", head, "--online", "acme/widget:rules")
    until(lambda: len(w.pulls()) == 2 and w.pulls()[1].get("auto"), f"a new pull request: {code} {said}")
    w.act("met", w.pulls()[1]["number"])
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check((w.repo / "note.txt").read_text().strip() == "fine", "and merged there, it is in the project")
