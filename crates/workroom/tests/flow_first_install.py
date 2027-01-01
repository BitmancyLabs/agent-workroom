"""The flow check's `first_install` part, in Workrooms of their own: `flow.py WORKROOM --only first_install` runs it
alone. What the parts share is in flowlib.py.

A first install on a machine that has no Claude Code: with no agent program at all, and with only Copilot CLI. Each is
a person who follows the quick start and sets nothing by hand."""
import json, os, pathlib, subprocess, sys, time
from flowlib import answer_all, check, CONSENT, says, Workroom, WORKROOM
from flow_model_chat import ChatServer

PROGRAMS = ("claude", "copilot", "agy")


def bare_path():
    """This machine's PATH without a folder that holds an agent program Workroom looks for: the machine of a person
    who has installed none."""
    dirs = [d for d in os.environ.get("PATH", "").split(os.pathsep) if d]
    return os.pathsep.join(d for d in dirs if not any(os.path.isfile(os.path.join(d, p)) for p in PROGRAMS))


def commands_cannot_run(base, bin_dir):
    """A computer where Claude Code cannot run commands (few_namespaces.py). With another agent on offer that is told, with
    what to do, and setup goes on; where Claude Code is the only one, it stops setup."""
    few = str(pathlib.Path(__file__).resolve().parent / "few_namespaces.py")
    cannot = "Claude Code can't run commands on this computer"

    def run(kinds, *words):
        home = base / f"h-few-{kinds or 'claude'}"
        env = Workroom(home, {"FEW_NAMESPACES_OF": WORKROOM, "HOME": str(base / "first-home"), "WORKROOM_AGENT_KINDS": kinds,
                              "PATH": f"{bin_dir}{os.pathsep}{bare_path()}"}).env
        r = subprocess.run([sys.executable, few, *words, "--home", str(home)], env=env, stdin=subprocess.DEVNULL,
                           capture_output=True, text=True, timeout=120)
        return r.returncode, r.stdout, r.stdout[-1500:] + r.stderr[-300:]

    code, out, detail = run("copilot", "doctor")
    check(code == 0 and f"warn  commands       {cannot}" in out and "user.max_user_namespaces" in out and "FAIL" not in out
          and "Nothing blocks Workroom" not in out and "Nothing blocks the other agents" in out,
          "where only Claude Code's commands cannot run, doctor says so with what to do, and that other agents can work", detail)
    code, out, detail = run("copilot", "setup", "--accept", CONSENT)
    check(code == 0 and cannot in out and "Setup goes on" in out and "Accepted. It is in the record." in out
          and "Nothing was changed" not in out, "setup says it too, and goes on to its end", detail)
    code, out, detail = run("", "doctor")
    check(code == 1 and f"FAIL  commands       {cannot}" in out and "1 problem blocks Workroom" in out,
          "with Claude Code alone on offer, it blocks", detail)
    code, out, detail = run("", "setup", "--accept", CONSENT)
    check(code == 1 and cannot in out and "Nothing was changed" in out and "Before you start" not in out,
          "and stops setup before anything is changed", detail)


