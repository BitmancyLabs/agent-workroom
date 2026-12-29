"""The flow check's `restart_shown` part, in a Workroom of its own: `flow.py WORKROOM --only restart_shown` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, re, signal
from flowlib import check, git, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/shown_change.rs crates/workroom/src/engine/recover.rs crates/workroom/src/engine/actions/since_last.rs
# seconds: 30
def restart_shown(base, others):
    """A restart cuts the turn of a step that shows its agent the item's change: the message that starts it again names the
    command that prints the change in place of the change, where the agent may run it, and a file that holds it where not."""
    try:
        cfg = base / "rs-settings" / "config.toml"
        for name, text in {"agents/builder": "---\nname: Builder\nkind: claude\nmode: accept-edits\n---\nbuild-rule\n",
                           "prompts/build": "helper seq -f 'made line %g' 1500 >> big.txt\nsay built\noutcome done\n",
                           "prompts/look": "say looking\nwaitfor go\nsay looked\n"}.items():
            at = cfg.parent / f"{name}.md"
            at.parent.mkdir(parents=True, exist_ok=True); at.write_text(text)
        h = Workroom(base / "h-rs", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_RULES_COMMANDS": "allow"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-rs"))})["id"]
        step = lambda id, on, to, **more: step_yaml(id, id, "active", agent="builder", prompt=f"prompts/{id}.md", max_visits=9, on={"enter": ["start_agent"], **on}, outcomes={"done": to}, **more)

        def looks(t, n):
            """What the item's agent was told in each turn, once it has begun its look number `n`."""
            v = h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running" and says(v).count("looking") == n, secs=60)
            return [x["prompt"] for x in v["turns"]]

        def cut():
            """Workroom is told to stop, which does not count against the turns it cuts, and started again."""
            h.kill(signal.SIGTERM); h.start()
        item = {}
        for word in ("read", "try", "write"):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(f"s-{word}", "todo", step_yaml("todo", "To do", "backlog"),
                step("build", {"turn_end": ["use_outcome"]}, "look"), step("look", {}, "end", access=word, show="[diff, since_last]"), step_yaml("end", "End", "done"))})
            item[word] = h.new_task(project, "Make the lines.", title=word, workflow=f"s-{word}")
            h.move(item[word], "build")
        [looks(t, 1) for t in item.values()]; cut()
        for word, t in item.items():
            first, again = looks(t, 2)[-2:]
            block = re.search(r"The change on the item's branch.*?\((\w+\.\.\w+)\).*?\n```(?=\n|$)", first, re.S)
            before, after = first.split(block[0])
            command = "".join(re.findall(r"`(git diff [^`]+)`", again))
            files = re.findall(r"`(\.workroom/[^`]+)`", again)
            short = before in again and again.endswith(after) and "+made line" not in again and len(again) < len(first) - len(block[0]) + 1200
            check(short and command and not files,
                  f"access {word}: the change is not sent again, all else is, with the command that prints it", again[:900])
            h.go(t); h.wait(t, rested, secs=60)
            h.prompt(t, f"bash {command}")
            v = h.wait(t, lambda v: v["turns"][-1]["prompt"].startswith("bash") and rested(v), secs=60)
            got = str([e["data"] for e in v["events"] if e["kind"] == "tool_result"][-1])
            check("+made line 7" in got, f"access {word}: the agent that runs the command gets the change", got[:600])

        # The item comes back to the step: its change, and what changed since, are both shown.
        h.move(item["try"], "build")
        first = looks(item["try"], 3)[-1]; cut()
        again = looks(item["try"], 4)[-1]
        check(first.count("```diff") == 2 and "```diff" not in again and "This step has had a turn on this item before" in again and len(set(re.findall("`git diff [^`]+`", again))) == 2,
              "of a change shown whole and since the last turn neither is sent again, and each has its command", again[:1800])
        h.move(item["read"], "build")
        rfirst = looks(item["read"], 3)[-1]
        rblock = re.search(r"The change on the item's branch.*?\((\w+\.\.\w+)\).*?\n```(?=\n|$)", rfirst, re.S)
        h.env.pop("WORKROOM_RULES_COMMANDS"); cut()
        again = looks(item["try"], 5)[-1]
        check("```diff" not in again and "`git diff" not in again and len(set(re.findall(r"`\.workroom/[^`]+`", again))) == 2,
              "cut again where a command asks a person first, it is told a file for each change instead", again[:1800])
        ragain = looks(item["read"], 4)[-1]
        rfiles = re.findall(r"`(\.workroom/[^`]+)`", ragain)
        check("```diff" not in ragain and "`git diff" not in ragain and len(set(rfiles)) == 2,
              "access read, cut where a command asks a person first, is told a file for each change instead", ragain[:1800])
        h.go(item["read"]); h.wait(item["read"], rested, secs=60)
        h.prompt(item["read"], f"read {rfiles[0]}")
        v = h.wait(item["read"], lambda v: v["turns"][-1]["prompt"].startswith("read") and rested(v), secs=60)
        got = [e["data"] for e in v["events"] if e["kind"] == "tool_result"][-1]
        wt = pathlib.Path(v["task"]["worktree"])
        held = wt / rfiles[0]
        # The stand-in reads a file's first 2000 characters.
        check(held.read_text() == rblock[0] and json.dumps(rblock[0][:1500])[1:-1] in json.dumps(got) and ".workroom" not in git(wt, "status", "--porcelain", "-uall"),
              "the step's agent reads the change as it was shown in that file, which git does not name", str(got)[:600])
        there = held.is_file()
        status, _ = h.goes_in(item["read"])
        check(there and status == 200 and not wt.exists(), "a finished task's folder that holds only that file is cleared", f"{there} {status} {wt.exists()}")
    except Exception as e:
        check(False, "the restart_shown part ran to its end", repr(e)[:900])
