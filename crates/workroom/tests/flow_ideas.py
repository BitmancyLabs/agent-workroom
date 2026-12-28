"""The flow check's `ideas` part, in a Workroom of its own: `flow.py WORKROOM --only ideas` runs it alone.
What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import check, idle, new_repo, says, Workroom, WORKROOM


# fits: crates/workroom/src/engine/proposals.rs crates/workroom/src/task_cli/mod.rs crates/workroom/src/task_cli/said.rs
# seconds: 6
def ideas(base, others):
    """The follow-up tasks agents propose: `workroom task ideas` lists them, `start --idea N` takes one up, also with
    other words, once; and an agent that proposes is told which ideas of its own project wait already."""
    h = Workroom(base / "h-ideas").start(); others.append(h)
    plain = base / "press-texts"; plain.mkdir(); (plain / "note.txt").write_text("a project with no code\n")
    a = h.ok("POST", "/api/projects", {"path": str(plain), "keep_history": True})
    b = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ideas"))})

    def propose(where, title, **more):
        t = h.new_task(where["id"], "wr propose_task " + json.dumps({"title": title, "prompt": "say as proposed", **more}), start=True, title="Finds it")
        return t, " ".join(says(h.wait(t, lambda v: idle(v) and says(v))))

    def run(*args):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=base,
                           text=True, capture_output=True, input="", timeout=120)
        return r.returncode, r.stdout, r.stderr

    waiting = lambda: {p["title"]: p["id"] for p in h.ok("GET", "/api/state")["proposals"]}
    tasks = lambda: len(h.ok("GET", "/api/tasks?all=1")["tasks"])

    finder, first = propose(a, "Shorten the invitation")
    _, second = propose(a, "Translate the invitation", project=a["name"].upper())
    n = waiting()["Shorten the invitation"]
    check("wait for the person already" not in first and f"#{n} “Shorten the invitation”" in second,
          "an agent that proposes is told the ideas of its project that wait already, also when it names that in capitals", first + second)
    _, again = propose(a, "shorten the Invitation")
    check(f"as #{n}" in again and len(waiting()) == 2, "the same title is refused, with the number of the one that waits", again)
    told = [propose(b, f"Idea {i}", project=name)[1] for i, name in enumerate((a["name"], "No such project"))]
    own, later = propose(a, "Print the invitation")[1], propose(b, "Idea 2")[1]
    check(all("Proposed as #" in x and "already" not in x for x in [*told, later]) and "Translate" in own and "Idea 0" not in own,
          "an agent learns nothing of another project it names, nor later whether it is there, and reads no idea from another one", str([told, own, later]))

    code, out, _ = run("ideas", "--project", b["name"])
    listed = json.loads(run("ideas", "--json")[1] or "[]")
    check(code == 0 and "Idea 1" in out and "invitation" not in out and len(listed) == 6 and f"(from task {finder}, Finds it)" in run("ideas")[1]
          and (listed[0]["id"], listed[0]["project"], listed[0]["ts"] > 0) == (n, a["name"], True),
          "the ideas that wait are listed, of all projects or of one, each with the task that proposed it", out + str(listed))

    (base / "words.txt").write_text("say in my words\n")
    wrong, key = run("start", "--idea", n, "--model", "opus"), run("start", "--idea", n, "say sk-ant-api03-" + "Ab1_Cd2-Ef" * 4)
    check(wrong[0] == 2 and "--model" in wrong[2] and key[0] == 1 and "looks like a key" in key[2] and n in waiting().values(),
          "an option that would be left out is refused, a key in the words is noticed, and the idea waits on", str([wrong, key]))
    code, out, err = run("start", "--idea", n, "--file", base / "words.txt", "--title", "My title", "--as", "helper", "--json")
    t = json.loads(out)["id"] if code == 0 else finder
    v = h.wait(t, lambda v: idle(v) and says(v))
    entry = [(e["detail"]["proposal"], e["detail"]["task"]) for e in h.entries("proposal.accept")]
    check((v["task"]["title"], v["task"]["project_id"], v["task"]["driver"]) == ("My title", a["id"], "name:helper")
          and "in my words" in says(v) and n not in waiting().values() and entry == [(n, t)],
          "an idea started with other words waits no more, the record names the task, and the task is its caller's", str([v["task"], says(v), err, entry]))
    before, (code, _, err) = tasks(), run("start", "--idea", n)
    check(code == 1 and "already" in err and tasks() == before, "a second start of the idea is refused and makes no task", err)
    code, out, err = run("start", "--idea", waiting()["Idea 1"], "--json")
    t = json.loads(out)["id"] if code == 0 else finder
    check("as proposed" in says(h.wait(t, lambda v: idle(v) and says(v))), "an idea started without words has its own", out + err)
    # Quick chats have no project, and are one another's no more than two projects are.
    line = lambda title: "wr propose_task " + json.dumps({"title": title, "prompt": "say x"})
    chats = [h.ok("POST", "/api/chats", {"prompt": p})["id"] for p in (line("Private letter"), line("A trip") + "\n" + line("Private letter"))]
    told = [" ".join(says(h.wait(c, lambda v: idle(v) and says(v)))) for c in chats]
    check(told[1].count("Proposed as #") == 2 and "A trip" in told[1] and not any("Private letter" in x for x in told),
          "a quick chat is told its own ideas and never another chat's, and may use the same title", str(told))