def commands_trial_hangs(base):
    """A computer where a sandbox inside a sandbox hangs (hanging_sandbox.py), with Claude Code alone on offer: whether it
    can run commands is not known, so nothing is called blocking and setup goes on. Both wait their 10 s side by side."""
    hangs = str(pathlib.Path(__file__).resolve().parent / "hanging_sandbox.py")
    trials, bwrap, mark = base / "hang-trials", base / "hang-bwrap", f"3000.{os.getpid()}2"
    trials.mkdir(); bwrap.mkdir()

    def hanging():
        found = []
        for p in pathlib.Path("/proc").glob("[0-9]*/cmdline"):
            try:
                found += [p.parent.name] if mark.encode() in p.read_bytes() else []
            except OSError:
                pass
        return found

    def begin(name, *words):
        home = base / f"h-hang-{name}"
        env = Workroom(home, {"FEW_NAMESPACES_OF": WORKROOM, "HANGING_SANDBOX_DIR": str(bwrap), "HANGING_SANDBOX_MARK": mark,
                              "TMPDIR": str(trials), "HOME": str(base / "first-home"), "PATH": bare_path()}).env
        return subprocess.Popen([sys.executable, hangs, *words, "--home", str(home)], env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    doctor, setup = begin("doctor", "doctor"), begin("setup", "setup", "--accept", CONSENT)
    # Each trial is seen while it hangs: on a busy machine one may be over before the other has begun.
    seen = set()
    while len(seen) < 2 and (doctor.poll() is None or setup.poll() is None):
        seen |= set(hanging())
        time.sleep(0.05)
    hung = len(seen)
    unknown = "Workroom could not find out whether Claude Code can run commands on this computer"
    out = doctor.communicate(timeout=60)[0]
    check(doctor.returncode == 0 and f"warn  commands       {unknown}" in out and "longer than 10 seconds" in out
          and "FAIL" not in out and "can't run commands" not in out and "Nothing blocks Workroom" not in out
          and "whether Claude Code can run commands here is not known" in out,
          "where the trial hangs, doctor says that it could not find out, and calls nothing blocking", out[-1500:])
    out = setup.communicate(timeout=60)[0]
    check(setup.returncode == 0 and unknown in out and "Setup goes on." in out and "Accepted. It is in the record." in out,
          "setup says it too, and goes on to its end", out[-1500:])
    check(hung == 2 and hanging() == [] and list(trials.iterdir()) == [], "no process and no folder of the trials is left",
          f"{hung} hung; left: {hanging()} {list(trials.iterdir())}")


def first_install(base, others):
    """No agent program: `workroom doctor` warns and says the ways out, nothing blocks, Workroom starts, no login is
    offered for a task, a task's start is refused in a person's words before anything is set up, and a model server
    added as an account is what new work runs as, with no other setting, and answers. Only Copilot CLI: it is the
    default login with no setting, and its sign-in fix is its own command."""
    chat = ChatServer()
    try:
        home, cfg = base / "h-first", base / "first-settings" / "config.toml"
        folder = base / "first-folder"
        folder.mkdir()
        (folder / "soup.md").write_text("# Grandma soup\nCarrots, onion\n")
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "PATH": bare_path(), "HOME": str(base / "first-home")})
        for k in ("WORKROOM_AGENT_PROGRAM", "WORKROOM_AGENT_LOGIN_FILE", "WORKROOM_AGENT_EGRESS"):
            h.env.pop(k)
        (base / "first-home").mkdir()

        r = subprocess.run([WORKROOM, "doctor", "--home", str(home)], env=h.env, capture_output=True, text=True, timeout=120)
        out = r.stdout
        check(r.returncode == 0 and "warn  agent program  no agent program is on this machine yet" in out
              and "Nothing blocks Workroom" in out and "FAIL" not in out,
              "with no agent program, doctor warns and nothing blocks Workroom", out[-900:] + r.stderr[-300:])
        check(all(name in out for name in ("Claude Code:", "GitHub Copilot CLI:", "Antigravity CLI:"))
              and "model server of your own, or with an API key" in out and "run `claude` once" not in out,
              "doctor names each program's install and the way with no program, and asks nobody to sign in to Claude", out[-900:])

        h.start(); others.append(h)
        st = h.ok("GET", "/api/state")
        check(st["kinds"] == [], "no login is offered for a task while nothing can run", json.dumps(st["kinds"])[:400])
        accounts = h.ok("GET", "/api/accounts")["accounts"]
        claude = next((a for a in accounts if a["id"] == "claude"), {})
        check(claude.get("found") is False, "Accounts says Claude Code is not on this machine", json.dumps(claude)[:400])
        project = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
        t = h.new_task(project, "What recipes are here?", title="Recipes")
        status, said = h.call("POST", f"/api/tasks/{t}/start")
        v = h.task(t)
        check(status == 409 and "No agent program is on this machine yet" in said.get("error", "")
              and "model server of your own or an API key" in said.get("error", "")
              and v["task"]["state"] == "new" and not v["task"]["worktree"],
              "a task's start is refused in a person's words, before anything is set up", json.dumps(said)[:400] + json.dumps(v["task"])[:300])

        # A model server added as an account, as setup's accounts step adds it, and nothing else set: new work runs as it.
        h.ok("POST", "/api/accounts", {"id": "my-qwen", "kind": "model", "label": "My Qwen",
                                       "base_url": f"http://127.0.0.1:{chat.port}", "model": "qwen-here"})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "my-qwen"})
        c = h.ok("GET", "/api/consent")
        text = json.dumps(c.get("text", {}))
        check("Claude Code" not in text and "My Qwen" in text,
              "\"Before you start\" names the account that runs, and no Claude Code that is not here", text[:900])
        h.ok("POST", "/api/consent", {"hash": c["hash"]})
        st = h.ok("GET", "/api/state")
        check([(k["word"], k["default"]) for k in st["kinds"]] == [("my-qwen", True)],
              "the model server is the one login offered, and new work runs as it", json.dumps(st["kinds"])[:400])
        h.ok("POST", f"/api/tasks/{t}/start")
        v = answer_all(h, t, decision="deny")
        check(says(v)[-1:] == ["echo: What recipes are here?"] and v["task"]["runs_as_name"] == "My Qwen",
              "the task runs as the model server and is answered", json.dumps(v["events"][-6:])[:900])

        # Only Copilot CLI on this machine: a stand-in named as the program is.
        bin_dir = base / "first-copilot-bin"
        bin_dir.mkdir()
        (bin_dir / "copilot").write_text("#!/bin/sh\ncase \"$1\" in --version) echo 'GitHub Copilot CLI 1.0.129 (stand-in)';; *) exit 2;; esac\n")
        (bin_dir / "copilot").chmod(0o755)
        env = dict(h.env, PATH=f"{bin_dir}{os.pathsep}{bare_path()}", HOME=str(base / "first-home"))
        r = subprocess.run([WORKROOM, "doctor", "--home", str(base / "h-first-copilot")], env=env, capture_output=True, text=True, timeout=120)
        out = r.stdout
        check(r.returncode == 0 and "ok    agent program" in out and "GitHub Copilot CLI 1.0.129" in out
              and "run `copilot login` once" in out and "claude" not in out.lower().replace("claude code:", ""),
              "with only Copilot CLI, it is the agent program with no setting, and its sign-in fix is its own", out[-900:])
        commands_cannot_run(base, bin_dir)
        commands_trial_hangs(base)
    finally:
        chat.close()
