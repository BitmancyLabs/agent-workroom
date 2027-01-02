# First run

What happens the first time you run Workroom, and the commands that go with it. Every step can be run again later on
its own.

```
install ──► workroom start ──► page: checks, accounts, rules, before you start ──► first project ──► first task
   │                              (before you start: only if it was not accepted in the terminal)
   └──► the same in a terminal: workroom setup (checks, settings, before you start) ──► workroom start
```

The terminal does what needs the terminal: the checks, and the fixes that need `sudo`. `workroom setup` runs the
checks, then the settings, then the consent step, because a setting can change what the consent text says. The page
shows the consent screen if it was not given in the terminal, then the first project.

Installing is `scripts/install.sh` (or `make install` in a clone): the two programs side by side in `~/.local/bin`,
from a release checked against its `SHA256SUMS`, or built from the source while there is none
([README](../README.md#quick-start)).

Workroom never runs `sudo` itself and never changes a system setting. It prints the exact command and why, and checks
again afterwards. It never offers to sign anyone in to Claude and never reads the sign-in. It can start the unmodified
`claude` in the same terminal so you sign in there.

## 1. Checks (`workroom doctor`)

Each line is a result and, when it fails, the fix. A blocking failure of the machine stops `workroom start` with a pointer
to this command. A warning does not.

```
workroom doctor

  ok    linux          Linux, kernel 6.8.0-49-generic
  ok    git            git version 2.43.0
  ok    bubblewrap     bubblewrap 0.9.0
  FAIL  sandbox        a sandboxed program could not start: <what bubblewrap said>
          Ubuntu's AppArmor restriction on user namespaces is on, and bubblewrap needs one.
          The narrow fix lets only /usr/bin/bwrap make them, and lasts across reboots:
            sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'
            abi <abi/4.0>,
            include <tunables/global>

            profile bwrap /usr/bin/bwrap flags=(unconfined) {
              userns,
              include if exists <local/bwrap>
            }
            EOF
            sudo systemctl reload apparmor
          The broad fix lets every program make them, until the next reboot:
            sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
          More: https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces
  ok    socat          socat 1.8.0.0
  ok    systemd        systemd user manager: running
  ok    data folder    ~/.local/share/workroom (will be made), 40.0 GB free
  ok    agent program  /usr/local/bin/claude (2.x.y (Claude Code))
  warn  sign-in        no sign-in file for the agent program was found
          Either sign in: run `claude` once in a terminal. Workroom never asks for your sign-in and never reads it.
          Or add an account that needs no sign-in, a model server of your own or an API key, and run new work as it: on the page, setup's step Your accounts, or Accounts.
          If the agent signs in another way, this is not a problem. To say that no sign-in is meant: workroom config set agent.login_file none
  ok    certificate authorities a key's place is checked against this machine's 140 certificate authorities
  ok    port           127.0.0.1:7480 is free

1 problem blocks Workroom. Fix it and run `workroom doctor` again.
```

What is checked, in this order, and why each is blocking or not:

| Check | How | Blocking |
|---|---|---|
| Linux | `uname` | Yes. The sandbox is built on Linux namespaces |
| `git` present and new enough for worktrees | `git --version` | Yes |
| `bwrap` present, its version, and its features | `workroom-fence describe` | Yes if missing. A version before 0.8.0 is a warning: one of the two locks on new namespaces is not there ([architecture.md](architecture.md#the-system-calls-a-sandbox-may-make)) |
| A sandbox actually starts | Start a fenced `true` with no network and read its exit status, for at most 30 seconds | Yes, also when it takes longer. This is the real test; the AppArmor check below only explains a failure |
| Ubuntu's user-namespace restriction | Read `/proc/sys/kernel/apparmor_restrict_unprivileged_userns` and check for a profile for the `bwrap` on PATH | Explains the failure above; prints the narrow fix first, with the [Ubuntu explanation](https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces) linked |
| Claude Code's commands (`commands`), when Claude Code is an agent on offer | Start a small sandbox inside a sandbox made as Claude Code's is, since it puts each command in one ([architecture.md](architecture.md#claude-codes-sandbox-inside-workrooms)) | Only where Claude Code is the only agent on offer. Where another agent on offer can work (its program is found, or it is a model server or API key that needs none) it is a warning, setup goes on, and the last line says that Claude Code can't run commands here in place of "Nothing blocks Workroom". Either way the fix is for what stopped the trial: too few namespaces allowed, Ubuntu's own profile for bubblewrap (`bwrap-userns-restrict`), Ubuntu's restriction, or a container. That the restriction is on is not enough: it stays on after the fix above. A trial that takes longer than 10 seconds is ended, and is a warning always, which says that it could not be found out. `workroom start` and the service say it and start all the same |
| `socat` | `socat -V` | Yes. The agent's one socket to the proxy needs it |
| systemd user session | The user's systemd manager answers | A warning without one: agents then run without a scope, so no memory or process limit holds them. A failure when `XDG_RUNTIME_DIR` is set and the manager does not answer, because scopes would be tried and fail |
| The agent program | `WORKROOM_AGENT_PROGRAM` or `claude` on PATH, and `--version` | Yes |
| A sign-in exists | That the sign-in file exists, without opening it | Warning only. The person may use another way the program supports, or an account that needs none, which the fix names beside signing in. No warning when the settings say that none is meant (`workroom config set agent.login_file none`), or when new work runs as an account on a model server of your own or with an API key (`agent.default`) |
| Data folder | Can be made and written; free space | Yes if it cannot be written |
| Port | Free on 127.0.0.1 | Yes for `start`, with the flag to pick another. Taken by Workroom's own service is no problem |
| Install (`doctor` only) | Whether `workroom` on PATH is this program, and the folder to add when PATH has none | Warning only |
| Service (`doctor` only, when there is one) | Whether the Workroom service runs, starts at login, and lingers | Warning only; the linger fix is printed |

`workroom doctor --json` prints the same as data, for the page and for scripts: `ok` (nothing fails), `status` (the
worst of `pass`, `warn` and `fail`; the terminal writes `pass` as `ok`) and `checks`, each `{"name", "status", "words",
"fix"}`, with `fix` (the lines shown under it) only when there is something to do. `GET /api/health`, the page's checks
of a folder before it is a project, and `GET /api/record/verify` (its `check`) give checks in the same shape. The exit
code is 0 when nothing blocks.

## 2. Before you start

Shown in the terminal by `workroom setup`, or as the first screen of the page if it was not given there. Nothing that
starts an agent works until it is accepted. It reads as a summary a person can take in at a glance, built from the
settings this program runs with; the paths and per-project settings it rests on are folded under "Read the details" on
the page (and printed at the end in the terminal). With the default settings (version 12 of the text, shortened):

> **Before you start**
>
> Workroom runs AI agents for you. Each works shut in a sandbox, a closed-off space on this computer, on a copy of your project. Here is what that means on this machine.
> Workroom asks you again only if agents could do more than you accepted, or if this text changes.
>
> | Agents can | Agents can't |
> | --- | --- |
> | Work on a copy of a project you add, never on the original | See your home folder, your keys or your other projects |
> | Use your Claude sign-in: their work counts against your Claude plan or API account | Reach the network from a command they run |
> | Connect to api.anthropic.com, and nowhere else | Change your project's own files: that happens only when you finish a task or keep its work |
> | Ask Workroom to search the web, where they have no working web search of their own: the words of each search leave this computer and go to Exa (mcp.exa.ai). Each search comes to your rules for other tools first | Push your work anywhere |
> | Ask Workroom to read any public web page: Workroom fetches it and gives them its text. This computer and your own network cannot be read that way. Each page comes to your rules for other tools first | Change your rules, or answer a question for you |
>
> **Your rules.** Change files: asks you first. Run commands: asks you first. Use other tools: asks you first. Finish
> a task: only when you press Finish. You can change these in Settings at any time; agents can't.
>
> **Good to know.** The sandbox is a strong fence inside this computer, not a separate virtual computer: it shares this machine's kernel, the core of its system. Agents can read
> your Claude sign-in file, which the agent program needs; their tools are kept away from it, but nobody has yet
> tested that by trying to get past it. What an agent reads and writes goes to its model's provider. What an
> agent has Workroom look up on the web leaves this computer too, and an agent chooses those words and addresses: read
> them before you allow one. A command an agent runs may still be able to use the agent program itself to reach the
> places that program reaches: Workroom looks at which program connects, not at who had it connect. Of its own accord Workroom sends nothing: no account, no telemetry. Any program running as you on this machine can use the page; other devices need the page password.
>
> ▸ Read the details (the agent program's path, the sign-in file, the network list with ports, the data folder, tool
> and other folders, and each project with settings of its own)
>
> [ I understand, continue ] [ Not now ]

The text above is the one a machine with a Claude sign-in and one place on the network list gets. It follows the
accounts that are there: with no sign-in shown, the line about your Claude plan is not there and the right
column says that no sign-in is shown; and each other account a task can run is said as what it is, a sign-in of
its own, a [model server of your own](agents.md#local-models) (no sign-in, no key, nothing billed to a plan), or
an API key (billed to that key's account).

What a command reaches: nothing, unless you opened a place to commands or the agent runs on a model server of your own.
The places on the network list are for the agent program itself, which has your sign-in; a command it runs, or a tool
that is a program, is refused there ([agents.md](agents.md#who-gets-to-the-network)). So agents can't "Reach the
network from a command they run", whichever program they are. Two things add to it:

- **Places you opened to commands** (`agent.commands_egress`, empty by default). Agents then can "Reach pypi.org from a
  command or a tool program they run", and can't "Reach any other place from a command they run". Claude Code's own
  commands stay without network, so for it only tool programs are said. Filling the setting in, or adding a place, asks
  you again.
- **A model server of your own.** Its one place is open to all that runs in the sandbox: agents can "Reach the same
  places from a command they run", with the program named. Claude Code's commands stay without network there too.

Where agents differ, each sentence says for which program it holds ("when Claude Code runs the task"). A program you
added yourself is called "the agent program", or by its account. With no agent program on the computer, the details say
"none on this computer".

This text got these words without a new version number, and nobody was asked again for them: agents can do less than what
was accepted before, never more. An acceptance from before counts the new setting as empty, so filling it in asks again.

When new work runs as one of those accounts (`agent.default`), it is said
first, as what a task, quick chat or item that names no other runs as, with the one place it reaches; the program's own
sign-in and network list are then said as what a task gets when it is chosen for it. That changes the words, not what an
agent can reach, so picking another account that is already offered does not ask again: what was accepted still holds,
and the page says so. The picture above the text draws the same: its door goes to the places new work reaches (a model
server of your own: that server alone), and each other account a task can run is named under it with its own places.
The picture is drawn from what the details already say, so it is not part of the hash of the text.

How it is kept:

- Accepting writes one entry to the record: what was shown (its version and a hash of the text), when, and how
  (terminal or page). The record already shows if an entry is changed later.
- When the text changes in a way that matters (a new place on the network list, a new kind of access, a limit that
  goes away), its version goes up and the screen is shown again with the changes marked.
- The facts in the text are read from the running settings, not written once: the agent program's path, the network
  list and the data folder are the real ones. If a change lets agents do more than was accepted, the screen is shown
  again; one that only takes away needs no new acceptance.
- `workroom consent show` prints the text and when it was accepted. `workroom consent withdraw` puts the screen back
  and stops new tasks until it is accepted again. Neither deletes anything.
- A script can pass `workroom setup --accept VERSION` or `workroom consent accept VERSION`, which work only with the
  current version number, so nobody accepts text they have not seen. There is no "yes to everything" flag for this
  step.
- Every start of an agent asks first: a task's start, a follow-up, an update and a retry.

## 3. Settings

`workroom setup` shows what it found and asks only what it cannot guess:

```
2. Settings (~/.config/workroom/config.toml)

  data folder     ~/.local/share/workroom
  page            127.0.0.1:7480
  agent program   `claude` found on PATH
  new work as     the agent program above
  accounts        none besides the programs' own logins: add a login, API key or model server on the page (Accounts)
  network         api.anthropic.com:443
  tool folders    none: agents get the programs in /usr/bin only

Does your project need tools from outside /usr/bin, such as Node.js or Rust? Give their folders
(DIR:DIR), or press Enter for none:

No sign-in for the agent program was found. Start /usr/local/bin/claude now, here, to sign in? [y/N]
```

- The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else `~/.config/workroom/config.toml`. Its keys match the
  environment variables, under plain names: [the table in settings.md](settings.md) has every one, with its
  variable and default.
- Order of precedence: a flag, then an environment variable, then the file, then the default. The environment variables keep
  working.
- `workroom config path | list | get KEY | set KEY VALUE | unset KEY`. `set` checks the value the same way `start`
  would, so a typo is caught at once and not on the next task. A file with a key the program does not know, or a value
  that is not a plain string (or a number, for the port), is refused as a whole.
- A setting that widens what an agent can reach (a tool folder, a read-only bind, a network place, a rule that asks
  less) is marked as such when it is set, and changes a fact on the consent screen, which then asks again before the
  next agent starts, with no restart. A change that only takes away (a place off the list, a rule that asks more) is
  covered by what was accepted, and asks nothing.
- `setup` asks two things only: tool folders, when none are set, and whether to start the agent program to sign in,
  when no sign-in is found. The other values are shown, and `workroom config set` changes them.
- The page password is kept hashed in its own file beside the settings, whose it is in another and the
  hash of its backup code in a third, never in this file.
- What agents run as: `new work as` is what a task, a quick chat or an item that names no agent runs as
  (`agent.default`), and `accounts` lists the other logins, API keys and model servers of the file. When new work runs
  as one of those accounts, a `new work` line under `network` says the places it reaches (a model server's own address
  only), since the `network` list is what the default login reaches. The page's setup
  has a step for this, "Your accounts", after the checks: it lists every account Accounts lists (the programs' own
  logins found on this machine, and the file's accounts) with whether each can run a turn now, in Accounts' words,
  and "Use for new work" on each. It adds one with Accounts' own form. Picking an account that is not offered for new
  tasks offers it first, since only an offered one can be the default, and so asks "Before you start" again. "Check
  again" asks each program for its sign-in and each server for its models, and calls no model. For a model server
  on this machine the form finds it: "Look for one on this computer" lists what answers at the usual addresses of
  Ollama, LM Studio, llama.cpp, vLLM and SGLang, and at the ports from 8001 to 8099, and a pick fills the form in. "Try it" is the one thing there that calls a
  model: one short question, only when pressed, that says whether the model can do tasks. When no server answers, the
  form links to Ollama and LM Studio; Workroom installs none itself ([Local models](agents.md#local-models)).

## 4. The first project (page)

Adding a project checks that it is a git repository with a commit, and says what would go wrong before it does:

| Check | What the page says |
|---|---|
| No `.gitignore`, or one that misses common build output | "A task commits every file the agent leaves. Build output such as `__pycache__`, `node_modules` or `target` would be committed. Add a `.gitignore`?" The page shows a starting file for the languages it sees and commits it on its own branch only when asked |
| Build output that is committed already (`__pycache__/*.pyc` in the first commit, say) | "`__pycache__/` is committed already (12 files). A task commits its changes to them like any other file's, so they come with its Finish, and a Finish is refused while your own runs have changed the same files here", with `git rm -r --cached __pycache__` and the `.gitignore` line to add, for you to run. A task leaves build output out of its commits only while nothing in its folder is committed |
| Uncommitted changes | "Tasks start from your last commit. Your uncommitted changes are not in the copy" |
| Size | "Each task copies the project's files, about 1.2 GB here, once per task" |
| A `CLAUDE.md`, an `AGENTS.md` | For each: "committed: it is in the copy, and the agent is given it" when committed; a warning when it is there but not committed; nothing when absent |
| A plain folder (not a git repository) | In words without git: Workroom keeps its history itself, in its own data folder, and writes nothing into the folder; each task works on a copy, and only work you keep comes back. How many files each task's copy holds, as the first save then takes them in. What a tool made (a folder called `target`, `node_modules` or `__pycache__`, only when what is in it shows that: `worktree::made_by_a_tool`), what a `.gitignore` in the folder leaves out and a git repository inside it are left out and named here, and later on the project's page. What the system and office programs leave beside the files (`.DS_Store`, `._` files, `Thumbs.db`, `desktop.ini`, `~$` and `.~lock.` lock files of open documents, iCloud's `.icloud` stand-ins, Dropbox's own files) is left out too, all through the kept repository's own exclude file, which each save brings up to what is in the folder. Added over the API with `keep_history`; `start_tracking` still makes it a git repository of your own instead |
| More than an agent can work with (a tenth of the disk with Workroom's data, at least 4 GB, or what `machine.copy_size` says; and 2,000,000 files and folders), in a plain folder or in a git project's last commit | Said first, before all else: that an agent can't work with all of it, its biggest parts, to pick a smaller folder, and, for its size, where to allow more. A note: it can still be added. In a plain folder counting stops as soon as the limit is passed, or after a few seconds, and follows no link |
| Files of 50 MB or more (a plain folder) | Names them with their sizes: each task's copy holds them, and the folder's history keeps every version. Nothing is left out by size: move them out first |
| A git repository in Dropbox, iCloud Drive, OneDrive, Google Drive or under `Library/CloudStorage` (by its path) | A warning: its `.git` folder is synced too, and a sync while git writes can damage it. Adding it still works. A plain folder there gets no warning: its history is outside it |

It does not say which programs or packages the project's work needs, or whether an agent can reach them: what an
agent is shown and may reach is yours to set (`agent.tools`, `agent.egress`, and `agent.commands_egress` for what its
commands may reach).

## Commands

| Command | What it does |
|---|---|
| `workroom doctor [--json]` | The checks, and the fix for each failure. Changes nothing |
| `workroom setup` | Checks, then settings, then consent. Safe to run again: it keeps what is set |
| `workroom setup --accept VERSION` | Accept the consent text of that version without a prompt |
| `workroom consent show / accept VERSION / withdraw` | Read, accept, or take back the acceptance |
| `workroom config path / list / get / set / unset` | Read and change the settings file |
| `workroom start` | Start the page; refuses when `doctor` finds a blocking failure, and names it |
| `workroom password set / clear / status` | A password for the page |
| `workroom start --host ADDRESS` | Listen on an address other than 127.0.0.1. Without a password it prints a one-time setup link where the first browser chooses one |
| `workroom service install / status / logs / restart / stop / start / uninstall` | Run it as a systemd user service ([install.md](install.md#run-it-as-a-service)) |

To reach the page from another machine, use an SSH tunnel, or `--host` with the password. The page is then served
over HTTPS, signed by a local authority each device trusts once at `/https`, or with a certificate of your own
([remote.md](remote.md)). A reverse proxy or a VPN in front works too.

## Getting started on the Overview

Until a project has a task that has run, the Overview starts with "Get started in about 5 minutes": three steps,
each with about how long it takes and the button that does it. Add an agent (Accounts), add a project, run a first
task. Each is ticked from what is there: an agent once one is offered and ready (or a task has run), a project once
there is one. Hide puts the card away on this browser.
