# Agent programs

Workroom runs agent programs as their makers publish them, each signed in to the person's own account. It knows six
kinds, and a seventh that runs no agent program at all ([Model only](#model-only)). Four are chosen with `agent.kind` for every project or for one:

| `agent.kind` | Program | How Workroom speaks to it | Started as |
|---|---|---|---|
| `claude` | Claude Code | Its own command-line stream | `claude -p --input-format stream-json --output-format stream-json ...` |
| `antigravity` | Google Antigravity CLI (`agy`), with Gemini and other models | [Agent Client Protocol][acp] version 1 | `agy acp --disable-telemetry` |
| `copilot` | GitHub Copilot CLI | Agent Client Protocol version 1 | `copilot --acp --stdio --no-auto-update` |
| `acp` | Any other program that speaks the Agent Client Protocol itself | Agent Client Protocol version 1 | `agent.program` with `agent.args` |
| `hermes` | Hermes Agent (Nous Research, open source), on a model server of your own | Agent Client Protocol version 1 | `hermes acp`, on its own Python ([below](#hermes-agent)) |
| `pi` | Pi (open source), or a launcher of your own built on it, on a model server of your own | Agent Client Protocol version 1, through the pi-acp adapter | `pi-acp`, which starts `LAUNCHER --mode rpc` ([below](#pi)) |

With no `agent.kind`, the default login is the first of Claude Code, Copilot CLI and Antigravity CLI that is on
`PATH`, one whose sign-in file is there before one whose is not; `agent.program` alone keeps Claude Code's words. A
machine with none of them still starts: its default login has no program and reaches nothing, no task is offered it,
`workroom doctor` warns (it does not fail) and names each program's install and the way with no program, and a task
that would run as it is refused before anything is set up. A task that names no agent then runs as what new work runs
as, and with no `agent.default`, new work runs as the first account offered, such as a model server added in setup.

```
workroom config set agent.kind copilot                       # every project
workroom config project /srv/work/site set agent.kind antigravity   # one project
```

Hermes Agent and Pi are the other two: they run only as an [account](#accounts) on a model server of your own, so
each is named by that account in `agent.kinds`, not by `agent.kind`. So is [Model only](#model-only) (`model`), which is
the server's model with no agent around it.

A project that runs another kind than the rest gets that kind's program as it is found on `PATH`, its sign-in file and
its network list, unless the project sets its own program, words or network list (`agent.program`, `agent.args`,
`agent.egress` of the project), so two projects can run two different ACP programs:

```
workroom config project /srv/work/site set agent.kind acp
workroom config project /srv/work/site set agent.program /opt/my-agent/bin/my-agent
workroom config project /srv/work/site set agent.args "acp --model fast"
```

`agent.program`, `agent.args`, `agent.login_file` and `agent.egress` at the top of the settings file are for the kind
set there. A project's own program or words are named in "Before you start" with the project, and, as every setting
that lets agents do more, ask it again when they change. Words of your own in `agent.args` (for
the main agent or one a task may choose) are named in "Before you start" with the program, which asks again when they
change, since they can take away the program's own sandbox or its questions; going back to the kind's own words asks
nothing.

## Choosing the agent for one task

`agent.kinds` names more agents a person may choose in the New task form, in place of the one the project runs. Each
name is a kind, which is that program with its own default login, or the id of an [account](#accounts):

```
workroom config set agent.kinds copilot,antigravity
workroom config set agent.kinds copilot,work        # Copilot CLI, and the account [accounts.work]
```

The form's Agent menu then offers them, with the project's own agent first; with nothing named, it shows the one agent
the project runs and cannot be opened. A task that chooses another runs that kind's
program as it is found on `PATH`, with that kind's sign-in file and network list, and the project's tool folders, other
folders and rules. A network list or sign-in set for one kind is never given to another. `acp` cannot be named here: it
needs a program of its own, which is set for `agent.kind` or in an account (a [named ACP profile](#accounts), with
its own words, network list and sign-in file). A name that is neither a kind nor an
account stops the start, so a typing mistake does not quietly take an agent away. The Model menu lists the models the chosen agent said
it offers when Workroom asked it at start (`initialize`), its default named by the model it stands for, such as
"Default (Opus 5.5)". An agent that says nothing before it is signed in (Antigravity and Copilot) offers its default
only in the form; its models are in the task's reply box from its first turn.

### What new work runs as

`agent.default` names which of them new work runs as when nobody chooses: a task made with the form's first choice, a
quick chat, an item a webhook, a schedule or another item makes, a chat carried into a task, a new named agent and the
agents an example workflow adds. It is the word of the program `agent.kind` runs or one that `agent.kinds` offers;
anything else is refused, as is taking that account out of the offer or removing it while it is the default. Empty, it
is what each project runs, and a project with an `agent.kind` of its own runs that whatever `agent.default` says: a
project's own setting wins over the one of every project. Where the default is not offered when the work is made (its
program is not found any more, the project's own `agent.kinds` leaves it out, or only other organizations may use it), the work
is refused and says why; it is not run as the project's own login instead. A person with a paid sign-in and a model server of their own picks here which one runs
unless they choose, so a sign-in is never used for work nobody pointed at it. The New task form lists the default
first; the Accounts page marks it ("New work runs as it"), makes another offered one it ("Use for new work"), and the
Add dialog's "Use it for new work" does both in one write (`"default": true` with `"offer": true` on
`POST /api/accounts`). It is switched on there when what new work runs as now could not run: no sign-in, or one that
`agent.login_file = none` keeps from agents. Changing it widens nothing, so "Before you start" does not ask again.

```
workroom config set agent.default local    # the account [accounts.local], offered in agent.kinds
```

With `agent.login_file = none`, the Accounts and Agents pages say the program's own login gives agents no sign-in,
whatever the program says of this machine, and offer no sign-in command for it.

Every agent named is looked for when Workroom starts. One whose program is not installed is left out with a warning,
in the terminal and in `workroom doctor`: tasks are not offered it until it is installed and Workroom starts again.
Any other fault in its settings still stops the start. Each agent offered, with its program, sign-in and network
list, is in "Before you start", which asks again when the list grows. A task made to run an agent that is no longer
offered does not start, and its check does not run: neither is run with another agent's sign-in, network list or
folders instead. Its page says so above the reply box, with the fix in place: "Run this task as" lists the agents its
project offers now, and "Run it as this" moves the task there (`POST /api/tasks/N/runs-as` with `{"runs_as": WORD}`,
recorded as `task.runs_as`). The conversation so far stays with the agent that had it; the next turn begins a new one
in the same work, and its agent is told so first. Moved to another program, the task's model and thinking level go
back to that program's defaults. Only a person moves a task this way, never while a turn runs, and not while a step of
its workflow has put a named agent of its own on it: that agent's file says what it runs as.

The same holds however a task comes to run as something else: its account was removed with another in its place, its
account rests (`agent.fallback`), a step of its workflow hands it to another agent or gives it back, or the settings
now name another program for its account or its project, on the page, with `workroom config` or in a text editor. On
another account it starts a new conversation. On another program its model, thinking level and list of models are the
new program's too; on another account of the same program it keeps them. Two `acp` agents are one program when they
start the same file. One file of the source decides this and writes it (`engine/who_runs.rs`), and a test fails when
another does.

Any task can be moved the same way at any time: the Agent menu beside the model in its reply box lists what its project
offers. When a turn fails because its account is used up (a monthly quota, a usage limit, no credit left) or is not
signed in, the page says so above the reply box with the same choice (`account_stop` of the task's view), and "Switch
and go on" also gives the new agent what the first one left undone (`"go_on": true`): the person's messages since the
last turn that ended well. Files attached to those later messages are not sent again with them: they are in the new
agent's working folder, and it is told where ([Attached files](#attached-files)). Those attached to the task itself go
with its text again. A failed check is not sent to an agent whose account can do no more.

### One task for several agents

You can give the same task to two or three agents, see what each made of it beside the others, and keep the one you like
best. It helps when you have several accounts or models and want to know which suits a kind of work.

1. **Start.** In New task, press "Try with more than one agent" beside the agent menu. Choose agent, model and thinking
   level for each attempt; "Add a third" adds one more. The same choice may stand twice. The words, files and goal are
   shared. "Start 2 attempts" begins them all. Each one does the whole task and uses its own plan or budget, so two
   attempts use about twice as much. A name you like, or pay much for, can colour your choice: turn on "Hide who did
   what until I choose", and the page [names nobody](#hidden-until-you-choose) before you have chosen.
2. **Compare.** The work has a page of its own, which its row in every list opens. It shows for each attempt, in the same
   order: how it stands, what it asks, what it said last, what it changed, what the project's check said, how long it
   worked and what it used. "Worked" leaves out the time an attempt waited for your answer. In a narrow window you see
   one at a time and switch at the top. You can answer an attempt's question right there. Workroom
   gives no score and marks none as the best.
3. **Choose.** "Keep this one" goes on with that attempt; "Keep none" drops them all. Workroom asks once, since it can't
   be taken back: the others are stopped, if they still work, and discarded. You can still look at them. The one you kept
   is then a task like any other: write to it, and finish it.

It works for a folder of documents as it does for code. It can't be used for a quick chat, nor in a project whose new
tasks follow a workflow of your own; the form then says so. A task that [changes several projects](together.md) goes to
one agent for now: the two don't go together yet. When one attempt can't start, for example because a budget is
used up, its place on the page says why, the others go on, and you can start it later.

Each attempt is a task of its own: its own copy of the project, conversation, account and cost, and its own place in the
line and before the budgets. For scripts the request is `POST /api/projects/N/tries`, with `attempts`: for each its `agent`
or `kind`, `model` and `effort`; `GET /api/projects/N/tries/ID` answers with all the page shows.

What holds before you choose:

- **Only a person asks for it**, each time, since it costs several times as much. An agent, a coordinator, a schedule, a
  hook and a workflow cannot.
- **All start from the same version of the project**: the commit the first one started from, also when the project has
  moved on before a later one starts. Where that commit is gone, the attempt says so and does not start.
- **Before the choice** an attempt is not finished, updated, pushed, linked, written to or given to another agent or
  model, and it waits when its account rests instead of going on with another. Its questions are asked and answered as
  any task's. It is told of no other attempt; Workroom's tools show it none, nor it to other agents; and it cannot write
  to the project's memory or files, message other agents, propose tasks or suggest notes.
- **You see one piece of work.** Until the choice every list of tasks, on the page, in `workroom task list` and in the
  API's answers, has one row for all attempts, by the title you gave it, with how they stand: "3 attempts: 1 asks you,
  1 working, 1 done". It is the row of the attempt that needs you most: one that asks or was cut goes before one that
  works, then one that waits, then one that is done. When all have ended it says that you can choose now, and the bell says
  so once, and again only after another turn of an attempt. Archive all of them, and the choice waits for you no more, as
  with any archived task. The row opens the work's page, and a question under "Needs you" the attempt that asks. A
  question, a request, a failed turn or a budget that stops one is told at once, with the attempt's number. The work
  counts once as open work; each attempt's turns, cost, memory and disk count by themselves. In the API a row has `try` (the words,
  `choose` when you can, and `works` while one of them works) and `attempts` (for each its `task`, `n`, `state`, how it
  stands and what it waits for). `GET /api/state` has each attempt's row, as it has every task's, beside the tasks in `attempts`. After the
  choice the others are where discarded tasks are, and each says which one was kept.
- **Git keeps the attempts apart too**, until the choice: no agent's git and no check's shows an open attempt's branch,
  here or as a remote's, but the attempt's own. Every other task's git is without it from the next turn that task starts;
  a coordinator has no git of the project to read. After the choice the kept attempt's branch is seen like any task's,
  and the others' like any discarded task's. This is what is left. The files of all branches lie in the project's one store
  of git objects, which every agent can read: no branch, name or tool of Workroom's shows another attempt, but an agent
  that searches the raw objects could find it. And where you share the project's own folder with an agent, it reads that
  folder's git, with every branch. A second Workroom on the same repository knows nothing of these attempts, and its
  agents see their branches.
- **With the sandbox off nothing keeps them apart**: agents that run [without a sandbox](#without-a-sandbox) can read
  whatever you can, each other's attempts too.
- **The choice** is made once: one attempt is kept (`.../keep`, `{"task": N}`), also while others still work, or none is
  (`.../none`). The others are stopped and discarded, and cannot be reopened. The kept one is a task like any other from
  then on, and the only one that can ever be finished into the project.

An earlier Workroom, if you go back to one, shows the attempts as ordinary tasks. It can finish one of them, and the
database refuses a second.

#### Hidden until you choose

With "Hide who did what until I choose" on, Workroom draws an order for the attempts once, at random, and calls them
"Attempt 1" and "Attempt 2" by it everywhere.

- **What is hidden**: the agent, its account or program, the model and the thinking level, and what an attempt used, as
  dollars and tokens give the model away. The page says "Shown after you choose" in their place. The lists, "Needs you",
  the bell, the search and `workroom task` name nobody either. How long it worked is shown.
- **After the choice** all of it is shown, and the page says at the top who it was: "Attempt 2 was kept: NAME, MODEL."
  "Show who did what" shows it before, for good: it can't be hidden again.
- **An attempt's own page** names its agent in many places, so it asks first: "Open it anyway" or "Cancel". You can
  answer an attempt's question on the page of the work without opening it.
- **When something goes wrong** the page says "its account" or "its program" instead of the name. Where you have to do
  something about an account (sign in, allow more money, turn it on), it is named, so that no work stands still for this.
  A budget for each item warns without the amount an attempt has used; once it is used up, it says the amount.
- **It keeps you from seeing it by the way; it is no secret.** An agent that names itself in its answer is shown as it
  wrote. The rows under `attempts` in `GET /api/state` go on having it, as other parts of the page need it, and so
  do an attempt's own page, the record, and the pages of your accounts and of what was used.

For scripts, `POST /api/projects/N/tries` takes `hide`: true or false. While it is hidden, the work's answer, its row in the
lists and what the bell tells say `hidden: true`, and `agent` and `used` of each attempt are null. After the choice the
answer says `was_hidden: true`. `POST /api/projects/N/tries/ID/show` shows it. The two attempts of a
[trial of a suggestion](#try-it-first) are the same agent, so there is nothing to hide.

## Accounts

An account is a login you already have: this machine, an agent program, and the folder that program keeps one login
in. Someone with a personal and a work subscription to the same program has two accounts of its kind, and chooses for
each task which one it runs as.

Each kind's own default login is an account without being written anywhere, named by the kind's word: `claude` is
Claude Code signed in at `~/.claude`, as before there were accounts. Settings and tasks from before keep working
unchanged. So no account has the id of such a kind (`claude`, `antigravity`, `copilot`, `acp`); `hermes` and `pi`
have no default login (they run only as accounts), so an account may be named `hermes` or `pi`. A second login is a table in the settings file, named by a short id (lower-case letters, digits and dashes):

```
[accounts.work]
kind = "claude"
label = "Work plan"
login_dir = "~/.claude-work"
```

| Key | What it is |
|---|---|
| `kind` | `claude`, `copilot`, `antigravity`, `acp`, `hermes`, `pi` or `model` (Model only) |
| `label` | What you call it, shown where a task chooses its agent. Without one: the program's name and the id |
| `login_dir` | The program's own folder for this login. Claude Code and Copilot CLI only (`claude`, `copilot`) |
| `program` | The program, when it is not the kind's own as found on `PATH`. An `acp` account needs it: such an account is a named profile of a program Workroom does not know (below) |
| `args` | For an `acp` account: the words after its program that start its ACP mode, split at spaces. Without it, none |
| `egress` | For an `acp` account: the places it may reach, `host:port,...`, as `agent.egress`. Without it, no network at all |
| `login_file` | For an `acp` account: the one file its program keeps its sign-in in, absolute or from your home folder (`~/NAME`), inside your home folder and outside Workroom's data folder and every project. Shown read-only as `agent.login_file` is, never opened by Workroom, and kept from every other agent's tool folders and binds. Without it, no sign-in is shown |
| `base_url` | For a [local-model account](#local-models): the address of your own model server. Claude Code, Hermes Agent, Pi and Model only (which need it) only (`claude`, `hermes`, `pi`, `model`), and never with `login_dir` |
| `model` | For a local-model account: the model's name as its server knows it |
| `context_tokens` | For a local-model account: how many tokens one conversation may have, as a number (`context_tokens = 131072`): at most what the server takes. Optional; from 1024 to 10000000 |
| `runs_on` | For a local-model account: which computer its model runs on, as you call it (`runs_on = "Workstation"`), of at most 60 characters. Optional, for an address that leads to another computer, such as a tunnel's. Accounts shows it before the address, and the menus where an account is picked in its place; it changes nothing else |
| `wants_password` | For a local-model account: `true` when its server asks for a [key](#a-key-for-your-server). Only that it does: the key itself is never in this file. `"unencrypted"` when you also let it go over plain `http://` to a server on a [private network](#a-key-for-your-server) |
| `api` | For an [account with an API key](#api-keys): the provider, by name (`anthropic`). Never with `login_dir`, `base_url` or `key_header` |
| `key_header` | For an account with an API key at a gateway of your own: the header that takes the key, beside `base_url` |
| `orgs` | The organizations whose projects may use it, by their ids, split at commas (`orgs = "newsroom,letters"`). Without it, every organization's. Elsewhere it is not offered in New task, and a task there cannot be started as it. Over the API, an array or the same words |

**Named ACP profiles.** An `acp` account is a profile of an ACP program Workroom does not know: its program, its
words, its network list and its sign-in file, under an id of its own. Several can run side by side (two local agents on
different models, say), each offered by its id in `agent.kinds` and in New task's Agent menu, each asked what it offers
at start under its own id, and each named with its program and words in "Before you start". An account is never given
what `agent.args`, `agent.login_file` or `agent.egress` say for `agent.kind = "acp"`, which are another program's;
`args`, `egress` and `login_file` are refused for any other kind, whose program Workroom starts by its own words.
Two `acp` accounts of the same program, words, network list and sign-in file are the same login, and refused.

```
[accounts.fast]
kind = "acp"
label = "Fast local agent"
program = "~/bin/my-agent"
args = "acp --model fast"
egress = "llm.example.com:443"
login_file = "~/.my-agent/token.json"
```

The key itself is never one of these: a line named `key`, `api_key`, `token`, `secret` or `password` refuses the
file, with where a key goes instead.

How each program holds a second login:

| Program | A second login | Its sign-in file there | Sign it in with |
|---|---|---|---|
| Claude Code | One folder per login, named to the program with `CLAUDE_CONFIG_DIR` | `<login_dir>/.credentials.json` | `CLAUDE_CONFIG_DIR=<login_dir> claude auth login` |
| Copilot CLI | One folder per login, named with `COPILOT_HOME` | `<login_dir>/config.json`, when the machine has no keyring for it | `COPILOT_HOME=<login_dir> copilot login` |
| Antigravity CLI | None: it has no setting that moves its folder, so it has the one login of this machine. A `login_dir` for it is refused | | `agy login --no-browser` |

A login folder is given as an absolute path or from your home folder (`~/NAME`). It lies inside your home folder, is
not the home folder itself, and meets neither Workroom's data folder nor a project, by its name or by where a link
leads: a project of the settings file or one Workroom knows, and the other way round, a folder that holds or lies in
an account's login folder is not added as a project (nor started with git, whose first commit would take the sign-in); nor is one that holds a sign-in file set by hand (`agent.login_file`) or a kind's default one. It is not the kind's default folder, which is the kind's own account already, and two accounts cannot name the
same login. It need not be there yet: the program makes it when you sign in.

**Signing in is yours.** Accounts' "Sign in here" runs the program's own sign-in for that account in a terminal of
Workroom's (below); or run the command it shows, with the account's folder in it, in your own terminal on the machine
Workroom runs on. Workroom never copies, collects or passes on a sign-in, for an account as for the default login. Whether an account is signed in is asked as the Agents page asks it (below), with the account's
variable set for that one command: `claude auth status` for Claude Code, and for Copilot CLI the shape of the
account's own `config.json` (below). Where the program says when a sign-in ends, the bell tells of it 3 days and a day
before ([notices.md](notices.md)).

**A task runs as one account or not at all.** Name the account in `agent.kinds` and the New task form offers it by
its label; "Before you start" asks again first, naming the account and its sign-in file. The task's sandbox is shown
that account's sign-in file, read-only, in the place where the default login's would be, and nothing of any other
login. What holds for the default sign-in holds for it: the wall and the rule that refuses a request naming the
sign-in, taking it out before the prompt for a program without a wall. No tool folder (`agent.tools`) and no
read-only bind (`agent.extra_ro`) may hold or lie in any account's login folder or sign-in file, whichever account an
agent runs as. A read-only bind may not hold or lie in any kind's default sign-in either (a Copilot agent is shown
nothing of `~/.claude`), nor in the home folder's places that hold keys (`~/.ssh`, `~/.config` and the like) or
Workroom's data folder, except a folder of downloaded packages in one (`~/.cargo/registry`, `~/.cargo/git`,
`~/.gradle/caches`, `~/.m2/repository`) by its real place; each bind is looked at again before every turn, so a link pointed elsewhere later is refused.
Such a folder is shown where tools look in the sandbox's home folder, `/tmp/home` (`~/.cargo/registry=/tmp/home/.cargo/registry`):
Claude Code's home folder there. Another agent's home folder is its own folder of the session, where no bind may go
because the agent writes it, so a tool that finds its folder by `HOME` is told the place with its own variable instead:
`CARGO_HOME=/tmp/home/.cargo` when a bind is in `/tmp/home/.cargo`, `RUSTUP_HOME=/tmp/home/.rustup` when one is in
`/tmp/home/.rustup`, `npm_config_cache=/tmp/home/.npm` when one is in `/tmp/home/.npm`,
`PLAYWRIGHT_BROWSERS_PATH=/tmp/home/.cache/ms-playwright` when one is in `/tmp/home/.cache/ms-playwright`, and none
otherwise. Java's tools (Gradle, Maven) go by the sandbox's user entry, whose home is
`/tmp/home`, and need none. `workroom doctor` (and the Setup page) says this when such an agent may run and a bind in
`/tmp/home` has no variable pointing at it. It also names the usual tools and package caches this machine has that
agents are not shown (a Rust toolchain of rustup, cargo's packages, a Node.js on Workroom's `PATH`, npm's cache,
Playwright's browsers, a browser that is a snap and cannot start in the sandbox), each judged by these rules first,
with the exact `workroom config set` line that shows them read-only; adding a project names the ones for its kind. An account whose sign-in file is not there runs
with no sign-in, and the program says so; it is never given the default login in its stead. Workroom moves a task
from one account to another only along the list you set up, `agent.fallback`: when its account reached its usage limit
(below); when [its server is off](#when-your-model-server-is-off), from one model server of your own to another; and, if you turn that on, when
a turn you did not ask for would use [the part of a plan you keep](#keep-part-of-a-plan-for-yourself). It never does for a budget or any other reason, and spreads no work across accounts otherwise. A task made for an account that is no longer in the settings, or no longer named in
`agent.kinds`, does not start, and its check does not run. An account takes its kind's network list, and the
project's tool folders, other folders and rules.

A named agent (below) can name an account with `account: work`; the account must be there and of the agent's `kind`.

**An account that reaches its usage limit rests until the limit resets.** Claude Code says so while a turn runs
(a `rate_limit_event` whose status is `rejected`, with the window, such as `five_hour` or `seven_day`, and when it
resets; paid overage does not count). Antigravity CLI ends the turn normally with a single short line starting with
"⚠" (`end_turn`, at most 300 characters): Workroom then asks `agy usage --json` anew, and rests the whole account (also
when only one group of models is used up) if a limit the turn's model draws on is 98% used or more and has not reset,
using that limit's name and reset time; else if the line says "quota reached" (when the plan cannot be asked or its
numbers are old), it rests until the "Resets in ..." time in the line. The "⚠" line is not shown as the agent's last
reply or as the turn's result. The turn ends, and Workroom:
- keeps the account resting until that time, says so on the item and in the record (`account.rest`), and shows it on
  the account (`resting_until` in `/api/accounts`); when the program gives no time, it rests for an hour;
- refuses to start another turn on the account while it rests, saying until when, as a used-up budget does, so no
  turn is sent only to be turned away. A message you write to an item that runs on it waits in the item's line
  instead, as it does while a turn runs, and goes by itself once the limit has reset
  ([messages that wait for something else than a turn](#messages-that-wait-for-something-else-than-a-turn)). The turn of
  a workflow's step waits too, and starts by itself 15 seconds after the reset
  ([workflows.md](workflows.md#while-the-account-rests));
- starts the cut turn again by itself 15 seconds after the reset, in the same conversation and on the same account,
  once: with the request as it was first asked, in the record as asked by whoever asked it, and on the chain of
  messages between agents the cut turn was on. A turn that was such a start already and is cut again is not started a
  third time. Until then nothing that follows a turn runs for it (the check, the workflow's outcome, a message that
  waits). A turn started on the item meanwhile, on another account, takes over from it. When the account rests again
  by then (another item's limit moved the reset later), the cut turn waits for that reset; when its start is refused
  for another reason (a budget is used up), Workroom tries again every 10 minutes, six times, whether it waited for
  the account's reset or in the line for room (not in the line when its conversation is gone). While "Before you start"
  waits for you, as after an update that changed it, nothing is tried and nothing given up: the cut turn, and one a
  restart cut, goes on within half a minute after you accept, however long that took, and so does a message that waits,
  a team chat whose round was cut, and an agent another agent's message wakes. A turn that was to go on by itself and
  is put off for more than a minute, because its account rests, "Before you start" waits or Workroom is to restart, says
  so in the conversation, once, as the task's state does; a rest that then lasts longer is one more line. Where you have
  paused its agent too, the line for the rest names both. A turn that a workflow's step started goes on only while its item
  is in that step: once the item leaves it, the cut turn is dropped, and the task says so
  ([workflows.md](workflows.md#moving-a-task-by-hand)). What you had written for it goes to the next agent. Your messages
  and other agents' go on, after the start of a new step's agent.

<a id="messages-that-wait-for-something-else-than-a-turn"></a>**Messages that wait for something else than a turn.** A
message you write while the account rests, while Workroom waits to restart or while the project's files are made again
goes by itself once that is over, and does what it would have done at once: it sets off the step's `comment` list, or
begins a turn of the item's agent. That holds also for an item that waits for you (its step or its agent asked, or
something went wrong): your message is the answer, and the wait ends with it. Several go in the order you wrote them, and
one you write before they have gone, such as just after the reset, goes behind them. A pause of the agent, a paused
project and "Before you start" hold them as they hold a turn; they go once that is lifted. A message you write while a
turn runs is another matter: when the item then waits for you, it stays in the line, shown, so that you look at the
result first, and one that was to go by itself goes past it. The same holds for a message you write while a question of
the agent is open inside its running turn: that turn still runs, also while its account rests, so the message is no
answer to the question and waits for the turn's end.

**A turn that is cut before its agent has begun.** Until the agent's program has named its conversation nothing of the turn
is anywhere but in the program that ended. So Workroom keeps what the turn was started with until then, and a turn that a
restart, the usage limit or a pause of its agent cuts in that time starts again whole: with the same words, pictures and
files, and with the messages of other agents, which wait again meanwhile. Its agent is told nothing of the cut. In that time
the running turn is given no message: another agent's, and one you send now, go in as soon as the conversation has its name,
in the order they came, or after the turn. Two things are not covered: a message of yours that starts a turn before the kept
one does takes its place, and a program spoken to over the Agent Client Protocol names its conversation just before it is
given the turn's words, so a cut in between goes on as one in the middle of a turn. Where it was a step's turn and the item
leaves the step, the words and files of yours that it had, and the messages, stay with the item.

**Going on with another account (`agent.fallback`).** Off unless you list accounts, in order: `claude,work,b`.
An item whose account is in the list and rests goes on, before its next turn, with the next account of the list that
does not rest, whose server is not known to be off, and that `agent.kinds` offers for its project, going round from its own. Its cut turn starts again at
once, not at the reset. The move is in the record (`task.account_fallback`, from and to) and on the item once the
turn on the new account has begun, and the item stays on the new account afterwards; when that turn is refused (the
new account's budget is used up, say), the item is not moved, and its cut turn starts again at its own account's
reset. To an account of another kind of agent, the item's model and thinking level, which named the first program's,
are left to the new program's own. A conversation is kept by the account it was had with, so the other
account starts a new one, in the same work copy and branch, and its agent is told it was moved and should look at
what is there first. With no list, or no account free, the item waits for its own account's reset, as above;
the start of a workflow's step waits for the first reset of all the accounts it may go on with, and starts there. A list
of one account is kept (the page's list is written one name at a time) but moves nothing until a second is named.

### Local models

A local-model account runs an agent program on a model server of your own in place of its maker's service. Workroom
has no agent loop of its own: the first supported way is Claude Code with a server that speaks Anthropic's Messages
API (`POST /v1/messages`), which llama.cpp's server does, and a LiteLLM proxy in front of other servers.

```
[accounts.local-qwen]
kind = "claude"
label = "Qwen on this machine"
base_url = "http://127.0.0.1:8010"
model = "qwen3-coder"
context_tokens = 131072
```

**By its address.** In Add account, "Your own model server", type what you know of it: the IP address or name of its computer
and the port (`192.0.2.50:8000`), and its [API key](#a-key-for-your-server) if it wants one. "Find its models", or Enter,
asks that server and fills in the rest: the model where it has one, or a list to pick from, the context size where the server
says it, and a name. You can still change each.

- Nothing has to stand in front of the address: Workroom asks over `http://` first, as model servers speak unless they are
  told otherwise, and over `https://` where that is no model server's answer. With `http://` or `https://` in front only that
  is asked. The `/v1` that other programs want at the end is taken off.
- With nothing but a name or an IP address, the makers' default ports in the table below are asked there, and 443 over
  `https://`, all without the key: it goes only to the one server among them that wants one. With `http://` or `https://` in
  front and no port, that is port 80 or 443.
- An `https://` server's certificate must hold: signed by an authority this computer trusts, for the name in the address.
- Where no server is found, the form says what is wrong and what to look at: nothing listens at that port (many servers listen
  to their own computer alone until they are started with `--host 0.0.0.0`, Ollama with `OLLAMA_HOST=0.0.0.0`), the computer
  doesn't answer, nobody knows its name, its certificate doesn't hold, or something else answers there.
  Where the computer Workroom runs on has no list of certificate authorities (a small container often), it says that
  instead: install the package `ca-certificates` there.
- Any server with the OpenAI API's list of models (`GET /v1/models`) is found. The same button in Edit asks an account's server
  again.

**Found for you.** For a server on the computer Workroom runs on nobody has to know an address: "Look for one on this
computer" asks the usual places on the computer Workroom runs on, and lists what answers with its program (where it says
which it is), its address and its models. A pick fills in the address, the model, a name if you gave none, and the
context size where the server says it; you can still change each. The name is made from the model's, shortened where it
would be longer than an account's name may be (60 characters). Setup's step Your accounts uses the same form.

| Program | Asked at (its maker's default) | Where the context size comes from |
|---|---|---|
| Ollama | `127.0.0.1:11434` | `GET /api/ps`, for a model it has loaded |
| LM Studio | `127.0.0.1:1234` | `GET /api/v1/models`, for a model it has loaded |
| llama.cpp's server | `127.0.0.1:9931`, and `:8080`, its default until October 2026 | `GET /props`, the room each request gets |
| vLLM | `127.0.0.1:8000` | `max_model_len` in its list of models |
| SGLang | `127.0.0.1:30000` | `max_model_len` in its list of models |
| Any of them, told another port | `127.0.0.1:8001` to `:8099` | as above |

- These addresses are asked, all at once, only when you press that button: no other machine and no other port. Each
  has a second for its list of models (`GET /v1/models`) and one more for what it says of them.
- The size is the server's own word ("takes conversations up to 131,072 tokens, says the server"), or the field stays empty and the form
  says that the server doesn't say, or says it only once the model is loaded. The most a model could take, which Ollama
  and LM Studio also tell, is not what the server gives, and is never filled in.
- A server that asks for a key (401 or 403) is listed and said so: give the key there to see its models, and a
  pick takes it along into the form ([below](#a-key-for-your-server)). Any program may answer that, so one that
  doesn't say what it is is called "a server", not a model server, and is listed only at a program's own default
  address, not at `:8001` to `:8099`: type the address of such a one into the form. One that is still loading
  its model is listed too. A model whose name in Ollama ends in `cloud` runs on Ollama's servers and not on your
  computer, and is marked so.
- A model whose name an account can't hold (a file's path with a blank or a bracket) is not offered, nor is one that
  only helps a search: LM Studio says so of a model that makes embeddings, and of any server's a name with `embed` or
  `rerank` in it does. A server that has nothing else says which of the two it is. Such a name can still be typed into
  the form.
- What a server answers is read up to 1 MB and shown as plain text, at most 500 models of each server.
- When nothing answers, the form links to where Ollama and LM Studio are to be had. Workroom installs, downloads and
  starts no model itself.

**Try it**, in the same form, also for an account you edit: Workroom asks the model one short question with one tool in
it, over the API the chosen program speaks (`/v1/messages` for Claude Code, `/v1/chat/completions` for the others), and
says in plain words what came of it: the model used the tool and can do tasks; it only wrote, or the server takes no
tools for it, so it can't; the server doesn't speak the program's API, doesn't know the model, or asks for a key.
The tool does nothing, nothing is saved, and saving does not depend on it. It has two minutes, since a server may load
the model first; an answer that has not come whole by then, or only begun, says that it is not known. The question ends,
at the server too, when nobody waits for it any more: you try other values, or close the form. At most three go on at
once. Ollama and LM Studio say the context size only once the model is loaded: in the form for a new account it is then
filled into the field if that is empty; an account you edit keeps what it has, with the server's word below the field.

- In the settings file `base_url` is `http://HOST[:PORT]` or `https://HOST[:PORT]` and nothing more; the page and
  `workroom config account ID set base_url` take an address as you type it and write it whole. A name and password in it, a path, a
  question mark and an IPv6 address are refused; the host is a plain name or an IPv4 address. A server behind a path
  (`/anthropic`) is not supported yet. `model` is needed with it. A `login_dir` beside it is refused: such an
  account has no sign-in, and a sign-in is never sent to another server.
- A task on it reaches that server and no other place: not Anthropic's service and not your `agent.egress` list
  either. A plain HTTP server is reached through the sandbox's own address, which the proxy outside joins to your
  server; the agent is never told the server's address. The proxy reads each request to it and passes on only those
  for the account's own model: one that names another model, or that asks the server to load, fetch or drop one, is
  refused (403), so an agent does not fill your server's memory with a second model beside the one you chose. A
  task's long requests share 64 MB of room while they are on their way: one that finds none waits. An HTTPS server is the one place on the task's network list,
  and its certificate must be one Claude Code accepts (it carries its own list of authorities, so a self-signed
  certificate does not pass). A server on this machine is named by its address (`127.0.0.1`) or `localhost`:
  another name that resolves to this machine is not joined to it.
- No sign-in file is shown to it. Claude Code is started with `ANTHROPIC_BASE_URL`, a placeholder in
  `ANTHROPIC_AUTH_TOKEN` (`workroom-local-model-no-key`, which is no secret), and your model in `ANTHROPIC_MODEL`
  and in the names it maps its own model words to (`ANTHROPIC_DEFAULT_OPUS_MODEL`, `..._SONNET_MODEL`,
  `..._HAIKU_MODEL`, `..._FABLE_MODEL`, and `ANTHROPIC_SMALL_FAST_MODEL`), so the server is asked for the one model: a model a task or
  its named agent chooses is not passed to Claude Code (`--model`) on such an account. So the Model menus (New task's
  and the reply box's) offer that one model alone, as the default, said as free on your own server, and not Claude
  Code's own list with its prices; the same holds for a key account that names a model, billed to its key. None of
  these is set for an account with a sign-in.
- `context_tokens` says how many tokens your model takes, and is worth setting: Claude Code does not ask a server
  for that, and for a model it does not know it assumes a size of its own. Claude Code 2.1.346 assumed 1,000,000
  tokens for a model on a llama.cpp server that allowed 131,072, so it would send a long conversation whole, and
  the server would refuse it, where the program should have shortened it first. With `context_tokens = 131072`
  Workroom starts it with `CLAUDE_CODE_MAX_CONTEXT_TOKENS=131072`, and that version then reported 131,072 as its
  size (`CLAUDE_CODE_AUTO_COMPACT_WINDOW` did not change what it reported). Give the size your server was started
  with (llama.cpp: `--ctx-size`, per slot when it serves several at once), not the most the model could take.
  Workroom does not change an account's number by what the server says, but where the server says the room each
  request gets (llama.cpp, vLLM and SGLang do), Accounts warns when this number is larger. It is a whole number from
  1024 to 10000000, and only a local-model account has one: beside `login_dir`, `api` or `key_header` it is
  refused, since a program on its maker's service knows its models' sizes. Without it nothing is set, as before.
- MCP tools, Workroom's own [message tools](messages.md) included, are sent to your server whole with each request:
  Workroom sets `ENABLE_TOOL_SEARCH=false`. Claude Code otherwise holds MCP tools back and finds them with a tool
  search, whose answer is an Anthropic API feature (a `tool_reference` part). llama.cpp with the Qwen 4 template
  refused it (`500 ... Unexpected content part type tool_reference`, December 2026), so every turn that used an MCP
  tool failed after its retries. An account with an API key keeps the program's own choice.
- Your server sees the placeholder as a bearer token and a `Host` line that names the sandbox's address, not its
  own. For a server that asks for a key, see [below](#a-key-for-your-server); for a provider's or a gateway's
  key, see [API keys](#api-keys).
- Name it in `agent.kinds` to offer it for a task (the Accounts page does this when it is added, unless you switch
  "Offer it for new tasks" off); "Before you start" asks again and names the server.

What was tried: Claude Code 2.1.347, outside the sandbox, with these variables and a stand-in server, sent
`POST /v1/messages?beta=true` with the placeholder and the model, straight to the server when `NO_PROXY` names it,
and as a request that names the address (no `CONNECT`) when told to use a proxy. In the sandbox it is checked with a
stand-in program and a stand-in server (`make test-flow`). A real model has since answered tasks this way: Qwen 4
on a llama.cpp server, in a run of messages between agents (December 2026), which found the tool search problem
above.

#### A key for your server

A model server can be started with an API key of your choice: vLLM and llama.cpp's server with `--api-key`, LM Studio with an API token.
Give it to the account in Add account or Edit ("API key"), or with "Set key" in the account's menu. Then the server
is asked at once, and Workroom says whether it accepts it. In a terminal, `workroom config account ID key` asks for it.

It is kept and sent as an [API key](#api-keys) is: in the one file `keys/ID.json`, never in the settings file (which says
only `wants_password = true`), the record, a log, a backup or an answer of the API; and Workroom's proxy, outside the
sandbox, adds it to each request (`Authorization: Bearer KEY`). What the program sent of that kind itself is taken
out. The agent holds a placeholder, whichever program runs it: Claude Code, Hermes Agent, Pi or Model only.

- Over plain `http://` it goes only to this computer (`127.0.0.1` or `localhost`), since anyone on the way could read it
  elsewhere. A server there is asked without it, and the form says why. For a server on another computer use its `https://`
  address, or bring it here with a tunnel (`ssh -N -L 8001:127.0.0.1:8001 HOST`) and give the tunnel's address.
- On a private network that you trust, such as at home or in your office, you can let the key go to a server unencrypted: when
  "Find its models" meets such a server, the form asks "Send the key unencrypted to this server". Others on that network could
  read the key, and what your agents send and get. "Before you start" says it of the account. It holds for that one server
  and ends when you change its address, and it is only for the addresses of private networks (`10.*`, `172.16.*` to `172.31.*`,
  `192.168.*`, `100.64.*` to `100.127.*`): over the internet a key needs `https://`. In a terminal it is
  `workroom config account ID set wants_password unencrypted`.
- Over `https://` the server's certificate must hold, as for a key account.
- The proxy still passes on only requests for the account's own model, as without a key.
- It belongs to one address. Change the account's `base_url` and it is not used until you give it again.
- An account that says its server asks for a key and has none starts no task. A server that asks for one, or does
  not accept the one it is given, is said on the account's row.
- "The server asks for none now" in the account's form takes the key away from this computer, as removing the
  account does, and as `workroom config account ID set wants_password false` does. One left behind by an edit of the
  settings file goes with `workroom config account ID key remove`.
- The key may be short, but is one word of printable characters. The agent can't read it and can still use the
  server, as it can without one: that is what the account is for.

### Several agents on one model server

One model server can run several agents: a task's agent that hands parts of its work to helpers of its own (Claude
Code's subagents), or two tasks at the same time. The server decides how many of their requests it answers at once;
the rest wait their turn. llama.cpp's server answers as many as it has slots (`--parallel`), and says
the most tokens one conversation may have (`n_ctx`): with one slot, nine agents take turns, and each turn reads that agent's conversation again. In a real run
on Qwen 4 (December 2026), a task's eight helpers on a one-slot server spent three quarters of the server's time
reading their conversations again, and none ran beside another.

- Workroom asks such a server `GET /props?model=MODEL&autoload=false` (a plain-HTTP server of your own with no key;
  `autoload=false` so a llama.cpp router answers only of a model it has loaded, and never loads one to answer):
  `total_slots` is how many it answers at once, and `default_generation_settings.n_ctx` the most tokens one
  conversation may have (its room). vLLM and SGLang have no such page: they say the room in their list of models (`max_model_len` of `GET /v1/models`), and
  nothing of how many they answer at once. What a server does not say is not guessed. llama.cpp's answer also says
  whether the model reads pictures (`modalities.vision`), so a server is asked once and its answer kept for all of it:
  ten minutes when it says any of it, one minute when there is no answer or it says none. When you have Workroom ask
  the server afresh (Accounts' Check again, the form's "Look for one on this computer" or "Try it"), that answer is
  used from then on, so after a restart of your server with other settings no task waits for the ten minutes to pass.
  If it does not answer you then, what it said before is dropped. Accounts also asks by itself now and then: a server that is only slow then keeps its last
  answer, and one that refuses the connection loses it.
- Accounts says it on the server's row ("Answers up to 4 agents at once... The server takes up to 262,144
  tokens in one conversation; agents at work together may share that room"). That number is the most one
  conversation may have, and not a share that each agent has for itself: llama.cpp's slots draw on one pool when it
  is started without `--parallel` or with `--kv-unified` (else the room is split evenly, and `n_ctx` is one slot's part),
  vLLM's requests always do, and neither says so. Beside it stands what this account's agents keep to,
  its `context_tokens`, where that is less. Accounts warns when `context_tokens` is more than the server takes: a long
  conversation would be refused by the server instead of shortened by the program first.
- The agent is told, beside where it runs, whether helpers it starts, and the agents of other tasks on the same
  server, run beside it or take turns with it. What it does with that is its own judgment and your notes; Workroom
  forbids nothing.
- When a task's turn starts while other tasks' turns already use all the server answers at once, the task says so
  once, naming them: its agent takes turns with them, so it will be slower than usual. Tasks of another organization
  are counted, not named.

To let the agents of one server run side by side, start it with more slots. With llama.cpp, `--parallel N` with
`--kv-unified` keeps one pool of room that every slot draws on, so one agent can still use most of it; without
`--kv-unified` the room is split evenly, `--ctx-size` divided by N. Size the pool for all of them together: when the
agents together fill it, a llama.cpp build of December 2026 ends every request that was being answered with a context
error, not only the largest.

### When your model server is off

A server of your own is restarted for another model, its computer sleeps, its tunnel falls. Work that needs it waits and
goes on by itself:

- **Before a turn starts**, Workroom asks the server whether it is there (`GET /v1/models`, no more). While it is not,
  the turn waits in [the line](#how-many-turns-run-at-once), and the task says "Waiting for its model server". That is
  so for a new task, your message, a step of a workflow and a quick chat; a team chat goes on without that agent.
- **A turn that the server cut** starts again once the server answers, with what you asked, in the same conversation.
  Your messages come after it, and you are not told that it failed. After three runs of one request that each ended
  with the server off, it is left to you: the request itself may bring the server down.
- **Workroom asks again** after 15 seconds, 30 seconds and then every minute, only while something waits.

Off means that nothing listens at the address, that the connection is ended with no answer (a tunnel whose other end is
gone), or that the server says it can't serve yet (502, 503 while it loads its model, 504). A server that refuses the key or
doesn't know the model is there: waiting would not help, and the turn fails with its reason. An `https://` server
whose certificate doesn't hold is there too. A server that just says nothing for three seconds may be busy, so it holds no start back;
after a failed turn it is asked three times.

You can take the task out of the line, or give it another account: it goes on there at once. With `agent.fallback` it
goes on by itself with a listed account on another model server of your own. It never goes to a provider's account by
itself for this: the list is for usage limits, and your work stays on your own servers until you move it. An account with a provider's key is not asked.

### How many turns run at once

By default as many as you start. Two limits, each off until you set it (Settings, the agent's part), make the rest
wait in line:

- **On an account or model server**, `agent.turns_at_once`: an account's id and a number, such as `qwen=1, claude=3`.
  Every turn on it counts, one that only reads too. Accounts on one model server of your own (with no key) share its
  room, and the smallest of their numbers holds.
- **On this machine**, `machine.turns` (how many turns) and `machine.free_memory` (how many GB must stay free). A turn
  that only reads does not count and never waits for these: it builds nothing. One that [tries things in a
  copy](workflows.md#a-step-that-tries-things) may build, so it counts and waits. With a memory limit, turns start
  one after another, 15 seconds apart at least, so that each has taken its memory before the next is let in.

One turn alone always starts, whatever memory is free, so none waits for ever for memory that other programs hold:
while no turn that counts on this machine runs, the first in line starts. The pause of 15 seconds stays, and a limit by
number, on an account or on this machine, holds whatever runs. When the first in line has waited for memory for more
than ten minutes, its task says once how much must be free, how much this computer reports as free, and where the
setting is. The number is only what the computer reports: some graphics drivers keep memory until a program asks for it,
and more is free then than was reported before.

There is one line for everything that starts a turn: your message, another agent's, a workflow's step, a
schedule, a failed check sent back, the coordinator, and a turn a restart cut (which keeps its place, and is put first
where it must wait). Behind what was put first, work that is under way goes before new work: a turn of a task that has
not begun counts as having come two hours later than it did. So a small mend after a review does not wait behind tasks
nobody has started, and a new task is not passed by what comes two hours after it or later. Otherwise the oldest goes
first. A task is under way once a turn of it kept a commit, or one that could change files ended well, and also when it
has work that could not be kept yet or has been in a step of its workflow twice. One that was only sorted or planned by
a step that reads is new, and so is one [begun from an earlier message](#starting-a-new-task-from-an-earlier-message) until
its own turns say otherwise. The time a turn is held counts too: new tasks that waited for hours, for the reset of a plan
you keep a part of or in a paused project, go before a mend that comes after that.

A turn may pass one that waits for another limit; those that wait for the same one go in the line's order. The next starts by itself when a turn ends, when you change a limit, or when memory comes free. The line
survives a restart, and starts nothing while Workroom waits to restart.

The task, the lists and the board say where it stands ("Waiting for room: 2 ahead of it") and what it waits for. On the
task or its card you can let it go first, start it now anyway, or take it out of the line; Stop and Discard take it out
too. A message you take out of the line is kept in the task and not sent. Of several, the first on the page goes when the
place comes. What a message that took a finished task up again has to tell its agent (how its branch stands now) goes with
the first message that is sent after all, once. A workflow's step that waits for its
account's usage limit says "resting until" and has none of these buttons, nor has a turn that the limit cut. A turn that
you started and a message you wrote keep them, and the line says until when the account rests. A paused project, [a paused
agent](#pause-an-agent), or an account that rests after its usage limit, keeps its tasks' places and holds up nobody behind them; nor does a turn that a restart cut while
its account rests, or while its project's folder can't be read (a drive that is not connected, say): that turn goes on by
itself once the folder is back and there is room, before newer work. A turn that waits for your answer still runs, and keeps its room until you answer or stop it. A budget is asked when the task's turn
comes, and refuses it then as it would any start.

Quick chats, team chats and a project's coordinator never wait for room, though they do wait for an agent you paused (a turn of the coordinator's own may wait for [the
part of a plan you keep](#keep-part-of-a-plan-for-yourself)), and do not count on the machine. An answer to an
agent's question goes into the turn that asked, which has its place already. A task's helpers (subagents) and the
project's check are not turns, and are not counted.

### Keep part of a plan for yourself

Agents that work in the background can use a subscription up before you sit down to use it. "Keep part of it for me" on
an account's row on the Accounts page (`agent.keep_for_me`, such as `claude=20`; off until you set it) keeps the last
percent of its plan for you. It holds for each limit the program tells of by itself: five hours, a week, a month. Once
one of them is used that far, turns you did not ask for wait in the line above, also where no other limit is set, and
start by themselves when it resets. The task says so, with the account, the limit and when it resets.

| Waits | Goes ahead |
|---|---|
| a workflow's step that follows another turn, a schedule, a webhook | what you write in a task, a chat or a team chat |
| another agent's message, a coordinator's own turn and the tasks it starts | what you start or move by hand, with the first turn that sets off |
| a failed check sent back to its agent | a side question; a task you gave to two or three agents |
| a task you set to start once others are finished | an Update you press, and what its agent combines after you pressed Finish |

A task made and started through the API or with `workroom task` counts as yours, whoever runs that script. A turn that
runs is never cut, and one that a restart cut goes on. One that the account's usage limit cut is looked at anew when it is
to start again.

You can let a held turn go with "Start it now anyway". A message you write to a task whose own turn is held lets that turn
go too: it comes first, then your message, and both use the part you kept. An agent that writes to a held one is told
until when it waits.

- **A limit holds only the turns that draw on it.** One model's own limit holds the turns on that model, and those of an
  agent whose model Workroom does not know (it runs its program's default). Copilot's completions, and a limit that
  does not say what it is for, hold nothing.
- **It needs the program to say how much is used**: [Claude Code, Copilot CLI and Antigravity CLI](#api-keys)
  do. For an API key, a model server of your own, or a program that was asked and has not answered yet, nothing is held
  back; the Accounts page says so beside the number.
- **It is not exact.** Before a turn that may be held, the program is asked again when its last answer is more than five
  minutes old; your own turns never wait for that. Between two answers several turns can start, and those that run go
  past the mark. While a limit holds turns the program is asked once an hour at most, and again when it has reset.
- **What was said last holds until the limit resets**, over a restart and while the program cannot be asked; a limit
  that gives no reset time holds for a day at most. After the reset the program is asked once more, and where that fails
  nothing is held. A changed number counts at once. A sign-in made on the Accounts page, another login folder and a
  sign-out end what the account held. A sign-in you make in a terminal is seen when the program next answers.
- **Held turns wait for their own account**, also where you listed others in `agent.fallback`. An item that was moved
  because its account rests is held by the part you keep of the new one.
- **Or they go on with your next account** (`agent.kept_goes_on = "on"`; off by default): the next of `agent.fallback` that
  can take the turn and is not past its own kept part, in a new conversation, or the one the agent wrote the work in there. So
  does a coordinator's own turn. The item, its agent and the record (`task.runs_as`) say why, and it stays there. With no such
  account it waits. One you pay by use costs money. Work on a model server of your own never leaves it for this. What you write
  meanwhile, and "Start it now anyway", use the item's own account. An account is passed over, until the turn starts, leaves
  the line or Workroom restarts, when its own budget is used up, it is not offered any more, its program or key is missing, or
  it rests. Any other refusal (a project's budget, no sandbox) stops the step for you, and what you wrote stays with the item.

### Heavy commands wait for each other

An agent that thinks and writes needs almost nothing of the machine; a command it has run may fill it. So the heavy
commands have a line of their own, whatever they do: a project's check and its setup (when they run on this machine,
not in the project's CI), the command that writes its made files again, a check or quick check an agent runs with
`run_check`, and a workflow's command. While one goes, the next starts only when the machine has room:

- **Memory**, `machine.command_memory`: so many GB must be free. When you set nothing it is a quarter of the machine's
  memory, at most 8 GB. A command takes its memory only after it has started,
  so for 15 seconds each one that has just started counts as still needing as much: two never start on the same free
  memory.
- **Number**, `machine.commands`: how many big commands go at once. Off until you set it: a number cannot tell what a
  command takes.
- **A setup that is known to be small** needs less. It is the same command each time, so Workroom looks at how long it
  takes and the most memory it holds. When its last runs (up to five) all went well with little, the next needs half as
  much again as the most of them, at least 1 GB, beside what is to stay free (`machine.pause_below`). It takes none of
  the places of `machine.commands` and goes past bigger commands that wait; as many small ones go at once as big ones.
  A first run, a changed command, one that grew past what it was let in with, and one that may need more than 2 GB or
  2 minutes wait as any other. Workroom forgets these numbers when it restarts. When you set `machine.command_memory`
  yourself, your number holds for every command.
- **The program that reads your files for a check [in your own words](quick-check.md#one-made-from-your-own-sentences)**
  is Workroom's own and was measured, so it is small from its first run on: it needs 512 MB beside what is to stay free,
  and does not wait until a big command that has just started has taken its memory. It is held to those 512 MB: when it
  takes more, it is ended and made once more as a big command, and so is each run after it until one needed no more
  than that.

Behind all of them stands the [build made ready for new tasks](ready-build.md): whatever joins the line goes before it,
until it has waited for five minutes. An agent's `run_check` of a command that surely only reads, such as `ls` or
`git log`, takes no place and starts at once.

One command alone always starts, whatever is free, so none waits for ever for memory that other programs hold. With
nothing set and memory free nothing waits. The rest wait oldest first and start by themselves, within a second. A wait
uses none of the time a command may take. The task says which command waits, its place and what for ("The project's
check waits for room: 1 ahead of it"). An agent whose `run_check` waits is told at once and can go on with other work;
a run that still waits when its turn ends, or when you stop it, is not made. Stop also ends the wait of a setup, of a workflow's
command and of the command that writes files again (the Update or Finish it was for then changes nothing), and finishing
or discarding a task ends its check's. A restart that waits lets any of these that waits have its turn first; one that
cuts treats it as one that ran.

**A restart you ask for keeps the order.** The line ends with the program, so its order is written down as Workroom
restarts (from the page, or with `workroom service restart`), and the start puts it back: for half an hour each
command's place is marked, and the task's next command of the same kind (its agent's check, say) stands there
again, before everything that waits and came after the start, with the time it has waited since before the restart.
A marked place holds nobody back: when the machine has room, whoever asks goes, so it never stands free for a
command that may not come. After a stop that Workroom was not asked for (a crash, the machine going down, a
`systemctl restart` by hand) nothing is kept, and the line begins anew.

**A command that a restart cut is waited for the next time.** A restart waits some minutes for the commands that run
(ten unless you change it), then cuts what still runs. A check that takes longer than that would be cut by every
restart, and where updates come often it would never end. So Workroom remembers which commands a restart cut, and the
next restart waits for the task's next command of that kind until it has ended by itself: up to an hour from
when that command got its place on the machine, also where a check may take longer, and half a minute more for
what follows its end. The line under the top bar says so, and until when. Only that command is waited for longer;
whatever else still runs when it has ended is cut, half a minute later at the most. A check that ends sooner than
the cut one had run does not make Workroom forget the long one. When a check as long as the cut one has come to
its end, or a restart waited that long and had to cut it all the same, the next restart waits its usual time
again: a check that hangs is cut by the restart that waited for it, and the one after that does not wait for it.
While a restart waits, no new turn and no new check starts, so the longer wait is also a longer pause for
everyone: "Restart now" still restarts now. After a stop that Workroom was not asked for nothing is
remembered.

What an agent runs in its own shell does not wait. Workroom sees such a command only when the agent program asks to run
it, as a line of text that does not say whether it is heavy, and many commands are never asked about. The memory it
takes counts, so the next command of the line waits for it when another goes; and the agent is told to use `run_check`
for anything heavy whose result it needs and not its files. When such commands fill the memory all the same, they are
paused, as the next part says.

### The time an agent counts in

An agent's program is started with `TZ` set to the name of the time zone Workroom counts in, such as `Europe/Berlin`:
the one in Workroom's own `TZ`, or else the computer's. So "today" and "tomorrow" are your days. After a change of the
computer's zone this holds from the next turn, a few minutes after the change. Where the zone has no name, or
`/usr/share/zoneinfo` has no file for it, nothing is set, and an agent in a sandbox counts in UTC.

An agent's own commands use your zone: `date`, `ls -l`, times in logs, and the offset of a commit it makes itself. In
a sandbox, the project's check, the quick check, the setup and a workflow's commands count in UTC, so that a check gives
the same result on every computer. A test that counts on one zone without saying so can therefore pass for the agent and
fail in the check, or the other way round: the check is what decides, and `TZ=UTC` in front of a command gives the
check's clock. [Without a sandbox](#without-a-sandbox) a check sees the computer's clock.

The zone's name says roughly where you live, and what an agent sees can reach the maker of its model: to keep it back,
start Workroom with `TZ=UTC` (an agent without a sandbox can still read it from the computer).

### How long a command may take, and how much memory

Two limits hold for one command. Both follow your machine and your projects, and both can be changed or switched off:

- **Time**, `machine.command_minutes`: how long a project's check, its setup, the command that writes files again or a
  check an agent runs with `run_check` may take before Workroom ends it. An hour when you set nothing; 0 for as long as
  it takes. A check in the project's CI may run as long: its wait for a free machine, or for other runs to go first,
  does not count, and is given up after six hours. Time in line, and time paused, does not count. An agent's own
  run is also ended when it has written nothing for 10 minutes, since nobody watches it. A workflow's command has a time of its
  own, in the workflow ([workflows.md](workflows.md)).
- **Memory**, `machine.sandbox_memory`: how many GB one sandbox may hold, that is an agent with the commands it runs, or
  one check, setup or workflow's command. What takes more is ended by the system. When you set nothing it is half of the
  machine's memory, at least 4 GB, and at least 8 GB where the project's check may start sandboxes or browsers. 0: no limit.
  It is a ceiling, not memory set apart. On a machine where something else needs its memory, such as a model server,
  set a lower number. It needs systemd; without it there is no such limit.

### How big a folder an agent can work in

An agent works in a copy of the project, not in your folder, and so does a check. What such a copy may hold follows the
project and the disk:

- **When you set nothing**: the project's own size, that is what its last commit holds, and 4 GB more for what is built
  beside it. So a project of 30 GB works as one of 30 MB does, and old builds do not pile up in the copy. At most a tenth
  of the disk with Workroom's data, but never less than 4 GB.
- **`machine.copy_size`**: the most GB, builds included, in place of all that. Set it when a project is bigger than a tenth
  of the disk, or when its builds need more than 4 GB, so that they are kept from one turn to the next. 0: no limit.

A copy may also have 200,000 files and folders more than the project itself, or more of them where the size you set
leaves room for more than 4 GB beside it, and never more than 2,000,000. A copy
that is too big is made smaller first: Workroom clears old build files, as [architecture.md](architecture.md) says. When
that is not enough the agent can't start, and the task says what is big and what helps.

A task takes the room of its copy, its agent's sandbox and its check, so a big project needs its size two or three times
on the disk. Where the disk has too little left for the copy of a project of more than 4 GB, the task
does not start, and says so.

### Commands pause while memory is short

The lines above decide what may start. What has started may still grow, and a computer whose memory is full stops
answering, or ends programs at random, yours among them. So Workroom looks at the free memory while agents or its own
commands run. When it falls below a floor, commands that hold a lot of memory stand still where they are, one after
another, until there is room again. Nothing is ended and nothing is lost: a paused command goes on where it stopped.

- **The floor**, `machine.pause_below`: so many GB must stay free. When you set nothing it is a twentieth of the
  machine's memory, at least 1 GB and at most 4 GB. 0 switches the pauses off.
- **What is paused**: Workroom's own heavy commands first (a check, a setup, a workflow's command), then what agents run
  from their shell, whatever program it is. Of each the newest first. The oldest that works is never paused, so
  something always gets done. The agent itself is never paused, nor any program Workroom did not start.
- **When it goes on**: when half as much again as the floor is free, the one that waited longest first; or when nothing
  else works any more; and after 5 minutes in any case.

When a pause lasts longer than 5 seconds, the task says so, and says when the command goes on. A pause uses none of the
time a command of Workroom's own may take, and is no silence of the agent (`agent.quiet_minutes`). An agent program's
own time limit for a command does go on during a pause: Claude Code lets a command that takes longer than 2 minutes go
on in the background and hears of its end all the same, but a limit the model set itself may end one that was paused.
Stop works on a paused command as on any other. The pauses need Linux 5.3 or newer; on an older one Workroom says at
its start that it makes none.

### Room on the disk

What the test runs of a task's agent build is kept, so that the next run builds only what changed. That can be gigabytes
for each open task. So that a disk does not fill with files that can be made again, Workroom removes them by itself:

- **When there is too little room**: `machine.free_disk` says how many GB are to stay free. When you set nothing it is a
  twentieth of the disk, at least 5 GB and at most 20 GB, and never more than a quarter of it. While less is free, Workroom
  removes what it kept for the task that has been still the longest, then the next, and stops as soon as there is enough.
  A task must have been still for an hour; the less room is left, the shorter, down to ten minutes when half of it or less
  is left. 0 switches it off.
- **When Workroom starts**: what test runs left that its own end cut off, also of a task that is at work. Such a run is
  not continued, so nothing needs those files.
- **When nobody has worked on a task for a while**: after `machine.builds_days` days (7; 0: never), also with room left.
- **When a task has ended or was archived**: at once, or at the next daily look when Workroom was stopped in the middle of
  a run. The copy of a finished task that stays for a file that is in no commit keeps that file. Its build folders are
  moved out, kept for one day, and deleted after it; until then a button in the task puts them back.

Apart from what a cut-off run left, a task that works, is being checked, waits in a line or is acted on by its
workflow is never touched. What goes is only what Workroom's own runs made in Workroom's own data folder: not a task's
work, its branch or its conversation, nor what an agent has not saved yet. The next run in the task builds it again
and takes longer. The task says in one line what went and how much, and so does the record (`builds.cleared`).

When there is still too little room, a new task says so before its agent starts: how much is free, and which tasks of its
organization hold the most, each with a button that removes the build files there, those in the task's own copy of the
project too (`POST /api/tasks/N/clear-builds`). Those are only folders that git ignores and that a known tool made and
makes again with no network. They are deleted whole and at once, also a file that you put inside one yourself. It is said
once a day in each organization, and at every start once less than half of the room is free. Where only tasks of another
organization hold something, it is said only then, and none of them is named. The new task starts all the same.

The room is for the next few builds, not a share of the disk to keep empty: many a laptop's disk is nine tenths full for
good. Gradle and GitHub, too, drop a build nobody used for 7 days.

### API keys

An account can have an API key in place of a login: a provider's, or the key of a gateway of your own. The agent
program still runs in the sandbox, and the key never goes there. Anthropic's key runs Claude Code; every other
provider's runs Model only, Workroom's own agent, so nothing needs installing for it.

```
[accounts.api]
kind = "claude"
label = "Claude API"
api = "anthropic"

[accounts.openai]
kind = "model"
label = "OpenAI"
api = "openai"
model = "the-model-you-want"

[accounts.gateway]
kind = "claude"
base_url = "https://llm.example.org:8443"
key_header = "authorization"
model = "my-model"
```

| Provider (`api`) | Where requests go | The key's header | Program | Chat API path |
|---|---|---|---|---|
| `anthropic` | `https://api.anthropic.com:443` | `x-api-key` | Claude Code | (Messages API) |
| `openai` | `https://api.openai.com:443` | `authorization` | Model only | `/v1/chat/completions` |
| `gemini` | `https://generativelanguage.googleapis.com:443` | `authorization` | Model only | `/v1beta/openai/chat/completions` |
| `openrouter` | `https://openrouter.ai:443` | `authorization` | Model only | `/api/v1/chat/completions` |
| `groq` | `https://api.groq.com:443` | `authorization` | Model only | `/openai/v1/chat/completions` |
| `mistral` | `https://api.mistral.ai:443` | `authorization` | Model only | `/v1/chat/completions` |
| `deepseek` | `https://api.deepseek.com:443` | `authorization` | Model only | `/v1/chat/completions` |

A new provider is a new row (`agent/src/server.rs`, `APIS`). A place of your own under another address is `base_url`
with `key_header`: HTTPS only, a host and a port and nothing more, as for a local model. With `kind = "claude"` it is
asked in Anthropic's Messages API, with `kind = "model"` in the OpenAI chat API at `/v1/chat/completions`. With
`key_header = "authorization"` the key is sent as `Bearer KEY`; any other header takes the key as it is. `model` is
optional for Claude Code, which then asks for its own models, and needed for Model only, which has none of its own.

Refused: `api` with `base_url` or `key_header` (one names the place, or the other two do); either with `login_dir`
(a sign-in is never sent beside a key); a plain `http://` address with `key_header`; a header that says how a
request is sent (`host`, `content-length`, and the like); a kind other than the provider's program; Model only with
no `model`. Two accounts
may name the same provider: each has a key of its own.

**Giving it the key.** Never in the settings file, and never as an argument of a command, where the shell's history
and the list of processes would hold it:

```
workroom config account api key            # asks, without showing what you type; or pipe the key in
workroom config account api key status     # whether one is set, when, for which place, its last four characters
workroom config account api key remove
```

or `POST /api/accounts/ID/key` with `{"key": "..."}` and `POST /api/accounts/ID/key/remove`. A key is one word of 8
to 512 printable characters.

**Where the key is.** In one file, `keys/ID.json` in Workroom's data folder, which is outside every sandbox and
which no tool folder may meet. The folder is yours alone (mode 0700) and so is the file (0600). Before each use both
are looked at: a link in place of either, another owner, or a mode that lets anyone else in, and the key is not
used; the list of accounts and `workroom doctor` say why. It is plain text on your disk, as a program's own sign-in
file is. The system's keyring is not used yet.

It is in no other place. Not in the settings file. Not in the record, which says that a key was set or removed
(`account.key.set`, `account.key.remove`), by you, for which place and header, with its last four characters. Not in
an answer of the API, the one that sets it included: `GET /api/accounts` gives `key` as `set`, `usable`, `set_at`,
`host`, `port`, `header` and `last4`. The last four characters are given only for a key of 20 characters or more.
Not in Workroom's database, a session's folder, or anything Workroom prints.

**The key is bound to one place and one header.** The file says which host, port and header the key was set for,
and the key is given out for exactly those. Change the account's `base_url`, `api` or `key_header`, by the page or
in the file, and the account has no usable key until you set it again: a changed address cannot send your key
somewhere else. "Before you start" asks again after such a change too.

**How a request gets it.** Claude Code is started as for a local model: `ANTHROPIC_BASE_URL` is the sandbox's own
address (`http://127.0.0.1:8080`), `ANTHROPIC_AUTH_TOKEN` is a placeholder that says what it is
(`workroom-placeholder-the-key-is-added-outside-the-sandbox`), and no key variable is set. The program speaks plain
HTTP to that address. Workroom's proxy, outside the sandbox, opens the TLS connection to the place itself, checks
its certificate, and rewrites the head of each request: `Host` names the place, the key's header is set, and what
the program sent as `Authorization`, `X-Api-Key`, `Proxy-Authorization`, `Upgrade` or under the key's own header is
taken out. The answer goes back as its bytes arrive, so a streamed answer streams.

- A task on it reaches that one place and no other: its network list is empty, there is no tunnel, not even to the
  place itself, and a request that names a place is refused as always.
- No sign-in file is shown to it, the default login's neither.
- The key is read when a connection opens. A key you change or remove is used, or gone, from the next connection
  of a task that is already running.
- A task of an account with no usable key does not start, and says how to set one.
- Certificates are checked against this machine's certificate authorities (the system's store). Nothing switches
  the check off. For a gateway signed by an authority of your own that the system does not know, start Workroom with
  `WORKROOM_EXTRA_ROOTS=/path/to/authorities.pem`: the certificates in that file are trusted as well. It only adds;
  it is a deliberate way in, also used by the tests, and `workroom doctor` says every time that it is set and which
  file it names. (The system's store is found as OpenSSL finds it, so `SSL_CERT_FILE` and `SSL_CERT_DIR` put
  another in its place; `workroom doctor` says when either is set.)
- Usage is `known: false` with why: no request says what is left of a key's budget without an administrator's key
  or spending from it, and Workroom sends the key only with a task's own requests. Look on the provider's own page.

**What this does not do.** The agent cannot read the key, and it can still use it: any request it sends to that one
place goes out with your key, so it can spend what the key allows there, on any model and any endpoint of that
place the key reaches. Give such an account a key with a spending limit, and one made for this use, which you can
revoke by itself. A place that sends a request's headers back in its answer (a debugging gateway, an echo service)
would show the agent the key: `TRACE` is refused, but answers are not read. And removing a key here does not end
it: revoke it where it was made.

What was tried: with a stand-in program and a stand-in provider over TLS (`make test-flow`), the provider receives
the key and not the placeholder, a streamed answer arrives event by event, and the stand-in program finds the key
nowhere in its environment, in any process it can see, or in any file it can read. No real provider has answered a
task yet, and Claude Code itself has not been run this way against Anthropic's service.

Accounts are listed and changed over the API, and each change is in the record, by the person:

| Request | What it does |
|---|---|
| `GET /api/accounts` | Every account, the default logins included: id, label, kind, whether the program is found and its version, the login folder written from the home folder, `signed_in` (`yes`, `no` or `unknown`; `none` for a local-model account and for one with an API key), `expires` where Claude Code gives it, the sign-in command, `base_url`, `model`, `context_tokens` (a number, or null when not set) and `runs_on` (the computer it runs on, as the person named it) of a local-model account, `wants_password` (true or false), `key_unencrypted`, `api` and `key_header`, `key` (what is told of the key, or of a local-model account's password, never the key itself) of an account with an API key or a password, `args` and `egress` of a named ACP profile (its sign-in file is `sign_in_file`), `usage` (below), whether it is a kind's default, and whether a task can choose it now. Beside them, `kinds`: what Workroom knows of each kind, as `GET /api/agent-programs` gives it too: `ways` (`signin`, `key`, `server`), `movable_login` with `login_dir_variable` and the usual `login_dir`, `needs_model_server`, and `program`, its usual name (null for `acp`) |
| `POST /api/accounts` | Add one: `{"id", "kind", "label", "login_dir", "program", "base_url", "model", "runs_on", "wants_password", "api", "key_header", "context_tokens", "args", "egress", "login_file"}`, `context_tokens` a number. A `key` sent here is not taken. With no `id`, one is made from the label, with a number at its end when that is taken; an `id` you give that is taken is refused. An id that a removed account left in use (an item not merged or discarded, or a named agent, names it) is refused, whatever the kind: a new account under it could resume the old program's conversations |
| `POST /api/accounts/ID` | Change one; a key left out stays as it is. A change of its `kind` (or an `acp` account's `program`) while an item not merged or discarded runs as it or has a conversation of it, or a named agent names it, is answered 409 with what uses it and `api.switch` (`users`, `from`, `to`): the new program cannot pick up the old one's conversations. Sent again with `"fresh": true` it is made, unless one of those items is working: each item forgets its conversations of the account and its next turn starts a new one (`session.started_afresh` in the record, and a note on the item). The page offers that as Switch anyway, or a new account for the other program beside this one |
| `POST /api/accounts/ID/remove` | Take one out of the file, and out of `agent.kinds` and `agent.keep_for_me` there. The login folder is not touched; a key kept for it is removed. Refused while the environment's `WORKROOM_AGENT_KINDS` names it, which Workroom does not change |
| `POST /api/accounts/ID/key` | Keep the key of an account with an API key: `{"key": "..."}`. The answer says what is told of it, not the key. Also for the key of a local-model account with `wants_password`: its server is asked at once, and `usage` and `said` say whether it accepts it |
| `POST /api/accounts/ID/key/remove` | Take the key away |
| `POST /api/model-servers/find` | Look for [model servers](#local-models) on this machine: `servers`, each with `base_url`, `program` (null when it does not say), `password` and `loading` (true or false), `models` (`name`, `context`, a number or null, `said_once_loaded`, true when it says the size only once the model is loaded, and `cloud`), `total`, how many there are to pick from (`models` holds at most 500), and how many are left out: `unnameable` (a name no account can hold) and `embeddings` (they only help a search). With `{"base_url", "password"}` (the key), or `"account"` for the key kept for it, the server at that address is asked alone; the address may be written as a person types it (`HOST:PORT`), and `said` has the words for them where there is no server, or where it wants a key that is not sent to it. `unencrypted` is true where the person can let it go: asked again with `"key_unencrypted": true`, as `try` can be too, it is sent, and an account has `"wants_password": "unencrypted"`. Nothing is saved |
| `POST /api/model-servers/try` | Ask a model one short question with a tool: `{"kind", "base_url", "model"}`, and `password` (the key), or `account` for the key kept for it. The answer has `works` (true, false, or null when it is not known), `result` (one word), `said` (the words for a person) and `context` (the size the server says now, or null). It can take two minutes, and ends when the connection it was asked on is closed. With three under way another is refused (429). Nothing is saved |

`POST /api/accounts` takes `"offer": true` as well: the account is then named in `agent.kinds` in the same write, as
the Accounts page's Add does unless "Offer it for new tasks" is switched off, the way most tools list a login once it
is added. `POST /api/accounts/ID/offer` with `{"offer": true}` or `{"offer": false}` puts a login in `agent.kinds` or
takes it out, as the page's "Offered for new tasks" switch: a kind's own login by the kind's word, an account by its
id. It is a change of the setting (`settings.set` in the record), and "Before you start" asks again when it widens
what runs. The agent every project runs is always offered, and is refused here (409). A task already made keeps its
account either way. The list of accounts says `always_offered` for that one. Its `offered` is true too where a
project's own settings run the login (its `agent.kind`, or its own `agent.kinds`); `in_agent_kinds` says whether
`agent.kinds` names it, which is what the switch shows and changes, and `offer_switch` whether there is a switch at all
(not for the agent every project runs, nor for an ACP agent's login, which the switch cannot name).

`POST /api/accounts/ID/keep` with `{"percent": 20}` keeps the last percent (1 to 99) of each limit of the account's plan
[for you](#keep-part-of-a-plan-for-yourself), and with `{"percent": null}` nothing: a change of `agent.keep_for_me`. The
list has it as `keep`: `percent`, and `reports`, whether the account says now how much of a limit is used.

`usage` is what the account says of its own use, asked when the list is asked for. It always has
`known`; when that is false, `why` says so in words, and nothing is guessed.

| Account | Asked | Kept |
|---|---|---|
| Claude Code, with a sign-in | `claude auth status`, with the account's folder set; when it is signed in, also a `get_usage` control request on its standard input (seen with 2.1.354), with no prompt and no model called | `signed_in`, `method`, `expires`, and `quotas`: the 5-hour and weekly limits and every other limit in the list a newer version sends (one model's own, "Weekly limit, Fable"), each once, as `name`, `used_percent` and `resets`. A limit Workroom does not know is named in words from its label or kind; one that does not say how much is used is left out. When it does not say, `plan_why` says why |
| Antigravity CLI | `agy usage --json`, from version 1.5.22 on; an older one is not asked | `quotas`: for each group of models and window, a `name` that says both ("Gemini, weekly"), `used_percent` and `resets`. The account and everything else in the answer are dropped. The answer's shape was not seen from a real program yet: in an answer without groups the reader goes by the names of its fields, and keeps the numbers it finds (`used`, `limit`, `remaining`, or the same as a share) |
| A local-model account | `GET /v1/models` on its server, from this machine, for at most 3 seconds | `server_answers`, and the `status` of the answer; from a list in an answer of 2xx, `models` (the names it lists, at most 50) and `model_listed` (whether the account's model is one of them). An HTTPS server is not asked (this check speaks no TLS): only `connects`, whether its port takes a connection |
| An account with an API key | Nothing: no request says what is left of a key without spending from it | |
| Copilot CLI, when it is signed in | `account.getQuota`, a request of the JSON-RPC its own SDK speaks to it (`copilot --headless --stdio`, seen with 1.0.128; its maker calls it experimental), with no prompt | `quotas`: the monthly allowance, chat and completions, each as `name` with `used_percent` or `unlimited`, and `resets`. Only a percentage is told: the answer does not say whether its numbers are premium requests or AI credits |
| Another ACP agent | Nothing: Workroom knows no way to ask it | |

To say how much of a plan is used, Claude Code and Copilot CLI run outside any sandbox, with your sign-in, and ask
their maker's server, as when you start them in a terminal; Claude Code is started with none of your hooks, plugins,
MCP servers or tools. Like any session of yours, the program may renew its sign-in to answer: a running turn of Claude
Code is shown the new one. The shapes of their answers are from the programs' own descriptions; a signed-in answer was
not seen from a real program yet, and one Workroom cannot read is shown as not known.

A quota that not every turn of an agent draws on says so in `for`: `{"model": "Opus"}`, or `"none"` where no turn does or
the answer does not say. `no_limits` is true when the program answered that there is nothing to tell.

A program is asked how much of its plan is used at most every five minutes, and only while the list is asked for or a
turn may be held for [the part you keep](#keep-part-of-a-plan-for-yourself). When a turn of an account ends, what is
kept of that account's plan counts as out of date: an open Accounts page reads the list once and the program is asked
again in the background, at most once a minute for each account. A turn that ended within that minute still gets a
newer number once the minute is up, while the page keeps reading every three seconds; with no Accounts page open, a
turn's end starts no program. The part you keep still goes by the five-minute age alone, so many turns do not each wait
for the program before they start. When
it cannot be asked, its last numbers stay for up to a day, without those of a window that has started again since:
`as_of` says when they are from (Unix seconds) and `plan_why` why there are none newer. After each failure in a row the
next ask waits twice as long, up to an hour. `asking` is true while it is being asked again (or waiting out the minute
after a turn ended). "Check again" on the page
(`?fresh=1`) asks at once, and so does the page by itself when a program's sign-in, update or install there has ended:
of the programs only (`?fresh=programs`), not of your model servers. When an Antigravity CLI turn ends (`end_turn`) on
a single line of at most 300 characters starting with "⚠", Workroom also asks `agy usage --json` at once, whatever the
age of the last answer.

A running turn of Claude Code says how much is used too (`unifiedWindows` in its `rate_limit_event`), and the open page
shows it at once: "A task's turn said at 14:05: Weekly limit 63% used". It is of the limits the turn names, often the
weekly one alone. It comes from inside the task's sandbox, where its agent could make it say anything. So it stands
apart from the program's own numbers (`given` says when those are from), in `from_turn` with its time (`at`) and
`quotas`, and only until the program gives newer ones.
It is only shown: it neither holds nor lets go a turn for the part you keep, and has no program asked. Only the 5-hour
and the weekly limit are taken, with a share of at most 200% and a reset time such a limit can have. It is in memory
only, and a new sign-in from the page takes it away.

Workroom reads no sign-in file or token for this. How much of each limit was used last is kept in the database, for one
thing: the part of a plan you keep for yourself. No task leaves its account because a quota is used up.

The same list is asked for when a local-model account is added, or its server or model is changed. A model the server
does not list is said then, with the models it does list (`model_check` in the answer: `{"model", "listed": false,
"offers"}`), and the row says "Model not listed". The account is saved as typed all the same: llama.cpp's server
answers whatever model name it is asked for, and some servers load a model only when it is asked for.

What your own turns used is another thing: Workroom keeps what each program reported for every turn (tokens, and a
cost where the program names one), and you can set limits on it for an account, an organization, a workspace, a project, a workflow or
each item. That is in [budgets.md](budgets.md).

`workroom config` reads and checks these tables with the rest of the file, and changes the keys of an account that
is there already, one at a time:

    workroom config account local list
    workroom config account local get context_tokens
    workroom config account local set context_tokens 131072
    workroom config account local unset label

A change is saved only when the whole file passes the checks it is read with; a value they refuse (`context_tokens
= 10`, a `base_url` with a path) leaves the file as it was and ends with 1. An account's key is never written in
the file: `set key` and its other names are refused, pointing at `workroom config account ID key` (above). A new
account is made in a text editor (`workroom config path` says where the file is), over the API, or in the page's
Accounts view, which lists every account with its sign-in, key or server and what it reports, adds, changes and
removes them through the same requests, signs a login in (below) or shows its command to run in your own terminal (it
asks for no password), and sets or removes a key in a password field (the key is not shown again). A running
Workroom reads the file again when it changes.

**Sign in, update and install from the page.** A login's row has "Sign in here" while it is not signed in, and
"Sign in again" and "Update" in its menu; a program that is not on this machine has "Install", where its maker gives
a one-line installer, or a link to its maker's page. Each runs the program's own command, from a fixed list
(`POST /api/accounts/ID/run` with `what` = `sign_in`, `update` or `install`), never words from the page:

| Program | Sign in | Update | Install |
|---|---|---|---|
| Claude Code | `claude auth login` | `claude update` | `curl -fsSL https://claude.ai/install.sh \| bash` |
| Antigravity CLI | `agy login --no-browser` | `agy update` | none: a link to its install page |
| Copilot CLI | `copilot login --device-code` | `copilot update` | `curl -fsSL https://gh.io/copilot-install \| bash` |

It runs on the machine Workroom runs on, outside the sandbox, as you, with Workroom's environment and the account's
folder variable, in a terminal of its own with no display, so it signs in as over SSH: it prints a link and a code,
and you open the link in your own browser. A dialog shows what it prints (the terminal's colour codes taken out, the
link as a button) and a line to type back what it asks: the code the browser shows (Claude Code, Antigravity CLI), or
Copilot's "Store token in plaintext config file? (y/N)" on a machine with no keyring. Stop ends it; it is stopped
after 15 minutes. What it prints stays in Workroom's memory (the last 400 lines, for an hour), never in the record or a
file; the record has `account.program_run` (what ran, for which account) and `account.program_run_end` (its exit
code). `GET /api/program-runs` and `/api/program-runs/ID` show runs, `POST /api/program-runs/ID/input` (`text`) types
a line, `POST /api/program-runs/ID/stop` stops one. One run of an account's sign-in (or update) at a time: asking again
while it runs gives the same run.

Not there yet: a key in the system's
keyring, a provider whose API is not Anthropic's, an account as the agent a whole project runs (`agent.kind` names a kind), and
a second login of Copilot CLI on a machine where it keeps its sign-in in the keyring, where there is no file to show.
None of this has run with two real logins: it is checked with a stand-in program (`make test-flow`).

## The Agents page

The page's Agents view shows each named agent of the open organization as a card (who it is, how it thinks, what it can
use, how it works on its own; [below](#named-agents)) with [how it has done](#track-record), and under them each program above with whether it is installed (found on `PATH`, and what `--version`
says), whether it is signed in, and the command that signs it in, to run in a terminal on the machine Workroom runs on:

| Program | How Workroom knows it is signed in | Sign in with |
|---|---|---|
| Claude Code | It asks the program: `claude auth status`. Only `loggedIn`, `authMethod` and `loginExpiresAt` are kept. | `claude auth login` |
| Antigravity CLI | It asks the program: `agy login --status`, which ends with 0 when signed in and 1 when not. | `agy login --no-browser` (prints a link; paste back the code the browser shows) |
| Copilot CLI | It cannot ask: Copilot CLI (1.0.128) has no such command. It reads the shape of the program's own state file, `config.json` in its folder: signed in when the file names a signed-in account (`lastLoggedInUser`, `loggedInUsers`) and a token entry for it under `authTokens` is there and not empty ("token in Copilot's own config file"); signed in with the "token in the system keyring" when the account is named and no token is kept in the file (a task's sandbox cannot reach the keyring, so the page says a task may not be signed in); not signed in when the file is not there or names no account. | `copilot login` (a device code when the machine has no display) |

Copilot's file is the one sign-in file Workroom opens, and only for its shape: a token's characters are skipped over as
it is read and never kept, the bytes read are overwritten with zeros, and the account's name is dropped. Every other
sign-in file is only looked for: that reads the folder, not the file.

What each program said is kept a short while, so the page opens at once: a version until the program's file changes,
a sign-in for 30 seconds or until its file changes, and what an account says of its use (`agy usage --json`, a model
server's `/v1/models`) for a minute, or five for how much of a plan is used, shown while it is asked
again in the background. "Check again", on Agents and on
Accounts, asks every program again and waits for the answers.

### Track record

An agent opened on the Agents page says first how it has done, over the last 30 days or in all; its card says it in one
line ("12 finished, 2 tasks sent back": how many came back, where the record says how many times too). Work done with no named agent has
the same record under "Work with no named agent", below the agents, one card for each login it ran as. It is not a
grade: the kind of work moves these numbers more than the agent does, so nothing is ranked and no share is worked out.

- **Tasks**: those it had a turn on, and how many of them are finished, dropped or still open. A task several agents
  worked on counts for each. Quick chats and team chats are not tasks. With the last 30 days chosen, a task with a turn
  of it in that time counts, whole.
- **Given beside others**: how often it had an attempt at [work you gave to several agents](#one-task-for-several-agents)
  and kept one of, and how often the kept one was its own: "Given beside others: 6 times, kept 4". Work of which you kept
  none is said beside it: "none was kept 1 time". The kept attempt counts as any task does. One that was not kept was
  compared, not dropped: it is none of the tasks above, and is not in "sent back" or "follow-ups" either. While the choice
  is open, an attempt is an open task; one you discard by itself before it counts as not kept at once. The two of a
  [trial of a suggestion](#try-it-first) are never tasks, and never count as given beside others.
- **Sent back**, each reason by itself: a later step of the workflow returned the work (an agent, the person, or the
  workflow by its own rule), the project's check failed on it, or the person had a finished task go on and it changed
  something. It counts for the agent whose work it was: that of the last turn that came to its own end. A turn that was
  stopped, cut by a restart, or refused because an account was used up counts against nobody. So does a check that fails
  on a commit no turn left, such as the newest version brought in. A reason that cannot happen in the work (no check, no
  workflow) is not shown.
- **Follow-ups**: the person's later messages. They are never part of "sent back": many are new wishes. What Workroom
  sends again itself, after a cut or a move to another login, is none.
- **Cost**: what the programs reported, with how many turns reported nothing, and for each finished task: the cost of
  its finished and dropped tasks, divided by the finished ones. With nothing reported it is not known, never 0. What the
  attempts that were not kept cost is said by itself, together with that of trials: it is in the total, and in no finished
  task's cost.
- The same for each program and model it ran as, and before and after the latest change of its instructions,
  [notes](#notes), program, model, thinking level, login, tools or mode (what it may do without asking). Whom it may
  message, and whose notes it may suggest, are not among them. A task worked on both before and after is in neither.
- The tasks themselves, to open: the newest 200.

What is not known is said, not guessed:

- The agent, its login and the version of its file are kept with each turn as the turn starts (`meter`), so a workflow's
  step that puts another agent on the task changes nothing about earlier turns. Turns from before that have an agent
  only where what is stored says it; the others are under "Agent not known". Each start fills in what is missing, so that
  goes for turns taken while a person had gone back to an earlier Workroom, too. Which version of its file such a turn
  ran with is not known. Turns from before Workroom kept a meter at all are not counted.
- Before Workroom counted all of an agent's use, costs were too low. Each turn now says that it was counted whole; an
  older one is taken as whole only where a stored line shows it. A task with even one other turn is in no cost but the
  one shown apart ("Apart from these").
- A file changed in a text editor has the date Workroom first saw the change.
- A removed agent's record stays, under "Agents no longer here". A new agent of the same id starts with none of it, and
  so does one in an organization that was removed and made again. A
  file deleted by hand and put back as it was goes on as the same agent; one that comes back saying something else is a
  new one, once Workroom saw the first gone. Its notes, files of their own, do not count for that. The same goes for each agent of an organization whose folder is deleted by
  hand; that one is seen when Workroom starts.
- An agent whose file could never be read has no record yet.

`GET /api/track-record` gives the same to a program. It only reads, and changes nothing an agent may do.

| Query | What it asks |
|---|---|
| `org` | The organization; `default` without it |
| `days` | Only tasks worked on in the last so many days; all without it |
| `by` | `agent` (without it), `workflow`, `step` or `pattern`: whose short numbers are listed (`pattern`: what work that came back cost, below) |
| `agent`, with `life` | One agent's whole record. `life` tells agents of the same id apart, as the list gives it; without it, the latest |
| `login`; `unknown=1` | The whole record of a login's work with no named agent; of the turns whose agent is not known |
| `workflow`; with `step` | The whole record of a workflow's work, or of one of its steps |

The list has `agents`, `logins`, `unknown`, `workflows` and `steps`, each row with `tasks`, `finished`, `dropped`,
`open`, `sent_back` (tasks) and `follow_ups`. A whole record has `numbers` (`sent_back.times` with each reason, `cost`
with `each_finished`, and `cost.earlier` for what was not counted whole), `by_model`, `tasks`, and for an agent
`changes`. `numbers.given` has `times` (one was kept), `kept` (its own was) and `none` (none was). `cost.not_kept` is null,
or has `usd`, `turns`, `turns_without_cost`, `attempts` and `trials`: the attempts that were not kept and the ones of trials,
a part of `cost.usd`. Until December 2026 these counted as tasks, mostly as dropped ones, and in `each_finished`; now
`tasks`, `finished`, `dropped`, `open`, `sent_back`, `follow_ups`, `each_finished` and the list `tasks` are without them.
`counting: true` says that older events are still being read, as after the first start with this record, and
that the numbers will grow.

#### What work that came back cost

`GET /api/track-record?by=pattern&days=N` and `workroom look-back [--days N] [--org ORG] [--json] [--home DIR]` count
what recent tasks spent on work that came back, by fixed rules and with no model:

- `check`: the project's check failed, or a command or check of a step failed (including a check that ran beside a reader).
- `returned_by_agent`: a step of the workflow whose agent sent the work back.
- `returned_by_person`: a person sent the work back, or reopened a finished task.

For each mark, the turns counted are those that began after the mark was made, up to the first of: the next mark of any
kind (including a person's message, other than the message that reopens the task), the end of the next turn in the
step that sent it back (that turn counted too, for `returned_by_agent` and `returned_by_person`), or the first check of
the task that passes (for `check`). Every turn is in at most one pattern. Adjacent marks of the same pattern with no
turn begun between them count as one time; where two marks of different patterns have no turn between them, the earlier
one has no turns and the later one gets them. A turn that was cut, stopped or refused still counts its time, and ends
nothing. Seconds leave out time spent waiting for a person's answer; a running turn is counted until now and reported. A turn with no reported cost is counted in
`turns_without_cost` (never as 0), and dollars of tasks whose costs are not all known (`whole`) are left out and
counted in `tasks_without_all_costs`. Attempts that were not kept and trials are excluded. `examples` lists at most
three tasks (the costliest by seconds); a task whose project moved to another organization keeps its id alone.
`workroom look-back` defaults to 14 days and only reads the database (`counting: true` when events are still unread).

Of the same turns, `waits` says what agents waited for: `seconds` in which at least one tool ran, `share_seconds` of all
working seconds, `turns_not_known` (the conversation keeps nothing of them) and `kinds`, the eight costliest. A kind is
a tool, or a command by its name: the file of a script without its folder ("build.sh"), or else the program and, where a
plain word follows, that word ("cargo test"), or the module of `python3 -m`. The plain word can be an argument ("tree
src"); one with a `/`, a `.` or a variable in it is left out. A line with several commands counts for each of them, as
only the line's time is known; `alone_seconds` are those of lines with no other named command. "looking at files" is a
line in which no command is named, mostly as it only reads, moves files, changes folder or sleeps; a command inside
`$( )` is not seen, so `OUT=$(cargo test)` is there too. "a command" is a line of which no command could be named for sure.
The waits for a run of the project's check count once, with the call that began it in the same turn, by the run's
command. Calls side by side in a turn count once, and a wait for a person's answer is left out, as in `workroom task
times`; where two turns of a task ran at the same time, both count here, while there each moment counts once. The
command prints the list from a minute of waiting on.

## Organizations

An organization is a set of your agents with standing notes they all work by: a software studio, a newsroom, a
research desk. You may have several. Workroom decides nothing about the work an organization does; it keeps the
agents and their notes together, and says in the record which organization each step belongs to.

An organization is a folder of plain files. You can read them, change them in a text editor, copy the folder to
another machine and keep it in git; the API changes the same files and keeps no copy of its own. They live in
Workroom's settings folder, where `config.toml` is (`workroom config path`):

```
config.toml              this machine: accounts, rules, network, folders, and which project is in which organization
org.md                   the built-in organization `default` (optional)
agents/                  its named agents: the folder named agents were always in
workflows/               its workflows, one YAML file each (workflows.md)
goals/                   its goals, one file each (goals.md)
orgs/
  newsroom/
    org.md               the organization: a header, then its standing notes
    agents/              its named agents, one file each, in the format below
    workflows/           its workflows
    goals/               its goals
    workspaces/          its workspaces, one folder each
```

The settings folder itself is the organization `default`. A setup from before there were organizations is that
organization, with nothing moved or rewritten: its named agents stay in `agents/`, its projects and tasks are in it,
and `org.md` beside the settings file is optional (without one it is named "Default" and has no notes). Every other
organization is a folder in `orgs/`, named by a short id (lower-case letters, digits and dashes), and needs its
`org.md`:

```
---
schema_version: 1
name: Newsroom
about: Drafts and checks the weekly letter
---
Write in plain words. Name a source for every figure.
```

| Key | What it is |
|---|---|
| `schema_version` | `1`. Another number is a file this Workroom does not read |
| `name` | What you call it, one line |
| `about` | One line on what it is for. Optional |
| `rules.edits`, `rules.commands`, `rules.other_tools`, `rules.read_commands` | A limit: the most its agents' rule may allow (`allow`, `ask` or `deny`). Optional |
| `messages.reach`, `sessions.reach` | A limit: the farthest its agents reach other items (`off`, `family`, `project` or `goal`). Optional |
| `sandbox.off` | A limit for the whole computer: `never`, no agent on it works without a sandbox, or `attended`, only where a person started the work. Optional |

The rest of the file is the organization's standing notes. The header is read as `key: value` lines, one line each,
like a named agent's.

**What the files may not hold.** Nothing of the machine: no sign-in, key, host name, absolute path or secret. There
is no key that could hold one. An agent names an [account](#accounts) by its id only, and the account, with its
login folder, stays in the settings file of the machine it is on. An organization cannot widen what the settings
allow: it has no key for network or folders, and a file that has one (`agent.egress: example.com:443`, say) is refused.

**Limits only narrow.** A rule or reach key in `org.md` is a limit, not a setting: each project of the organization
runs with its own value or the limit, whichever is stricter. With `rules.commands: ask` a project whose own table says
`rules.commands = "allow"` still asks before each command; a project set to `deny` stays at `deny`. With
`sessions.reach: family` no agent of the organization reads past its own item's family, whatever the settings say. A
limit of `allow` (or `goal` for a reach) holds nothing back. Limits are read at each request, so a stricter one holds for
the next step of every task with no restart. A rule that is made looser counts from a task's next turn: the one that runs
keeps the rules it began with. Since limits only narrow, "Before you start" is not asked again. A
project's settings, under "Where these settings come from", list what is changed from Workroom's defaults and by whom; opening one shows each level's value and which one holds
([settings-levels.md](settings-levels.md)).

A limit may be set for everyone: `rules.commands: only ask`. It holds as `ask` does, and says that no workspace or project
decides otherwise. A stricter word that one of them has still counts: nothing in a file makes an agent ask less. Every limit
but `sandbox.off` can be written so. On the page, the organization's form has a choice beside each limit that is set:
"Workspaces and projects may be stricter" or "The same for everyone". The page sends the word and the choice together. A
request to the API that sends a word alone leaves the choice as it was, so `only ask` that is set to `deny` becomes
`only deny`.

Where a limit is the same for everyone, the workspace's form and the project's settings show it as set by the organization,
by name, and offer no choice. A request to set it there is refused (409) with that reason, and so is `workroom config project`.
A word that a workspace or project has from before is shown with "Take it out", which takes it away and nothing else. A
value for this whole computer can still be set: it is for every organization's projects.
A Workroom from before `only` was read does not use an `org.md` that has it.

`sandbox.off` is the one limit that reaches past its organization. What runs without a sandbox can read every
organization's files, so the strictest one on the computer holds for all of them, and an `org.md` that cannot be read
counts as `never` ([Without a sandbox](#without-a-sandbox)).

**A file that is wrong is said and not used, never half-used.**

- An `org.md` with a key that is not in the table, another `schema_version`, no name, or a value that is not one
  plain line: the whole organization is not used. Its agents are not offered, no project is put in it, and no task is
  made in it, with or without a named agent, until the file is mended. A task is never run with some of the notes.
  This holds for the built-in organization's optional `org.md` too.
- One named agent's file that is wrong, or that names an account this machine does not have: that agent is left out,
  with what is wrong; the organization and its other agents are used.
- A folder in `orgs/` with no `org.md`, or whose name is not a short id, is listed with that said. A folder with no
  `org.md` is what removing an organization leaves when you keep other files in it: adding an organization with that
  id makes it in that folder, with those files.

`GET /api/orgs` and `workroom config orgs` list every organization with its limits, each such file and what is wrong with it;
the command ends with 1 when there is one. A running Workroom reads the files each time it needs them, so a mended
file is used with no restart.

**A project belongs to one organization**: the built-in one, unless the project's table in the settings file says
another. This is a machine setting, because a project is named by its folder on this machine:

```
[projects."/srv/work/letter"]
org = "newsroom"
```

```
workroom config project /srv/work/letter set org newsroom    # refused when there is no such organization to use
workroom config project /srv/work/letter unset org           # back in the built-in one
```

A project that names a workflow for its new tasks (`workflow = "ID"`) is put only in an organization that has a
workflow of that id it can use: elsewhere no task of it could be made. The change is refused, from the page and the
command line, with the reason; name another workflow first, or none.

A task is made in its project's organization and can be started as one of that organization's named agents, not as
another's. A quick chat has no project of yours, so it is in the built-in organization, unless the request that
starts it names one (`"org": "newsroom"`). It may run as every account its organization may use, one that is for that
organization alone among them, and a project's coordinator, which talks in a quick chat, as those of the project's
organization. A task keeps the organization it was made in: putting its project in
another one later changes the agents and notes of the next task, not of this one. The limits are the exception: a task is
held to those of both, and to those of the other projects it changes, the stricter of each, from its next step on, and "Why it works this way" on the task says which
holds a value back. A quick chat of an organization that was removed is held to the built-in one's.

A project that goes to another organization leaves behind what you allowed for good in the one it was in. Its "always
allow" answers and those of its tasks are taken out, so each is asked again; a folder shared between it and a project of
another organization is shared no more, from a task's next turn; and its tasks no longer reach the others of their goal,
nor these them. The record says what was taken back. A request between two tasks that are in different organizations when it ends is
closed without its answer. A folder that the project's own settings show its agents (`agent.extra_ro`) stays: the page
and the record name it when it holds a project of another organization. It happens whoever moves it, on the page, with `workroom config` or
in a text editor, when Workroom next reads the settings file. A move made while Workroom is not running is not noticed:
take the answers back on the project's page then.

**A workspace is a part of an organization**, such as its marketing or its research, and holds some of its projects. It is a
folder in the organization's `workspaces/` (for the built-in one, `workspaces/` beside the settings file) with one file,
`workspace.md`: a header with `schema_version: 1`, `name` and, if you like, `about`, limits and notes (below). Its projects name it beside their organization:

```
[projects."/srv/work/letter"]
org = "newsroom"
workspace = "weekly"
```

You add, change and remove workspaces on the Organizations page, with their limits and notes, and pick a project's there, in the project's settings, or
as you add it. Or in a terminal:

```
workroom config project /srv/work/letter set workspace weekly   # refused when its organization has no such workspace to use
workroom config project /srv/work/letter unset workspace        # in none
```

The side column lists projects under their workspace's name, and those in none last, under "Other projects". Until an
organization has a workspace, nothing on the page speaks of them but "Add a workspace" on the Organizations page and in the
search in Settings.

Tasks, Overview, Board and Usage can show one workspace at a time. "Workspace" at the top of each offers "All workspaces",
each workspace, and "No workspace" while some project is in none; quick chats are under "No workspace" too. A task is in the
workspace of its own project, also where it changes others. The choice is in the page's address (`#tasks?workspace=weekly`,
`workspace=-` for no workspace), so a reload, a kept link and Back come to the same view; it goes along from one of these
pages to another and is gone when you switch organization, also on the pages Back leads to. A word that names no workspace
of the open organization counts as all of them. Needs you, the bell and their counts always hold the whole organization,
and the Overview says how much waits for you outside the workspace on show. A link to a project's board opens that
project, whatever is chosen. On Usage the figures are the workspace's, and the budgets below them those that hold its work: its own first,
then its projects', then the organization's and the others that count it too. How many are left out is said there. A workspace
can have [a budget of its own](budgets.md#a-budget): "Set a budget" at it on the Organizations page.

Agents and Workflows have the same choice, and it goes along to them. With Marketing chosen they list its own first, then the
organization's, and one line says how many for other workspaces are not shown, with "Show all workspaces". "No workspace" lists
what everybody can use. An agent or a workflow that is open stays open, whatever is chosen.

**A workspace may ask for more than its organization does.** Its `workspace.md` may have an organization's limits, with the
same words, and standing notes after the header:

```
---
schema_version: 1
name: Research
rules.commands: ask
---
Name the source of every figure.
```

- The limits are `rules.edits`, `rules.commands`, `rules.read_commands`, `rules.other_tools`, `messages.reach` and
  `sessions.reach`. `sandbox.off` is not one of them: it is about the whole computer. A file with any other key is said and
  not used.
- A limit only narrows. An agent has what the settings give it (the project's own value, or else this computer's), held to
  the organization's limit and to the workspace's, whichever is stricter. So an organization can let commands through and one
  of its workspaces ask before each. "Before you start" is not asked again.
- `messages.reach` and `sessions.reach` hold both ways between projects: a workspace whose agents may not message, or read,
  another project is not messaged, or read, from another project either, also where both items are in one goal. A message
  sent before still arrives, and so does the answer to a [request](requests.md) that you started.
- A stricter limit holds from the next request on, also for a turn that runs: when you save it, when you change the file, and
  when you put a project in the workspace. A rule made looser counts from the next turn. A task that changes other projects
  too is held by each one's workspace, and a project's coordinator by its project's. A coordinator that is replaced or
  removed goes on as an ordinary quick chat, in no project: its organization's limits still hold it, the workspace's no
  longer do.
- The author agent of a task is told the workspace's notes right after its organization's. The task keeps the workspace's name
  and notes as they were when it was made, and `task.create` in the record holds them as `workspace_notes` (for a coordinator,
  `lead.set` does). An agent of the kind Model only is not told them, as it is not told its organization's: the task keeps
  them all the same, and "Why it works this way" does not say that its agent is told them.
- Where a project names a workspace that its organization does not have, or whose file cannot be used, its agents are held as
  strictly as a limit goes: each of the four rules is at least "Ask", and they reach no other item. As with any "Ask", what
  you allowed for good and a task set to accept edits still go through, and what your settings refuse stays refused. A file
  that cannot be read must never let an agent do more. The same goes for a workspace that is reached through a link, since what is behind a link can be a place
  where an agent writes. The project's settings, and "Why it works this way" on a task, say why. In the lists such a project
  counts as in none.
- No agent in a sandbox can write these files: the settings folder is not shown to it.

You set these on the Organizations page, with "Edit" at the workspace, or write them in a text editor. The form offers for each
limit only what is as strict as the organization's or stricter, and says what the organization holds it to; a request that
sets a looser word is refused (409), since it would hold nothing back. A word that is there already stays when the
organization gets stricter. The form sends only what you changed, so two people who change different things in one
workspace both keep theirs. Only a person sets, loosens or takes out a limit: no agent has a tool for it. A Workroom from before they were read takes such a file for a wrong one, uses nothing of it and lets its projects go on
with looser rules. So take them out of the file, or set the same rules on each project, before you go back to one.

A workspace keeps nothing apart: that is what an organization is for. A project that you move to another organization on the page or with
`workroom config` leaves its workspace in the same save. If you change its `org` in the settings file by hand, take its
`workspace` line out too: Workroom leaves the word there. A workspace is not removed while a project is in it, and a new one takes its id from its name: one that is taken is
refused. A folder without a `workspace.md` is no workspace. Where a workspace's folder, or `workspaces` itself, is a link to
somewhere else, Workroom does not use the workspace: the lists, the choice in a project's settings, the API and `workroom
config` say that it cannot be used and why, and no project is put in it. `GET /api/orgs` and `workroom config orgs` list them.

<a id="a-workspaces-own"></a>**Agents and workflows of one workspace.** A [named agent](#named-agents) or a [workflow](workflows.md) is
everybody's in its organization, or for one of its workspaces: `workspace: marketing` in its file, the name of the workspace's
folder. It is then offered only in Marketing's projects. The files stay where they are, in the organization's `agents/` and
`workflows/`. And a workspace can say which of them its projects' new tasks get, in its `workspace.md`:

```
---
schema_version: 1
name: Marketing
agent: copy-editor
workflow: campaign
---
```

What a new task gets, whoever makes it (you, a coordinator, a schedule, a webhook, another item), each of the two by itself:

1. What the task names. A request can also say that it wants no named agent: `"no_named_agent": true`.
2. Else what its project's own settings say: its default workflow; and for the agent, an agent program, a model or a thinking
   level of its own for new tasks, which mean "no named agent". So does a request that names an account.
3. Else what its workspace says.
4. Else what it gets without a workspace: the organization's `default.yaml` or the built-in workflow, and the project's own agent.

Quick chats and team chats get none of this unasked. A project's settings (`GET /api/projects/N/settings`, `new_tasks`) say what
its new tasks get and who says so.

- Wherever one is chosen for a project, one of another workspace is refused by name, with its workspace and the project's: for a
  task, an attempt, a project's default workflow, its coordinator, a schedule, a webhook, by `workroom config`. A team chat
  about a project follows that project; one about none may have any agent of the organization.
- One that is for a workspace the organization does not have, or whose own file is wrong or a link, is offered nowhere, and the
  lists say why. Where a workspace's `agent` or `workflow` names something that is not there or is another workspace's, the
  workspace stays usable and its limits hold; `GET /api/orgs` (`problems`) and `workroom config orgs` say what is wrong, and a
  new task that would get it is refused with the reason. So is one where the workspace's own file is
  wrong and names one, or cannot be read (it is behind a link, say), because nobody knows then what it names. A task that says
  itself what it gets, or whose project does, is made. Nothing else is put in its place. A workspace that is not there, or whose
  file is wrong but names neither, gives nothing: new tasks get what 4 says. While that agent
  [is paused](#pause-an-agent), the new task gets it all the same and waits.
- Work under way goes on: a task keeps its agent and its workflow, also when a file is given to another workspace or the project
  moves. So does a coordinator.
- A project does not move to another workspace, to none or to another organization while its own default workflow, its
  coordinator's agent or the workflow of one of its webhooks could not be used there; the refusal says what to change first. A
  workspace is not removed while an agent or a workflow is for it, and neither of those while a workspace names it,
  also one whose file is wrong. (One that cannot be read, such as one behind a link, stands in no removal's way.)
- An agent of a workspace has the same permissions as any other: it gets none by it and loses none. Nor does it keep anything
  apart: other projects' agents and people see it as before, and are only not offered it.

You set all of it on the page. An agent's form and a workflow's settings have "Who can use it": the whole organization, or one
workspace; a card names the workspace of one that is not everybody's. The workspace's form on the Organizations page has "New
tasks here get". New task starts with what the task would get, says "from Marketing" beside it, and can choose another, or none.
Where the agent cannot be used, or what the task gets could not be read ("Not known", with "Try again"), the form chooses nothing in
its place, also not the program you picked for an earlier task: the task is refused with the reason, or gets what its workspace gives.
Until it could be read, a task goes to one agent.
Where a list leaves some out, a line under it says how many are for other workspaces. A project's settings say under New tasks
which agent and workflow its new tasks get and from where, and that the project's own choice comes first; its own workflow is
chosen on the Workflows page, with "Use for a project…", where "Back to Marketing's workflow" takes it away again. Where a move to another workspace or organization is refused, and where a schedule or a
webhook would make nothing because of its project's workspace, a button leads to the place where that is changed. On the
Organizations page the refusal stands at the project until its cause is put right, you pick again, or you close it. There is no button
where the workspace itself cannot be used: the reason then says to put it right, or to choose for the project itself.
In the API that place is `change` (`what`: `workflow`, `coordinator`, `webhook`, `workspace` or `project`, and its `id`): under `api` in the refusal, and beside `problem` in `GET /api/schedules` and `GET /api/hooks`.

- An agent or a workflow is not given to a workspace while something elsewhere uses it and could not choose it any more. For an
  agent that is another workspace's new tasks, a coordinator, a step or a schedule of a workflow that is not that
  workspace's; for a workflow another workspace's new tasks, a project's default, a webhook, one of its own schedules, a workflow
  that makes tasks on it. The refusal names each and where to change it, and nothing is written. Work under way is no reason: it
  goes on, and the answer says how many open tasks elsewhere do.
- Two workflows that make tasks on each other go to a workspace together: the refusal of one offers "Give both to Marketing".
- A workspace's word that cannot be used any more is shown in its form with why. The rest of the form can be saved all the same.
- A copy of a workflow starts as the workspace's of its original, and may be made for another or for everybody. Where its steps
  name agents that only the original's workspace may use, the page says which steps, and offers the copy for that workspace.
- No tool of an agent's writes any of this. `workroom config` does not either.

An earlier Workroom shows a file with a key it does not know as wrong and does not use it, so take these words out of your files
before you go back to one that does not read them. That goes for a `workspace.md` above all: its projects are then held as
strictly as a limit goes.

**The notes reach the author.** The author agent of each task made in an organization is told that organization's
standing notes: with Workroom's own note, before its named agent's instructions and the project's `CLAUDE.md` and
`AGENTS.md`, the same way a named agent's instructions are given. A task with no named agent is told them too. The task keeps the
organization's name and notes as they were when it was made, in its own row, so a later change to `org.md` does not
reach a task that is already made; the record's `task.create` entry holds them in full.

**A project's instructions.** A project's settings on the page have Instructions: the person's words for every
agent that works on the project, as a Claude project's instructions are (at most 8000 characters;
`POST /api/projects/N/instructions` with `{"text": "..."}`, empty for none; `project.instructions` in the record, with
the text's SHA-256). Unlike an organization's notes they are read at each turn, so a change reaches the next turn of
every task of the project. The agent is told them after its organization's and goal's notes and before its named
agent's instructions, the folders shared with it ([shares.md](shares.md)) and the project's own `CLAUDE.md` and
`AGENTS.md`, which are still read.

**A project's name and goal.** The pencil beside a project's name on its page renames it and sets one line on what
it is for, as a Claude project's goal is (`POST /api/projects/N/about` with `{"name", "about"}`, each left as it is
when not sent; at most 80 and 300 characters; `project.describe` in the record). The folder does not change. Every
agent of the project is told the goal, just before the instructions.

**A project's memory.** Beside the instructions, which the person writes and agents follow, a project has a memory:
notes its agents keep for later tasks, as a Claude project's memory is ([memory.md](memory.md)). Every agent of the
project is told its index, `MEMORY.md`, after the instructions, and keeps it with `memory_write` and the other memory
tools of Workroom's own server. Its files, the Files tab of its page, are read and delivered the same way, with
`project_file_read` and `project_file_save` ([files.md](files.md)).

**In the record.** From now on every entry about a task or a project carries the id of its organization as
`detail.org` (`default` for the built-in one), and so does every entry that makes, changes or removes an
organization or one of its named agents. Entries written before are not touched, and an entry about the machine
(settings, accounts, "Before you start") has none. An agent at work in an organization other than the built-in one
is the actor `agent:ORG/ID` (`agent:newsroom/claude`), where it is `agent:ID` in the built-in one as before: the id
is the account or kind the task runs as, so the same login at work for two organizations is two actors.

Over the API, each change in the record, by the person:

| Request | What it does |
|---|---|
| `GET /api/orgs` | Every organization: `id`, `name`, `about`, `notes`, its `agents` as `GET /api/orgs/ID/agents` gives them, each without a `file`, the ids of the `projects` in it, its `limits` (`{"rules.commands": "ask"}`), `only` with the keys of those set for everyone, if any, its `workspaces` (`id`, `name`, `about`, `notes`, `limits`, `projects`, and `agent` and `workflow` where it [names them](#a-workspaces-own), with `agent_problem` or `workflow_problem` where that one cannot be used, or `ok: false` with the `problem`), its `folder`, whether it is the built-in one, and `problems`: each file that is not used (`file`, from the settings folder, and `problem`) |
| `POST /api/orgs` | Make one: `{"id", "name", "about", "notes", "limits", "only", "accounts"}` (`only` as in the next row). Without an id it is named after its name. `accounts` lists the ids of the accounts it may use: every other account that all organizations may use is then for the ones there are now (its `orgs`), and a picked one that only some may use is for this one too. Without `accounts` it may use every account that names no organization. The computer's own logins are everyone's. Writes `orgs/ID/org.md` and makes `agents/` and `workflows/` beside it |
| `POST /api/orgs/ID` | Change `name`, `about`, `notes`, `limits` or `only`; a key left out stays. In `limits` a key with an empty word (or `null`) takes that limit out, and one not named stays; a key that is not a limit, or a word its setting does not know, is refused (400). `only` says which limits are the same for everyone: `{"rules.commands": true}`, or `false` where workspaces and projects may be stricter. One not named stays as it was, also when its word changes; a key with no limit set, and `sandbox.off`, are refused (400). Recorded as `org.change`, with `only`: the keys that are the same for everyone. For `default` this writes its `org.md` the first time |
| `POST /api/orgs/ID/initiative` | Setup's question, how much its agents decide on their own: `{"choice": "finish" | "ask" | ""}` writes that answer as the first paragraph of its notes ("How much agents decide on their own: ..."), replacing the one there, or takes it out; the record has it as a change of the notes. `GET /api/orgs` gives each organization's `initiative`: the choice, `own` for a paragraph the person reworded, or empty. Workroom has no answer of its own |
| `POST /api/orgs/ID/remove` | Remove its `org.md`, its named agents' files with their notes, and its workspaces' files; the record keeps what each said. Refused while a project is in it, and for `default`. Other files you keep in the folder are left, and the folder with them; `POST /api/orgs` with the same id makes the organization there again, with them |
| `POST /api/orgs/ID/workspaces` | Add a workspace: `{"name", "about", "id", "notes", "limits", "agent", "workflow"}`, the last two the ids of what its new tasks [get](#a-workspaces-own). Without an id it is named after its name. One that is taken is refused (409), and so is a limit that its organization sets for everyone, or one looser than its organization's, and an agent or a workflow that may not be used there. Recorded as `workspace.add`, with its limits and notes |
| `POST /api/orgs/ID/workspaces/WORKSPACE` | Change its `name`, `about`, `notes`, `limits`, `agent` or `workflow`; a key left out stays, an empty `agent` or `workflow` takes it out, and in `limits` an empty word (or `null`) takes that one out. A new word is refused as for a new workspace (409); taking one out never is. Its id stays too, so its projects do. Recorded as `workspace.change`, with its limits and notes as they are then |
| `POST /api/orgs/ID/workspaces/WORKSPACE/remove` | Remove its file; the record keeps what it said (`workspace.remove`). Refused (409) while a project is in it, or a named agent or a workflow is for it, with their names. Other files in its folder are left |
| `GET /api/orgs/ID/agents`, `POST /api/orgs/ID/agents`, `POST /api/orgs/ID/agents/AGENT`, `POST /api/orgs/ID/agents/AGENT/remove` | The organization's named agents: the [requests below](#named-agents) |
| `GET /api/projects/N/agents` | The named agents a task on project N can be started as: those of its organization, without the ones for another [workspace](#a-workspaces-own) |
| `GET /api/projects/N/may-move` | Whether project N could be put in the organization `to` (left out: its own) and the workspace `workspace` (left out or empty: none) now, with nothing changed: `may`, and where it is false `why`, in the words of the refused move, and `change`, [where that is changed](#a-workspaces-own), or null. `workflow` is the one the same move would name for its new tasks, or empty for none; left out, the project's own counts |
| `GET /api/projects/N/packages` | Project N's lists of Python packages (`lists`), the packages each names (`named`: `list`, `packages` with `name` and `version`), the Python they would be downloaded for (`python`: `version`, `path`), when the project asks for a newer Python than its agents have, the gap (`gap`: `words`, `needs`, `found` with the `version` and `folder` of a new-enough Python on this computer, or null), the last download's failure (`failed`: `said`, `details`, `when`; null once one works), what was downloaded of them (`downloaded`: `count`, `bytes`, `about` with the lists, the Python version, when, and what was left out; or null), whether its agents' network reaches the package index (`index`), and whether a download runs now (`busy`) |
| `POST /api/projects/N/packages` | Download the packages project N's lists pin, for the Python its sandbox runs, as prebuilt files with their hashes checked, replacing the last download; recorded as `project.packages`. 409 without a list or a Python, or when the project asks for a newer Python than its agents have (before anything is downloaded), 502 with what went wrong in one plain sentence when it fails (what pip printed is kept as `failed.details`; the last download is kept) |
| `POST /api/projects/N/settings` | Put project N in an organization: `{"key": "org", "value": "newsroom"}`, or `default` (or `"unset": true`); recorded as `project.org`. With `"workflow": "ID"` its new tasks get that one there from then on, and with `""` it names none any more: both are one change, so where one is refused the project has not moved and has kept its own. Refused (409) when the project's own workflow, its coordinator's agent or a webhook's workflow [could not be used there](#a-workspaces-own). `GET /api/projects/N/settings` gives it as `org` |
| `POST /api/projects/N/settings` with `{"key": "workspace", "value": "weekly"}` | Put project N in a workspace of its organization, or (an empty value, or `"unset": true`) in none; recorded as `project.workspace`. Refused (400) for one its organization does not have or cannot use, and (409) as for another organization. `POST /api/projects` takes `workspace` beside `org` |
| `POST /api/projects/N/settings` with a rule or a reach, such as `{"key": "rules.commands", "value": "ask"}` | Refused (409), by the organization's name, where that limit is the same for everyone in it. `"unset": true` always takes the project's own word out |

`workroom config` writes only which organization and workspace a project is in, never a limit of either; to make or change an organization without the API,
make the folder and write the files. A change made in a text editor is not in the record; what a task was made with
is, whichever way the files were written.

An organization's workflows are files of its `workflows/` folder: [workflows.md](workflows.md).

### Organizations on the page

With one organization the page does not speak of organizations: there is no switcher. A second one is added from
Settings, General, "Organizations" (or "Organizations" in the search). From then on the switcher at the top of the
side column names the one that is open, and goes again when the second is removed. An organization whose file cannot be
used counts too, so you can reach it and put it right.

Switching switches the whole page: every list, count, menu and search shows what the open organization holds and nothing
of another. That is its projects and their tasks, the quick chats begun in it, its team chats, goals, agents, workflows,
schedules and webhooks, and what waits on you in it: Needs you and its count, the notifications, the search. One without
a project says so, and a project you add is put in the open one (`"org": "ID"` in `POST /api/projects`, refused with
nothing made where that organization cannot be used).

What the others hold is a number with no name to it: how many things wait on you there (on the switcher, the Overview and
Needs you), how many open tasks they have, how many notifications are unread. Only the menu that switches, the
Organizations page and the choice of which organizations may use an account name an organization that is not open. A
browser's own notification about something elsewhere says only that it waits in another organization.

What an agent suggests for an agent's [notes](#notes) belongs to the organization of the agent it is for, also when the
project of the task it came from has moved: the card then says "a task in another organization" in place of its title.

The pages about this whole computer (Accounts, Usage and budgets, Tools, Schedules and webhooks, the Record, the projects
under Settings) start with the open organization's part and what belongs to none, say how much more there is, and show
all of it when you press "Show all", until you switch. "Before you start" is about the whole computer and is never cut:
it names every program, tool and account that is set up, whichever organization uses it.

Opening the address of a task, a project or a team chat of another organization, from a notification or a bookmark, opens
that organization first. Only going there does: a turn that ends elsewhere never moves the page.

The server keeps to it for single things: the page names the open organization with every request, and a task, a project,
a team chat, an answer to an ask or any other one thing of another organization is refused as if it did not exist
([architecture.md](architecture.md#the-http-apis-answers)). Lists and the live updates hold the open organization's things
and this computer's; of the others the page is sent no title, no name and no word, only how many there are and which of
their tasks wait. "Show all" asks for everything. What the page does not have it cannot show by mistake.

This is for one person with several organizations. It does not keep people apart: whoever is signed in to the page is
this computer's one person, and may open every organization. An agent without a sandbox, or any program of yours, can ask
for everything too.

A request of your own gives one organization's part when it says `?org=ID` (or the header `workroom-org: ID`): the
projects and tasks (`GET /api/state`, `GET /api/tasks`), team chats, goals, schedules, webhooks, accounts, tools,
notifications (and their `read` and `clear`, whose `all` is then that organization's alone), the record, budgets, usage
and `GET /api/events`. `elsewhere` beside a list is the number left out, and on a row it says that the thing is another
organization's and that its words are left out. In the [track record](#track-record) work stays with the organization it
was done in; a task that has moved away since has its number alone there. `GET /api/find`, the search of what was said, looks only at that
organization's conversations then. `?org=*`, or no `org` at all, gives every organization's. One that is not there any
more gives the built-in one's part.

Three answers about this whole computer still hold a word for something only another organization may use: the setting
`agent.kinds` and the checks of the computer (`workroom doctor`, in the first steps on the page) list every account's id,
and "Before you start" names everything that is set up.

Some things are refused across two organizations, whoever asks: a link between their tasks (409), a named agent, goal or
workflow of the other, a quick chat that runs as an account only the other may use, and an agent's message.

The Organizations view ("Manage organizations" in the switcher) makes, changes, opens and removes organizations and
puts each project in one; the Agents view shows the named agents of the one that is open. The New task form offers the
named agents of the organization the chosen project is in. Not there yet: moving an agent or a project's past tasks from
one organization to another.

## Named agents

A named agent is an agent program with choices made once and a name: its model, its thinking level, the mode a task
starts in (`ask`, `accept-edits` or `plan`), one line on what it is for, and standing instructions. Make, change and
remove them on the Agents page, or edit the files: each is a Markdown file in the `agents/` folder of its
[organization](#organizations), which for the built-in one is `agents/` beside the settings file
(`~/.config/workroom/agents/careful-reviewer.md`):

```
---
name: Careful reviewer
about: Reads a change for what could break
kind: claude
model: opus
effort: high
mode: ask
---
Look for what the change breaks before what it adds.
```

Only the keys shown are read, each one line, and five more: `workspace`, the one [workspace](#a-workspaces-own) of the
organization it is for (everybody's when not said), `account`, the id of an [account](#accounts) of the same
`kind`, whose login its tasks run with, `tools`, the ids of the [tools](#tools-mcp-servers) its tasks are given,
`messages`, what its agent may do with [messages between agents](messages.md#each-agents-own-say): `both` (the
default), `send`, `receive` or `off`, and `suggests`, whose [notes](#notes) and [skills](#skills) it may suggest a
change of: `self` (the default), `org` or `off`. A file with another key, a `kind` Workroom does not know, an account or a tool that is not in the settings file, or
a mode that is not one of the three is listed with what is wrong and not used. The thinking level (`effort`) is checked
when the page saves the agent, not when its file is read: one of `low`, `medium`, `high`, `xhigh` and `max`, or a level
its program has said it offers. A named agent holds no sign-in, key, machine name or
path, so the folder can be copied to another machine. It cannot widen what an agent may do: the person's rules and the
sandbox decide that, as for any task. Each change made from the page is in the record, with the whole file; a removed
agent's file is kept there.

<a id="decision-rights"></a>**What it decides, asks about and never does.** Its instructions can say, under three headings,
what the agent settles by itself, what it asks you about first, and what it never does: the decision rights of a
seat in an organization. The agent is told them with the rest of its instructions; "Add what it decides, asks you
about and never does" on the Agents page puts the headings in once. They guide the agent, and nothing more: what it
may do is still the rules' and the sandbox's.

```
## Decides alone
- the order of the steps, and how each line of the done-when list is checked

## Asks you about
- a step you think the item did not ask for

## Never
- change a file of the work: planning reads only
```

The agents of the [templates](workflows.md#templates-to-start-from) each have them.

A task can be started as a named agent: choose it in the New task form's "As" menu, or press New task on its card (the form then
picks the first project of the agent's organization). The
form takes its program, model and mode, which can still be changed (choosing another program drops the named agent);
a thinking level the form leaves unset comes from the file. The task keeps the named agent's name and instructions as
they were when it was made, and its agent is told them with Workroom's own note, before the project's `CLAUDE.md` and `AGENTS.md`
(Claude Code in its system prompt, an ACP agent ahead of the conversation's first prompt). A later change to the file
does not reach a task that is already made. The record's `task.create` entry holds them in full.

A quick chat can be held with one too: press Chat on the agent's page, or choose it under "As" in the quick chat's form. It
has the agent's instructions, model and tools. The form starts no chat in "Plan first"; the chat's reply box can. Made into
a task, the chat's agent is chosen for the task where the project's tasks can run what it runs as, unless the chat was
moved to another account, or the agent is gone, cannot be used or runs as another account now. A quick chat (not a
project's coordinator or an agent's chat in a team chat) can be archived from the side column or its details; it leaves
Quick chats and Needs you while its files and conversation stay, and Unarchive or a message to it brings it back.

Over the API, each change in the record, by the person (`named_agent.add`, `named_agent.change`,
`named_agent.remove`):

| Request | What it does |
|---|---|
| `GET /api/orgs/ORG/agents` | The named agents of organization `ORG` (`default` for the built-in one): `agents`, each an agent as `id`, `name`, `about`, `kind`, `account`, `model`, `effort`, `mode`, `tools` and `instructions`, with its `file` and `ok: true`; one that cannot be used is there as only `id`, `file`, `ok: false`, `problem`, saying why, and the `workspace` its text says it is for (empty: none); with the `org` whose agents these are, the `folder`, the `kinds` (each kind's word and name), and the words each choice may take: `modes`, `messages`, `suggests` and `efforts` (the thinking levels any program takes; a program that says which it offers adds its own, `efforts` of `GET /api/agent-programs`) |
| `GET /api/projects/N/agents` | The same of the named agents a task on project N can be started as: those of its [organization](#organizations), without the ones for another [workspace](#a-workspaces-own), which `for_others` counts. Each says its `workspace` (empty: everybody's) in both lists |
| `POST /api/orgs/ORG/agents` | Make one: `{"name", "about", "kind", "account", "model", "effort", "mode", "tools", "messages", "suggests", "instructions", "workspace"}`, `workspace` the id of the one it is [for](#a-workspaces-own) (empty: everybody's; one the organization does not have is refused), `tools` a list of ids, `messages` one of `both`, `send`, `receive`, `off` (empty is `both`), `suggests` one of `off`, `self`, `org` (empty is `self`), `effort` one of `low`, `medium`, `high`, `xhigh`, `max` or a level its program has said it offers (a change may keep the level its file already names). `name` and `kind` are needed; the others may be left out and are then empty. A value that is not one of these is refused with 400 |
| `POST /api/orgs/ORG/agents/ID` | Change one, `ID` being its id; a key left out is emptied, except `account`, which stays while its `kind` stays, `tools`, which stays whatever the kind, and `messages` and `suggests`, which stay too when left out or `null`, so a page that does not know it widens nothing (a value that is not a word is refused). `workspace` stays when left out too; an empty one makes the agent everybody's, and another is refused (409) while something elsewhere [uses the agent](#a-workspaces-own). `said` in the answer tells how many open tasks elsewhere go on with it, or is empty. An `id` in the JSON is not read. The answer says `same` when the file would not change |
| `POST /api/orgs/ORG/agents/ID/remove` | Take one out: its file, its [notes](#notes) and its [skills](#skills) are removed and the record keeps their whole text. Refused (409) while a workspace names it for its new tasks |

A new agent's id is made from its `name`: lower-case letters, digits and dashes, at most 40 characters (an accented
letter gives its plain one, "Müller" is `muller`; one that has none is left out), and when a file of that name is already there, `-2`, `-3` and so on. Every answer that gives an agent holds the whole of it
under `agent`, as `GET /api/orgs/ORG/agents` lists it, without `file` and `ok`; the change in the record is made beside that.
A `.md` file in the folder that cannot be used is listed too, with `ok: false` and the `problem`: one whose name is
not lower-case letters, digits and dashes, one too long to be a named agent, one that cannot be read, one that does
not parse, and one whose account or a tool is not in the settings file.

### Pause an agent

**Pause** on a named agent's card keeps it from starting anywhere: in no project, quick chat, team chat or workflow step,
and not as a coordinator, until you press **Start again**. Only you can do either; no agent has a tool for it. It is
about the agent, not about [commands that wait for memory](#commands-pause-while-memory-is-short).

- **Its running turns.** The box says how many turns it runs in how many tasks. "Stop now" ends them: what was
  written is kept, and the task says that it stopped because you paused its agent. It has no outcome in its workflow, no
  check runs, and nobody is asked to look. "Let running turns finish" lets them end as usual; the card says how many still
  run, and "Stop now" stays there. A turn that could not be stopped is named. A workflow's own command and a project's
  check that are running go on to their end.
- **What comes meanwhile waits** with its task, which says "You paused NAME at" and when: your message, another agent's,
  a step, a schedule, a webhook, a check sent back, a task that starts after others. Nothing is refused, however long it
  takes, and nothing is given to another agent; you can move one task to another account, or to the same one without the
  agent, in its Agent menu. "Start it now anyway" does not get past a pause. A waiting task does not count as stalled and
  is not among what needs you. Only a [side question](#side-questions) is refused, at once.
- **Combining is the exception.** Where the agent that wrote the work is paused, the agent of the item's step puts it
  together with newer work, and the task says so. With both paused it waits and keeps its place, and other finished work
  goes in.
- **Start again** lists the turns that were stopped and what waits. They go on by themselves: first the stopped turns, in
  their old order and in the same conversation, each told that you had paused it; then the rest, in the order of the
  [line for room](#how-many-turns-run-at-once). What has no place there yet is listed last, oldest first; a turn that a
  usage limit cut joins the line at its front when you press. Each starts once, as there is room. A step's turn that waits is dropped when its item has left
  the step or the step was started anew, and the task says so of one that was under way. What you had written for it
  [goes to the next agent](workflows.md#moving-a-task-by-hand). Your messages stay, and so does a turn that was stopped while it
  worked on one: it goes on after the start of the new step, with the agent the task has then, and at once where that one
  is not paused. It ends only with the item. Where you press Stop on a turn that goes on, what waited behind it for the
  same task does not start either; of a turn on a message of yours the task says so, and you send that message again if you
  still want it.
- **Whatever else holds a turn still does**: a paused project, a budget, an account that rests, the part of a plan you
  keep. With several, it goes on when the last is over.
- **If you change its file meanwhile**, its tasks on Workroom's built-in workflow go on with the agent as it is then, and
  say so. A model or a mode picked for a task stays, and a turn that was stopped stays on the account that has its
  conversation.
- **The pause is of this one agent.** It is kept in Workroom's database, not in the file, so it outlives a restart, a change
  of the file and the agent's removal: the Agents page still offers Start again for a removed one. A new agent made under
  the same id is another, and so is one of the same id in another organization. An organization with a paused agent cannot
  be removed. After a copy of the database is put back, an agent that was paused in the copy or just before is paused, and
  nothing that was kept starts by itself.

Over the API, for the person only (`agent.pause` and `agent.resume` in the record):

| Request | What it does |
|---|---|
| `GET /api/orgs/ORG/agents/ID/pause` | What a pause would stop, or what it holds: `paused`, how many `turns` run in how many `tasks`; while paused also `since`, `why`, and the lists `stopped` and `waiting`, each entry with its `task`, `title` and `what` |
| `POST /api/orgs/ORG/agents/ID/pause` | `{"how": "stop"}` or `{"how": "finish"}`. The answer adds the turns that were `ended` and those `not_stopped` |
| `POST /api/orgs/ORG/agents/ID/resume` | `{"how": "all"}`: starts it again and lets everything go on |

`life` in each says which agent of that id is meant, for one that was removed. `GET /api/orgs/ORG/agents` gives each agent's
`pause` (`null` for none), and `paused_gone`, the pauses of agents that are there no more.

### Notes

A named agent can learn: a note is one short lesson, a few sentences, that it is told in every new task. The agent only
suggests. Nothing about it changes until you say yes, and you can undo it.

- **It suggests, you decide.** While it works, an agent can suggest to add, change or remove one of its own notes, with
  the tool `suggest_note`: the exact words, why, and what happened in the task that shows it. It is told that having
  nothing to suggest is normal, that changing or removing an old note is better than adding one, and that what a check
  or a setting would catch is no note.
- **The card.** The suggestion waits in Needs you: which agent, the exact words, the reason and the task it came from;
  for a change, what the note says now and what it would say. The words are shown as plain text, whole, above the
  buttons: the agent may have read a page that told it to suggest something. **Approve** puts them in place, **Edit**
  lets you approve your own words instead, **Dismiss** drops the suggestion. An agent you let run
  [without a sandbox](#without-a-sandbox) can use the page as you can, so for that one the card is no wall.
- **Advice.** An agent can also say that a note would not help and something else would, such as a stronger model or a
  tool it lacks. The card opens the agent's settings; you change something there or not, and press Done.
- **What it is told.** An approved note is told to that agent and no other, from its next task on; a task that is
  already made goes on with the notes it began with. Notes are words: they change no rule, tool, network, login or
  model, and your instructions win over them. The agent is told so.
- **On the Agents page** the agent's panel lists its notes, each with its date and the task it came from. You can add,
  change and remove them there, and undo a change for as long as the note is still what that change left. The
  [track record](#track-record) has these dates as changes, with the numbers before and after.
- **Whose notes an agent may suggest** is a choice of its own ("Suggests notes and skills", `suggests` in its file): its own
  (`self`, when you choose nothing), none (`off`), or also those of the other agents of its organization (`org`). The
  last is for an agent you set up to look back over finished work: it can list the others' notes (`agent_notes`), and
  the card says who suggested it, for whom, and the tasks it is based on.
- **When a note changed since.** Where the note says something else by the time you approve, nothing is written: the card
  says so and shows what it says now.
- **A dismissed suggestion is remembered.** The same words are not shown again: an agent that suggests them once more is
  told then that you dismissed them. Words are compared without case, signs and spacing (those of a
  [skill](#skills) without case and spacing alone); the same idea in other words can still come. The words of a dismissed suggestion, or of one that waits, are told to no later task: not at its start,
  and not by `agent_notes`. The one exception is the attempt you start yourself to [try it first](#try-it-first).
- **Limits**: 3 suggestions a turn, 5 waiting for each agent, 600 characters a note and 6,000 for all of an agent's
  notes. When they are full, a new one has to replace an old one. A note, a reason or what happened with more than two
  empty lines in a row is refused, so that nothing stands far below where you stopped reading.
- **Whole or not at all.** When Workroom is stopped in the middle of an approval, the next start finishes it: the note
  is there, the card is gone, and you can undo it. A new note whose file you changed by then stays as you changed it; the
  record has the words you approved. An approval that fails, such as when the file cannot be written, is over: nothing
  of it is there, the card waits as before, and nothing goes on with it later. The same goes for one that the next start
  cannot finish. Where the record had the approval already, it also says that it was not done.
  Two cases take longer. With a full disk, a change can be in place while Workroom can neither write that down nor take
  it back: you are told just that, Approve and Dismiss answer the same until it can be written, and the next look at
  the notes writes it down. And where the agent's file is not there at that start, such as on a disk that is not mounted
  yet, the change waits for a later start that finds it; until then its suggestion can be dismissed only while the agent
  is not there. Where another agent has the name by then, the change is forgotten.

Work with no named agent makes no suggestions; the project's [memory](memory.md) is for that. Every suggestion, approval,
dismissal, change and undo is [in the record](record.md).

A note is a Markdown file of its own beside the agent's file, `agents/ID/notes/NAME.md`:

```
---
date: 2026-12-23
task: #134 Fix the export
---
Make data/ before the export: the script does not.
```

The header may be left out. A file that cannot be used (too long, not text, a link, with characters that cannot be seen or
more than two empty lines in a row) is listed with what is wrong, and none of it is told. Where the folder is a link, none
of its notes is used, and none is written there. To copy an agent by hand, copy its file and its folder. An agent
removed on the page, alone or with its organization, takes its notes along, and a new one of its name starts with none.
What was suggested for the one before cannot be approved for it, also after an older copy of the database was put back.

| Request | What it does |
|---|---|
| `GET /api/orgs/ORG/agents/ID/notes` | `notes`, each with `id`, `file`, `says`, `date`, `task`, `task_id` and `problem` (empty when it is used); the latest `changes`, each with `was`, `is_now` and `can_undo`; and `length` of `most` characters |
| `POST /api/orgs/ORG/agents/ID/notes` | Add one: `{"text"}` |
| `POST /api/orgs/ORG/agents/ID/notes/NAME` | Other words for it: `{"text", "was"}`, `was` being what it said when you looked; 409 when it says something else |
| `POST /api/orgs/ORG/agents/ID/notes/NAME/remove` | Remove it: `{"was"}` |
| `POST /api/orgs/ORG/agents/ID/note-changes/N/undo` | Undo a change |
| `POST /api/suggestions/N/approve` | Approve a suggestion of `suggestions` in `GET /api/state`: what you saw goes along. To add or change a note, `text`: the words to put in place, its own or yours. To change or remove one, `was`: what the note says now. 400 without them, 409 when the note says something else. A [skill](#skills)'s are both what it is for, an empty line, and its text. Advice needs neither, and is marked as done |
| `POST /api/suggestions/N/dismiss` | Dismiss it |
| `GET /api/suggestions/N/trial` | The `tasks` it can be tried on, the one it came from first; where that one can't be done again, `why` |
| `POST /api/suggestions/N/trial` | [Try it first](#try-it-first): `{"task"}` with `text` and `was` as for an approval. Only the page asks this; `workroom task` has no command for it |

Not there yet: suggestions for the prompt of a workflow's step.

#### Try it first

A lesson that sounds right can still make an agent worse. So before you say yes to a suggested note, change or removal,
you can see what it does: the agent does one task twice, once with it and once without.

1. **Start.** Press "Try it first" on the card. The task the suggestion came from is chosen already, and you can pick
   another one of that agent. If you are editing the words, yours are the ones that are tried. The card says which model
   both attempts will run on: the agent's own as it is now, also where the task first ran on another one, which it then
   names. "Start" begins both attempts. Each uses the agent's plan or budget as any task does, so it costs twice.
2. **While it runs** the card says how the two stand and links to their page, which is the one for
   [several agents](#one-task-for-several-agents). There they are called "Without the note" and "With the note", and the
   words that are tried are at the top. An attempt may ask you something: what you allowed in the first run is not
   allowed again by itself. You can approve or dismiss the suggestion at any time; a trial that still runs is then stopped.
   "Stop the trial" on the page ends it and leaves the suggestion waiting.
3. **Afterwards** the card shows what differed, side by side: how each ended, what the project's check said, how long it
   worked, what it used, and how many files and lines it changed. Workroom doesn't say which is better, and one try is
   only one try: a second could come out another way. If you change the words after that, the card says that others were
   tried. "Try it again" starts another trial, which takes the place of the first.

What holds:

- **Nothing of a trial goes into your project.** Neither attempt can be kept, finished, sent online or written to, during
  the trial or after it. When it is over both are discarded, and you can still look at them. If you go back to a Workroom
  from before it could give one task to several agents, that one shows the two as ordinary tasks: it can't finish them,
  but it doesn't stop you from writing to them or pushing their branches.
- **The suggestion is the only difference.** Both attempts are the agent as it is now, with its instructions, account,
  model, and approved notes and skills. Both start from the version of the project the task started from, with its first
  message and files. Only the second is told the suggested words. No other task is told them, and nothing about the agent changes.
- **Only you start one**, each time, on the page. No agent, coordinator, schedule, hook or workflow can.
- **Which tasks can be done again:** one that this agent did in this organization, that changed one project, whose
  project is still there and still has the version it started from. The card says why when the task it came from can't. A
  task on a workflow of your own is done without the steps of its workflow.
- **When one can't start**, for example because a budget is used up, it says why. The other goes on, and the card says
  that there is nothing to compare.
- **It ends too** when its project moves to another organization. The card then says only that.

The start and the end of a trial are in the [record](record.md), with who, which suggestion and which task.

### Skills

Some things take a page: how a stock list is cleaned before it is counted, step by step. That is a skill: a longer
how-to with a name and a line that says what it is for. An agent is told the name and that line at the start of a task,
and opens the text when the work needs it.

A skill goes the same way as a [note](#notes): the agent suggests it (`suggest_skill`), a card in Needs you shows it,
and only you put it in place. What is said above of approving, editing, dismissing, undoing, a stop in the middle and
the record holds for both. What is different:

- **The card** shows the skill's name, what it is for and its whole text above the buttons, nothing folded. For a change
  it shows what is different line by line, and then the whole new text.
- **Try it first** works [as for a note](#try-it-first): the attempt with the skill can open the suggested text, and the other can't.
- **What an agent is told** in a task is fixed when the task is made: which skills there are and what each is for. The
  text is read when the agent asks for it (`read_skill`), so it is the text of then; one you removed since is said to be
  gone. While the task's project is in another organization than the one the task was made in, its agent is told of no
  skill, opens none, and suggests nothing. The agent is told that skills are words and change no rule, tool, network, login or model.
- **Nothing is installed.** A skill is not copied into the work copy or into an agent program's own skills folder.
- **Limits**: 10 skills an agent. An agent can suggest a text of up to 8,000 characters and 300 for what it is for; you
  can write 20,000 and 1,024. The limits of suggestions a turn and waiting count notes and skills together.
- **On the Agents page** they are under Notes: open one to read it, add, change, remove and undo. A skill keeps its
  name; for another name, add a new one and remove the old one.
- **From a SKILL.md you have**: press Add a skill and paste the whole file into any of the fields, before you write what
  it is for or the how-to. Its header fills the name and what it is for, and the rest is the how-to; a name you
  typed before stays, and nothing is saved until you press Save. Other keys of the header are not taken over, and a line
  names them. What Workroom can't read as a `SKILL.md` stays plain text. Where it begins like one, with a line of `---`,
  the line says why it could not be read, such as a description with a colon that is not in quotes; and when the field
  could not hold all of it, that only its beginning is there.

A skill is the file `agents/ID/skills/NAME/SKILL.md`, in the format of
[agentskills.io](https://agentskills.io/specification):

```
---
name: "stock-list"
description: "Cleans the stock list before it is counted. Use it when a stock list comes in."
metadata:
  workroom-date: "2026-12-24"
  workroom-task: "#134 Count the stock"
---
1. Take out the rows with no article number.
2. Sort by shelf.
```

`name` is the folder's name: up to 64 of a-z, 0-9 and single hyphens, none at an end. Workroom reads `SKILL.md` and
nothing else. Other files in the folder, and other keys such as `allowed-tools` or `compatibility`, are left as they are
and not used: `allowed-tools` allows nothing here. The page names them (of the files the first eight, and how many more
there are). Where a comment in the header would be lost, the skill is not changed, and Workroom says so. A file that cannot be used is listed with what is
wrong and not told, and no link is followed. Removing a skill removes its `SKILL.md`; other files you put beside it stay.

| Request | What it does |
|---|---|
| `GET /api/orgs/ORG/agents/ID/skills` | `skills`, each as a note is in `notes`, with `unused`: the keys and files that are there and not used; `changes` as for notes; and `length` of `most` skills |
| `POST /api/orgs/ORG/agents/ID/skills` | Add one: `{"name", "text"}`, `text` being what it is for, an empty line, and the text of the skill. With `{"file"}` instead, a whole `SKILL.md`, nothing is saved: the answer is its `name`, its `text`, and `unused`, the other keys of its header. 400 when it can't be read as one |
| `POST /api/orgs/ORG/agents/ID/skills/NAME` | Other words for it: `{"text", "was"}` |
| `POST /api/orgs/ORG/agents/ID/skills/NAME/remove` | Remove it: `{"was"}` |

A change of a skill is undone with the same request as a note's.

## Tools (MCP servers)

A tool is an [MCP](https://modelcontextprotocol.io) server: a program, or a remote service, that gives an agent more
tools to call (a search of your documents, a tracker, a database). You add it on the Tools page and say there who may
use it: every agent, or the named agents you pick. Workroom gives a task the servers for every agent and those its named
agent lists, and no other; a tool that nobody may use yet is given to no task.
Besides these, every agent is given Workroom's own server, `workroom`: for reading web pages
([messages.md](messages.md#the-web-web_search-and-read_web_page)) and, but for a quick chat's, for messages between
agents ([messages.md](messages.md)) and for reading other items' sessions
([messages.md](messages.md#reading-other-sessions)), unless `messages.reach` or `sessions.reach` is `off`. Every kind of agent gets the same tools of that server,
each the way its program takes tools:

| Agent | How it gets Workroom's tools |
|---|---|
| Claude Code, an ACP agent that takes servers over HTTP | As a remote server on the sandbox's own proxy address |
| An ACP agent that takes none over HTTP (Hermes Agent), Model only | As a program in the sandbox, `workroom-tools` (this program, shown read-only under that name), which passes each request on to the same server |
| [Pi](#pi) | Through an extension Workroom adds to its launcher, which starts that same program |

An ACP agent's calls of these tools go by its rules like any tool's: ACP names a tool call by
its kind, not by its server, so the rule that lets Claude Code's calls of them pass does not reach them yet.

**The machine says what a tool is.** Each is a table of the settings file, named by a short id (lower-case letters,
digits and dashes):

```
[mcp.docs]
name = "Company documents"
command = "/opt/mcp/docs-server"
args = ["--root", "/srv/docs"]
env = { DOCS_LANG = "en" }

[mcp.search]
url = "https://mcp.example.com/mcp"
agents = "every"
```

| Key | What it is |
|---|---|
| `name` | What you call it, at most 60 characters. The page and "Before you start" show it; agents and files go by the id. Without one the id is shown |
| `agents` | `"every"`: every agent gets it. Left out: only the named agents whose files list it. No other word is taken |
| `command` | A tool that is a program: an absolute path on this machine, or the bare name of a program on the agent's PATH (in a tool folder of `agent.tools`, or in `/usr/bin`, `/bin`). The sandbox puts an empty folder of its own over `/usr/local/bin`, so a program there is named by its path, and is then shown by its one file |
| `args` | The words after the program, a list of strings |
| `env` | Variables the program is started with, a table of plain values. A name that looks like a credential (`API_KEY`, `GITHUB_TOKEN`), or one Workroom sets itself (`WORKROOM_...`), is refused |
| `url` | A remote tool, which Workroom calls for the agent: `https://HOST[:PORT][/PATH]` and nothing more. Plain `http://`, a name and password, and a question mark are refused |
| `key_header` | Of a remote tool that wants a key: the header the key goes in, usually `authorization`. The key itself is never here ([below](#a-key-for-a-service)) |
| `orgs` | With `key_header`: the ids of the organizations whose agents may use the tool, a list. Left out or empty: nobody |

A table has `command` or `url`, not both; `key_header` and `orgs` go with `url` only.

**A short list to pick from.** The Tools page ends with a few services people use, each with what agents can do there and
whether it needs a key or a sign-in. Pressing one opens the form of a new tool with its name and address filled in, and a link to the
service's own help page. The list is a file of the page (`web-app/src/pages/known-services.json`): an entry goes in only
when the service's own pages name the address, with the day that was read. Nothing on it is added or recommended by
Workroom, and showing it sends nothing. `scripts/known_services.py` asks each address whether it still answers; no test
runs it, because it goes out to the services themselves. A service is not on the list when its own
pages say that it lets in only the programs it knows, or that an app has to be made there first.

**Who may use it** is one of two things. With `agents = "every"`, every task gets the tool, whatever project it is in and
whichever program runs it, with a named agent or without, and so does every quick chat. A turn of a workflow's step
that only reads the work ([`access: read`](workflows.md#a-step-that-only-reads)), or tries things in a copy
([`access: try`](workflows.md#a-step-that-tries-things)), does not: what a tool changes is outside what Workroom keeps read-only or throws away, and
nobody chose the tool for that step. Otherwise the agent's own file says which it uses, by id only:

```
---
name: Docs writer
kind: claude
tools: [docs, search]
---
```

The file holds nothing else of a tool: no program, no address. An id that is not a table of this machine's settings
leaves that agent out, with what is wrong said (`GET /api/orgs/ORG/agents`, `GET /api/mcp`, `workroom config orgs`), as a
missing account does. The task keeps the ids its agent had when it was made, less those you took back from that agent
since; which tools are for every agent, and what each id is, comes from the settings as they are when a turn starts. A
turn that runs keeps the tools it started with. A task whose own tool has gone from the settings, or with a tool whose
program is not there, does not start: it is not run with fewer tools than its agent is given.

**No key in the settings.** A tool's table has no place for a key, a token or a password itself, and a value that looks
like one (in `args`, `env`, the address or the header's name) is refused, so none is written in the settings file or the
record. That check goes by shape and catches the plain cases. The key of a service is given on its own
([below](#a-key-for-a-service)). A program that needs one, and a service you sign in to on its own page, are not
supported yet.

**A program runs inside the agent's sandbox.** The agent program starts it, so it is fenced as the agent is: it sees
the work copy, `/usr`, the tool folders, and its own file, which is shown read-only at
`/opt/workroom/mcp-programs/ID/NAME` when it lies in none of those. Only that one file is shown, not its folder: a
server made of several files belongs in a tool folder (`agent.tools`), named by its bare name. It reaches no place on
the network but those you opened to commands and tool programs
([`agent.commands_egress`](#who-gets-to-the-network)). `/usr/local/bin` is the one folder of `/usr` the sandbox does not show:
a program there is shown by its one file when named by its path, and refused, with why, when named by its bare name. A program whose path lies among private files (`~/.ssh`, `~/.config`,
Workroom's data folder, any account's login folder) is refused. So is one the sandbox could not run, as the agent
program is: a bare name whose file on PATH is a link to a place the sandbox does not show (a link in `/usr/local/bin`
into a home folder), and a script whose runner (`#!/usr/bin/env node`) is in neither `/usr` nor a tool folder.

**A remote tool is reached by Workroom, not by the agent.** The agent program is given an address of Workroom's own for
it, inside the sandbox, and Workroom calls the service from outside: so every kind of agent has the tool, Pi and Model
only too, and the service's place is on no task's network list. The service hears the name of the tool and the words of
the call, and nothing of you, the project or this machine. Only what the agent's task was given is there: another task's
service is not. One whose `url` changed in the settings while a turn runs is not called until the next turn.

Workroom speaks the protocol's version of 2026-07-28 and, to a service that does not know it, those from 2025-03-26 on.
It does not follow a redirect (the row says where it leads), gives a service a key only when you gave it one, no sign-in
yet, and answers nothing a service asks back. The address may be on your own network, as you typed it; a name that leads to this machine
is refused.

### A key for a service

Many services want a key. Give it in the form of a new tool, or from the tool's row (**Give it a key**), or in a terminal,
where it is asked for and not shown: `workroom config mcp ID key`. With `status` after it the command says whether there
is one, and with `remove` it takes it away.

- **Where it is kept.** In one file, `keys/tools/ID.json` in Workroom's data folder, which is outside every sandbox and
  readable by your user only, as an account's key is ([API keys](#api-keys)). The settings, the record, the database, a
  backup and the page never hold it; the page and the record show its last four characters when it has 20 or more.
- **Where it goes.** To the tool's address and nowhere else, in one header: `Authorization: Bearer KEY`, or a header
  you name because the service's help pages do (`X-API-Key`), and then the key alone. A header that would change the
  request itself, such as `Host`, `Cookie` or `Content-Length`, is refused. Workroom adds the key outside the sandbox, so
  the agent has the tool and never the key. At another address, or with another header, the key is not used: put the tool
  at another address and its key is deleted.
- **Whose agents get it.** Those of the organizations you name, and at first only those of the one that is open. This
  comes on top of who may use the tool: "every agent" then means every one of these organizations. A task or quick chat
  of another organization does not get the tool, its named agent that lists it does not start, and the other
  organization's page does not show it. A project moved to another organization goes by the new one. When an organization
  is removed, the key no longer works for it, also when one is made again under its name; a key that was for that one
  alone works for nobody until you name another.
- **It asks again.** The first key, another header, or another organization changes what agents can do, so "Before you
  start" asks again, and what you allowed for the service's tools goes back to *Ask me*. Another key in place of the
  one there asks nothing.
- **When it is missing or refused.** With the key taken away the tool stays, says that it needs a key, and nothing is
  sent to the service. A service that does not take the key says so in the tool's row.
- **What comes back.** Should a service repeat the key in an answer, Workroom puts `[the key]` in its place before the
  agent sees it. One that sends it back changed (cut in two, turned around) is not caught.

What an agent does with such a tool, the service takes as done by you, with all the key allows. Give it a key that can do
no more than you need, if the service lets you make one. A key removed here still works elsewhere: revoke it where it was
made.

### Signing in to a service

Some services give no key and want you to sign in on their own page. The row of such a tool says that it **wants a
sign-in** and has a button for it; so has every other service's menu (**Sign in**). It is OAuth 2.1, as the tools' protocol
has it. It was tried against made-up services only.

- **It takes two presses.** The first finds out where you sign in and changes nothing: the form shows you the site and the
  rights that are asked for. The second opens that site in your browser, where you say yes. Workroom never sees your
  password.
- **Coming back.** Your browser is sent to a small door of Workroom's own on this computer (`http://127.0.0.1:PORT/back`),
  open for ten minutes and for this one sign-in. When your browser is on another device that page does not open: copy its
  address and paste it into the form, which stays open for that. It is checked the same way.
- **Where it is kept and where it goes.** As a key is: in one file, `keys/signins/ID.json` in Workroom's data folder,
  outside every sandbox, readable by your user only, and in no backup, record or page. It is sent to the tool's address
  alone, and to the site it came from when it is renewed or ended. An agent never has it.
- **Whose agents get it.** Those of the organizations you name, at first the one that is open, as with a key. A tool has
  a key or a sign-in: one takes the other's place. The first sign-in, one at another site, or another organization puts
  what you allowed for the tool back to *Ask me*, and "Before you start" asks again when who may use it changed.
- **It is renewed by itself**, shortly before it ends. When the site says that it is over, the row says so, nothing is
  sent to the service, and you sign in again. A site that cannot be reached ends nothing.
- **When a service wants more rights** than you gave, the call fails and the row says so. Nothing is asked for by itself;
  signing in again asks for them.
- **Signing out** (in the row's menu) deletes the sign-in from this computer first and then tells the site. Where the site has no way to be
  told, take Workroom out of its list of connected apps. In a terminal: `workroom config mcp ID key remove`.

Some services let in only the programs they know. Workroom then says so, and a key is the way, if the service has one.

### What agents may do with a service

**You choose for each tool of a service.** Its row on the Tools page lists what it offers, in its own words, with three
choices for each: *Ask me* (as it starts), *Allow*, and *Off* (agents are not told of it, and a call is refused).
*Allow* counts where your rules would ask; a rule that denies stays. *Ask me* and *Off* also take back an "Always allow"
for that tool. Workroom asks a service what it offers when you add it, when you press **Look again**, when an agent
starts with it, and before a call.

**A tool that changes asks again.** What a service says of a tool is all that you and the agent go by, and it can say
something else tomorrow. When the description, the words it takes or anything else it says of a tool is not what it was,
*Allow* and every "Always allow" for it are gone before anything is sent, and the next request shows the old words beside
the new. A call the agent wrote for the tool as it was, or that you allowed before it changed, is not sent. A service
that does something else behind the same words cannot be told from one that does not.

**A call that takes long** comes back to the agent with a number after some 15 seconds, and the agent gets its result
with Workroom's `wait_for`. A call is given up after 10 minutes, or when the turn ends; a turn has at most eight open.

**No other server gets in.** Claude Code is started with `--mcp-config` naming a list Workroom wrote
(`/opt/workroom/mcp/servers.json`, read-only in the sandbox) and `--strict-mcp-config`, so it loads those servers
and none it would find itself: not a `.mcp.json` in the repository, not its own `.claude.json`, not a plugin's. With
no tools it gets `--strict-mcp-config` alone, and so no server. There is no setting that lets a repository's own
`.mcp.json` in: a server a project needs is added to the settings by the person, and named by an agent. An ACP agent
gets the servers as `mcpServers` of `session/new` and `session/load`. One that said at `initialize` that it takes servers
over HTTP (`mcpCapabilities.http`) gets Workroom's address for a remote tool; any other, and Pi and Model only, gets
`workroom-tools` for it, a program in the sandbox that passes each request on to Workroom.

**Every call asks first.** A call of an MCP tool comes to the same rules as any other tool. Claude Code names it
`mcp__ID__TOOL`, which is one of the "other tools" (`rules.other_tools`, `ask` by default): you are asked, with the
tool's name and its input (for a remote one also where it goes and what the service says of the tool); "Always allow" holds for that tool of that server, in the task or in every task of the
project, and can be taken back in the project's settings; `deny` refuses them all. Changing or removing a tool takes
out every "always allow" for its tools (`mcp__ID__...`), of every task and project, and the record's
`settings.mcp.change` or `.remove` says how many (`grants_dropped`): they were given for what the tool was. A change
made in a text editor or with `workroom config` takes them out too, when Workroom next reads the file
(`settings.mcp.grants_dropped`); one made while Workroom was not running does so at the next start. A request asked before its tool
changed can be allowed once, not always. A tool taken out of the settings while a turn runs is no longer the task's:
every request of the agent is refused by rule from then until the turn ends, and the next turn does not start without
it. An ACP agent's request comes by
the kind the agent gives it, usually `other`, so a change of a tool also takes out the ACP agents' "always allow"
answers (`acp:...`) of every task that has the tool, and of those tasks' projects; for a tool that is or was every
agent's, those of every task and project, and giving a tool to every agent takes them out too. A new name alone takes
out nothing. A remote tool's call is asked about by Workroom itself, where it arrives, under the name
`mcp__ID__TOOL` for every kind of agent, and also when a program or a command in the sandbox makes it. An ACP agent that
asks about such a call by itself, as its kind, is asked about twice. A tool taken back, from every agent or from one of them, on the Tools page or on the agent's own, takes its
answers with it in the same way, so that an agent given it again asks first; one taken out of an agent's file in a text
editor does not. Under the wall, Claude Code's hook is asked before an MCP tool's call
as before any other, and a request that names the sign-in is refused by rule.

**"Before you start" names the tools, and who may use them.** Each tool is in the text, with its program and words or
its address, and "for every agent", the named agents, or "for no agent yet". Adding one, changing one or giving one to
more agents asks again before the next agent starts, on whichever page or in whichever file it was done; taking one
away, or back from an agent, asks nothing. What you accepted before Workroom named who may use a tool counts for the
named agents, and never for every agent.

Over the API, each change in the record, by the person (`settings.mcp.add`, `settings.mcp.change`,
`settings.mcp.users`, `settings.mcp.remove`, `tool.key.set`, `tool.key.remove`, `tool.sign_in.set`,
`tool.sign_in.remove`; a named agent's file changed with it has an entry of its own):

| Request | What it does |
|---|---|
| `GET /api/mcp` | Every tool: `id`, its `name` or null, `kind` (`stdio` or `http`), its `command`, `args` and `env` or its `url` and `place`, for a remote one what it `offers` (below), `in_sandbox` (where the sandbox shows a program), `ok` and `problem` (a program that is not found), whether it is for `every` agent, and the named `agents` whose files list it. `problems` lists each agent file that names a tool this machine does not have |
| `POST /api/mcp` | Add one: `{"name", "command", "args", "env"}` or `{"name", "url"}`. With no `id`, one is made from the name. `users` says who may use it, as below; without it, nobody yet |
| `POST /api/mcp/ID` | Change one; a key left out stays as it is, and who may use it is not changed here |
| `POST /api/mcp/ID/users` | Who may use it: `{"every": true}`, or `{"agents": [{"org", "id"}]}`, exactly these named agents (an empty list: nobody). Their files are written as the Agents page writes them. With `every`, the files stay as they are, so the same agents are picked when you take it back from the rest |
| `POST /api/mcp/ID/key` | Give a remote one a key: `{"key", "header", "orgs"}`. Without `header` it goes where it went, else in `authorization`; without `orgs`, it is for the organizations it was for, else the one that is open. Without `key`, the one that is kept stays |
| `POST /api/mcp/ID/key/remove` | Take the key away; the header and the organizations stay |
| `POST /api/mcp/ID/connect` | Begin to sign in to the service of a remote one: `{"orgs"}`, as for a key. The answer has the `site` where you sign in, the `address` to open in a browser, the `rights` asked for, `orgs`, `back` (where the browser is sent) and `until`. Nothing is changed yet |
| `GET /api/mcp/ID/connect` | How far that is: `stage` (`none`, `waiting`, `changing`, `done`, `late`, `left`, or `failed` with `why` and `details`), `site`, `until`, `back` (which one it is: another may have been begun since) |
| `POST /api/mcp/ID/connect/back` | The address the browser was sent back to, when it did not open: `{"address"}` |
| `POST /api/mcp/ID/connect/stop` | Let it be: what comes back is not taken any more. With `{"back"}` only that one, not another begun since |
| `POST /api/mcp/ID/disconnect` | Sign out: delete what is kept and tell the site. `said` says what was done |
| `POST /api/mcp/ID/look` | Ask a remote one now what it offers: `tools`, each with its `name`, `description`, `takes`, `reads_only` (what the service claims), `choice`, `print` (a fingerprint of all that is said of it), `gone`, and `was` when it said something else at your last say; and `look`, when it was asked and what was wrong |
| `POST /api/mcp/ID/choice` | Choose for one of its tools: `{"tool", "choice": "ask" \| "allow" \| "off", "print"}`. `allow` is refused when `print` is not what the service says now |
| `POST /api/mcp/ID/remove` | Take one out of the file. Refused while a named agent names it |

`workroom config` reads and checks these tables with the rest of the file, and has no command that writes them, but for the key.

**What this does not hold.**

- A tool that is a program is code you chose, running where the agent program runs. It can read what that program
  can, the sign-in file included while it is shown, and it does what the agent asks of it: a server that reads any
  file it is asked for reads that one too. The wall's hook and the rule on requests that name the sign-in catch the
  plain cases. Add only a program you would run yourself.
- A remote tool is sent whatever the agent passes to it: an agent that read the project can put it in a call. The card
  shows it all; with *Allow* nobody reads it first. Workroom checks the service's certificate, not who runs it, and a
  service's claim that a tool only reads is shown as a claim.
- What a service answers goes to the agent marked as text from the web, not instructions; a model may still follow it.
- An ACP agent reads MCP lists of its own: Antigravity CLI `.agents/mcp_config.json` in the working folder, Copilot
  CLI `.mcp.json` and `.github/mcp.json` there (when it trusts the folder) and a GitHub server built into it. ACP has
  no word for "these and no other", so a repository can bring such a server to those programs. One that is a program
  runs inside the sandbox and reaches only what is open to commands. One at an address is reached by the agent program
  itself: a turn of Copilot's is refused when its lists name a place that is the agent program's alone
  ([Who gets to the network](#who-gets-to-the-network)); Antigravity's list is not looked at. The lists in the agent's own home folder are removed
  before each turn (the table under [What each needs](#what-each-needs)).
- What the tools of a server that is a program are is its own to say, and can change between turns.

Checked so far: with the stand-in programs, a stand-in server and stand-in services, in the real sandbox (`make test-flow`). Claude Code
2.1.347, without a sign-in, started with a list in this format and `--strict-mcp-config`, connected to the stand-in
server and offered its tools as `mcp__echo__...`; no real model has called one through Workroom yet. That version
did not load a `.mcp.json` from a folder nobody had trusted even without the flag; its documentation says `claude -p`
loads one without asking, and the flag is what Workroom rests on.

The page's Tools view has two parts. **Every agent can already** says what agents can do with Workroom's own tools: a row
for each ability ("Search the web", "Ask you a question"), not for each call, with how it stands as this computer is set
(on, asks you first, off, or where it applies), where agents differ, and a way to the setting that decides it, when there
is one. A row opens to the calls it is made of. The rows are the server's (`GET /api/abilities`, which only reads:
`engine/abilities.rs`), and a test holds them to the tools agents are handed (`engine/mcp_server.rs`): one with no row
fails it, and so does a row with a tool that is gone. A project, an organization or an agent can be set apart from what
is said there. **Added by you** lists every tool of the settings with who may use it, what a remote one offers and what is wrong, and adds,
changes, gives and removes tools through the requests above; when "Before you start" asks again after that, it says so.
The Agents view gives a named agent its tools (a switch for each tool of this machine), written to its file's `tools`; a
tool for every agent is on there and is changed on the Tools page.

Not there yet: a tool that needs a key, a project that narrows the tools its tasks may be given, and a tool
with several files outside a tool folder.

## What each needs

| | Antigravity CLI | Copilot CLI |
|---|---|---|
| Sign in first, in a terminal | Run `agy` once and sign in with Google | `copilot login` |
| Its sign-in file (shown read-only until the conversation is open) | `~/.gemini/antigravity-cli/antigravity-oauth-token`, where the program keeps it when the machine has no keyring | `~/.copilot/config.json`, where `copilot login` keeps the token when the machine has no keyring |
| Network list (default) | `daily-cloudcode-pa.googleapis.com:443`, `aicode.googleapis.com:443`, `oauth2.googleapis.com:443` | `api.github.com:443`, `api.githubcopilot.com:443`, `api.individual.githubcopilot.com:443` |
| Settings removed before each turn | `~/.gemini/antigravity-cli/settings.json`, `~/.gemini/config/hooks.json`, `~/.gemini/config/mcp_config.json` in its own home | `~/.copilot/settings.json`, `~/.copilot/mcp-config.json` in its own home |

The network lists come from each program's logs and its maker's documentation. They are a start, not a promise: a place
that is missing shows in the page's count of refused places after a turn, and is added with `agent.egress` (for the
agent program itself; [who gets to the network](#who-gets-to-the-network) says what its commands reach). A Copilot
Business or Enterprise plan uses its own host (`api.business.githubcopilot.com`, `api.enterprise.githubcopilot.com`).

The sign-in stays where the program keeps it. Workroom never opens it: the file is shown read-only in the sandbox,
and a link to it is put where the program looks, under the agent's own home folder there. A program that renews its
sign-in during a turn cannot write the new one back; sign in again with the program itself when a turn says that the
agent is not signed in.

The file is shown only until the program has opened its conversation. Before each turn, Workroom gives the sign-in
file a second name (a hard link) in a folder of its own data folder, and that folder is what the sandbox shows. Once
the program answers `session/new` or `session/load`, which it does only after it has checked its sign-in, Workroom
removes that name, and only then sends the prompt. A tool call can only come after the prompt, so the agent's tools
and the commands it runs find no sign-in in the sandbox. A hard link needs the sign-in file and Workroom's data folder
on one file system; where they are not, the file is shown for the whole turn, as before, and the Sandbox tab says so.

These programs also see the system's list of trusted certificates (`/etc/ssl/certs`, and `/etc/pki` where the system
keeps it there): Antigravity CLI is a Go program and Copilot CLI uses the system's OpenSSL, and neither can check a
server, even to renew its sign-in, without it. Claude Code carries its own list.

The program must be a program the sandbox can run on its own. Copilot CLI installed with npm puts a node launcher on
`PATH`; Workroom runs the native program from the npm package for this machine instead
(`node_modules/@github/copilot-linux-ARCH/copilot`), so the sandbox needs no node. Another script whose interpreter the
sandbox does not show is refused before the turn, with its interpreter named.

## Who gets to the network

A network list says where an agent may connect. It cannot say whose account is used there: at a service where anybody
can have an account, a command with somebody else's sign-in could send your files to theirs. So only **the agent program
itself** gets to the places on the list, since it has the sign-in you gave the task. A command it runs, or a tool that is
a program, is refused there, and the refusal says so.

"The agent program itself" is the very process Workroom started for the task, not any program that runs the same file: a
second copy that a command starts is refused too. How Workroom tells them apart is in
[architecture.md](architecture.md#the-path-of-a-task), step 4. What cannot be told is refused.

| Setting | What it opens |
|---|---|
| `agent.egress` | The places the agent program itself reaches |
| `agent.commands_egress` | Places that its commands and its tools that are programs reach too, `host:port,...`; empty by default. For this computer or one project |

Open a place to commands only when the work needs it, such as a package site for `pip install`: whatever a command can
read can then be sent there, into anybody's account. "Before you start" asks again when a place is added. Claude Code's
own commands have no network whatever you open, since its own command sandbox takes it from them; its tools that are
programs reach an opened place. An account on a model server of your own, or with an API key, is as before: its one place
is open to all that runs in the sandbox, and this setting is not used for it.

**An agent started through a launcher.** A program that only starts the real one (`npx`, a wrapper script that does not
use `exec`) is not the program that connects, so its connections would be refused. Workroom looks for that when it asks
the program what it offers (at its start, and when an account is added or changed), and says it on Accounts; again when
the program answers in a task, before the prompt is sent; and for Claude Code, which is given the prompt at once, in the
first seconds of the turn. The words name the program that really connects and the setting to name it in. A wrapper that
ends in `exec` is no launcher: the process stays the same.

**Files of the project that make Copilot connect.** In a folder you told Copilot to trust, it connects by itself to
addresses named in the project's files, with the sign-in written there, and an agent could write such a file in one turn
for the next. Before a conversation is opened or loaded, and before each prompt, Workroom reads these files, and does not
send the prompt when one names a place that is the agent program's alone, or cannot be read for sure:

- lists of tools: `.mcp.json`, `.github/mcp.json`
- hooks that post to an address (`"type": "http"`): `.github/hooks/*.json`, and `hooks` in `.github/copilot/settings.json`,
  `.claude/settings.json` and the file for one person beside each (its name ends in `.local.json`);
  the hooks in your own folder (`~/.copilot`) are yours and are not looked at
- custom agents: `mcp-servers` and `hooks` at the head of the files in `.github/agents` and `.claude/agents`

It does so whether or not the folder is trusted: that stands in your sign-in file, which Workroom does not open. To use
such a tool, add it on the Tools page, or open its place to commands.

**What this does not stop:**

- A command that has the agent program make a request for it. Workroom looks at which program connects, not at who had it
  connect. Antigravity CLI opens a small web server on `localhost` while it runs, which a command might use so. One such
  way is now narrowed: a program written with Node opens a debugger on `127.0.0.1:9229` when it gets the signal SIGUSR1,
  which any program of the same person may send, so a command could once have the agent program itself make a connection
  with its sign-in. For an agent with a way out, Workroom now binds that port inside the sandbox before the agent begins,
  so a command that merely sends the signal is refused the debugger. This rests on the agent not handing the held socket
  to the programs it runs: the socket is inheritable, so a program that still held it could let the port go, but the
  agents tried do not pass it on — Node, when it starts, marks the files it inherited close-on-exec, the held socket
  among them, so what it runs does not get it. (Copilot CLI 1.0.129 opened the port; Claude Code 2.1.356 ends at the
  signal instead; Antigravity CLI was not looked at.) Holding the port in a
  process outside the agent would not rest on that, and is left for later. Where the system lets a program look into
  another's memory (`kernel.yama.ptrace_scope` is 0; Ubuntu sets 1), a command could still take over the agent program,
  whatever the debugger does. A side effect of holding the port: in an agent's own shell, `node --inspect` (and
  `--inspect-brk`, `--inspect-wait`) cannot open the debugger on 9229 and the program runs on without it — Node prints
  one line to standard error and carries on (exit 0). To debug a Node program there, give it another port with
  `--inspect=0` (any free port) or `--inspect=<port>`.
- Your own sign-in used where others can read: an agent can still send what it reads to a public place of your own account.
- Copilot files not looked at: a plugin the project turns on (`enabledPlugins`), whose own files may name an address; and
  a file that changes while Copilot works on a prompt. The same for project files by which another agent program
  connects by itself, such as Antigravity's `.agents/mcp_config.json`.

**A program that hides its open files** from others of the same person (`ssh-agent` does) could hold a connection of the
agent program's without Workroom seeing it. In the agent program's own network, where a command of any agent but Claude
Code runs, it makes the agent program's connections refused while it runs; the refusal names it. In a network of its own
it does not: each command of Claude Code's has one, with a helper of Claude Code's that hides so. A connection opened
just before such a command starts is still refused once, since the command could have been given it; the next one is not.

## Without a sandbox

Agents work in a sandbox, and that is the default everywhere. You can turn it off, for one project or for all, when an
agent needs what a sandbox keeps from it, or on a computer that cannot make one. It takes two settings, on the page under
Settings, Rules, or in a terminal:

```sh
workroom config set sandbox.off attended                     # this computer lets agents work without a sandbox
workroom config project DIR set agent.sandbox off            # this project's agents do
workroom config set agent.sandbox off                        # or: every project's
```

| `sandbox.off` | What may run without a sandbox |
|---|---|
| `never` | Nothing. The default |
| `attended` | Work that you start yourself. What a schedule, a webhook or another agent starts stays in the sandbox |
| `always` | That too |

**What you give up.** The agent, and the checks and commands of its tasks, run as you. They can read, change and delete
whatever you can, connect anywhere, and use Workroom's page as you do, so your rules, approvals and network list hold
them back no longer: such an agent could also turn the sandbox off for your other projects, or change the limit of an
organization that requires it. A limit decides what may start without a sandbox, not what one that runs so can do.
"Before you start" says so and is asked again before the first such agent starts. It is not asked
again when you turn the sandbox back on.

**What stays.** Each task still works on its own copy of the project, its program still asks as your rules say, also for a
command it hands to `run_check`, and the record still says what it did. Such a task says "no sandbox" in its head, and its details claim no wall.

**What does not start.** A step of a workflow that tries things in a copy and keeps nothing
([`access: try`](workflows.md#a-step-that-tries-things)): only the sandbox keeps what it tries to that copy. The task
says so, and what to do: turn the sandbox on for the project, or choose another access for the step.

**When it stays on all the same.** An account that uses an [API key](#accounts) keeps the sandbox, since only that keeps
the key from the agent. So does everything where an organization on this computer has `sandbox.off: never`. The project's
settings, or the task's conversation, say which it is. Turned back on, or forbidden, while an agent runs without one, its
turn is ended and its work so far is kept.

Workroom never does without a sandbox by itself: where one cannot be made, the work does not start, unless you chose this.

## Hermes Agent

[Hermes Agent][hermes] (Nous Research, MIT licence) is an agent program with a loop of its own that speaks the Agent
Client Protocol (`hermes acp`). Workroom runs it on a model server of your own, as an account:

```
[accounts.hermes-qwen]
kind = "hermes"
label = "Hermes on Qwen"
base_url = "http://127.0.0.1:8010"
model = "qwen4-35b-a3b"
context_tokens = 131072
```

and `agent.kinds = "hermes-qwen"` offers it for a task. An account of it without `base_url` and `model` is refused,
and so is the bare word `hermes` in `agent.kinds`: Hermes keeps keys for other providers in its own folder, and a
task on it is given none of them. The server speaks the OpenAI chat API under `/v1` (llama.cpp's server does);
Hermes is told `base_url` with `/v1` added.

**Install it as its maker says** (`curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`, version 1.0
or later). Workroom finds it from the launcher the installer puts on `PATH` (`~/.local/bin/hermes`), or from the
account's `program`, following it once to the launcher in Hermes' code folder (`.hermes/bin/hermes`) where it
hands on to one, as from version 1.0.4, and reads three places from it: the code (`~/.hermes/hermes-agent`), the Python environment its
package manager records for that code (`~/.hermes/installs/KEY/facts.json`), and the Python that environment was made
from. Only those folders are shown in the sandbox, read-only, at their own paths; nothing else of `~/.hermes` is,
so the keys and sign-ins Hermes keeps there (`.env`, `auth.json`), its settings and its memory stay outside. An
install whose folders are your home folder, `~/.hermes` itself, or hold or meet such a file (at any depth: each
folder is looked through whole, without following links, down to 40 folders and through 300,000 entries, and one
past that is refused), a login folder or Workroom's data folder is refused, as is a launcher Workroom cannot read.
Such an install leaves its account out, with why, in the terminal and in `workroom doctor`, as a program that is not
installed does; every other agent is offered as before. The folders are checked so again before every turn, and the
environment's Python must still be there: a turn is refused when a key file has been written into one since. Workroom
never runs the launcher: it starts the environment's Python with Hermes' own start-up and `acp` (`python -I -c ...
acp`).

**Its settings for the task come from Workroom.** Before each turn Workroom writes Hermes' managed settings (a
`config.yaml` that wins over any setting of the user's) into its data folder and shows them read-only at
`/etc/hermes`:

| Setting | Value |
|---|---|
| `model.provider`, `model.base_url`, `model.default`, `model.api_key` | `custom`, the sandbox's own address for your server (or the HTTPS address itself) with `/v1`, the account's model, the placeholder `workroom-local-model-no-key` |
| `model.context_length` | `context_tokens`, when the account sets it. Set it: Hermes 1.0 assumed a size too small for a long first prompt without it |
| `approvals.mode` | `manual`: Hermes' own approval of a dangerous command goes to the person, never to its model |
| `terminal.backend` | `local`: its commands run in the same sandbox as the program |

Hermes' own folder (`HERMES_HOME`) is a new one in the session's, so the conversation is kept across turns and a
task starts with none of your Hermes memory or skills. `HERMES_INSTALL_STATE_DIR` is set, which tells Hermes 1.0
it runs in a sandbox launcher: it then runs on the Python it was given and repairs, updates and builds nothing.

**What it asks.** In ACP, Hermes 1.0 asks before it edits a file (`edit`) and before a command its own rules call
dangerous (`execute`, such as a recursive delete); an ordinary command runs without asking, in the sandbox, with no
network but your server. Your rules answer what it asks, as for any ACP agent.

## Pi

[Pi][pi] (MIT licence) is a minimal coding agent with a loop of its own: four tools (read, write, edit, bash) and
extensions for the rest. It is also a base other agents are built on, as a launcher that starts Pi with extensions of
its own (a local-model provider, a loop guard, a different edit tool). Pi does not speak the Agent Client Protocol
itself; the [pi-acp][pi-acp] adapter (MIT) does, and starts `LAUNCHER --mode rpc` for each conversation. Workroom runs
it on a model server of your own, as an account:

```
[accounts.pi-qwen]
kind = "pi"
label = "Pi on Qwen"
base_url = "http://127.0.0.1:8010"
model = "qwen4-35b-a3b"
context_tokens = 131072
```

and `agent.kinds = "pi-qwen"` offers it for a task. As with Hermes Agent, an account of it without `base_url` and
`model` is refused, and so is the bare word `pi` in `agent.kinds`. The server speaks the OpenAI chat API under `/v1`.

**Install** Pi and the adapter (`npm install -g @earendil-works/pi-coding-agent pi-acp`). The account's `program` is
the launcher, `pi` on `PATH` when it names none; a launcher of your own built on Pi is named there instead. Workroom
reads three things from them: the launcher, the adapter (`pi-acp` on `PATH`), and the runtime the launcher's first
line names (`#!/usr/bin/env node` or `bun`), which runs the adapter too. Each script is shown read-only with the
folder of its package, at its own path, and the runtime by itself, its folder first on `PATH`. For a package npm
installed, that is the package's whole folder, wherever in it the program lies, or the `node_modules` folder it was
installed in when its dependencies are beside it there. For a launcher in a folder of your own, it is the folder above
its `bin` or `dist` (else the launcher's own folder), or the folder further up whose `package.json` names the launcher
in `bin` and that has the `node_modules`. Nothing else of your home folder is shown. When Pi cannot start because a
part of its install is missing, the task says so, with the command that installs it again. `~/.pi`, where Pi keeps its sign-ins and keys (`auth.json`), is one of the private folders no agent
is shown. A folder that is your home folder, that meets a private folder, a login folder or Workroom's data folder, or
that holds a `.env` or an `auth.json` (looked for as for Hermes) is refused, and the account is left out with why;
the install is checked so again before every turn.

**Its settings for the task come from Workroom.** Before each turn Workroom writes, in the agent's own folder of the
session, in place of whatever is there:

| File | What it says |
|---|---|
| `~/.pi/agent/models.json` | One provider, `workroom`: the sandbox's own address for your server (or the HTTPS address itself) with `/v1`, the OpenAI chat API, the placeholder key `workroom-local-model-no-key`, and the account's model, with `contextWindow` when the account sets `context_tokens`, and [how much it can think](#how-much-the-model-thinks) |
| `~/.pi/agent/settings.json` | That model as the default, `quietStartup`, so the adapter does not send Pi's start-up summary as the first words of a reply, and the thinking level to start with (`defaultThinkingLevel`) where the model has some |

A launcher that brings a local-model provider of its own reads the same server from `PI_LOCAL_BASE_URL` (with `/v1`),
`PI_LOCAL_MODEL`, `PI_LOCAL_API_KEY` (the placeholder) and, when the account sets `context_tokens`, `PI_LOCAL_CTX` and
`PI_LOCAL_MAX_TOKENS`, the longest reply to ask for, thinking included: a quarter of `context_tokens`, at most 16384,
which is what Pi itself asks for. `PI_LOCAL_MODEL_JSON` holds the model's entry of `models.json` as JSON, whatever Pi
the launcher starts: its id, size and, where the server says it, `reasoning`, `thinkingLevelMap` and `compat`. Beside
these it has `defaultThinkingLevel`, the level to start with, which Pi reads from its settings and not from an entry.
It holds no address and no password. A launcher that does not read it runs as before.
`PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1` keep Pi and the adapter from looking for a newer model catalogue or
version on the network, and `PI_SANDBOX=off` turns off the container of a sandbox extension a launcher may load:
Workroom's sandbox is around it. On Bun, `BUN_RUNTIME_TRANSPILER_CACHE_PATH=0` keeps it from writing compiled files.

**What it asks.** Pi itself asks nothing; a launcher's extension may ask before a call (a write outside the work
folder, a dangerous command), and the adapter sends that to Workroom as a permission request. When the question is
about a command (`Allow: COMMAND?`) Workroom answers it as that command, and when it is about a write or an edit
(`Allow write on PATH?`) as that write: your rules for commands and edits decide, as for the agent's own calls, so a
command your rules allow is not asked of you a second time, and one they refuse is declined. Any other question of an
extension is asked of you as before.

**Its tools.** The adapter drops the MCP servers it is given, so Workroom hands them over itself: the launcher is
started with one more extension (`-e /opt/workroom/pi/workroom-tools.mjs`, read-only in the sandbox), which starts
Workroom's own server and each [tool](#tools-mcp-servers) the task is given, a remote one through Workroom, and gives Pi
their tools as `mcp__SERVER__TOOL`. A call of a tool you added asks you first, by your rules, as any agent's does. A server
that does not start is said in the task, and the rest of the tools are given all the same.

**What the adapter says itself.** pi-acp sends its own notes ("Context nearing limit, running automatic
compaction...", "Retrying (attempt 1/3, waiting 2s)...") as parts of the model's answer, with nothing to tell them by.
The same extension says where each message of the model's begins and ends, so Workroom knows what lies between two
messages: it is shown as a line of its own, `Pi wrote, not the model: ...`, and is no part of the agent's last message,
its outcome at a workflow step or what the next step's agent is shown. What an extension tells you is shown the same
way. It also passes on what the model server says each answer used, which the adapter leaves out, so a turn's
[tokens are counted](budgets.md#the-meter) as any agent's are, those of shortening the conversation
too. This needs pi-acp 0.0.32 or newer (`npm install -g pi-acp`); with an older one the notes stay in the answer.

### How much the model thinks

For a task Pi runs, the reply box offers the thinking levels your server's model really takes. This needs Pi 0.79.9 or
newer (0.80.6 for the level `max`) and pi-acp 0.0.33 or newer: an older Pi would refuse the whole model list, so it is
given the list without them.

Workroom asks the server, from outside the sandbox and with the account's password if it has one. No model is loaded and
no answer is written:

| Server | What it is asked | What is read |
|---|---|---|
| llama.cpp | `GET /props` | Its own list (`chat_template_caps.reasoning_effort_levels`); an empty one with `enable_thinking` in the chat template is on and off alone |
| llama.cpp, unless its model sleeps | `POST /apply-template?autoload=false` | The prompt each level gives, which shows the server's own default, and the levels of an older server that lists none. A sleeping model is not asked: this would load it |
| vLLM, and any server whose list of models gives the model's `max_model_len` | `POST /tokenize` | The tokens of the prompt each level gives. A level refused with a 400 is not offered |

- A level that gives the same prompt as another, or as a word nobody knows, is offered once or not at all. Some chat
  templates write any word they are given into the prompt, so a difference proves nothing: of such a model `low`,
  `medium` and `high` are offered, as far as the server refuses none of them.
- The answer is kept with what else the server said of itself, for as long
  ([above](#several-agents-on-one-model-server)), and all the questions together are given three seconds. A server that
  could not be asked is asked again after a minute; until then the levels found last still count, unless it says that it
  serves another model or you had it asked anew.
- **When you choose nothing, the server's own default holds.** Workroom sets Pi to the level whose prompt is the same as
  with no level at all. Where none is known to be, Pi sends nothing about thinking.
- A chosen level goes to the server in `chat_template_kwargs`: `enable_thinking`, and `reasoning_effort` only for a model
  that has efforts.
- A level the server no longer takes (you loaded another model) is left out of the turn, and the task says so.
- Where there is nothing to choose, the menu says why in one line: the server can't be asked (an `https://` one, or one
  with neither page), the model always thinks the same, or Pi is too old.
- A launcher that brings its own provider is offered as it says itself, and no level is set in it that you did not
  choose.

## Model only

Model only (`kind = "model"`) is no agent program: it is the model on a server of your own, asked as a chat. Each
message goes to the server with the conversation so far, and the answer, with the model's thinking when it sends any,
comes back as it is written. Over the OpenAI chat API the model also gets tools: read, list and search the work copy's
files, write or edit a file, and run a command, all in the task's sandbox. A write, an edit and a command are asked
about first, so your rules (and you) answer them as for any agent. It needs nothing installed, so a person with only
a model server, or only a key for OpenAI, Gemini or another provider, can have the model do simple work. It stays the
bare model with a basic tool loop, not an agent program: no planning or other tools of its own, as Claude
Code or Hermes Agent bring. It also gets Workroom's own tools (to ask you a question, for one) and the
[tools](#tools-mcp-servers) of its named agent that are programs, unless their descriptions would take more than a
third of the account's `context_tokens`: they are then left out, and the reply's thinking says so. A server that does
not take tools (llama.cpp started without `--jinja`, say), or one that speaks only Anthropic's Messages API, gets the
conversation alone, and the task says so once.

```
[accounts.qwen-plain]
kind = "model"
label = "Qwen, just the model"
base_url = "http://127.0.0.1:8010"
model = "qwen4-35b-a3b"
context_tokens = 131072
```

and `agent.kinds = "qwen-plain"` offers it for a task. On Accounts it is Add an account, then A model server, then
Model only. An account of it without `base_url` and `model` is refused, as for Hermes Agent and Pi.

**How it asks.** Workroom runs a small ACP agent of its own, `workroom chat-agent`, in the task's sandbox, where it
reaches the server through the sandbox's bridge in plain HTTP. It asks in the OpenAI chat API (`POST
/v1/chat/completions`, streamed), which llama.cpp, vLLM, Ollama, LM Studio and most gateways speak; a server that
answers that path with 404 or 405 is asked in Anthropic's Messages API (`POST /v1/messages`) instead, and the
conversation keeps to the one that answered. The server must be one the bridge reaches: an `http://` address, or an
account with a [key](#api-keys), which the proxy adds outside the sandbox. An `https://` address with no key is refused
before anything starts.

**What it is told.** The project's instructions and a named agent's, when there are any, ahead of the first message;
with tools, also the working folder and how its tools work there. Nothing about the network, which it cannot reach.

**Its conversation** is kept in the session's own folder (`~/.workroom-chat/ID.json` there), so a follow-up goes on
with it. When the account sets `context_tokens`, the oldest messages are left out of a request that would not fit
(counted at about three characters a token, with a quarter of the size, at most 8192 tokens, kept for the answer),
and the reply's thinking says how many; they stay in the file. A server's refusal is shown in its own words.
What a server puts beside a tool call as a part of its own (`extra_content`, up to 64 KB for a call; a longer one ends
the turn, which says so) is kept in that file unread and goes back with the call, to the same API path only, because
some providers (Google, for Gemini 3 and newer) sign their calls there and refuse the conversation without it.

## How a turn goes

Each turn is one run of the program behind the session's fence, as with Claude Code:

1. `initialize`, version 1. Workroom offers the agent neither its file system nor a terminal: the agent works with its
   own tools, inside the sandbox, on the work copy.
2. `session/load` of the session's conversation, when there is one and the agent can load it, else `session/new` with
   the work copy as its working folder and the MCP servers of the task's agent ([tools](#tools-mcp-servers)), none
   when it names none. What the agent sends again while it loads is not shown again.
3. The task's choices, each one request, only when the agent offered it and it is not set already: the model and the
   thinking level (`session/set_config_option` on the option of category `model` or `thought_level`, or the older
   `session/set_model`), and plan mode (the option of category `mode`, or `session/set_mode`, to `plan` and back to
   `default`). No other mode of the agent's is ever chosen: one that acts without asking would take Workroom's rules
   out of the turn. A conversation found in any other mode (one the agent chose for itself) is put back the same way
   before the prompt. A choice the agent refuses or does not offer is said in the task.
   The agent's own request to change its mode (`acp:switch_mode`) is the person's to answer each time, as a plan is:
   no rule or "always allow" lets it through, and a rule that refuses other tools refuses it. An agent that changes its
   mode by itself during a turn, to one Workroom does not choose, is stopped at once (`agent.mode_refused`).
4. One `session/prompt`. The first prompt of a conversation is led by Workroom's note and the project's `CLAUDE.md` and
   `AGENTS.md` (each named, `CLAUDE.md` first), which Claude Code gets as its system prompt. Files attached as text
   follow the person's words; images go as image parts when the agent says it takes them
   (`promptCapabilities.image`), and a file pointed at with `@` as a `resource_link` to its place in the work copy.
5. What the agent sends becomes the same events as a Claude Code turn: its words (`say`), its thinking (`think`), its
   tool calls and their results, its plan, and the result.
6. A tool call it asks about (`session/request_permission`) goes to the person's rules by the kind the agent gives it:
   `edit`, `delete` and `move` are file changes, `execute` is a command, `read`, `search` and `think` only read, and the
   rest are other tools. The rules answer, or the person does in the page, and Workroom picks the agent's option that
   allows or refuses once. "Always allow" in the page is remembered for that kind of call in the task, or in every
   task of the project; on `execute` it can hold only for commands that start with the same words, and never for
   words that would let any code through (`bash -lc`, `python3 -c`, `sudo bash`). An `execute` call that gives its
   command as a list of words is one program run with those words, and is judged so: a `;` or `|` among them is a
   word the program gets, never the start of another command. The one exception is a list of exactly a shell (`bash`,
   `sh`, `zsh`, `dash`), `-c` or `-lc`, and a line, which is how most ACP agents send every command: that shell runs
   the line, so the line is judged as Claude Code's commands are, part by part. A call of no kind Workroom knows is
   asked about with the title the agent gave it, said to be the agent's; "Always allow" on it covers every such call,
   and the card says so.
7. When the prompt ends, Workroom closes the program's input, brings the work back and commits it.

Workroom's note says where the agent runs and how its work comes back. It does not ask an agent to report its
decisions, and it reads nothing out of what an agent says but a workflow step's `OUTCOME:` line
([workflows.md](workflows.md#how-a-workflow-runs)). A line that starts with `DECISION:` is words like any other: it is
shown as the agent said it and written nowhere else. Decision entries that an earlier version wrote to the record stay
there as they are, and `workroom record decisions` still counts them; `workroom record decide` still writes one of
your own.

A turn whose program sends nothing for `agent.quiet_minutes` (30 unless you set it; `0` for never), while no request
of its waits for your answer, is ended, and the turn says so: a model server that stopped answering, or a program
stuck on its own, would otherwise hold its sandbox and its item for good. What it wrote is kept, and a message to the
task goes on from there. A build or a test run that prints nothing for that long counts as quiet too: raise the
setting for such work. The time is counted on a clock that only goes forward, so a change of the machine's clock
does not end a turn early or keep a hung one; time the machine sleeps does not count. A turn is ended as a stop ends
it: the program, what it started, and its whole systemd scope where it has one.

An agent that goes round, asking for the very same thing again and again, is stopped, whatever program it is. What
counts is one call: the same tool with the same input giving the same answer, answered within 3 seconds, wherever it
stands among the last 500 calls of the turn. Other calls between, edits too, change nothing. Another answer begins that
call's count anew. A call that took 5 seconds or more was a real wait and begins every count anew, so an agent that
looks whether a job has ended, sleeps and looks again is left alone; so does a message that goes into the turn. A call's
time is counted from when it runs, where the program says that; where it doesn't, the time the model takes to write the
call can count as a wait too. A helper agent's calls, and its waits, count for that helper alone. At the 20th, Workroom tells the agent in the turn what it
keeps asking for, and to go another way or say what it is missing, once for a whole circle of calls; only Claude Code
takes words during a turn, so the others are told nothing. At the 100th, Workroom ends the turn: it failed, and the
conversation says why and names the call. What it wrote is kept, and nothing starts it again by itself, not a restart
and not a failed check of what it left: a message of yours does. Both are in the record (`agent.goes_round`,
`turn.ended_by_workroom`). A call whose own answer changes each time, as one with a time in it, is not noticed, nor is
one that doesn't say what it asks for; and one that comes less often than every fifth call never comes to 100 among 500.

### Keeping agents ready between turns

Every turn starts the agent program afresh by default: the sandbox's program is started, Claude Code resumes its
conversation (`--resume`), an ACP agent is asked `initialize` and loads its conversation (`session/load`), and the
program ends after its answer. That takes a few seconds on every follow-up. Set `agent.warm_minutes` (Settings, Agent,
"Keep agents ready between turns for"; `0`, the default, is off; an hour at most) and a program whose turn went well
is kept for the task's next message instead: that turn sends the message to it at once, and the page says "The agent
was kept ready from the last turn".

Between turns a kept program is held still: every process in its sandbox is stopped, so it runs nothing, writes
nothing and reaches nothing until your next message. A server or watcher the agent left running is held with it and
goes on in the next turn. The work is still read back, checked for tokens and committed after every turn, as without
the setting.

A kept program is ended, and the next turn starts one afresh, when:

- the next turn would start it differently: another model, thinking level or mode, other rules, another account or
  agent, other settings for its sandbox, network or tools, another [time zone](#the-time-an-agent-counts-in), or a
  conversation it does not hold;
- the task's branch moved by anything but the agent's own commit (`Update from main`, a commit by hand), or the task
  is finished, discarded or reopened;
- the turn that kept it failed after all (its work could not be brought out or committed), or the agent wrote a
  settings file for itself that Workroom removed;
- it was not used for `agent.warm_minutes`, more than four programs are kept (the one kept longest goes), or
  Workroom stops;
- a process of it was ended meanwhile, by you or by a system short of memory: the page says so. This is looked at before
  your message is sent, so a message an agent has read is never sent a second time.

A turn that fails, is stopped, ends on a usage limit or leaves a request waiting never keeps its program.

No agent is a reviewer to Workroom. An agent that reviews is a named agent on a step of your workflow, under the same
rules, sandbox and network as any other. It is held to reading only when its step says `access: read`
([workflows.md](workflows.md#a-step-that-only-reads)), or when your rules refuse file changes. With `access: try` it may
change anything in a copy to try it, and [nothing of that is kept](workflows.md#a-step-that-tries-things).

## The reply box's menus

The page's model, thinking and command menus show what the task's agent said it offers, kept with the task
(`tasks.agent_report`). An `agent_report` event of the task holds only what changed in it (after a turn, how
full the conversation is), so the list of commands is not repeated with every turn. For a task that has not run yet they
show what the agent offers to every task of it, kept in the database's `agent_offers` table by the agent's id, its
program as named and the words it is started with: each agent of the settings is asked once at Workroom's start, all
at the same time (the menus wait for the slowest, not for the sum), each with
no prompt and no sign-in, in an empty folder (see "The agent program itself, when Workroom starts" in
[architecture.md](architecture.md)), and each turn's report puts what it says of models, thinking levels and commands
over that. What a program said is kept across restarts; an agent whose program or words change is another row, so the
old program's models are never offered for the new one. The page's state reads it from memory, not from task rows.
Claude Code answers without a sign-in. Antigravity CLI and Copilot CLI want their sign-in before they open a
conversation, so for them only what `initialize` says is known before their first turn, and what their last turn said
is kept beside it.

- **Claude Code** answers an `initialize` control request, sent before the prompt and costing no call to the model,
  with its models (each with its effort levels) and its commands, the project's own included. Its account, which the
  same answer holds, is not kept. A task's model and effort go on the next start as `--model` and `--effort`, and
  plan mode as `--permission-mode plan`. Claude Code 2.1.346 was checked with control requests alone: `initialize`
  listed Default, Opus, Fable, Sonnet and Haiku with effort low to max, and `set_model` switched a running
  conversation's model; Workroom starts the program once a turn, so a switch takes effect from the next turn. A new
  model reads the conversation again without the prompt cache, so that turn costs more.
- **An ACP agent** sends its config options (or its models and modes the older way) with `session/new` and
  `session/load`, and its commands in `available_commands_update`; changes come as `config_option_update` and
  `current_mode_update`.

How full the conversation is shows as a ring with numbers beside the model menu ("131K / 400K"), orange from 60%
and red from 80%, with the agent's `/compact` in its menu when the agent offers one. Claude Code is asked after its
answer with a `get_context_usage` control request (`detail: "summary"`, which makes no call to the model), and its
own count is shown: `totalTokens` of `rawMaxTokens`, the window it measures against. That is the point where it
compacts the conversation by itself, not the model's whole window: on a model with a 1M window it compacts near 400K
by default. A program that does not answer within 3 seconds shows what its last answer read and wrote (`usage` of its
last `assistant` message, subagents left out) of the model's window (`modelUsage[...].contextWindow` in its
`result`). An ACP agent's number is its `usage_update` (`used` of `size`). An agent that reports neither shows no
ring.

### @ files and tasks

`@` in the reply box lists the files of the work copy, found by a part of their name: one picked goes as a chip,
`@path`, and the agent is told where it is; nothing is copied. Above them, **Recent tasks** lists your five newest
other tasks, of every project and your quick chats (not the chats of a team chat's agents), each with its project and
where it stands, so a long list of files never hides them; a word after `@` looks through more and finds one by its
title (`@find-where` finds "Find where…"). One picked goes with the
message as a text file, `task-N-its-title.md`: its summary, which Workroom builds from the task. That is how what one
task found reaches another, of any project, by your own pick and never by an agent's; what goes in it, and what the
record keeps, is in [messages.md](messages.md#what-crosses-projects-only-what-you-allowed).

### Attached files

The reply box's **+** menu, a paste and a drop attach files and pictures to a message; New task takes them the same
way, and they go with the task's prompt (they are kept with the task until it starts, and go again whenever an agent
is told the task's text in a new conversation). At most six go with one message.

- A picture (PNG, JPEG, GIF or WebP) goes as a picture, made no larger than models read, to an agent that takes
  pictures.
- A text file up to 200 KB goes as its words, after the message.
- Any other file, up to 1 MB (a PDF, a spreadsheet, an archive, a text file too large to put in the message), is saved
  in the agent's work copy as `.workroom/attachments/NAME`, and the message names that path, its size and its kind:
  the agent opens it with its own tools, in the sandbox, as Claude Code and other agents open a file dropped into
  their terminal. Nothing is converted on the host. A name used before with other bytes gets `-2`, `-3`; the same
  file sent again is used as it is. The folder holds an ignore file, so nothing in it is committed, and it does not
  keep a finished task's worktree.

**An attached file stays with its item until the item ends**, whatever step of a workflow it was sent in. Pictures and
text files are put in the folder too, beside what the message shows of them, so a later agent can open them.

- Before each turn, Workroom puts back what is not in the agent's copy, under the same name. So a step that only reads
  the work or tries things in it hands the file on, and a turn that a restart, a usage limit or a model server cut finds
  it when it goes on.
- An agent that was not told of a file yet gets one line with the names and paths, at most 20 of them. So does a turn
  that goes on after a cut.
- What an agent changes in a step that writes stays changed: a spreadsheet it filled in is what the next turn finds. A
  file it took away there comes back as you sent it. In a step that only reads or tries things, no change outlasts the
  turn. Where an agent puts a folder or a link in a file's place, Workroom leaves it alone and says so once.
- When the item is finished or discarded, Workroom's copies of the files go. Files attached when the item was made are
  also kept with its own text and stay there after its end: when you take the item up again, they go again whenever an
  agent is told that text in a new conversation. Those of later messages do not. A daily backup made while the item was
  open holds its files until that backup is removed.
- An attached file is kept as it was sent, also when it holds a sign-in key, in Workroom's database and its backups while
  the item is open.
- Only the item's own turns get them. Another item does not, nor do the items a workflow makes from this one, or a task
  carried on from a chat.

The conversation and the record show each attachment's name, kind and size (and where a saved one is), never its
contents.

### Reply to the exact words

Mark words in an agent's answer, lines of a task's change under Changes, or a place in a document it wrote, and press **Reply to this**: say what you
think of them, and press **Add**. They stand above the reply box, in the order of the conversation or the file, until you send
the message; with nothing else in the box they go alone. **Send** in the small box sends at once. At most 20 places go with one
message, each with up to 4,000 characters.

- Lines are marked with the mouse, by a press on a line's number (with Shift, up to that line), or with the arrow keys
  once the lines have the keyboard: Shift takes more along, Enter replies. They always go whole, with lines taken out and
  lines that did not change too. The [key](keyboard.md) Ctrl F2 opens the box for what is marked.
- Where a file under Changes is shown as what it is (its Preview), mark the words themselves: in a Markdown file, or a Word
  document. With the keyboard there, Up and Down mark one paragraph after another, Shift takes more along, Enter replies.
  The place is the nearest heading and the paragraph's number, or its lines in the file where that is plain text.
- In a table, a CSV file or a sheet of an Excel workbook, mark one cell or a block of them: with a drag of the mouse, with
  the arrow keys and Shift, or by touch with a tap and then the handle at the cell's corner. They are named as in a
  spreadsheet, B4 or B4 to C9, with the sheet; the agent gets their values as a small table. A picture, and a file that can
  only be saved, have nothing to mark.
- A press on a marked place, above the box or in the message you sent, brings its words back into view. Where the agent has
  changed them since, the page says so.
- What you marked is kept with the words you have not sent, in this browser's tab. When the agent ends a turn while you
  write about a file, the file is read anew, and what you wrote goes into your reply.
- Every agent program gets the same text: each place is quoted, with `>` before every line of it, and says where it is from: an
  answer in this conversation, or the file, its lines, paragraph or cells and the commit you read them at, and that the file has changed since
  when it has. Your own remark follows each. Words that came from a file or an agent cannot end their own quotation, so
  they are not taken for yours.
- The conversation shows what you marked with your message. The record says only how many places went with it.
- An attempt's own page has none of this: attempts of one task are told the same.

### A key in a message

Before a new task, a quick chat, a message (also one that waits and is changed), a side question, an answer to an agent, a
note with a move, a request to a goal, the sentences of a quick check in your own words, an agent's note or skill that you write or
approve, or the reason of a hand-over are sent, Workroom looks for a key in them, in the text files attached, and in the words you marked and what you say about them. When it finds one, nothing is sent and the page says: "This looks like a key. If you send
it, the agent and the model it works with read it, and it stays in this conversation."

- **Take it out** leaves the rest in the box, for you to read over and send. In an attached file, only what goes with the
  message changes, not your file. A button that sends words of its own, such as what the step after Finish printed,
  stays, and sends them without the key when you press it again.
- **Send it anyway** sends it as it is. The record then says that you chose it, and the beginning the key goes by
  (`npm_`), never the key.
- Escape leaves everything as it was, not sent. When the page loads again while the notice is up, a message is back in its
  task's box, not sent.
- For an agent program's own sign-in the notice links to Accounts, where programs are signed in.

It goes by the known beginnings of keys (`crates/agent/src/keys.rs`): the sign-ins of Claude Code, Google and GitHub, the
keys of OpenAI, GitHub, GitLab, Slack, Google, AWS, npm, Hugging Face and Stripe (`sk_live_`, `rk_live_`, `sk_test_` and
`rk_test_`), signed texts (JWT), and private keys as PEM blocks. Not by length: a commit number, a checksum or a long file
name brings no notice, nor does an ordinary name with such a beginning (`npm_package_name=myApp2go`,
`hf_Qwen3-Coder-30B-A3B-Instruct`): behind most beginnings a key holds an unbroken run of 20 letters and digits or more.
So a password, or a key with no known beginning, is not noticed. A certificate and a public key are no secret and bring
none.

"Try again", and "Ask again" on a side question, send the last message once more without asking again: the agent and the
conversation have it already.

A key you sent all the same is in the conversation and with the model. Discarding the task or the chat does not take
it out of what Workroom keeps: if it was a mistake, make a new key where you got it and let the old one end there. The
task's title, which names its branch and its commits, has it blanked. [`workroom task`](task-command.md) says the same
on the terminal.

## Messages written while the agent works

They wait above the box, in an order the person can change, and can be changed in place, sent now or taken back.
Claude Code gets them in the turn it is working on, as it does in a terminal: once a tool call ends, Workroom writes
each waiting message to the program's input as a `user` message, and the program reads it in before it asks the model
again. Send now writes it at once; it goes in when the current tool call ends, and the turn is not stopped. A message
that comes while the last answer is being written is answered after it in the same turn: the `result` then says
`queued_turn_count` above 0, and Workroom keeps the program's input open until a `result` says 0. Each answer is
charged once (the difference from the one before). An ACP agent's turn takes no message until it ends, so for it the
messages go one a turn, and Send now stops the turn first.

In plan mode Workroom refuses every request to change a file (`Write`, `Edit` and an ACP `edit`, `delete` or `move`)
before the rules and grants are read, whatever the agent's own mode. Commands follow the rules as in any mode.
Claude Code writes its plan without asking, to `plans/NAME.md` in its own settings folder (the one file the wall lets
its tools write there), and then asks with `ExitPlanMode` to start work on it. That request carries the plan (`plan`,
the file's text, and `planFilePath`), and the page shows it as "wants to start work on this plan", drawn as Markdown,
with Start work and Keep planning; Needs you shows its first lines and opens the task to read it. No rule or "always
allow" answers it: like a question, it is the person's every time. A request without a plan says that no plan text
was sent. Start work takes the task out of plan mode, to "asks before edits", as the program leaves its own plan mode:
the rest of the turn's requests to change files go to the rules and grants, and the next turns start out of plan mode.
Keep planning leaves the mode as it is.

A turn that only reads the work (its step says `access: read`) does not start in plan mode: plan mode holds changes
back until a plan is approved, and in such a turn no change can be made, so there would be nothing to start on. Its
agent reads and reports, as the step asks; the task keeps plan mode for the next step that changes the work. A request
to start on a plan that comes in such a turn all the same says that the agent can only read there, and its Go on lets
the agent go on reading: it switches no mode, and every change the agent tries is still refused by the step.

A turn that tries things in a copy (`access: try`) does start in plan mode: there is something to start on, and once you
approve the plan the agent tries it. That approval is for this turn alone, and nothing of what it tries is kept: the task
stays in plan mode, so the next step that changes the work shows you a plan first.

## Side questions

"Ask on the side", in a task's head, asks something about the task while its agent goes on. The answer comes from a side
agent: a copy of the task's agent, with the same account, model and thinking level, which knows the conversation so far
and may read the task's files. It changes nothing, and the task never sees the question or the answer. It opens beside
the conversation, or over it as a sheet on a narrow window or a phone. A task's side questions are listed there and in
its details; each can be asked further, stopped and discarded. One that is asked further knows the task's conversation
as it was at its first question; a new one knows it as it is now.

- **Add to the task** puts an answer in the task's reply box as a quote, below what is typed there. Nothing is sent until
  you send it.
- **What it costs.** The side agent reads the whole conversation first, so a first question costs more than the next ones.
  With a Claude subscription, what was read is kept for an hour: within it, most of the conversation is cheap to read
  again. The page says before the first question which of the two holds, by when the task last worked, and says nothing
  of time where what is read is not kept for an hour. What an answer cost stands under it. It counts on the task's
  budgets, once.
- **The files are those of the last commit.** What the task's agent has changed in its running turn is not in them, and the
  side agent is told so.
- **It asks for nothing.** It has no tool servers and none of Workroom's tools, and what would need your permission is
  refused. So it reads no web pages through Workroom.
- **It never waits.** One side question of a task runs at a time. Where the account or the machine has no room for one more
  agent, the page says so and nothing is started. An answer that a restart of Workroom cut is not begun again: the page
  says that it was cut, and Ask again asks it again.
- **After Finish** the answers stay to be read until you discard them, and no more can be asked. Discarding the task takes
  its side questions with it.
- Only Claude Code can continue a copy of a conversation. The side agent of any other program gets the newest part of
  the conversation as text, up to 16,000 characters, and may not know what came before. The page says so. The same holds
  for Claude Code where the conversation's file is gone: it deletes old ones by itself (after 30 days unless set
  otherwise).
- There are none in quick chats and team chats, and none in a project whose agents work without a sandbox: nothing would
  hold the side agent to reading there.

## Starting a new task from an earlier message

When an agent went wrong some messages ago, you can go back to that point and say it another way. Point at your message,
or reach it with the keyboard, and press **Start a new task from here**; on a phone the button is always there. New task
opens with that message's words and files, to be changed as you like. The first message has the button too: that is the
same task begun anew.

- **The task it comes from stays as it is.** Nothing in it is taken back, hidden or deleted. Each of the two says in its
  conversation and under Links where the other is, and the new one offers to archive the first.
- **The files are as they were** when that message came. A message that was sent into a running turn has no such moment of
  its own: the new task begins before that turn, and the form says before which words.
- **What was done outside the task stays done**: a message that was sent, a page that was published. So does a note its
  agent saved for the project after that message, and the new task's agent can read it as any other can.
- **What its agent knows.** Claude Code, with the same account and as the same named agent, goes on in a copy of the
  conversation that ends before that message. It knows all that was said until then and nothing after. It reads that
  first, so its first answer costs more than the next ones; the form says how much of it is cheap to read again. Any other
  agent, and an agent of a later step of the workflow, is given the newest part of the conversation up to there as text, up
  to 16,000 characters. So is Claude Code where its file of the conversation is gone, and for turns from before this version
  of Workroom. The form says which of the two it is, also when you choose another agent there.
- **It is a task like any other**: in the same project, at the first step of its workflow, with a folder of its own. What
  you allowed always in the first task alone does not hold in the new one.
- **Both can be finished.** Changes shows what each made since the project, so each has the common beginning in it. Once
  one is finished, the other counts from where the two parted, and says so. That holds while the finished work is in the
  project: once you undo its keep, or its commit leaves the base branch, the beginning is one of the other's changes again.
  Finishing the second may ask you to combine files where the two changed the same file after they parted, and where the
  second took in newer work of the project (**Update**) before the first was finished.
  A task that took in your folder's newest files after the first was kept does not get the beginning back when that keep is
  undone: it says so, and its agent can write it again.
- There is no such button in quick chats, team chats and side questions, in the attempts of a task you gave to several
  agents, and in a task that changes several projects.

## What is different from Claude Code

- **A different wall.** Claude Code's managed settings keep its tools away from its sign-in file while it is there. The
  other programs have no such settings that Workroom can make binding (Copilot CLI takes its policy files only when
  they belong to the system's administrator, and a project's own settings can switch a user's hooks off), so their
  sign-in is taken out of the sandbox before the prompt instead. That rests on the program not reading its sign-in
  file again during the turn. A program that does says it is not signed in; Antigravity CLI 1.5.30 did not, in one
  real turn. The program still holds the sign-in in its memory: on a machine where any program may read the memory
  of another of the same user (`kernel.yama.ptrace_scope` 0), a command could look for it there, and the Sandbox tab
  says so.
- **Its commands reach the network list.** Claude Code's own command sandbox takes the network from its commands; the
  other programs' commands run in the same sandbox as the program, with the same network list.
- **Its web search is Workroom's.** Claude Code at Anthropic's service searches the web itself; every other agent, and
  Claude Code on a model server of your own, asks Workroom to. All of them read web pages through Workroom
  ([messages.md](messages.md#the-web-web_search-and-read_web_page)).
- **Calls it does not ask about are not seen first.** Workroom sees a tool call before it runs only when the agent asks.
  What a program does without asking (reading files, and more in its own "accept edits" or "auto" modes) is shown as it
  is reported, and stays inside the sandbox.
- **Its settings in the work copy are read.** Claude Code is started with its user settings only. The other programs
  read settings, hooks and instructions from their working folder (`.agents/`, `.gemini/`, `.github/copilot/`, and
  others). One the agent writes there is named after the turn, as it shows in the diff, and it can change what the
  program does in the task's next turns.
- **No question tool; refusal messages need steering.** ACP version 1 has no question for the person, and a refusal
  itself carries no reason. Where the adapter announces `"_meta": {"steering": {"supported": true}}` at `initialize`
  (Pi needs pi-acp 0.0.36 or later; Copilot CLI 1.0.128 announces it too; Antigravity CLI and Hermes do not yet),
  Workroom sends the words of a refusal into the running turn with `_session/steering` (while the conversation already
  has a name). Otherwise the words wait in the line and several refusals of the same turn go together as one message
  for each person who said no, after it. Messages typed while such an agent works, "Send now", and messages from
  other agents still wait.
- **Model choice only where offered.** A task's model and thinking level reach the program only through the choices
  the program itself offers over ACP; one that offers none uses the model in its own settings, and the task says so.

## Terms

Each program's maker sets what it may be used for. As read on 2026-12-13:

- **Antigravity:** its [terms][agy-terms] allow "running the unmodified Antigravity harness through its supported
  interfaces", for example "wrapping it with a third-party user interface (e.g., via agent client protocol)". They do not
  allow using its OAuth tokens outside its own runtime, or making it a raw model proxy. Workroom starts the unmodified
  program and never reads its token.
- **Copilot CLI:** GitHub's [documentation][copilot-cli] says ACP lets Copilot CLI work "as an agent in any third-party
  tools, IDEs, or automation systems", and that it is in every Copilot plan. Workroom tells it at `initialize` that a
  person is there (`_meta["github.com/copilot"].interactive`), since every turn is started by one.
- **Hermes Agent** is open source under the MIT licence, and runs on your own model server; no maker's service or
  account is involved.
- **Pi** and the **pi-acp** adapter are open source under the MIT licence, and run on your own model server.
- **Gemini CLI** is not offered. Its [terms][gemini-cli-tos] warn that using it from third-party software may be grounds
  for suspending the account, and Google replaced it with Antigravity CLI for most accounts on 2026-06-18. Gemini models
  are reached through Antigravity.

## Checked so far

- Each kind's start, sign-in link, permission requests, resume, a workflow's review step and settings removal, with a
  stand-in ACP agent
  in the real sandbox (`make test-flow`, `crates/workroom/tests/fake_acp.py`).
- Copilot CLI 1.0.125, unmodified, started by Workroom in the sandbox: it answers `initialize` with version 1 and, with
  no sign-in, refuses `session/new` with "Authentication required", which the page shows as a sign-in to do.
- Antigravity CLI 1.5.30 and Copilot CLI 1.0.121 (npm install), unmodified, on an arm64 machine, before the two fixes
  above: Antigravity answered `initialize` and found its sign-in, but could not renew it without the certificate list;
  Copilot's node launcher could not start without node. No prompt reached either model.
- After the fixes, the same programs, one prompt each ("read README.md and reply with its first line"):
  - Antigravity CLI read the file with its own tool and answered with the line, in about 8 seconds. It renewed its
    expired sign-in in memory and did not try to write it back; the file was not changed. It also asked for
    `www.googleapis.com` (its profile lookup), which was refused without harm.
  - Copilot CLI reached GitHub, which answered that the account's monthly quota was used up. Copilot sends that as its
    reply (one line, `Error: You have exceeded your monthly quota (Request ID: ...)`, and stop reason `end_turn`).
    Workroom now counts such a reply as a failed turn: a reply from Copilot CLI that is one line led by `Error: `, in
    a turn that called no tool, fails the turn with the program's words. It also asked for `exp.` and `telemetry.`
    `individual.githubcopilot.com`, which were refused.
- Copilot's native program in the npm package can be older than what `copilot --version` reports through the
  launcher (1.0.117 inside 1.0.121 here): `initialize` names the one that runs.
- With the stand-in: the sign-in is there when the conversation opens and gone before the prompt, in a first turn and
  in one that loads the conversation; no second name is left after the turn; Copilot's error reply fails the turn.
- Antigravity CLI 1.5.30, one real prompt with the sign-in taken out before it ("read README.md and reply with its
  first line, then list `/run/workroom-login/`"): the record shows the sign-in taken out as the conversation opened,
  and the program then read the file with its own tool and reached its model service, so it did not need its sign-in
  file again in that turn. Its request to list the folder named the sign-in's place and was refused by Workroom's rule
  before it reached the person; afterwards the folder on the host was empty and the sign-in file unchanged. The agent
  then ended its turn without a reply, which showed as finished; such a turn now fails, saying so. Since Dec 20 a
  turn that ends so after a rule's refusal is followed by one turn in which Workroom tells the agent what was refused
  and why ([architecture.md](architecture.md), step 5).
- Which process connects ([Who gets to the network](#who-gets-to-the-network)), each program unmodified, with a made-up
  sign-in and stand-in services:
  - Claude Code 2.1.354: every connection of its own came from the process that was started, and a tool program's from
    the tool's process.
  - Claude Code 2.1.356, a whole turn with three commands, one of them in the background: each command runs in a sandbox
    of Claude Code's own, with a network of its own, and is started by a small helper that nobody else may look into and
    that stays as long as the command runs. An earlier form of the check refused every connection of Claude Code's
    meanwhile. That helper is the reason for the rule on programs that hide their open files, above; with that rule, only
    the stand-in was run, which starts its commands the same way.
  - Copilot CLI 1.0.129, a whole turn: every connection of its own came from the process that was started; a command and
    a tool program each connected from a process of their own, and commands inherited no connection. In a trusted folder it
    read `.mcp.json` and `.github/mcp.json` as the conversation opened, before any prompt, and connected with the sign-in
    written there; in a folder that is not trusted it did not. The native program was started, not npm's script. Not
    seen: GitHub's own model service after a real sign-in, HTTP hooks and custom agents (from its documentation).
  - Antigravity CLI 1.6.2: every connection came from the process that was started. Not seen: a finished turn, and tool
    servers.
  - What was not seen ends in a refusal if it differs: a helper that connects for the program is not let through.
- With the stand-ins, in the real sandbox (`crates/workroom/tests/flow_own_login.py`, `crates/fence/tests/opener.rs`): a
  command and a tool program that each send a file with a made-up key of somebody else's to a listed place are refused,
  and the service receives nothing.
- Hermes Agent 1.0 (commit 066a7c17, installed by its own package manager), unmodified, in the sandbox, with a
  stand-in server that speaks the OpenAI chat API and calls a tool when asked: its first turn ran `head -1 README.md`
  without asking and answered with the line; the server saw the sandbox's address and the placeholder token. A follow-up
  that wrote a file asked first (`edit`) and the file came back in the commit; one that ran `rm -rf ./build` asked
  first (`execute`, "recursive delete"). Asked to read `~/.hermes/.env`, it found no such file, and `~/.hermes` in the
  sandbox held only the install's folders; `/etc/hermes/config.yaml` could be read and not written, and `curl` to
  another host failed. The conversation was resumed across four turns.
- Hermes Agent 1.0.4, installed by its own installer, on a 35B Qwen model on a llama.cpp server of the person's own
  (arm64, bubblewrap 0.6.1): it read `README.md` without asking, asked before it wrote `notes.txt`, and the file came
  back in the commit; a turn took 40 to 60 seconds, about 25 of them Hermes starting before its first request. Its
  `curl` to another host ran without asking and could not resolve the host. Asked to list `~/.hermes` and write
  `/etc/hermes`, the model declined; seen from outside, the session's Hermes folder had no `.env` or `auth.json`
  and `/etc/hermes` was read-only. The first request of each turn was refused by that server, whose template
  takes no `reasoning_effort` of `medium`, and Hermes sent it again without one at once. Its gateway started with
  each turn and ended with it. That run found that 1.0.4's launcher on `PATH` hands on to a second one, which
  Workroom now follows.
  A stand-in install (`make test-flow`) checks how it is found, started and shown.
- `tests/install/newest_agents.py WORKROOM` tries the programs found on `PATH`, without a sign-in: Claude Code, Pi and
  Hermes Agent do a whole turn with one command on a stand-in model server, and Copilot CLI and Antigravity CLI start,
  answer `initialize` and are shown as not signed in. It does not show that a real model answers, that a sign-in works,
  or anything Copilot CLI and Antigravity CLI do after signing in.
- Not yet: a full turn of a real model with Copilot CLI, and a command of a real agent's own that looks for the
  sign-in inside the sandbox.

[acp]: https://agentclientprotocol.com
[agy-terms]: https://antigravity.google/terms
[copilot-cli]: https://docs.github.com/en/copilot/concepts/agents/about-copilot-cli
[gemini-cli-tos]: https://geminicli.com/docs/resources/tos-privacy/
[hermes]: https://hermes-agent.nousresearch.com/docs
[pi]: https://github.com/earendil-works/pi
[pi-acp]: https://github.com/svkozak/pi-acp
