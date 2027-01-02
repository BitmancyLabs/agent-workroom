# Settings

`workroom config set KEY VALUE` writes `~/.config/workroom/config.toml`; `workroom config list` shows every setting and
where it comes from. An environment variable of the same meaning wins over the file, and a flag wins over both.

<!-- settings: made from SETTINGS in crates/settings/src/table.rs; WORKROOM_WRITE_SETTINGS=1 cargo test -p settings docs_say writes it -->

| Setting | Variable | What it is | A project may set it |
|---|---|---|---|
| `home` | `WORKROOM_HOME` | The data folder (default $XDG_DATA_HOME/workroom, else ~/.local/share/workroom) | |
| `host` | `WORKROOM_HOST` | The address the page listens on (default 127.0.0.1); any other asks browsers for a page password | |
| `port` | `WORKROOM_PORT` | The port of the page (default 7480) | |
| `https.serve` | `WORKROOM_HTTPS` | Serve the page over HTTPS on its own port: auto (when it listens beyond this machine), on or off (default auto) | |
| `https.cert` | `WORKROOM_HTTPS_CERT` | A certificate of your own for HTTPS, a PEM file with its chain (with https.key); empty: one signed by Workroom's local authority | |
| `https.key` | `WORKROOM_HTTPS_KEY` | The private key of https.cert, a PEM file | |
| `https.names` | `WORKROOM_HTTPS_NAMES` | More names the local authority's certificate for this machine covers, split at commas, such as a name your router gives it (default: localhost, the host name and .local, its addresses) | |
| `restart.wait_minutes` | `WORKROOM_RESTART_WAIT_MINUTES` | How many minutes a restart of Workroom, such as for an update, waits at most for running checks and other commands that take long to end; it does not wait for turns: one that runs is cut and goes on by itself after the restart, and no new turn or long command starts meanwhile. A command that an earlier restart cut is waited for past this time, until it ends by itself, an hour from its start at the most (default 10; 0: do not wait) | |
| `tasks.maker_quiet_hours` | `WORKROOM_MAKER_QUIET_HOURS` | How many hours a task that a script, a coordinator or another task drives waits for them to look at it before it is said to wait for you (default 4; 0: it stays with them) | |
| `agent.kind` | `WORKROOM_AGENT_KIND` | The agent program of the default login, which new work runs as unless agent.default names another: claude, antigravity, copilot or acp (default: the first of claude, copilot and antigravity found on PATH, one signed in first) | yes |
| `agent.kinds` | `WORKROOM_AGENT_KINDS` | More agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, or the id of an account ([accounts.ID]), split at commas (default none) | |
| `agent.default` | `WORKROOM_AGENT_DEFAULT` | What new work runs as when nobody chooses (a task, a quick chat, an item a webhook, a schedule or another item makes): agent.kind's program, or one agent.kinds names, by its word or account id (default: agent.kind's) | |
| `agent.program` | `WORKROOM_AGENT_PROGRAM` | The agent program (default: the kind's program found on PATH: claude, agy or copilot) | yes |
| `agent.args` | `WORKROOM_AGENT_ARGS` | For an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`) | yes |
| `agent.login_file` | `WORKROOM_AGENT_LOGIN_FILE` | Its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there) | |
| `agent.egress` | `WORKROOM_AGENT_EGRESS` | The places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none) | yes |
| `agent.commands_egress` | `WORKROOM_AGENT_COMMANDS_EGRESS` | The places the commands an agent runs, and tools that are programs, may reach too, host:port,... (default none: only the agent program itself connects anywhere). Whatever they can read can be sent there, to any account of that place. Claude Code's own commands still connect nowhere; an account on a model server of your own is not changed | yes |
| `agent.tools` | `WORKROOM_AGENT_TOOLS` | Folders with tools every agent may use, DIR:DIR..., shown read-only | yes |
| `agent.extra_ro` | `WORKROOM_AGENT_EXTRA_RO` | More read-only binds, SRC=DST,... | yes |
| `agent.fallback` | `WORKROOM_AGENT_FALLBACK` | Accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas. With none, or one alone, an item waits for the reset. While a model server of your own is off, an item on it goes on only with an account of the list on another server of your own (default none) | |
| `agent.turns_at_once` | `WORKROOM_AGENT_TURNS_AT_ONCE` | How many turns may run at once on an account or model server, each as ID=N, split at commas (qwen=1,claude=3); more wait in line, as a rule work under way before new work. Accounts on one model server of your own share its smallest number; turns that only read count, quick chats never wait for it (default none: no limit) | |
| `agent.keep_for_me` | `WORKROOM_AGENT_KEEP_FOR_ME` | The last percent of each limit of an account's plan that you keep for yourself, each as ID=N, split at commas (claude=20): past it, turns you did not ask for wait in line until the limit resets. An account whose program does not say how much is used holds nothing back (default none) | |
| `agent.kept_goes_on` | `WORKROOM_AGENT_KEPT_GOES_ON` | Whether a turn you did not ask for goes on with the next account of agent.fallback when agent.keep_for_me would hold it, in a new conversation in the same work: on or off. An account you listed may be paid for what it uses, and then such work costs money. With none listed, or none that can take it, the turn waits (default off) | |
| `machine.turns` | `WORKROOM_MACHINE_TURNS` | How many turns may run at once on this machine; more wait in line, as a rule work under way before new work. Turns that only read, quick chats and coordinators do not count (default 0: no limit) | |
| `machine.free_memory` | `WORKROOM_MACHINE_FREE_MEMORY` | How many GB of this machine's memory must be free for a turn to start while another runs; while less is free, turns wait in line, and they start one after another. One alone always starts. Turns that only read, quick chats and coordinators do not wait for it (default 0: no limit) | |
| `machine.commands` | `WORKROOM_MACHINE_COMMANDS` | How many big commands may go at once on this machine: a project's check, its setup and the command that writes files again, a check an agent runs with run_check, and a workflow's command; more wait in line, oldest first. A setup that took little the last times is not counted: as many of those go beside them (default 0: no limit) | |
| `machine.command_memory` | `WORKROOM_MACHINE_COMMAND_MEMORY` | How many GB of this machine's memory must be free for a heavy command to start while another goes; one alone always starts (default: a quarter of the machine's memory, at most 8; 0: no limit) | |
| `machine.command_minutes` | `WORKROOM_MACHINE_COMMAND_MINUTES` | How many minutes a project's check, its setup, the command that writes files again and a check an agent runs with run_check may take before Workroom ends them; for a check in the project's CI, how long its jobs may run: waiting for a free machine, or for other runs to go first, does not count, and is given up after six hours (default 60; 0: as long as it takes) | |
| `machine.sandbox_memory` | `WORKROOM_MACHINE_SANDBOX_MEMORY` | How many GB of this machine's memory one sandbox may hold: an agent with its commands, a check, a setup or a workflow's command; what takes more is ended by the system (default: half of the machine's memory, at least 4, and 8 where the project's check may start sandboxes or browsers; 0: no limit) | |
| `machine.pause_below` | `WORKROOM_MACHINE_PAUSE_BELOW` | Below how many GB of free memory Workroom pauses commands that agents and it itself run, the newest first, until there is room again; none is ended, and the oldest always goes on (default: a twentieth of the machine's memory, at least 1 and at most 4; 0: never) | |
| `machine.copy_size` | `WORKROOM_MACHINE_COPY_SIZE` | How many GB a task's copy of its project may hold, with what is built in it; an agent cannot start in a bigger one, and old builds are cleared from it first (default: the project's own size and 4 more, and at most a tenth of the disk with Workroom's data, but at least 4; 0: no limit) | |
| `machine.free_disk` | `WORKROOM_MACHINE_FREE_DISK` | How many GB of the disk with Workroom's data are to stay free: while less is free, Workroom removes what its own test runs built for tasks, the task that has been still the longest first, until there is enough; the next run builds it again (default: a twentieth of the disk, at least 5 and at most 20; 0: never) | |
| `machine.builds_days` | `WORKROOM_MACHINE_BUILDS_DAYS` | After how many days without anything in a task Workroom removes what its own test runs built for it, also with room on the disk; the next run builds it again (default 7; 0: never) | |
| `agent.quiet_minutes` | `WORKROOM_AGENT_QUIET_MINUTES` | How many minutes an agent's turn may go without a word from its program before Workroom ends it; time it waits for your answer does not count (default 30; 0: never) | |
| `agent.warm_minutes` | `WORKROOM_AGENT_WARM_MINUTES` | How many minutes an agent's program is kept ready after its turn, held still in its sandbox, so that the next message in the same task goes on in it instead of starting it again; it is ended sooner when the task's settings, account, model or base change, or the task is finished (default 0: off) | |
| `backup.keep` | `WORKROOM_BACKUP_KEEP` | How many daily backups of Workroom's own data (its database, the record, the settings folder; not keys, passwords or sign-ins) to keep in the backups folder of the data folder (default 7; 0: none are made) | |
| `base.check_remote` | `WORKROOM_BASE_CHECK_REMOTE` | Whether a task's first turn and Update from the base fetch the one remote branch the project's base branch follows (origin's main for main, say) and say in the task when the base is behind it, with a button that moves it forward (on, the default); update moves the base forward by itself first, only as a fast-forward (never when the base has commits of its own, or a change not committed would be overwritten); off fetches nothing; never for a plain folder Workroom keeps: on, update or off (default on) | |
| `rules.edits` | `WORKROOM_RULES_EDITS` | When an agent asks to change a file: allow, ask or deny (default ask) | yes |
| `rules.commands` | `WORKROOM_RULES_COMMANDS` | When an agent asks to run a command: allow, ask or deny (default ask) | yes |
| `rules.read_commands` | `WORKROOM_RULES_READ_COMMANDS` | A command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow) | yes |
| `rules.other_tools` | `WORKROOM_RULES_OTHER_TOOLS` | When an agent asks to use another tool: allow, ask or deny (default ask) | yes |
| `rules.project_allow_days` | `WORKROOM_RULES_PROJECT_ALLOW_DAYS` | How many days an "always allow" given for a project holds; then it lapses, the record says so, and the agent's next such request asks again (default 0: until taken back) | |
| `intake.schedules` | `WORKROOM_INTAKE_SCHEDULES` | Whether the schedules written in workflow files make items by themselves: on or off (default off) | |
| `intake.hooks_start` | `WORKROOM_INTAKE_HOOKS_START` | An item a webhook made: wait (its first step's actions wait for you) or run (default wait) | |
| `sandbox.off` | `WORKROOM_SANDBOX_OFF` | Whether anything on this computer may run without a sandbox: never, attended (only work a person starts) or always (also what a schedule, a webhook or another agent starts); alone it changes nothing, agent.sandbox says which projects ask for it (default never) | |
| `agent.sandbox` | `WORKROOM_AGENT_SANDBOX` | Whether agents, and the checks and commands of their tasks, run in a sandbox: on, or off where sandbox.off allows it; an account with an API key keeps the sandbox (default on) | yes |
| `messages.reach` | `WORKROOM_MESSAGES_REACH` | Which other items' agents an agent may message: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project) | |
| `sessions.reach` | `WORKROOM_SESSIONS_REACH` | Which other items' sessions (conversations and records) an agent may read, read-only: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project) | |
| `web.search` | `WORKROOM_WEB_SEARCH` | Where a web search goes that an agent without a working one of its own asks Workroom for: exa or parallel (hosted, no key), searxng (your own server, at web.searxng), account (one of your accounts, at web.account) or off; each search asks as rules.other_tools says (default exa) | |
| `web.searxng` | `WORKROOM_WEB_SEARXNG` | The address of your own SearXNG server, such as http://127.0.0.1:8888, used when web.search is searxng; it may be on this machine or your network, and must have json among its search formats | |
| `web.account` | `WORKROOM_WEB_ACCOUNT` | The account that searches when web.search is account: claude (the program's own sign-in) or an added Claude Code account with a sign-in folder of its own; never a key or a model server | |

<!-- end of settings -->

## Backups, and going back

Each daily backup (`backup.keep`) is a data folder of its own: `workroom record verify --home` it checks it, and its
`README.txt` says how to go back to it. No key, password or sign-in is in it: not the accounts' and webhooks' keys, nor,
of the settings folder, the page's password and sign-ins, the `https` folder, the key `https.key` names, agents'
sign-in files, or another file that is a private key or a sign-in by its name (`.pem`, `.key`, `.env`) or by what it
holds. If they were lost too, choose the password again (`workroom password set`) and put your own certificate's key
back; Workroom makes its own https certificates again by itself, and each device that trusted the old one must trust
the new one.

A new version that has to change Workroom's database copies it first, into the `database-copies` folder of the data
folder (the newest two are kept), and the page says so meanwhile. To go back to such a copy, stop Workroom, then
`workroom database copies` lists them and `workroom database put-back NAME` says what would be lost; with `--yes` it does
it. The database until then is kept beside them, so that can be undone the same way. An older Workroom does not open a
database that a newer one changed: it says so on its page, and goes on by itself once a copy it can read is put back.

## Your rules

The `rules.*` settings are yours: Workroom ships no rules of its own beyond the defaults above, which ask you about
everything but a command that only reads files, as the agent's own reading tools do not ask either. That command is
judged by its shape (each program in it, joined by `|`, `;`, `&&` or `||`, with no redirection but to `/dev/null`, no
`$`, no backquote) and it still runs in the sandbox; a refusal of commands refuses it too. "Always allow" on a
command holds for the commands that start with the words you give (`cargo test`, also `cargo test 2>&1`); a line of
several commands joined the same way goes ahead when each of them is one you allowed by its words or only reads (`cd
crates/x && cargo test 2>&1 | tail` does, `cargo test; curl ...` asks). For Antigravity
CLI a command that only reads is one like any other, also in a line of several: it needs your yes too. The words
offered are ones that, allowed, let that very line through under your rules: for a line of several commands that ask, the words of each (at most five),
given together with one press, each to change or leave out. A command that no words can cover is named, and the line
keeps asking because of it. Words that would let any code through
are never offered and not taken when you type them: a program that runs the code it is handed (`python3`, `bash`,
`node`) needs the script or module it runs after it (`python3 -m unittest`, `bash scripts/ci.sh`), never an option
such as `-c` or `-lc`, and one that only starts another (`sudo`, `env`, `nohup`, `timeout 10`, `time`, and the
runners `uv run`, `npm exec`, `pnpm dlx`, `poetry run`) is looked through to the one it starts (`timeout 10 cargo
test`, but not `sudo bash`). Such words that an earlier version took are taken out at the next start, each with an
entry in the record and a note in the task it was given in. A program allowed by its name alone (`make`, offered for
`make` with nothing after it) does not cover an option before what it runs (`make -f other.mk`, `git -c ...`), nor, for `make`, a variable set
beside it (`make test CC=clang`), and one
that reads with some options and writes with others (`find`, `sort`, `sed`) covers only the uses that read. A rule that refuses a kind of request wins over "always
allow" given in a task. A command of its own that an agent hands to Workroom's `run_check` is one of its commands too:
where you refuse them all it is refused, and the project's own check still runs. In the sandbox it is not asked about,
as it runs on a copy; where a project's agents run [with no sandbox](agents.md#without-a-sandbox), it is asked about like the others,
with the same "always allow"; a card nobody answers within nine minutes is taken away, and the agent goes on without
that command. One given for a whole project holds until you take it back, or, with
`rules.project_allow_days`, for that many days: then it lapses (`project.rule_lapsed` in the record) and the next
such request asks you again. The days count from when you gave it, and one given before the setting keeps no end. One thing is not a rule
and does not change: a question an agent puts to you is yours to answer. An agent
cannot change your rules, since the settings file is outside its sandbox. A rule made stricter holds at once, from the
agent's next request, even in a turn that runs; a rule that lets agents do more is used from their next turn, and
"Before you start" asks you again first.

## A project's own values

A project can have its own value of each setting the table marks, used for its agents in place of the one above,
whatever decided that. They go in the same file, under the project's folder:

```
[projects."/srv/work/game"]
agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
agent.tools = "/opt/rokit/bin"
rules.commands = "allow"
```

`workroom config project DIR set KEY VALUE` writes them, `workroom config project DIR list` shows them beside what every
project has, and the project's row under Projects, in the page's Tasks view, does both. What a project does not set is as every
project has it. The agent program, its sign-in, the data folder and the port are the same for every project. "Before you
start" names each project that has settings of its own.

Rules and reach (`rules.*`, `messages.reach`, `sessions.reach`) can be held stricter still by the project's organization and by
the workspace it is in. Those limits are set on the Organizations page and kept in their own files, never here
([agents.md](agents.md#organizations)): of the value set here and both limits, the strictest counts. Where the organization
sets a limit for everyone, a project cannot set its own: `workroom config project` refuses it and says whose it is.

Which named agent and which workflow a project's new tasks get can come from its workspace too, where the project says nothing
of its own: its `workflow` for the one, its agent program, model or thinking level for new tasks for the other
([agents.md](agents.md#a-workspaces-own)). `workroom config project` refuses a workflow that is for another workspace, and a
move of the project to where its own workflow, its coordinator's agent or a webhook's workflow could not be used. It finds the coordinator in the data folder the settings name (`home`), not in one given
to `workroom start` with `--home`.

## When a change takes effect

`config set` checks a value as `start` would and saves nothing it would refuse. A file with a key it does not know is
refused as a whole, so a typo never leaves a setting at its default without a word.

The **settings** button on the page shows the same list and changes the same file, with the same checks; each change
made there is written to the record. The data folder is changed in a terminal only. A running Workroom reads the
settings file again whenever it changes, from the page, `workroom config` or a text editor, so a saved setting needs no
restart: a rule is used at once (a stricter one from the agent's next request, a looser one from its next turn), and
every other setting from an agent's next turn, in a new sandbox. A change that lets agents do more than "Before you
start" said when you accepted it (a place on the network, a tool folder, a rule that asks less) shows that screen
again before the next agent starts; a change that only takes away does not. Only the data folder, the address and the
port are used from the next start: the Settings panel shows a change of them in one bar with a **Restart Workroom**
button, which starts the program again in place once no agent is at work. A settings file that cannot be used (a
typo) leaves agents with the settings from before, and the panel says why.
