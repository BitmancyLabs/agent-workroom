"""Tests for newest_agents.py and install_newest_agents.sh: stand-ins for every program, no network."""
import concurrent.futures, http.server, json, os, pathlib, shlex, subprocess, sys, tempfile, threading, unittest, urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE, TESTS = ROOT / "tests" / "install", ROOT / "crates" / "workroom" / "tests"
PROGRAM = ROOT / "target" / "debug" / "workroom"
sys.path[:0] = [str(HERE), str(TESTS)]
import newest_agents


def script(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


def folder(test):
    """A new folder in target/, not under /tmp, which an agent's sandbox replaces."""
    (ROOT / "target").mkdir(exist_ok=True)
    held = tempfile.TemporaryDirectory(prefix="newest-", dir=ROOT / "target")
    test.addCleanup(held.cleanup)
    return pathlib.Path(held.name)


class NewestAgentsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # `make test-install` runs these before its own build: a clone that has none yet makes it here.
        if not PROGRAM.exists():
            subprocess.run(["cargo", "build", "--locked", "--workspace"], cwd=ROOT, check=True)

    def setUp(self):
        self.me = folder(self)
        argv, sys.argv = sys.argv, ["", str(PROGRAM)]  # flowlib reads the program under test there
        try:
            from flow_hermes_flow import stand_in_hermes
            from flow_pi_flow import stand_in_newer_pi, stand_in_pi
        finally:
            sys.argv = argv
        stand_in_hermes(self.me)
        _, self.path = stand_in_pi(self.me)
        stand_in_newer_pi(self.me)
        self.bin = self.me / ".local" / "bin"
        script(self.bin / "claude", (TESTS / "fake_claude.py").read_text())
        for name in ("copilot", "agy"):
            self.acp(name)
        # The Workroom under test says which variables it was started with.
        self.workroom, self.env_seen = self.me / "workroom", self.me / "env.txt"
        script(self.workroom, f'#!/bin/sh\nenv >> {shlex.quote(str(self.env_seen))}\nls -A "$HOME" | sed "s/^/found there: /" >> {shlex.quote(str(self.env_seen))}\n'
                              f'exec {shlex.quote(str(PROGRAM))} "$@"\n')

    def acp(self, name, change=("", "")):
        """The stand-in ACP agent as `name`, which wants a sign-in to open a conversation."""
        text = (TESTS / "fake_acp.py").read_text().replace('sign_in = args[args.index("--sign-in") + 1] if "--sign-in" in args else None',
                                                           'sign_in = ".no-sign-in"')
        self.assertIn('sign_in = ".no-sign-in"', text)
        self.assertIn(change[0], text)
        script(self.bin / name, text.replace(*change))

    def run_it(self, *words, **more):
        env = {"PATH": f"{self.bin}:{self.path}:/usr/local/bin:/usr/bin:/bin", "HOME": str(self.me), **more}
        r = subprocess.run([sys.executable, str(HERE / "newest_agents.py"), str(self.workroom), *words], env=env,
                           capture_output=True, text=True, timeout=250)
        return r, dict(line.split(": ", 1) for line in r.stdout.splitlines() if line.split(": ")[0] in newest_agents.PROGRAMS), r.stdout[-6000:] + r.stderr[-2000:]

    def test_programs_that_work_and_a_persons_sign_in_is_not_passed_on(self):
        mine = {n: "mine-not-to-be-used" for n in ("ANTHROPIC_API_KEY", "GH_TOKEN", "CLAUDE_CONFIG_DIR", "XDG_CONFIG_HOME",
                                                   "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "WORKROOM_AGENT_LOGIN_FILE")}
        # Pi has a PATH with none of the others, which --only leaves out.
        alone = {"pi": {"PATH": f"{self.path}:/usr/local/bin:/usr/bin:/bin"}}
        with concurrent.futures.ThreadPoolExecutor() as side_by_side:
            for name, (r, ends, said) in zip(newest_agents.PROGRAMS, side_by_side.map(
                    lambda n: self.run_it("--only", n, **mine, **alone.get(n, {})), newest_agents.PROGRAMS)):
                started = "Claude Code stand-in" if name == "claude" else "Stand-in ACP agent 0.1"
                self.assertEqual((r.returncode, ends), (0, {name: f"{started}: works"}), said)
        seen = self.env_seen.read_text()
        homes = {line for line in seen.splitlines() if line.startswith("HOME=")}
        self.assertEqual(len(homes), 5, homes)
        self.assertTrue(all(h.startswith("HOME=/var/tmp/workroom-newest-") for h in homes), homes)
        self.assertNotIn("mine-not-to-be-used", seen)
        self.assertNotIn("WORKROOM_AGENT_LOGIN_FILE", seen)
        # Hermes' home has the link to its install, and no other home has anything.
        self.assertEqual({line for line in seen.splitlines() if line.startswith("found there: ")}, {"found there: .hermes"})

    def test_each_failure_is_named_and_the_others_still_run(self):
        script(self.bin / "claude", "#!/bin/sh\necho 'no such flag' >&2\nexit 3\n")
        self.acp("copilot", ('"code": -32000, "message": "Authentication required"', '"code": -32601, "message": "Method not found"'))
        (self.bin / "agy").unlink()
        next((self.me / ".hermes" / "installs").glob("*/facts.json")).unlink()
        r, ends, said = self.run_it()
        self.assertEqual(r.returncode, 1, said)
        self.assertIn("no such flag", ends["claude"], said)
        self.assertIn("Method not found", ends["copilot"], said)
        self.assertIn("not here: agy", ends["antigravity"], said)
        self.assertIn("newest-hermes", ends["hermes"], said)
        self.assertIn("no Python environment of Hermes was found", r.stdout)
        self.assertEqual(ends["pi"], "Stand-in ACP agent 0.1: works", said)
        self.assertIn("copilot: the last events of its task:", r.stdout)

    def test_a_turn_that_went_wrong_is_not_works(self):
        """A Claude Code that does not ask, one that says something else, one whose file is another, one without a file."""
        text, ran = (TESTS / "fake_claude.py").read_text(), 'r = run_command(["/bin/sh", "-c", got["command"]]'
        broken = (('if what else {})}, ask=True)', 'if what else {})}, ask=False)', "without asking"),
                  ('last = rest; say(rest)', 'say("Bye.")', "Bye."),
                  (ran, 'r = run_command(["/bin/sh", "-c", "echo x > first.txt"]', "not README.md's first line"),
                  (ran, 'r = run_command(["true"]', "not in the task's commit"))

        def one(n):
            old, new, _ = broken[n]
            self.assertEqual(text.count(old), 1, old)
            script(self.me / f"bin{n}" / "claude", text.replace(old, new))
            return self.run_it("--only", "claude", PATH=f"{self.me / f'bin{n}'}:/usr/local/bin:/usr/bin:/bin")
        with concurrent.futures.ThreadPoolExecutor() as side_by_side:
            for (_, _, why), (r, ends, said) in zip(broken, side_by_side.map(one, range(len(broken)))):
                self.assertEqual(r.returncode, 1, said)
                self.assertIn(why, ends["claude"], said)


class ModelTest(unittest.TestCase):
    def test_it_calls_the_shell_it_is_offered_once_and_then_ends(self):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), newest_agents.Model)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()

        def ask(path, tools, messages):
            body = json.dumps({"model": "m", "stream": True, "tools": tools, "messages": messages}).encode()
            with urllib.request.urlopen(f"http://127.0.0.1:{server.server_port}{path}", body, timeout=20) as r:
                self.assertEqual(r.headers["content-type"], "text/event-stream")
                return [json.loads(x[6:]) if x[6:] != "[DONE]" else None for x in r.read().decode().splitlines() if x.startswith("data: ")]

        first = [{"role": "user", "content": "hi"}]
        claude = [{"name": "Read"}, {"name": "Bash"}]
        got = ask("/v1/messages?beta=true", claude, first)
        self.assertEqual([e["type"] for e in got], ["message_start", "content_block_start", "content_block_delta", "content_block_stop", "message_delta", "message_stop"])
        self.assertEqual((got[1]["content_block"]["name"], json.loads(got[2]["delta"]["partial_json"])), ("Bash", {"command": newest_agents.COMMAND}))
        got = ask("/v1/messages", claude, [*first, {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1"}]}])
        self.assertEqual((got[2]["delta"]["text"], got[4]["delta"]["stop_reason"]), (newest_agents.DONE, "end_turn"))
        for name in ("bash", "terminal"):
            shell = [{"type": "function", "function": {"name": name}}]
            got = ask("/v1/chat/completions", shell, first)
            self.assertEqual(got[0]["choices"][0]["delta"]["tool_calls"][0]["function"], {"name": name, "arguments": json.dumps({"command": newest_agents.COMMAND})})
            self.assertEqual((got[1]["choices"][0]["finish_reason"], got[-1]), ("tool_calls", None))
            got = ask("/v1/chat/completions", shell, [*first, {"role": "tool", "content": ""}])
            self.assertEqual(got[0]["choices"][0]["delta"]["content"], newest_agents.DONE)


class InstallTest(unittest.TestCase):
    def test_all_goes_into_the_folder_and_one_that_fails_is_named(self):
        me = folder(self)
        calls, own, to = me / "calls", me / "own", me / "in to"
        own.mkdir()
        note = f'echo "$0 $* HOME=$HOME KEY=${{NPM_TOKEN-}}" >> {shlex.quote(str(calls))}\n'
        script(me / "bin" / "npm", f'#!/bin/sh\n{note}case "$*" in *copilot) exit 1;; esac\n')
        script(me / "bin" / "curl", f'#!/bin/sh\n{note}case "$*" in *hermes*) exit 22;; esac\necho "touch installed-here"\n')
        env = {"PATH": f"{me / 'bin'}:/usr/bin:/bin", "HOME": str(own), "NPM_TOKEN": "mine"}
        run = lambda *words: subprocess.run(["bash", str(HERE / "install_newest_agents.sh"), *words], env=env, capture_output=True, text=True, timeout=60)
        for words in ((), ("",), (str(me),)):
            self.assertEqual(run(*words).returncode, 2, words)
        self.assertFalse(calls.exists())
        r = run(str(to))
        self.assertEqual(r.returncode, 1, r.stderr)
        self.assertIn("not installed: @github/copilot https://hermes-agent.nousresearch.com/install.sh\n", r.stderr)
        made = calls.read_text().splitlines()
        self.assertEqual(len(made), 6, made)
        self.assertTrue(all(line.endswith(f"HOME={to}/home KEY=") for line in made), made)
        self.assertTrue((to / "home" / "installed-here").exists())
        self.assertEqual(list(own.iterdir()), [])
        path = subprocess.run(["sh", "-c", f'{r.stdout}\necho "$PATH"'], env=env, capture_output=True, text=True).stdout
        self.assertEqual(path, f"{to}/bin:{to}/home/.local/bin:{env['PATH']}\n")


if __name__ == "__main__":
    unittest.main()
