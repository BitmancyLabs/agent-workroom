# Use Workroom

First a task from start to finish, then what to know before you trust an agent with your work. What is there for people
who work with git, pull requests and build tools comes last, under a heading of its own; you need none of it for
letters, lists and plans. When something does not work, see [troubleshooting.md](troubleshooting.md).

## A task, from start to finish

1. **Add a project.** A project is a folder your agents work on. **Add a project** has four ways to one: **New folder**,
   **A folder I have**, **Code projects found here** and **Clone**. Workroom looks at the folder first and says what to
   know about it; then you press **Add project**. A plain folder stays as it is: Workroom keeps its history in its own
   data folder and writes nothing into yours until you keep an agent's work.
2. **Start a task.** Press **New task**, pick the project, and say in your own words what the agent should do.
   **Start the task** sets it to work. **Create, start later** only makes the task; **Start the agent** on its page
   starts it. The agent works on a copy, so your own files stay as they are meanwhile.
3. **Answer it.** When the agent asks to change a file, run a command or use another tool, a card says what it wants to
   do: **Allow**, **Always allow…**, **Deny**, or **Say no, and why**. A question of the agent's comes as a card too.
   All that waits for you, in any task, is under **Needs you**. [Your rules](settings.md#your-rules) can let a kind of
   request through, or refuse it, without asking you.
4. **Read what it did.** The **Changes** tab shows each file it changed. To have something done differently, write to
   the agent in the box under the conversation; it goes on in the same copy. Workroom does not judge the work and has no
   review of its own. If you want a second agent to read it first, make that a step of a
   [workflow](workflows.md#a-review-as-a-step-of-your-own).
5. **Keep it or discard it.** In a plain folder, **Keep the work** puts the files into your folder; files you changed
   meanwhile stay as you left them, and **Undo keeping** takes the work out again. For a folder with git the button says
   **Finish**, and what it does is [below](#finish). **Discard** gives the task up, and nothing in your folder changes.
   You are asked before any of these happens.

If you or another task changed the same file meanwhile, Workroom says so and offers to have the agent combine the two;
then you finish again. A document or picture the agent does not combine is yours to choose: one version, the other, or
both, side by side. A message to a finished task makes its copy again, and the agent goes on.

You can run several tasks at once. If Workroom is stopped or killed, its agents end with it. At the next start, what
they had written is brought back. As a rule the work then goes on by itself; where it does not, the task says so, and a
message from you goes on with the conversation.

## What to know first

**What an agent can reach**

- An agent works in a sandbox, a closed-off part of this computer. It has a copy of the project, the programs in
  `/usr/bin`, and nothing from your home folder but what you or the settings give it, such as a
  [shared folder](shares.md), and its own sign-in (below). A project can be set to work
  [without a sandbox](agents.md#without-a-sandbox); its agents then run as you and can reach all that you can. The task
  says "no sandbox" at its top.
- The agent program itself reaches only the places on its network list. For Claude Code with a Claude sign-in that is
  `api.anthropic.com:443`, unless you change it. [Antigravity CLI and Copilot CLI](agents.md#what-each-needs) have
  lists of their own, and an account on a model server of your own or with an API key has that one place. A task's
  details show its list, under Safety.
- The commands it runs have no network, with two exceptions: places you
  [open to commands](agents.md#who-gets-to-the-network), and the one place of an account on a model server of your own
  or with an API key. Claude Code's commands have none in either case. This is no perfect wall: Workroom looks at
  which program connects, so a command may still get the agent program to make a request for it.
- An agent can ask Workroom to search the web or to read a public web page for it. The words of the search, or the
  address, then leave this computer. Each such request comes to you first, unless your rule for other tools says
  otherwise.
- What an agent reads and writes goes to the company whose model it uses, or to your own model server.

**Your sign-in**

- For a program that uses a sign-in of its own, the sign-in file is inside the sandbox, read-only, because the program
  needs it. For Claude Code, settings are switched on to keep it from the agent's tools, and **they are not proven**:
  nothing has tried to get past them.
- The other programs have no such settings that Workroom can rely on. Where it can, Workroom takes their sign-in file
  out of the sandbox before the agent gets your request. This is not proven with the real programs either. Where it
  can't, as when the file and Workroom's data folder are on different disks, the file stays in the sandbox for the whole
  turn, and **the agent's own tools can read it**. To see which of the two it is, open the line "Workroom set up the
  sandbox" in the task's conversation (it can have later words in their place) and read what begins with `wall:`.
- Also with the file taken out, such a program still holds the sign-in in its memory. On some computers a command could
  look for it there; `workroom doctor` warns where that is so ([more](agents.md#what-is-different-from-claude-code)).
- An account's API key is not in the sandbox. Workroom adds it outside.

**What goes on without you**

- You are asked only about what the agent program asks for. A command that only reads files goes ahead by itself, unless
  you change that rule. A program other than Claude Code may do more without asking, such as reading files; it still
  does that inside the sandbox.
- A project's `CLAUDE.md` and `AGENTS.md` are passed to the agent (both when both are there, `CLAUDE.md` first). The
  project's `.claude/settings` files are not used by Claude Code. Other programs do read settings of their own from the
  project's folder, also ones an agent wrote there.
- Workroom pushes no work online unless you press for it or a setting of yours says so. Two settings of a project do:
  [Finish can open a pull request](#pull-requests), and the project's check can run on GitHub, which pushes the work
  there each time it runs.
- A command you set for after Finish runs as you, outside any sandbox.

**Who can use the page**

- Any program that runs as you on this machine can use the page without the password. The password guards the other
  ways in ([remote.md](remote.md)).

## For people with git, pull requests and build tools

### Branches and copies

In a project with git, each task gets a branch and a worktree of its own, and its agent works on a copy of that in the
sandbox. The work copy's folder is in the task's details, under **Details for developers**, to open in an editor or a
terminal. Workroom's commits are not signed.

### Finish

**Finish: add to main** (the button names your base branch) is a local `git merge` into the branch that is checked out
in your project folder. Workroom does not take it back; git can revert it. Afterwards the task's worktree is removed and
its branch deleted, since the base branch holds the work. A worktree with anything in it that is not committed stays;
build output such as `__pycache__` does not count. A discarded task's branch stays. If you
delete it, work that is not in the base branch is gone; a message to the task says so and starts it again from there.

**Update from main** brings newer work of the base branch into the task before you finish.

When the project is Workroom's own source and the running program was built in it, the finish says that the running
program is unchanged: build it again your way, then press Restart Workroom in Settings.

### The check

Give a project a command such as `make test` in its settings, under **Check after each turn**, and each task shows
whether it passed. Workroom runs it on the commit's files alone, in a sandbox with no network.

- **When it runs** is a setting: after each turn, only when you press **Run the check**, or once at Finish, with a
  [quick check](quick-check.md) after each turn. At Finish, the work goes in only once the check has passed.
- **When the check fails**, the agent can get what failed and try again, as often as you set there.
- **Run it in the project's CI on GitHub** runs it there instead. Each commit to check is then pushed to a branch of the
  repository, and the agent's code runs outside Workroom's sandbox.

The check's copy has no git, so `git diff --exit-code` does not work in it.

### Pull requests

For a project whose remote takes work by pull request, there are two ways:

- **One task at a time:** **Push branch…** and **Open draft PR…** stand under the Finish button in the Changes tab. Each
  shows its exact command (`git push`, `gh pr create --draft`) before it runs with your own sign-in, and the record
  keeps what ran.
- **All finished work of a project on GitHub:** set it in the project's settings, under **How finished work goes in**.
  The button then says **Finish: send online** and opens the pull request. The task is finished once that is merged
  there: by somebody, or, if you choose so, by GitHub itself once the repository's rules are met. Beside that choice
  you can name files and folders that a person merges even then, such as a price list or contracts. Work that changes
  one of them waits for somebody there, and Finish says so before it is sent.

Either way the work goes out as one commit in your name, so what the agent wrote and took out again on the way stays on
your computer. Before **Finish: send online** sends anything, it shows the title and the text of the pull request, for
you to change: a draft by the task's agent, which is asked to follow the repository's own template if there is one, or
else the task's title and one sentence. It also says what those words do there, such as `Closes #12`, or a name that is
told.

If a check of your own on this computer (git's `pre-push` hook) stops **Finish: send online**, the task comes back to
you, and its conversation shows what the check said, under Details: which file and line, if the check names them.

More work on a task whose pull request is open goes into that one, also after the repository was renamed or moved on
GitHub and you gave the project its new address. Give the project another repository (a fork, a copy), and Finish says
that it opens a new one there; the earlier one stays open where it is.

### Tools and packages

To give agents more than the programs in `/usr/bin`, such as a Node.js or Rust installation, name the tool's own folder:
`workroom config set agent.tools /path/to/node`, with a colon between two folders. Agents can read everything in such a
folder.

With no network for commands and the check, a build needs its packages on this machine: in the repository, or in a
package cache shown read-only. `workroom doctor`, and adding a project, name the toolchains and package caches this
machine has that agents are not shown (rustup's toolchain, cargo's packages, Node.js, npm's cache, Playwright's
browsers), with the exact `workroom config set` line that shows them.

Files a build makes that the project commits (a built page, generated code) are made by the agent in its sandbox like
any other change, so the build's tools must be shown there too. A check that builds them again and compares shows when
one is stale.

### From a terminal

The same works from a terminal or a script: `workroom task start "Fix the login page"` in the project's folder, then
`workroom task wait N` and `workroom task finish N`, with `--json` for programs ([task-command.md](task-command.md)).

### Whether all is well

`workroom record verify` checks the record of every step and names each line that was changed, removed or
added by hand. [record.md](record.md) lists every action an entry can name.

`GET /api/health` says whether Workroom can go on with its work. It looks at whether the database answers, the record
checks out, there is room to write, the clock thread is looking, nothing that new work needs is stuck, what happened is
saved, "Before you start" is accepted, and a backup was made in the last two days (unless backups are off). It also says
how many tasks' work is still being brought back after a stop.

Its `status` is `pass`, `warn` or `fail`, with each check beside it, in the shape of the IETF health-check draft; a
`fail` comes with HTTP 503. Each check has its `name`, `status`, `words` and, when there is something to do, `fix`, as
in `workroom doctor --json` and `GET /api/record/verify`. Like the rest of `/api/`, it answers only you on this machine,
or a browser signed in with the password, so a monitor runs here as you:
`curl -fsS http://127.0.0.1:7480/api/health`.
