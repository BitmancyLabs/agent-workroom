# Use Workroom

A task from start to finish, what to know before you trust an agent with your work, and the two commands that say
whether all is well.

## A task, from start to finish

1. **Add a project:** pick one of the git repositories Workroom finds in your home folder, browse to any folder, clone
   one from its address, or start a new folder. A folder git does not track yet is tracked from when you add it.
   A plain folder stays one: Workroom keeps its history in its own data folder and never talks about git there.
2. **Make a task and start the agent.** It gets a branch and a worktree of its own, and works on a copy in a sandbox.
3. **Answer it.** When the agent wants to use a tool or asks something, a card appears under its output.
   [Your rules](settings.md#your-rules) can let a kind of request through or refuse it without asking you.
4. **Read the diff** in the Changes tab. You can send a follow-up. If you gave the project a check command (in its
   settings, under Check after each turn), such as `make test`, the task also shows whether it passed on that commit: the
   program runs it after each turn on the commit's files alone, in a sandbox with no network (or, when its settings say
   so, only when you ask with Run the check, or once, when you finish the task, with a
   [quick check](quick-check.md) after each turn). Workroom has no review of its own: a second agent that
   reviews the work is a step of a workflow you write
   ([an example](examples/workflows/build-and-review.yaml)).
5. **Merge it or discard it.** The merge is a local `git merge` into the branch that is checked out in your project
   folder. If newer work there changed the same files, Finish says so and offers to have the agent combine the two
   in the task; then you finish. A document or picture the agent does not combine is yours to choose: one version, the
   other, or both side by side. After the merge the task's worktree is removed and its branch deleted, since the
   base branch holds the work (a worktree with anything in it that is not committed stays; build output such as
   `__pycache__` does not count); a message to the task makes them again. A discarded task's branch stays.
   For a project whose remote takes work by pull request, Push branch and Open draft PR hand the branch on there
   instead: each shows its exact command (`git push`, `gh pr create --draft`) before it runs with your own sign-in,
   and the record keeps what ran. The work goes out as one commit in your name, so what the agent wrote and took out
   again on the way stays on your computer. If all finished work of a project on GitHub is to go in that way, set it in
   the project's settings, under How finished work goes in: Finish then opens the pull request, and the task is finished
   once it is merged there: by somebody, or, if you choose so, by GitHub itself once the repository's rules are met.
   More work on a task whose pull request is open goes into that one, also after the repository was renamed or moved on GitHub
   and you gave the project its new address. Give the project another repository (a fork, a copy), and Finish says that it opens a
   new one there; the earlier one stays open where it is.
   Beside that choice you can name files and folders that a person merges even then, such as a price list or contracts:
   work that changes one of them waits for somebody there, and Finish says so before it is sent.
   Finish shows the title and the text the pull request gets, for you to change: a draft by the task's agent, which
   follows the repository's own template if there is one, or the task's title and one sentence. It also says what they do
   there, such as `Closes #12`, or a name that is told.
   If a check of your own on this computer stops the sending, the task comes back to you, and its conversation shows what
   the check said, under Details: which file and line, if the check names them.
   A task's details show its work copy's folder, to open in an editor or a terminal.
   When the project is Workroom's own source and the running program was built in it, the finish says the running
   program is unchanged: build it again your way, then Restart Workroom in Settings.

You can run several tasks at once. If the program is stopped or killed, its agents end with it. At the next start, what
they had written is brought back, and a follow-up resumes the conversation.

The same works from a terminal or a script: `workroom task start "Fix the login page"` in the project's folder, then
`workroom task wait N` and `workroom task finish N`, with `--json` for programs
([task-command.md](task-command.md)).

An agent has the programs in `/usr/bin` and nothing from your home folder. To give it more, such as a Node.js or Rust
installation, name the tool's own folder: `workroom config set agent.tools /path/to/node`, with a colon between two
folders. Agents can read everything in such a folder. Their commands and the project's check have no network, so a
build needs its packages there too: `workroom doctor`, and adding a project, name the toolchains and package caches
this machine has that agents are not shown (rustup's toolchain, cargo's packages, Node.js, npm's cache, Playwright's
browsers), with the exact `workroom config set` line that shows them read-only.

## What to know first

- The agent's only way to the network is `api.anthropic.com:443`. Its commands have no network at all, so a project's
  packages must already be in the repository, or in a package cache shown read-only (`workroom doctor` names the ones
  this machine has). Files a build makes that the project commits (a built page, generated code) are made by the
  agent in its sandbox like any other change, so the build's tools must be shown there too; a check that builds them
  and compares (`git diff --exit-code` does not work there: the check's copy has no git) is where a stale one shows.
- The agent's own sign-in file is inside its sandbox, read-only, because the `claude` program needs it. Settings are
  switched on to keep it from the agent's tools, and **they are not proven**: nothing has tried to get past them.
- Any program that runs as you on this machine can use the page without the password. The password guards the other
  ways in.
- A project's `CLAUDE.md` and `AGENTS.md` are passed to the agent (both when both are there, `CLAUDE.md` first). Its
  `.claude/settings` files are not used.
- Nothing is pushed for you, and the commits are not signed.

## Whether all is well

`workroom record verify` checks the record of every step and names each line that was changed, removed or
added by hand. [record.md](record.md) lists every action an entry can name.

`GET /api/health` says whether Workroom can go on with its work: the database answers, the record checks out, there is
room to write, the clock thread is looking, "Before you start" is accepted, and a backup was made in the last two days. Its `status` is `pass`, `warn` or
`fail`, with each check beside it, in the shape of the IETF health-check draft; a `fail` comes with HTTP 503. Each check
is the same item that `workroom doctor --json` and `GET /api/record/verify` give: its `name`, `status`, `words` and, when
there is something to do, `fix`. Like the
rest of `/api/`, it answers only you on this machine, or a browser signed in with the password, so a monitor runs here
as you: `curl -fsS http://127.0.0.1:7480/api/health`.
