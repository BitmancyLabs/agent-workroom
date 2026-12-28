"""The flow check's `task_not_read` part, in a Workroom of its own: `flow.py WORKROOM --only task_not_read` runs it alone.
What the parts share is in flowlib.py."""
import json, socket, subprocess, threading
from flowlib import check, new_repo, rested, step_yaml, workflow_yaml, Workroom, WORKROOM


def cut_after(h, last, lost=False, first=None):
    """The port of a stand-in between the command and Workroom, which passes each request on until Workroom has answered
    the one that begins with `last`; that answer is `lost` too when asked. From then on it ends every connection without
    an answer, as a Workroom does that goes down to restart. With `first`, that is done before `last` is passed on, and
    nothing is cut."""
    real, gone = h.url.split("//")[1], threading.Event()
    server = socket.create_server(("127.0.0.1", 0))

    def serve():
        while True:
            conn, _ = server.accept()
            with conn, conn.makefile("rb") as f:
                head = b"".join(iter(f.readline, b"\r\n"))
                length = next(int(x.split(b":")[1]) for x in head.split(b"\r\n") if x.startswith(b"Content-Length:"))
                body = f.read(length)
                if gone.is_set():
                    continue
                at_last = head.startswith(f"{last} HTTP".encode())
                if at_last and first:
                    first()
                with socket.create_connection(real.split(":")) as to:
                    to.sendall(head.replace(f"Host: 127.0.0.1:{server.getsockname()[1]}".encode(), f"Host: {real}".encode()) + b"\r\n" + body)
                    answer = to.makefile("rb").read()
                if at_last and not first:
                    gone.set()
                    if lost:
                        continue
                conn.sendall(answer)

    threading.Thread(target=serve, daemon=True).start()
    return server.getsockname()[1]


