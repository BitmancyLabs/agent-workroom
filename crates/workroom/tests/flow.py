#!/usr/bin/env python3
"""The whole flow, driven through the real `workroom start` and real bubblewrap sandboxes, with a stand-in agent
(fake_claude.py) in place of the `claude` program. No model, no network, no sign-in.

It walks what a person does, through the HTTP API: add a project, make a task, start the agent, answer a permission
request and a question, send a follow-up, read the diff, merge; two tasks at once;
stop; kill the program and start it again; resume. After each part it reads what is on disk (the project folder, the
worktrees, the processes, the record) and not only what the API says.

usage: flow.py WORKROOM [--keep] [--jobs N] [--shard K/N] [--only PART|walk]   exit 0 = every check held; last line: count
       --jobs N runs the later parts N - 1 at a time beside the first walk, each in a process and a Workroom of its own.
       --shard K/N runs share K of N of the later parts (tests/durations.json splits them by time), and the first walk
       only in share 1, so N machines together run every check once. A share without the walk runs N parts at a time.
       `workroom-fence` must lie beside WORKROOM.
"""
import json, os, pathlib, shutil, signal, subprocess, sys, tempfile, time

# Each part is a file of its own beside this one (flow_PART.py, the first walk in flow_walk.py); what they share,
# the check count with it, is in flowlib.py. The folder of this file is where they are found, also under `python3 -P`.
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(1, str(HERE.parents[2] / "scripts"))
import flowlib
from side_by_side import UNLISTED, parse_shard, split
from flowlib import failed, new_repo, processes_of, report, Workroom, WORKROOM
from flow_walk import flow
from flow_adding import adding
from flow_harder import harder
from flow_renewal import renewal
from flow_account_limits import account_limits
from flow_account_fallback import account_fallback
from flow_quiet_turns import quiet_turns
from flow_accounts import accounts
from flow_orgs import orgs
from flow_workflows import blank_endings, workflows
from flow_stall import stall
from flow_fresh_rounds import fresh_rounds
from flow_allow_lapse import allow_lapse
from flow_guidance import guidance
from flow_packages import packages
from flow_workflow_actions import workflow_actions
from flow_restart_sweeps import restart_sweeps
from flow_restart_waits import restart_waits
from flow_cut_work import cut_work
from flow_cut_use import cut_use
from flow_intake import intake
from flow_step_options import step_options
from flow_review_example import review_example
from flow_local_models import local_models
from flow_budgets import budgets
from flow_mcp_tools import mcp_tools
from flow_api_keys import api_keys
from flow_acp_flow import acp_flow
from flow_hermes_flow import hermes_flow
from flow_pi_flow import pi_flow
from flow_model_chat import model_chat
from flow_same_tools import same_tools
from flow_first_install import first_install
from flow_messages import messages
from flow_prompt_files import prompt_files
from flow_workflow_edges import workflow_edges
from flow_org_edges import org_edges
from flow_workflow_examples import workflow_examples
from flow_team_chat import team_chat
from flow_agent_switch import agent_switch
from flow_notices import notices
from flow_news import news
from flow_tidy import tidy
from flow_kept import kept
from flow_archive import archive
from flow_task_setup import task_setup
from flow_check_fix import check_fix
from flow_check_ci import check_ci
from flow_quick_check import quick_check
from flow_health import health
from flow_backups import backups
from flow_live_stream import live_stream
from flow_base_remote import base_remote
from flow_past_task import past_task
from flow_attachments import attachments
from flow_after_finish import after_finish
from flow_git_view import git_view
from flow_venv_links import venv_links
from flow_goals import goals
from flow_warm_turns import warm_turns
from flow_links import links
from flow_https import https
from flow_repeats import repeats
from flow_requests import requests
from flow_session_reading import session_reading
from flow_shares import shares
from flow_instructions import instructions
from flow_leads import leads
from flow_lead_choices import lead_choices
from flow_memory import memory
from flow_project_controls import project_controls
from flow_project_files import project_files
from flow_combine import combine
from flow_big_copy import big_copy
from flow_made_files import made_files
from flow_documents import documents
from flow_waiting_asks import waiting_asks
from flow_starts import starts
from flow_turn_line import turn_line
from flow_task_command import task_command
from flow_slow_calls import slow_calls
from flow_who_runs import who_runs
from flow_heavy_commands import heavy_commands


