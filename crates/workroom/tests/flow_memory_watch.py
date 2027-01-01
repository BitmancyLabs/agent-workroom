"""The flow check's `memory_watch` part, in a Workroom of its own: `flow.py WORKROOM --only memory_watch` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, signal, time
from types import SimpleNamespace
from flowlib import check, idle, new_repo, processes_of, step_yaml, until, workflow_yaml, Workroom

GB = 1024 * 1024  # in the kB of /proc/meminfo


def stat(pid):
    """A process's state letter, its parent and the processor time it has used, as /proc says it; none once it is gone."""
    try:
        text = pathlib.Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return None
    fields = text[text.rfind(")") + 2:].split()
    return fields[0], int(fields[1]), int(fields[11]) + int(fields[12])


def watched(base, others, name):
    """A Workroom that pauses commands when less than 4 GB of memory is free, a project in it, and what a part needs to
    set the memory and to look at the processes."""
    cfg, memory = base / f"{name}-settings" / "config.toml", base / f"{name}-meminfo"
    cfg.parent.mkdir(parents=True)

    def free(gb):
        new = memory.with_suffix(".new")
        new.write_text(f"MemTotal: {64 * GB} kB\nMemAvailable: {int(gb * GB)} kB\n")
        new.replace(memory)

    free(60)
    cfg.write_text('[machine]\npause_below = "4"\n')
    home = base / f"h-{name}"
    env = {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_MEMINFO_FILE": str(memory), "WORKROOM_TEST_MINUTE_SECS": "10"}
    h = Workroom(home, env).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"]

    def eats(name, secs, more=""):
        """A command that takes 300 MB and uses the processor for `secs` seconds of its own; then it says so. Two
        names of its own in its command line find it and the agent that ran it."""
        return (f"/usr/bin/python3 -c \"import time; eater = '{name}'; a = bytearray(300 << 20); "
                f"exec('while time.process_time() < {secs}: pass'); print('ate ' + eater){more}\"")

    def pid_of(name):
        """The process that eats: the one with the memory, not the shells and sandboxes that name it too."""
        for d in pathlib.Path("/proc").iterdir():
            if d.name.isdigit():
                try:
                    if (d / "cmdline").read_bytes().startswith(b"/usr/bin/python3\0-c\0import time; eater = '%s'" % name.encode()) \
                            and int((d / "statm").read_text().split()[1]) * os.sysconf("SC_PAGE_SIZE") > 280 << 20:
                        return int(d.name)
                except OSError:
                    pass
        return None

    def up(name):
        until(lambda: pid_of(name), f"{name} to have its memory")
        return pid_of(name)

    def runs(pid):
        before = stat(pid)
        time.sleep(0.3)
        after = stat(pid)
        return bool(before and after and after[2] > before[2])

    held = lambda pid: (stat(pid) or " ")[0] == "T"
    notes = lambda t: [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and "paused_for_memory" in e["data"]]
    said = lambda t: [n["paused_for_memory"] for n in notes(t)]
    asks = lambda name, secs, title: h.new_task(p, f"bash {eats(name, secs)}\nsay the end", title=title, start=True)

    def allow(t):
        v = h.wait(t, lambda v: v["permissions"])
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})

    return SimpleNamespace(**locals())