# fits: crates/workroom/src/task_cli/mod.rs crates/workroom/src/task_cli/said.rs crates/workroom/src/task_cli/client.rs docs/task-command.md
# seconds: 10
def task_not_read(base, others):
    """`workroom task`, where Workroom goes away right after it did the thing: the command says that it was done and that
    the task could not be read afterwards, and ends with 0, so that no script does it a second time."""
    h = Workroom(base / "h-task-not-read").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-task-not-read"))})["id"]
    waiting = lambda id, name, **more: step_yaml(id, name, "waiting", on={"enter": ["wait_for_person"]}, outcomes={"approve": "end", "again": "ask", **more})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("asks", "ask", waiting("ask", "Your word", ready="end"),
        waiting("look", "Look at it"), step_yaml("end", "End", "done"))})

    def run(last, *args, **how):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", str(cut_after(h, last, **how))], env=h.env, cwd=base,
                           capture_output=True, text=True, timeout=60)
        return r.returncode, r.stdout, r.stderr

    def unread(got, first, t):
        """It ended with 0, said `first`, then that the task could not be read, and what looks again."""
        code, out, err = got
        return (code == 0 and err == "" and out.startswith(first + "\n  The task could not be read afterwards: ")
                and "the connection ended before an answer" in out and out.endswith(f"\n  Look again: workroom task show {t}\n"))

    def unread_json(got, t):
        """The one value `--json` printed, when it ended with 0 and says why the task could not be read; else {}."""
        code, out, err = got
        said = json.loads(out) if code == 0 and err == "" else {}
        return said if said.get("id") == t and "the connection ended before an answer" in said.get("not_read", "") else {}

    # A message.
    t = h.new_task(p, "say hi", title="Told", start=True); h.wait(t, rested)
    sent = f"POST /api/tasks/{t}/prompt"
    told = run(sent, "send", t, "say one"); h.wait(t, rested)
    as_json = run(sent, "send", t, "say two", "--json"); h.wait(t, rested)
    words = [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "prompt"]
    check(unread(told, f"Sent to task {t}.", t) and unread_json(as_json, t) and [words.count(w) for w in ("say one", "say two")] == [1, 1],
          "a message that was sent is said as sent when the task cannot be read after it, and is there once", str([told, as_json, words]))

    # A move and an outcome: the look for the agent fails.
    item = h.new_task(p, "Work.", title="Moved", workflow="asks"); h.wait(item, lambda v: v["task"]["step"] == "ask" and rested(v))
    moved = run(f"POST /api/tasks/{item}/move", "move", item, "look"); h.wait(item, rested)
    chosen = run(f"POST /api/tasks/{item}/outcome", "choose", item, "again", "--json"); h.wait(item, rested)
    moves = [e["detail"].get("to") for e in h.entries("task.move", task=item)]
    check(unread(moved, f"Task {item} was put into Look at it.", item) and unread_json(chosen, item).get("moved") == {"step": "ask", "agent_started": None}
          and h.task(item)["task"]["step"] == "ask" and moves[-2:] == ["look", "ask"] and moves.count("look") == 1,
          "a move and a chosen outcome are said as done, once each, and whether an agent started is not known", str([moved, chosen, moves]))

    # A start, cut after its agent started and after the task was made; and the hand-over.
    before = len(h.ok("GET", "/api/tasks?all=1")["tasks"])
    made = run("POST /api/tasks", "start", "say x", "--project", p)
    m = h.ok("GET", "/api/tasks?all=1")["tasks"][0]["id"]
    started = run(f"POST /api/tasks/{m + 1}/start", "start", "say x", "--project", p, "--json"); h.wait(m + 1, rested)
    check(made[0] == 0 and made[1].startswith(f"Made task {m}, but whether its agent started is not known: ") and "could not be read" not in made[1]
          and made[1].endswith(f"\n  Look again: workroom task show {m}\n") and unread_json(started, m + 1)
          and len(h.ok("GET", "/api/tasks?all=1")["tasks"]) == before + 2, "a start gives the number of the task it made", str([made, started]))
    # The answer to the start itself is lost: its agent did start, and the command does not say that it did not.
    lost = run(f"POST /api/tasks/{m + 2}/start", "start", "say x", "--project", p, "--json", lost=True)
    said = unread_json(lost, m + 2)
    check("whether its agent started is not known" in said.get("not_read", "") and said.get("agent_started", "") is None,
          "a start whose own answer is lost gives the task's number, and does not say that nothing started", str(lost))
    h.wait(m + 2, rested)
    given = run(f"POST /api/tasks/{t}/hand-over", "hand-over", t)
    check(unread(given, f"Gave task {t} to the person.", t), "a task that was handed over is said as handed over", str(given))

    # What Workroom refused, or was never asked, is not done.
    no = [run(f"POST /api/tasks/{item}/move", "move", item, "nowhere"), run(f"GET /api/tasks/{item}?after={2 ** 63 - 1}", "move", item, "look")]
    check([c for c, _, _ in no] == [1, 1] and all(out == "" and err for _, out, err in no) and h.task(item)["task"]["step"] == "ask",
          "what was refused, or did not reach Workroom, still ends with 1", str(no))

    # The item changes its step after the command looked at it and before what it asks for is there.
    def meanwhile(step, what, *args):
        def goes():
            h.move(item, step); h.wait(item, lambda v: v["task"]["step"] == step and rested(v))
        return run(f"POST /api/tasks/{item}/{what}", *args, first=goes)

    late = [meanwhile("look", "move", "move", item, "--again"), meanwhile("ask", "move", "move", item, "ask", "words"),
            meanwhile("look", "outcome", "choose", item, "ready", "words")]
    went = f'task {item} went from the step "ask" to "look" meanwhile, and nothing was done: `workroom task show {item}` '
    check([c for c, _, _ in late] == [1] * 3 and went + "shows it, and --again" in late[0][2] and '"again": true' not in late[1][2]
          and f'task {item} is in the step "ask" already, and nothing was done: --again runs it once more' in late[1][2]
          and went + "says what can be chosen now. Workroom's reason: " in late[2][2] and h.task(item)["task"]["step"] == "look",
          "what a step's change meanwhile gets refused is said in the command's own words", str(late))

    # The same on the built-in workflow, where nothing can be chosen and no step runs again.
    late = []
    for what, *args in ("move", "move", "--again"), ("outcome", "choose", "ready"):
        plain = h.new_task(p, "say hi", title="Built in")
        def starts():
            h.ok("POST", f"/api/tasks/{plain}/start"); h.wait(plain, rested)
        late.append(run(f"POST /api/tasks/{plain}/{what}", args[0], plain, *args[1:], first=starts))
    check([c for c, _, _ in late] == [1] * 2 and "meanwhile, and nothing was done" in late[0][2] and "built-in workflow" in late[1][2]
          and not any("--again" in err or "can be chosen" in err for _, _, err in late),
          "on the built-in workflow a step's change meanwhile names nothing that is refused there", str(late))

    # Workroom refuses to start the agent of the task that was made: its project is paused in between.
    m = h.ok("GET", "/api/tasks?all=1")["tasks"][0]["id"] + 1
    refused = run(f"POST /api/tasks/{m}/start", "start", "say x", "--project", p, first=lambda: h.ok("POST", f"/api/projects/{p}/pause", {}))
    check(refused[0] == 1 and f"task {m} was made but not started: " in refused[2] and h.task(m)["turns"] == [],
          "a start whose agent Workroom refuses to start ends with 1 and names the task it made", str(refused))
