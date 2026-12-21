"""The flow check's `first_install` part, in Workrooms of their own: `flow.py WORKROOM --only first_install` runs it
alone. What the parts share is in flowlib.py.

A first install on a machine that has no Claude Code: with no agent program at all, and with only Copilot CLI. Each is
a person who follows the quick start and sets nothing by hand."""
import json, os, pathlib, subprocess
from flowlib import answer_all, check, says, Workroom, WORKROOM
from flow_model_chat import ChatServer

PROGRAMS = ("claude", "copilot", "agy")


def bare_path():
    """This machine's PATH without a folder that holds an agent program Workroom looks for: the machine of a person
    who has installed none."""
    dirs = [d for d in os.environ.get("PATH", "").split(os.pathsep) if d]
    return os.pathsep.join(d for d in dirs if not any(os.path.isfile(os.path.join(d, p)) for p in PROGRAMS))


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
    finally:
        chat.close()