def main():
    # Not under the checkout, where a unix socket's path can get too long, and not under /tmp, which the sandbox replaces.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-flow-", dir="/var/tmp")).resolve()
    home, repo = base / "h", new_repo(base / "repo")
    h = Workroom(home)
    others = []
    # `--only NAME` runs one part alone, for whoever is working on it: one of the later parts, or `walk`, the first
    # walk with the adding part that goes on from it.
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    try:
        if only and only != "walk":
            globals()[only](base, others)
            return report(base)
        jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 1
        parts = [] if only else LATER
        walk = True
        if "--shard" in sys.argv and not only:
            k, n = parse_shard(sys.argv[sys.argv.index("--shard") + 1])
            parts, walk = split(parts, seconds, n)[k - 1], k == 1
            print(f"flow: share {k} of {n}: {'the first walk and ' if walk else ''}{len(parts)} of {len(LATER)} later parts")
        slots = jobs - 1 if walk else jobs
        beside = in_parallel(parts, slots) if jobs > 1 else None
        if walk:
            h.start()
            flow(h, home, repo)
            adding(h, base, home, repo)
        if beside is not None:
            for part in beside:
                part.result()
        else:
            for part in parts:
                globals()[part](base, others)
    finally:
        for one in [h] + others:
            if one.proc and one.proc.poll() is None:
                one.kill(signal.SIGTERM)
        left = processes_of(base)
        for pid, _ in left:
            try: os.kill(pid, signal.SIGKILL)
            except OSError: pass
        if "--keep" in sys.argv:
            print(f"kept: {base}")
        else:
            shutil.rmtree(base, ignore_errors=True)
    return report(base)


# The parts after the first walk. Each starts a Workroom of its own, so each can also run alone (`--only NAME`).
LATER = ["harder", "renewal", "account_limits", "account_fallback", "quiet_turns", "accounts", "orgs", "workflows", "blank_endings", "workflow_actions", "restart_sweeps", "restart_waits", "cut_work", "cut_use", "intake", "step_options", "review_example",
         "local_models", "budgets", "mcp_tools", "api_keys", "acp_flow", "hermes_flow", "pi_flow", "model_chat", "same_tools", "first_install", "messages", "prompt_files",
         "workflow_edges", "org_edges", "workflow_examples", "team_chat", "agent_switch", "notices", "news", "tidy", "kept", "archive", "health", "backups", "live_stream", "base_remote", "past_task",
         "attachments", "after_finish", "git_view", "goals", "links", "https", "requests", "warm_turns", "session_reading", "check_fix", "check_ci", "quick_check",
         "shares", "task_setup", "instructions", "leads", "lead_choices", "memory", "project_controls", "project_files", "stall", "fresh_rounds", "allow_lapse", "guidance", "packages", "venv_links", "combine", "made_files", "documents", "waiting_asks", "task_command", "starts", "repeats", "turn_line", "slow_calls", "heavy_commands", "big_copy", "who_runs"]
# How long each part took in CI, so the slowest start first and the shares of --shard take about the same time.
DURATIONS = json.loads((HERE / "durations.json").read_text())["flow"]


def seconds(part):
    return DURATIONS.get(part, UNLISTED)


def in_parallel(parts, jobs):
    """Run `parts`, `jobs` at a time, each as its own `flow.py WORKROOM --only PART` beside the first walk, which goes on
    in this process. Each part's lines are printed whole when it ends, and its checks are counted here. Returns one
    future for each part."""
    import concurrent.futures, threading
    lock = threading.Lock()
    order = sorted(parts, key=lambda p: -seconds(p))
    extra = ["--keep"] if "--keep" in sys.argv else []

    def one(part):
        began = time.time()
        r = subprocess.run([sys.executable, __file__, WORKROOM, "--only", part, *extra], capture_output=True, text=True)
        lines = r.stdout.splitlines()
        with lock:
            print(f"---- {part} ({time.time() - began:.0f} s)\n" + r.stdout + r.stderr, end="", flush=True)
            flowlib.checks += sum(1 for line in lines if line.startswith(("ok     ", "FAILED ")))
            failed.extend(f"{part}: {line[7:]}" for line in lines if line.startswith("FAILED "))
            if r.returncode != 0 and not any(line.startswith("FAILED ") for line in lines):
                failed.append(f"{part}: ended with exit code {r.returncode} before any check failed")

    pool = concurrent.futures.ThreadPoolExecutor(jobs)
    futures = [pool.submit(one, p) for p in order]
    pool.shutdown(wait=False)
    return futures


if __name__ == "__main__":
    sys.exit(main())