# fits: crates/fence/src/pause.rs
# seconds: 21
def memory_watch(base, others):
    """While memory is short (machine.pause_below) commands an agent runs from its shell are paused where they are,
    whatever program they are, the youngest first and never the oldest. The agent goes on, nothing is ended, and a pause
    is no part of an agent's silence."""
    w = watched(base, others, "mw")
    h, home, free, up, runs, held, notes, said, asks, allow = w.h, w.home, w.free, w.up, w.runs, w.held, w.notes, w.said, w.asks, w.allow
    quiet = lambda minutes: h.ok("POST", "/api/settings", {"key": "agent.quiet_minutes", "value": minutes})

    # Two agents, each with a command from its shell. The younger command is paused, its agent is not.
    old = asks("older", 18, "Older"); allow(old); older = up("older")
    quiet("1")  # 10 s here, for the turns that start from now on
    new = asks("younger", 6, "Younger"); allow(new); younger = up("younger")
    time.sleep(1.5)
    check(runs(older) and runs(younger) and not notes(old) and not notes(new), "with memory free nothing is paused")
    free(3)
    until(lambda: held(younger), "the younger command to be paused")
    agents = [pid for pid, cmd in processes_of(home, h) if "fake_claude" in cmd and "bwrap" not in cmd and "workroom-fence" not in cmd]
    check(runs(older) and not runs(younger) and agents and not any(held(a) for a in agents),
          "memory short: the younger command is paused, and the older one and both agents are not", str([(a, stat(a)) for a in agents]))
    until(lambda: said(new) == [True], "the task to say so")
    n = notes(new)[0]
    check(n["text"] == "Paused: this computer is short of memory (3.0 GB was free). A command the agent runs stands still where it is, and goes on by itself when there is room."
          and not n.get("error"), "the task says that it is paused, why, and that it goes on by itself", json.dumps(n))
    # Longer than agent.quiet_minutes: the pause is not the agent's silence. The older one ends meanwhile, and
    # with nothing older at work the younger goes on though memory is as short as before.
    v = h.wait(old, idle, secs=60)
    check(v["turns"][-1]["state"] == "done" and "ate older" in json.dumps(v["events"]) and not notes(old), "the oldest is never paused, and ends", json.dumps(v["turns"][-1])[:600])
    v = h.wait(new, idle, secs=60)
    check(v["turns"][-1]["state"] == "done" and "ate younger" in json.dumps(v["events"]) and said(new) == [True, False]
          and notes(new)[1]["text"].startswith("A command the agent runs goes on after "),
          "the younger goes on by itself where it was, and ends well; each is said once", json.dumps([v["turns"][-1], notes(new)])[:600])


# fits: crates/fence/src/pause.rs
# seconds: 19
def memory_watch_own(base, others):
    """Workroom's own commands are paused as well, before an agent's. A pause is no part of a command's time, a stop
    works on a paused one, and a killed Workroom leaves nothing paused."""
    w = watched(base, others, "mo")
    h, home, env, p, free, up, runs, held, notes, said, asks, allow, eats = (
        w.h, w.home, w.env, w.p, w.free, w.up, w.runs, w.held, w.notes, w.said, w.asks, w.allow, w.eats)

    # Workroom's own commands: paused before an agent's, though that is younger; a pause is no part of their time.
    limit = 15
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
        "eats", "one", step_yaml("one", "One", "active", on={"enter": [f"run_command: {{ run: {json.dumps(['/bin/sh', '-c', eats('flow', 5)])}, timeout: {limit} }}"]},
                                 outcomes={"ok": "end", "failed": "end"}),
        step_yaml("end", "End", "done"))})
    old = asks("first", 120, "First"); allow(old); first = up("first")
    t = h.new_task(p, "nothing", title="Flow", workflow="eats")
    flow = up("flow")
    free(3)
    until(lambda: held(flow), "the workflow's command to be paused")
    time.sleep(limit + 2)
    check(held(flow) and runs(first) and said(t) == [True] and "The workflow's command stands still" in notes(t)[0]["text"],
          "Workroom's own command is paused as a whole, and its task names it", json.dumps(notes(t)))
    free(60)
    ended = lambda: [e["data"] for e in h.task(t)["events"] if e["kind"] == "workflow" and e["data"].get("action") == "run_command" and e["data"].get("result") != "running"]
    until(ended, "the workflow's command to end")
    check(ended()[0]["result"] == "ok" and said(t) == [True, False], "it goes on when there is room, and the pause was no part of its time", json.dumps(ended())[:400])

    # A stop on a paused one.
    t = asks("stopped", 60, "Stopped"); allow(t); stopped = up("stopped")
    free(3)
    until(lambda: held(stopped), "the command to be paused")
    h.ok("POST", f"/api/tasks/{t}/stop")
    v = h.wait(t, idle)
    until(lambda: stat(stopped) is None, "the stopped command to be gone")
    check(v["turns"][-1]["state"] == "stopped" and runs(first), "a stop ends a paused command, and the other goes on")

    # Workroom is killed while one is paused: nothing of it is left, paused or not. There is room until it has its
    # memory: paused before that, it would never have it.
    free(60)
    t = asks("cut", 60, "Cut"); allow(t); cut = up("cut")
    free(3)
    until(lambda: held(cut), "the command to be paused")
    h.kill(signal.SIGKILL)
    until(lambda: stat(cut) is None and stat(first) is None, "the sandboxes to end with Workroom")
    check(processes_of(home) == [], "a killed Workroom leaves nothing behind, paused or running", str(processes_of(home)))
    free(60)
    h = Workroom(home, env).start(); others.append(h)
    check(h.ok("GET", "/api/state")["tasks"] is not None, "and starts again")
