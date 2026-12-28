"""The flow check's `task_choose` part, in a Workroom of its own: `flow.py WORKROOM --only task_choose` runs it alone.
What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import check, GATE, new_repo, open_gate, rested, says, step_yaml, workflow_yaml, Workroom, WORKROOM


# fits: crates/workroom/src/task_cli/mod.rs crates/workroom/src/task_cli/said.rs docs/task-command.md
# seconds: 10
def task_choose(base, others):
    """`workroom task choose` and `move`: what waits for a person in a workflow is decided with the commands `wait` prints,
    and the next agent is told the words given with them. A refusal is Workroom's own."""
    cfg = base / "task-choose" / "config.toml"
    (cfg.parent / "prompts").mkdir(parents=True)
    (cfg.parent / "prompts" / "told.md").write_text("told\nwaitfor go\noutcome done\n")
    h = Workroom(base / "h-task-choose", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-task-choose"))})["id"]
    works = lambda id, name: step_yaml(id, name, "active", prompt="prompts/told.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "ask"})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("asks", "ask",
        step_yaml("ask", "Your word", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"approve": "end", "rework": "build"}),
        works("build", "Building"), works("polish", "Polish it"),
        step_yaml("test", "Testing", "active", on={"enter": [f"run_command: {{ run: {json.dumps(['bash', '-c', GATE])}, timeout: 100 }}"]}, outcomes={"ok": "ask", "failed": "ask"}),
        step_yaml("end", "End", "done"))})

    def run(*args, text=""):
        r = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=base,
                           capture_output=True, text=True, input=text, timeout=90)
        return r.returncode, r.stdout + r.stderr

    def told(t):
        """What the agent that works now was told, once its turn is over and the item waits for the person again."""
        h.go(t)
        return [x for x in says(h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ask")) if x.startswith("told: ")][-1]

    t = h.new_task(p, "Work.", title="A draft", workflow="asks")
    code, said = run("wait", t)
    check(code == 3 and f"workroom task choose {t} approve " in said and f"workroom task choose {t} rework " in said and "on the page" not in said,
          "a wait prints the command for each outcome the step offers, and does not send the person to the page", said)
    code, said = run("choose", t, "rework", "-", text="make it blue\n")
    check(code == 0 and "put into Building, and is in Building now. An agent started on it." in said, "an outcome is chosen, and what came of it told", said)
    busy = run("move", t, "polish")
    check(busy[0] == 1 and ("a turn is running in this task" in busy[1] or "acting on it" in busy[1]), "a move while a turn runs is refused in Workroom's words", str(busy))
    heard = told(t)
    check("The person chose rework: make it blue" in heard, "the next agent is told the words of the outcome", heard)

    shown = run("show", t)[1]
    check("  Step:    Your word (ask)\n  Move to: build, polish, test, end\n" in shown, "show names the step and where the item can go", shown)
    code, said = run("move", t, "polish IT", "green after all")
    heard = told(t)
    check(code == 0 and "is in Polish it now. An agent started on it." in said and "green after all" in heard and "make it blue" not in heard,
          "an item is moved to a step by its name, and the agent there is told the words of the move alone", said + heard)

    code, said = run("move", t, "--again", "--json")
    check(code == 0 and json.loads(said)["moved"] == {"step": "ask", "agent_started": False}, "its step runs once more, and no agent is said to have started", said)

    # The step's command stands at its gate, so whether an agent starts is not known yet.
    ran = []
    for how in [], ["--json"]:
        ran.append(run("move", t, "test", *how))
        open_gate(h, f"t{t}", "commands")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ask")
    check([c for c, _ in ran] == [0, 0] and f"Its step still runs, and no agent has started yet.\n  Follow it: workroom task wait {t}\n" in ran[0][1]
          and json.loads(ran[1][1])["moved"] == {"step": "test", "agent_started": None}, "while its step still runs, it is not said that no agent started", str(ran))
    moves = len(h.entries("task.move", task=t))
    plain = h.new_task(p, "say hi", title="Built in")
    no = [run("choose", t, "nope"), run("move", t, "nowhere"), run("move", t, "ask", "words"), run("choose", plain, "approve"), run("move", t, "Your word"), run("move", plain, "todo", "words")]
    there = f'workroom task move: task {t} is in the step "ask" already, and nothing was done: --again runs it once more'
    send = "; `workroom task send %s` reaches its agent\n"
    check(no[2][1] == there + send % t and no[4][1] == there + "\n" and "already, and nothing was done" + send % plain in no[5][1],
          "a move to the step the item is in is refused in the command's own words, which say what to type", str(no))
    check([c for c, _ in no] == [1] * 6 and "it has approve, rework" in no[0][1] and "has no step" in no[1][1]
          and "built-in workflow" in no[3][1] and [run("choose", t)[0], run("move", t)[0]] == [2, 2] and len(h.entries("task.move", task=t)) == moves,
          "what the workflow does not offer is refused in Workroom's words, and nothing moves", str(no))
    empty = [run("choose", t, ""), run("move", t, " "), run("move", plain, "")]
    check([c for c, _ in empty] == [1] * 3 and f"the word is empty, and nothing was done: name an outcome of the task's step, as in `workroom task choose {t} WORD`" in empty[0][1]
          and all("the step is empty, and nothing was done: name the step to move to, as in `workroom task move" in x for _, x in empty[1:])
          and len(h.entries("task.move", task=t)) == moves, "an empty step or word is refused in the command's own words, and nothing moves", str(empty))
    check("--again" in run("show", t)[1] and not any("--again" in run(how, plain)[1] for how in ("show", "wait")),
          "--again is named where a step can run once more, and not on the built-in workflow")
    code, said = run("choose", t, "approve")
    check(code == 0 and "is in End now. No agent started on it." in said, "an outcome needs no words, and may end the workflow", said)
