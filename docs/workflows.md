# Workflows

A workflow is the steps a work item goes through: a small status machine that you write. Each step is a column on a
board and a box in a graph. Workroom adds no step of its own: there is no review, no check and no approval in a
workflow unless its file says so.

A workflow is one YAML file in the `workflows/` folder of an [organization](agents.md#organizations). The board, the
graph and the text are three views of that one file; none keeps a copy of its own.

```text
config.toml
workflows/                    the built-in organization's
  default.yaml
orgs/
  newsroom/
    org.md
    agents/
    prompts/
      draft.md
    workflows/
      default.yaml            what a new task of this organization gets
      draft-and-check.yaml
      .layout/
        draft-and-check.json  where you put each box; safe to delete
```

**What is built so far.** The files, their checking, the API, the layout side file, a task that knows its workflow
and its step, moving a task by hand, the board, and the running of a workflow: its triggers and actions are
carried out ([How a workflow runs](#how-a-workflow-runs)), and schedules, which make an item at a time
([Schedules](#schedules)). On the page, the Workflows view lists an organization's workflows and opens each as a
graph whose boxes you place, which says how many unfinished items are in each step and shows them going along the
arrows as they move on, and as its text, with a panel per step for its name, kind, agent, outcomes and prompt
file, and two switches for the actions that make its agent work (`start_agent` when an item comes in, `use_outcome`
when its turn ends: an agent or a prompt given in the panel to a step with no `on` turns both on, and either can be
turned off; any other list is changed in the text); the Board view shows a project's items in the columns of its
workflow; an item's page shows its step, why it waits, and its outcomes; and the Schedules and webhooks view lists
both. **What is not built yet:** an outcome reported by a tool call in place of the last line, a changed file that
takes effect only when you confirm it, and secrets by name.

## The smallest one

```yaml
schema: 1
id: default
name: Plain board
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: doing
    name: Doing
    category: active

  - id: done
    name: Done
    category: done

  - id: dropped
    name: Dropped
    category: stopped
```

Saved as `workflows/default.yaml`, this is what every new task of the organization gets: four columns that you move
items between by hand.

## One of your own, with a build and a check

Nothing here is built in. `check` and `approve` are this person's steps, with this person's names; another
organization's workflow has none of them, or others.

```yaml
schema: 1
id: build-and-check
name: Build and check
about: An agent builds, the tests run, then I decide
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: build
    name: Building
    category: active
    agent: builder                 # a named agent of this organization, never a login or a model
    prompt: prompts/build.md       # a file in the organization's folder
    max_visits: 3                  # how often one item may come here in a round
    on_cap: needs-me               # where it goes then
    on:
      enter:    [start_agent]
      turn_end: [use_outcome]
      comment:  [start_agent]
    outcomes:
      done:    check
      blocked: needs-me

  - id: check
    name: Checking
    category: active
    manual: false                  # nobody drags an item in here
    max_visits: 3                  # as often as build
    on_cap: needs-me
    on:
      enter:
        - run_command: { run: ["make", "test"], timeout: 600 }
        - use_outcome
    outcomes:
      ok:     approve
      failed: build                # a loop; build's max_visits bounds it

  - id: approve
    name: Waiting for me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      approve: finished
      reject:  build

  - id: needs-me
    name: Needs me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      retry: build
      stop:  dropped

  - id: finished
    name: Done
    category: done

  - id: dropped
    name: Stopped
    category: stopped
```

## A review, as a step of your own

Workroom has no review of its own: no Review button, no reviewer and no task that is "under review". An agent that
reviews is a step like any other, and [`examples/workflows/build-and-review.yaml`](examples/workflows/build-and-review.yaml)
is one to copy and change, with its two prompt files and two named agents beside it (New workflow on the page offers
it under Templates as "Build and review", and writes all five files into the organization, keeping any agent or prompt of
the same name it has already)
([`prompts/build.md`](examples/workflows/prompts/build.md), [`prompts/review.md`](examples/workflows/prompts/review.md),
[`agents/builder.md`](examples/workflows/agents/builder.md), [`agents/reviewer.md`](examples/workflows/agents/reviewer.md)):
an agent builds, a second agent reads the change and ends with `approve` or `changes`, `changes` goes back to the
builder with the reviewer's findings (three builds at most since you last decided, then the task waits for you), and `approve` waits for
you to decide.

What the example's review step is, and is not:

- **It only reads.** The step says `access: read`, so the reviewing agent runs with the work read-only, nothing it
  writes is brought back or committed, and its requests to change a file are refused
  ([A step that only reads](#a-step-that-only-reads)). It is still an agent with its own network list and sign-in.
- **It sees the change, and what the builder said.** The step says `show: [diff, last_message, command_output]`:
  the reviewer is told the change on the item's branch against where the work started and the builder's last
  message, besides the step's prompt, the item and the outcome words
  ([What a step shows its agent](#what-a-step-shows-its-agent)). It reads the files too, as they are in the
  item's last commit and worktree.
- **It runs nothing, so test results are shown to it.** A step that only reads refuses commands that do more than
  look (builds, tests, scripts, loops, variables, `$( )`, output to a file), and the example's prompt tells the
  reviewer not to try. `command_output`
  gives it the end of the output of the last `run_command` on the item, with its result. The example's
  file has no such command, because which one it is depends on your project. New workflow on the page asks for
  it ("Command that tests the work"; `"check": "make test"` in `POST /api/orgs/ORG/workflow-examples/ID`): given
  one, the workflow it writes has a step `check` ("Checking") between `build` and `review` that runs it with
  `sh -c`, goes on to the review when it passes and back to the builder, who is then shown its output, when it
  fails; like the build, it takes an item at most three times since you last decided, and then the item comes to you. Without one, put such a step in yourself, as in the workflow above. Review & finish shows the last
  command a step ran on the item under "How it was tested", beside the project's own check.
- **Its findings are its reply.** The builder's step says `show: [last_message]`, so when the reviewer ends with
  `changes` the builder is given what the reviewer wrote. No file in the work carries the findings, and none is
  left there.
- **Its `approve` is about one commit.** The word moves the item only while the item's branch is still at the
  commit the reviewer was started on ([An outcome is about one commit](#how-a-workflow-runs)). It is still a word
  that moves an item to a step: nothing is merged or refused because of it, and Finish does not ask whether a
  review approved what it merges. Finishing a task is yours, as before; the item's note and its record say which
  commit was approved, to compare with the one you finish.
- **It is told what its step's prompt tells it.** What the person asked the builder along the way (follow-ups,
  answers to questions) is not passed on unless the builder says it in its last message.

### A bug review of the project as it is

[`examples/workflows/bug-review.yaml`](examples/workflows/bug-review.yaml) has one agent step and no build: a named
agent that only reads ([`agents/bug-reviewer.md`](examples/workflows/agents/bug-reviewer.md), `access: read`)
looks over the project as it is, or the part the item names, and writes one sorted list of findings in its reply;
then the item waits for you in "Findings for me", where `done` ends it and `again` asks for another look. New
workflow offers it under Templates as "Bug review" (it takes no check command). Its prompt
([`prompts/bug-review.md`](examples/workflows/prompts/bug-review.md)) asks for what makes such a list usable: say
which copy was reviewed, since the item's copy is the project's base and may be behind its remote (Workroom says
so in the item when it is); for each finding where it is, what goes wrong, how to see it and how sure the agent is;
each finding checked against the work as it is before it is listed; findings grouped by cause, with duplicates
marked; and a short ranked top 5 at the end. The agent files no issue and contacts nobody: what to file, fix or
drop is yours. It works for any work the agent can read, code or not.

### Templates to start from

New workflow on the page lists, under Templates, the built-in Basic board and each example here. Choosing one writes
ordinary files into the organization, which you then change like any other; nothing of them is built in, and a
task follows only the workflow its project uses. Besides Build and review and Bug review above:

- **Plan, build and review** ([`plan-build-review.yaml`](examples/workflows/plan-build-review.yaml)): an agent that
  only reads writes a plan and a numbered "Done when" list before any work starts, and the item waits in "Plan
  ready" for your approval. Then an agent does the work and another checks it against that list, line by line, not
  against the builder's account of it. The check step says `independent_of: [build]`, so the agent that built
  cannot check its own work ([A step someone else must do](#a-step-someone-else-must-do)), and `show: [notes, diff,
  command_output]`, so it reads the plan and the builder's note side by side. A change sent back is redone once by
  the workflow (`max_visits: 2`); after that, or when an agent is stuck, the item waits in "Needs a decision", where
  you can send it back to the build or to the plan, or stop it. It takes a check command like Build and review.
- **Software factory** ([`software-factory.yaml`](examples/workflows/software-factory.yaml)): for a stream of requests of
  any kind. An agent that only reads sorts each one: `small` is built at once, `big` is planned first and the plan waits for
  your approval, `unclear` comes to you with one question. [`prompts/sort.md`](examples/workflows/prompts/sort.md) says what
  always counts as big (signing in, money, people's data, anything sent outside): change that list first. The project's own
  check runs on the built work ([`run_check`](#the-projects-check-in-a-step)); a project without one goes on to the checker,
  who is told so. The checker is another agent, and [tries things](#a-step-that-tries-things) in a copy that is thrown away.
  Work that comes back is built three times at most since your last decision, then it is yours. Two items are built at once
  (`max_items: 2`), and nothing new starts by itself while five wait for you (`stop_new_when_waiting: 5`). What you write
  to an item that waits for you goes to the agent it is for, the sorter, the planner or the builder, and changed work is
  checked again. Give the checker a strong model on the Agents page: it is there for what the builder missed.
- **Draft and approve** ([`draft-and-approve.yaml`](examples/workflows/draft-and-approve.yaml)): for writing that is
  not code. An agent writes the draft as a file in the item's work, the item waits for your OK, and `changes` with
  your reason sends it back to the writer.
- **Research and decide** ([`research-and-decide.yaml`](examples/workflows/research-and-decide.yaml)): an agent that
  only reads compares the options for a question and recommends one with its sources, a second agent
  (`independent_of: [research]`) looks for what it missed, and the item waits for your decision; `dig` sends it back
  to the researcher with the second look and your reason.

Every step of these says what it is for (`about`), so the page shows it on the graph and the board. And every step that waits
for you says where a message of yours goes (`comment: [{move_to: STEP}]`): to an agent of the workflow, and not to the
project's own, whose work no later step would look at.

### A check against a rubric, for work that is not code

A project's check command is a program that ends with 0 when the work is fine; prose, research or a design has no
such program. Workroom has no second kind of check for it, because a step already is one: give the review step above
an agent that only reads (`access: read`) and a prompt that is the rubric (the style guide, the brief's must-haves,
"every figure has a source"), and have it end with `approve` or `changes`. `changes` sends the item back to the
agent that writes, with the rubric's findings as its reply; `approve` moves it on. Like the review, it decides
nothing about Finish: with no such step, or with no workflow of your own, Finish is the plain next thing to do, with
no warning and no review asked for (`engine/tasks.rs`, `merge`).

What a program can check in such work (a word that is never used, a total that does not add up) can be a quick check made
from your own sentences ([quick-check.md](quick-check.md#one-made-from-your-own-sentences)).

## The format

The file's keys, all of them. A key that is not here refuses the file.

| Key | | |
|---|---|---|
| `schema` | needed | `1` |
| `id` | needed | the file's name without `.yaml`; a lower-case letter, then lower-case letters, digits and dashes. Not `simple` |
| `name` | needed | free text, one line |
| `about` | | one line about it |
| `workspace` | | the one [workspace](agents.md#a-workspaces-own) of the organization it is for, by the name of its folder: it is then offered only in that workspace's projects. Everybody's when not said. The workspace must be there. Not in `default.yaml`, which is everybody's. On the page this is "Who can use it" in the workflow's settings |
| `start` | needed | the id of the step a new item is in |
| `steps` | needed | a list of steps, at most 50 |
| `stop_new_when_waiting` | | with this many of its items or more waiting for you, the workflow starts nothing new: 1 to 100. No limit when not said. See [How much is under way](#how-much-is-under-way) |
| `schedules` | | a list of schedules, at most 20: times at which the workflow gets a new item by itself. See [Schedules](#schedules) |

A step's keys:

| Key | | |
|---|---|---|
| `id` | needed | fixed: tasks, the record and the arrows name a step by it, so a step can be renamed freely |
| `name` | needed | free text, one line: the column's title |
| `about` | | one line that says what the step is for, at most 300 characters: its definition. The page shows it beside the step's name, in the graph and on the board |
| `category` | needed | one of `backlog`, `active`, `waiting`, `done`, `stopped`. It decides where the column stands on the board and what the step means: `done` and `stopped` are final |
| `agent` | | a named agent of the same organization, by its file's name. It must be there, and be everybody's or for the workspace the workflow is for: a workflow that is everybody's names no workspace's agent |
| `prompt` | | a `.md` or `.txt` file inside the organization's folder, written from that folder (`prompts/build.md`). No absolute path, no `..`, no hidden file, and no link that leads out of the folder. In the built-in organization, whose folder holds `orgs/`, nothing under `orgs/`, by its name or through a link |
| `access` | | `write`, `read` or `try`: what an agent that starts while an item is in this step does with the item's work: changes it, only reads it, or tries things in a copy of which nothing is kept. `write` when not said. See [A step that only reads](#a-step-that-only-reads) and [A step that tries things](#a-step-that-tries-things) |
| `conversation` | | `own` or `new`: whether an agent that comes back to an item it wrote goes on in its own conversation about it. `own` when not said. See [An agent that comes back](#an-agent-that-comes-back) |
| `stall_after` | | the longest an item may stay in this step with nothing running: a whole number of minutes, hours or days, `45m`, `2h`, `3d`, from 1m to 30d. Goes with `on_stall`. See [A step's time limit](#a-steps-time-limit) |
| `on_stall` | | the step an item goes to when it has stayed here longer than `stall_after`. Not the step itself, and not on a final step |
| `show` | | a list of `diff`, `last_message`, `command_output`, `check`, `notes` and `since_last`, each at most once: what is added to what the step's agent is told. Nothing when not said. See [What a step shows its agent](#what-a-step-shows-its-agent) |
| `beside` | | `[run_check]` or `[run_quick_check]`: the project's check, or its quick check, runs at the same time as the step's agent, which only reads. Nothing when not said. See [The check beside a reader](#the-check-beside-a-reader) and [The quick check in a step](#the-quick-check-in-a-step) |
| `stop_rest_on` | | a list of this step's outcomes, only with `beside`: whichever of the two says one of them first, the other is stopped. Nothing is stopped when not said. See [Stop the rest](#stop-the-rest) |
| `independent_of` | | a list of steps of this workflow whose agent may not take a turn here, not the step itself. See [A step someone else must do](#a-step-someone-else-must-do) |
| `max_items` | | how many items the workflow itself puts into this step at once: 1 to 100. No limit when not said. Not on a final step. See [How much is under way](#how-much-is-under-way) |
| `max_visits` | | how often one item may come into this step, counted from your last decision about it: 1 to 50, 3 when not said. See [Limits](#limits) |
| `on_cap` | | the step an item goes to when it has been here that often since you last decided |
| `ask_again` | | how often, in one visit, the step's agent is asked once more for its outcome when its turn reported none this step can follow: 0 to 3, 1 when not said. See [When the agent reports no outcome](#when-the-agent-reports-no-outcome) |
| `manual` | | `false`: a person may not move an item into this step by hand. `true` when not said |
| `on` | | actions, by what sets them off |
| `outcomes` | | words, each with the step it leads to |

<a id="who-has-the-next-move"></a>**Who has the next move** on an item in a step is worked out from the file, never
written in it, so it cannot disagree with what the step does. The page shows it on each step and board column, and
`GET /api/orgs/ORG/workflows/ID` gives it as each step's `next_move`:

| `next_move` | When |
|---|---|
| `nobody` | the step is final (`done` or `stopped`) |
| `agent` | the first thing its `enter` list does is `start_agent`: the step's agent, or the item's own |
| `workroom` | the first thing its `enter` list does is `run_command`, `run_check`, `run_quick_check`, `move_to` or `create_items` |
| `person` | the first thing its `enter` list does is `wait_for_person`, or `enter` does none of these: the item stays until someone moves it, writes to it or chooses an outcome |

What sets actions off (`on`): `enter` (an item comes into the step), `turn_end` (its agent's turn ended), `comment`
(a person wrote to it), `children_done` (the items it made are all finished) and `unblocked` (every task that
blocks it, in any project, has ended; [links.md](links.md)).

The actions, each list carried out in the order written:

| Action | |
|---|---|
| `start_agent` | start the step's agent on the item |
| `use_outcome` | take the outcome word that was reported and follow it |
| `wait_for_person` | stop and wait for you; the step's outcome words are your choices |
| `move_to: STEP` | go on to a step |
| `run_command: {run: [...], timeout: N}` | run a program. `run` is a list of words, the program first; never one line for a shell. `timeout` is in seconds, at most 86400 (a day), 600 when not said. With `run_again_after_restart: true` it runs again when a restart of Workroom cut it, and only then; see below |
| `run_check` | wait for the project's own check of the item's work, and follow what it says: `ok`, `failed` or `not-run`. See [The project's check in a step](#the-projects-check-in-a-step) |
| `run_quick_check` | wait for the project's quick check of the item's work, and follow what it says: `nothing-found`, `found` or `not-run`. It never stands for the project's check. See [The quick check in a step](#the-quick-check-in-a-step) |
| `create_items: [{title, prompt, workflow}]` | make new items under this one, each on a workflow of the same organization |

Rules of the format:

- **The arrows are written once**, on the step they start from: its `outcomes`, its `move_to` actions and its
  `on_cap`. The graph's arrows are worked out from these; there is no second list to keep in step.
- **Nothing is filled in.** There are no `{{...}}` and no expressions. A command's words are passed as they are
  written.
- **Nothing of the machine.** There is no key for a sign-in, a key, a rule, the network or a folder. A step names an
  agent by the id of a named agent, which itself only chooses among what your settings allow.
- **A strict part of YAML.** One document; no anchors (`&name`), aliases (`*name`) or tags (`!name`); no key twice.
  Plain values are read as YAML 1.2 reads them, so `on`, `yes` and `no` are text. A value that must be text and
  looks like a number goes in quotes.
- **No positions in this file.** Where a box is drawn is in the layout side file.

[workflow.schema.json](workflow.schema.json) is the same format as a JSON Schema, so an editor can complete keys and
mark mistakes as you type. With the YAML language server, the first line of a workflow file can name it:

```yaml
# yaml-language-server: $schema=https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/docs/workflow.schema.json
```

## How a workflow runs

A workflow does what its file says and nothing else. A step with no `on` does nothing by itself: you move items
through it by hand. The built-in `simple` has no `on` anywhere, so a task on it behaves as it always did.

**What sets a list off.**

| `on:` | When |
|---|---|
| `enter` | the item comes into the step: you moved it, an action moved it, you chose an outcome, or it was made into the workflow's first step |
| `turn_end` | a turn of the item's agent ended in this step, whoever started the turn. A turn that failed (also one that Workroom ended because its agent [went round](agents.md)) or that you stopped sets nothing off: the item waits for you, with the reason, or moves on by the step's `stall_after` |
| `comment` | you wrote to the item while it is in this step. The step's list is what happens with your message, and only that; a step with no `comment` list passes your message to the step's agent as a follow-up ([Who gets your message](#who-gets-your-message)). A message written while a turn runs waits and goes when the turn ends, by the same rule, or when the workflow's actions that follow the turn have ended. It does not go by itself into an item that then waits for you (a `wait_for_person`, or a stop): it stays in the line, shown, until you send it. One you wrote while the account rested, Workroom waited to restart or the project's files were made again does go by itself, also into an item that waits for you ([agents.md](agents.md#messages-that-wait-for-something-else-than-a-turn)). A message you send to an item that waits for you, in a step with no `comment` list, is your answer: the item waits for you no more, and what you queue during that turn goes when it ends |
| `children_done` | the items this one made have all ended: each is in a final step, or was merged or discarded. While a turn of the item's agent runs, the list waits, and runs when that turn has ended. While the item waits for you (its workflow stopped, a step asked you, or it waits to be let in), the list waits too, and runs once you go on: a move, an outcome or a message of yours. An item that comes into the step after its items have all ended runs the list then |
| `unblocked` | every task linked as blocking this one ([links.md](links.md)), in any project, has ended: each is in a final step of its own workflow, or was merged or discarded. It waits as `children_done` does (for a turn, for you), and runs once for each set of blockers: a blocker linked later that has not ended makes the item wait again, and its end runs the list again. An item that comes into the step after its blockers have all ended runs the list then |

The actions of a list run in the order written, one list at a time for an item. While a list runs, the item is
not moved, merged or discarded by hand (the answer is 409); stopping the item stops what runs.

**What each action does.**

- `start_agent` begins a turn of the step's `agent` on the item, through the same session, sandbox, rules and
  "Before you start" as a turn you start yourself: there is no second way to run an agent. The agent is told, in
  this order: the step's `prompt` file as it is now; that the step only reads, or tries things in a copy, when it does; the item's title and
  text, when its conversation is new; how the item came to the step and the end of the last command's output,
  when a move or a command led here; what the step's `show` names; the reason you gave with an outcome you
  chose, when no agent was told it yet; your message, when one set this off; and, when the step's `turn_end` list has `use_outcome`, one line that names the
  step's outcome words. The prompt file's text is kept under its SHA-256 the first time it is used (in the
  database, and in full in the record as `workflow.prompt`), and each start names that hash, so the record shows
  what an agent was told even after the file changed. A step with no `agent` runs as the agent the item was made
  to run as: its project's, unless you chose another when you made it. An agent other than the one that ran last
  starts a conversation of its own, unless it [comes back to work it wrote](#an-agent-that-comes-back); the work is in the item's worktree either way. **If a turn is already running
  in the item, no second one is started**: the action is refused and the item waits for you. A start that fails
  (the prompt file cannot be read, "Before you start" is not accepted, the turn is refused) leaves the item with
  the agent, model and conversation it had. `start_agent` ends
  its list: what should follow the turn belongs under `turn_end`.
- `use_outcome` takes the word that was reported and goes where the step's `outcomes` say it leads. See below.
- `wait_for_person` marks the item as waiting for you and ends its list. The step's outcome words are your
  choices: `POST /api/tasks/N/outcome {"word": "approve"}`. You can say why:
  `{"word": "changes", "message": "The second test is missing."}` (at most 4000 characters). The message is in
  the record with the move (`task.move`, `message`), in the item's conversation, and is told to the next agent
  that a step starts on the item, once, as `The person chose changes: The second test is missing.`, whatever
  that step's `show` says. Until then the item's view has it as `workflow.choice`.
- `move_to: STEP` goes to the step and ends its list.
- `run_command` runs a program. It reports `ok` when the program ends with 0, and `failed` when it ends with
  anything else, is ended by a signal, or runs longer than its `timeout`. `failed` is followed at once, where the
  step's `outcomes` have it (else the item waits for you); `ok` lets the list go on, and is followed by a
  `use_outcome` after it or, when the list ends with the word unused, where the step's `outcomes` have `ok`. So
  two commands in one list are "the first, and then the second". A command that could not run at all (the
  sandbox could not be made or refused it) or that you stopped is neither `ok` nor `failed`: the item waits for
  you. A program that is not there to start ends with something other than 0, so it is `failed`. It has no
  network, but when you had the project's Python packages downloaded (Download packages in its settings), pip and uv
  find them there, as they do in the project's check. In a line for bash (`["bash", "-c", "make test | tee log"]`)
  every part counts, so it is `failed` when `make test` fails; write `PART || true` for one that may. Another shell
  (`sh -c`) cannot be asked how each part ended: a line with a pipe or a row then goes by its last part, and the
  item says that only that decided. A value the command sets itself, such as
  `["env", "PIP_FIND_LINKS=/other", ...]`, is the one it runs with.
  While the command waits for room on this machine nothing holds the item: a stop, a move, an outcome or a message of
  yours takes the command's place, and it does not run. A message says so in the conversation. What you had said before
  is not lost with the command: it stays until an agent was told it
  ([Moving a task by hand](#moving-a-task-by-hand) has the rule). `workflow.choice` has the words of your newest
  outcome or move in `message`, and those before it that no agent was told as `earlier`. After a new commit on the
  item's branch the command does not start either: the item then waits for you, and a notification says so.
- `run_again_after_restart: true` in a `run_command` says that the command is safe to run again from the start when
  Workroom restarts in the middle of it (in the step's panel: "Safe to run again if Workroom restarts in the middle").
  **Do not set it for a command that sends, publishes or pays**, or changes anything outside its sandbox that must happen
  once: nobody can tell how much of a command that was cut was done, and it would be done twice. Tests, a build and a linter
  are safe. Without it the item waits for you. A command that failed, ran too long or that you stopped is never run again by
  this, and after three ends of Workroom in a row that nobody asked for (a crash, a power cut), all in the middle of the
  command, the item waits for you, as the command may be the cause.
- `create_items` makes items under this one, in the same project and organization, each on the workflow it names
  (else the one any new task of the project gets), in that workflow's first step, whose `enter` list then runs.
  An item with no `prompt` gets its title as its text.
  Each works as the item that made it: its named agent, else its agent, and its model, thinking level and mode. A
  step that names an agent still gives that step to that agent. Where the maker's agent is gone or not offered now,
  the item works as any new task of the project. Where the maker has no named agent and runs as the project's own agent, and
  the project's [workspace names an agent](agents.md#a-workspaces-own) for new tasks, each item gets that agent, with its model
  and thinking level and the maker's mode. This holds also for a maker that was made with "no named agent": that is said of
  one task, and is not passed on.

<a id="the-projects-check-in-a-step"></a>**The project's check in a step.** A project can have a check: one command, set in
its settings, that says whether the work is good. `run_check` lets a workflow wait for it, wherever it runs (on this
machine or in the project's CI), so the command stands in one place:

```yaml
  - id: check
    name: Checking
    category: active
    max_visits: 3
    on_cap: needs-me
    on:
      enter: [run_check]
    outcomes:
      ok: review                   # the check passed
      failed: build                # it failed: the builder is told what it said
      not-run: needs-me            # it could not run, is not known to have passed, or the project has none; may be left out
```

- **It is about the work the last step left**: the item's last commit. A check that runs on that commit already is
  waited for, and one that ran on it before with the same command is used and not run again, but for a failure that was
  followed already (the next point). Otherwise it starts now,
  also in a project whose check runs only when you ask or at Finish: what a quick check said is no result here. When the work changes meanwhile, the old result moves nothing
  and the changed work is checked. Run this step again uses no result that was there before.
- **A failure that was followed is looked at once more.** A check can fail for a reason that is not the work's: a test that
  goes by the clock, a service that was away. So where the workflow has followed a check that did not pass, and the item
  comes to such a step again with the same commit and the same command, the check runs once more, and what it says then
  counts. The conversation says that it does. When it passes then, both results are named there, so you see that it may
  fail by chance; when it fails again, the next agent is told that it failed twice, and that result is used from then on. A
  run that was stopped or cut is no second one. A check that failed at Finish, and that the workflow
  followed (below), counts here as any other. One that fails online is no result of the project's check, and this rule
  does not touch it.
- **What it said goes to the next step's agent**, as a command's output does: that it passed, or the tests that failed
  and the end of what it wrote. `show: [check]` tells it to any other step's agent, a reviewer say.
- **`not-run` is not about the work.** The sandbox could not be made, the program is not there, the CI gave no answer,
  the project has no check any more. So it is when the check ended without an error and is not known to have passed (a
  part of it ran in the background, say): that is never taken as `ok`. With no `not-run` among the step's `outcomes`
  the item waits for you with why. With one, the visit to the step it leads to is no try there (`max_visits`), because
  nobody did anything wrong; the checking step counts its own tries, so this cannot go round for ever.
- **It has no limit of its own.** `max_visits` and `on_cap` hold as for any step, and when an item stops there because
  the check kept failing, the reason you read says what failed in it. Your decision gives fresh tries.
- **A check that fails at Finish** can go back through the workflow too. Where the step the item is in when you press
  Finish, its last one say, names an outcome `failed` (`outcomes: {failed: build}`), the item leaves the line of finished
  work and goes where that leads: the agent there gets what failed, and the steps after it, a review say, look at what it
  mends before you finish again. Its conversation says so, and `max_visits` holds as for any step. Workroom then does
  not send the failure to the agent itself. A step without `failed` changes nothing: the item stays in it
  ([quick-check.md](quick-check.md) says what its agent gets then). Where Workroom ends just after such a check failed,
  the next start does what was still to come, once. A failure that cannot be sent to the agent then, as the project is
  paused, is not sent later by itself: the conversation says so, once, and why. Where the workflow is busy with the
  item for so long that the item cannot be moved, the conversation says so and names the step: move the item there
  yourself, with a note that the check failed (its card on the Board, Move it), or leave it as it is, and Workroom
  follows the failure at its next start.
- **A check that fails online**, on finished work that went there as a pull request, takes the same way: the item is
  still in the step it was finished in, so it goes where that step's `failed` leads, once all checks there have ended.
  The agent gets what the failed check wrote, and is told so where the project's check passed at Finish on the same
  work. What it mends goes into the same pull request when you finish again. Without `failed`, and with the workflow
  over, the failure goes to the item's agent, as often as the project allows. Where it cannot be given to an agent
  (another service said so, a check was only cancelled there, somebody added to the pull request, what it wrote cannot be read, the step it leads to has
  had all its tries), the item waits for you. A check that fails in GitHub's merge queue goes back the same way once
  GitHub took the work out of the queue a second time, where nobody else's work was tested together with it. In a project
  with **Run what failed in CI once more** on, that is the third time where nothing that failed the second time names a
  file the work changes: it then joins the queue once more by itself first.
- <a id="combined-at-finish"></a>**Work that is combined at Finish** can go back to its reader. The approval was for the
  work before, and what is made of it and newer work of the project that changed the same lines has been read by nobody.
  Where the step the item is in when you press Finish names an outcome `combined`, the item goes where that leads:

  ```yaml
    - id: ready
      name: Ready to finish
      category: done
      outcomes:
        combined: review             # newer work changed the same files: the combined work is read again
        failed: build                # the project's check failed at Finish; may be left out
  ```

  - Finish asks nothing first then: the item's agent combines the two at once, whatever "After a clash is combined" says.
    The item is neither shown to you for a second Finish nor goes in. The next step's agent is told which files clashed
    and that the newer work is in the item's branch now (of more than three files, the first three and how many more).
    Nothing is in the project before the item is approved and you finish it again. When the project has moved on once
    more by then, it goes round again: only `max_visits` limits that.
  - A version you choose for a file that cannot be combined counts as combined: the result is new to the reader too.
  - A clash in one of several projects that the item changes is enough.
  - Newer work that does not clash is not `combined`: git puts the two together, no agent does, and the item goes in as
    with no such outcome.
  - **One move, not two.** When the project's check of the combined work fails, `failed` goes first where the step names
    both: work that has to be mended first is not worth reading yet. With `combined` alone the reader gets the work, and
    what failed with it, and Workroom does not send the failure to the agent itself.
  - In a paused project, or while Workroom is not running, the item stays in line and goes on afterwards. A pause that
    ends the agent's turn in the middle of combining sends the item out of the line; have its agent combine the two again
    there (or press Update), and it goes to its reader then. A limit that stops the move keeps the work out, and the item
    says why.
  - It is about Finish alone: an Update that you ask for before you press Finish, or a message you write to the agent
    yourself, moves nothing by this. Nor does a clash online once the item's pull request is open: after "Bring it up to
    date" you look at the result yourself, and your next Finish adds it to the pull request with no reader in between.
    A step without `combined` changes nothing either.
- **While it waits it holds no agent**, and nothing but the check takes room on the machine. The item can be moved,
  written to or stopped (Stop waiting): the check then ends by itself and moves nothing. The wait survives a restart of
  Workroom, which runs a cut check again, and in a paused project the item goes on when the project does.
- **The workflow decides alone.** While an item waits here, Workroom does not also send a failed check back to its agent,
  as it otherwise does by itself in a project set so.
- **A project with no check** is never taken as passed. The item waits for you and says what to set; where the step names
  `not-run`, it goes where that leads, and the next agent is told that the project has none. (With the check
  [beside a reader](#the-check-beside-a-reader) it always waits for you.) The workflow's page says it too, for each project
  that uses the workflow and has none.

`run_check` ends its list, as `start_agent` does.

<a id="the-check-beside-a-reader"></a>**The check beside a reader.** A check of ten minutes and a review of ten minutes take
twenty when each has a step of its own. A step whose agent only reads can have the project's check run at the same time:

```yaml
  - id: review
    name: In review
    category: active
    agent: reviewer
    prompt: prompts/review.md
    access: read                   # needed: what is being checked must not change meanwhile
    beside: [run_check]
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      approve: ready               # the check passed, and the agent said approve
      changes: build               # the check passed, and the agent said changes
      failed: build                # the check failed, whatever the agent said
      not-run: needs-me            # it could not run, was stopped, or is not known to have passed; may be left out
```

- **The item goes on once, when both have ended.** A check that failed goes before the agent's word, and so does one that
  could not run: neither is hidden by an agent that approved. Where the check passed, the agent's word leads, so `ok` is no
  outcome of such a step. `failed` and `not-run` are the check's words: the agent is not offered them.
- **The next step's agent is told both**: what the check said, and which word the agent reported. What the agent found goes
  along as always, with `show: [last_message]`.
- **When one side fails, the other goes on to its end**, unless the step says otherwise ([stop the rest](#stop-the-rest)). An agent that reads may still find what no check shows. An agent
  whose turn fails, or that reports no outcome, leaves the item waiting for you, with the check's result on it.
- **The two cannot get in each other's way.** The agent changes nothing, and the check runs on a copy of the commit. Only the
  agent can ask you something; the check goes on while it waits for your answer.
- **Each is seen and stopped alone.** The item's page says that both run. Stop ends the agent's turn, and the check goes on
  to its end; Stop the check ends the check, and the agent works on. In the project's CI, what still runs of that commit is cancelled.
- **A message you write while the agent's word waits for the check** starts a turn as always. The word stands unless that turn
  reports another one.
- **The agent's word is its own.** `run_command` under `turn_end` is refused here: its end would take the place of that word.
- **Everything else is as above**: a check of this very commit that ended before is used, the whole counts as one visit, the
  check takes its usual place among the machine's heavy commands, and a restart or a pause is waited out.

Leave `beside` out and nothing runs side by side.

<a id="stop-the-rest"></a>**Stop the rest.** Often one answer is enough: when the check has failed, the work goes back whatever
the review says, and when the review wants changes, the check of work that is about to change says little. Name the outcomes
that settle it, and whichever of the two says one of them first ends the other:

```yaml
    beside: [run_check]
    stop_rest_on: [failed, changes]    # outcomes of this step; leave it out and both always run to their end
```

- **The check says one of the words**: the agent's turn is ended, with whatever it had not said yet and any question it waited
  with, and the item goes where that word leads. An agent that waits in line for room is not started, and neither is one for whose commit an
  earlier result of the check still counts. What the turn cost until then counts as always.
- **The agent says one of them**: the item goes where the word leads, and the check is stopped. It then says nothing of the
  work, neither that it passed nor that it failed: a later step that waits for the check of the same commit runs it anew. A
  check you asked for yourself goes on, and the item does not wait for it. In the project's CI on GitHub, what still runs of
  that commit is cancelled, so the check of the next round does not wait behind it.
- **The next step's agent is told** which one had not come to its end, so it does not take silence for a good sign.
- **It saves time and tokens, and costs findings.** Without it, the next round starts with what both had to say; with it, with
  what the first one said. It pays where one of the two takes much longer than the other, or where its answer alone sends the
  work back. A word that lets work through, such as `approve`, is better left out: the check would then not be waited for.
- **Your own Stop still means stop.** An item whose turn you stopped waits for you, also when the check fails at that moment.

<a id="the-quick-check-in-a-step"></a>**The quick check in a step.** A project can have a [quick check](quick-check.md) beside
its check: one command that looks at what a task has changed. `run_quick_check` lets a workflow wait for that one, alone in a
step (`enter: [run_quick_check]`) or beside an agent that only reads. Its words are its own:

| Outcome | The quick check |
|---|---|
| `nothing-found` | found nothing in what it looked at |
| `found` | found something |
| `not-run` | could not run, was stopped, or is not known to have looked at everything; or the project has none |

For a project whose full check waits for Finish: an agent builds, another reads while the quick check looks at the same work,
and what neither objects to is ready for you.

```yaml
schema: 1
id: build-read-ready
name: Build, read, ready
start: build
steps:
  - id: build
    name: Building
    category: active
    max_visits: 3
    on_cap: needs-me
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: read
  - id: read
    name: Reading
    category: active
    access: read
    conversation: new
    beside: [run_quick_check]
    stop_rest_on: [found, changes]
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      approve: ready               # it found nothing, and the agent said approve
      changes: build
      found: build                 # the builder is told what it found
      not-run: needs-me            # may be left out: the item then waits here
  - id: needs-me
    name: Needs me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      again: build
      ready: ready
  - id: ready
    name: Ready to finish          # Finish runs the project's check
    category: done
```

- **It is never the project's check.** That one runs when the project's settings say. Where they say At Finish, Finish
  needs it whatever the quick check said, also where `nothing-found` leads to the last step. The next agent is told that it was the quick one.
- **One work gets one run.** Where Workroom runs the quick check by itself after each turn, the step waits for that run, or
  takes what it said if it has ended on this very work. Otherwise the step starts one, whatever is chosen under When it runs.
  One that did not end with `nothing-found`, and that the workflow has followed already, is made once more, as the
  [project's check](#the-projects-check-in-a-step) is.
- **In all else it is as `run_check`**: newer work is looked at anew, and a restart, a pause, Stop waiting, `stop_rest_on`, the
  tries and the line of heavy commands work the same. Beside an agent `nothing-found` is no outcome, as `ok` is none there.
- **A step has one of the two beside its agent.** To wait for both, give the other a step of its own.

<a id="who-gets-your-message"></a>**Who gets your message.** An agent belongs to a step, not to the item it
worked on last. A message you write to an item goes to **the agent of the step the item is in**: the step's
`agent` when it names one, else the item's own agent, which is the one the item was made to run as (its
project's, unless you chose another when you made it). The same rule decides who `start_agent` starts, so there
is one answer for a step, whoever starts the turn. What follows from it:

- The agent of a step the item has left never takes your message. After a review step has moved the item on to
  a step that waits for you, a message goes to the item's own agent, not to the reviewer. When that is another
  agent than the one that ran last, it starts a conversation of its own (or
  [goes on in the one it wrote the work in](#an-agent-that-comes-back)) and is told first what the item is and
  that another agent worked on it; the record has it as `task.agent`, with what it was told.
- What the turn may do with the work is the step's `access`, as for every turn that starts in the step. An
  agent that only read in its own step does not get the work to change in the next one, because it is not the
  agent of the next one.
- The model, the thinking level and the mode you pick in the reply box are for **the item's own agent**, from its next
  turn, also while a step's agent is on the item. That one goes by its own page. Where its page names no mode, it
  works in the mode the item was made with, or in a stricter one you picked since: a freer one never reaches it.
- `GET /api/tasks/N` says who it would be before you write, as `workflow.reply_to`: `agent` (a named agent's id,
  empty for the project's own), `name`, `account`, `of` (`step`, `item`, or `workflow` when the step's `comment`
  list starts no agent), `access` (`write`, `read` or `try`), `step`, and `by` (`comment` when the step's `comment` list
  takes the message, else `message`). Where `of` is `workflow`, it also has `moves`: where the list begins with a
  `move_to` to another step in that version, `{"step", "name", "starts", "agent"}` (the target step, its name or id,
  whether entering it starts an agent, and that agent's name or `null`); else `null`. The page names the agent in the
  reply box and in the item's details; where `of` is `workflow` it names nobody, and when `moves` is set it says so
  above the reply box, with a button that moves the draft into a side question.
- An item's `named_agent` and `agent_name` are its own agent, in every view and on the board, also after other
  agents worked on it. The agent a step put on it last, when that is another one, is beside them as `agent_on`.
- What Workroom itself asks about the work goes to somebody else: the agent that wrote it ([next](#who-combines)).
- To send an item back with your reason, choose the outcome with a message
  ([`POST /api/tasks/N/outcome`](#how-a-workflow-runs)): the word decides the step, and that step's agent is
  given your words.

<a id="who-combines"></a>**Who combines the work with newer work.** Where an update or a Finish finds newer work of the
project that changed the same lines, an agent has to bring the two together. In an item that went through several agents
that is **the agent that wrote the work**: the one whose turn changed it last, with its own model and account, in the
conversation it wrote it in where that is there still, so it doesn't read everything again. The same agent gets a failed
check that you send back from the item's page.

- Where it cannot run now (its file is gone, its account rests after its usage limit or is not signed in), the agent of
  the step the item is in takes the turn, or the item's own agent where the step names none or its agent only reads or tries things. One
  line in the conversation says so. That does not make it the one who wrote the work.
- An agent that starts in the item for something else before the two are one, and may write, is told of both versions and
  combines them on its way: one turn does both, and the item's page names that agent while it runs. A turn that a message
  started, yours or another agent's, may leave them as they are; then it is done, but the item stays in its step and says
  why: what follows a turn waits until the two are one, and an outcome the agent gave is not kept.
- The agent of a step with `access: read` or `access: try` is never asked. One in plan mode shows you its plan first, as in any turn. The
  turn may change the work whatever the step's `access` says, which is about the step's own agent.
- The item stays in the step it was in. The turn is none of the step's: its `turn_end` list does not run, no outcome is
  asked for, and it does not count for `independent_of`. A turn of the step that waits for its account's reset still
  starts again after it. Only a failed check that goes to the step's own agent is a turn of the step like any other.
- <a id="newest-first"></a>**The step's agent asks for the newest version itself**
  ([`bring_in_newest`](messages.md#the-newest-version-bring_in_newest)) and ends its turn: the update is made first, and
  only then does the step's `turn_end` list run, with the outcome the agent gave. So a check that the outcome leads to
  runs on the merged commit. Where files have two versions, the item stays in its step until they are one, also when
  the combining is stopped or fails and you press Update again, and after a restart; then the outcome counts. It counts no more once
  the item is moved or another turn of the step ends. An update that cannot be made moves nothing: the item waits for
  you and says why. So it does where a newer version is online and can't be fetched, or your project's copy can't be
  brought up to it by itself (`base.check_remote = "update"`, or finished work that goes in online). An Update that you press while a turn runs doesn't hold the workflow up: it is made once the workflow
  is through with that turn.
- You see who it would be before you press anything: under **Changes** in the item's details, in the question Finish asks,
  and in the line of finished work. `GET /api/tasks/N` has it as `combines` in `workflow`: `agent`, `name`, `of` (`writer`,
  `step` or `item`), and `instead_of` and `why` where another one stands in. It is null for an item on `simple`, which has
  one agent.

<a id="an-agent-that-comes-back"></a>**An agent that comes back.** A review sends the item back, and the agent that wrote
the work gets it again. It goes on in the conversation it wrote the work in, so it still knows what it read and why it
did what it did. It is told that the work may have changed since, and what `show`, the outcome's reason and your message
add. The same holds for a message of yours that goes to it after another agent's turn.

It starts a new conversation, and is told the item from the beginning, where

- its last turn ended more than an hour ago: by then a model service has let go of what it kept of the conversation, and
  all of it would be read and paid for again. When a step that may change the work starts its agent, what you told it
  about this task before comes along: your messages on the task and your answers on question cards, each with its
  question (the newest 6,000 characters). An agent that had the task before is told them whenever such a step
  starts it in an empty conversation, whatever emptied it, such as another agent's turn or a cut before its first word
  (with its own last message, if no other agent worked since), but not with `conversation: new`. One that did not write
  the work last is known by its name only: renamed since, or on an account with another name, it is not told them. The
  new conversation begins also when no other agent worked in between, as after a long wait for you: an agent that wrote
  the work is then told that it did, in an earlier conversation, and its own last message comes along too (the last
  4,000 characters). The item says why the conversation is new. A message of yours to the agent that worked last goes on
  in its conversation, however old, and so does a turn that was cut and goes on by itself;
- it runs with another account or another program now, or that conversation is gone. Where its account rests and the work
  was written on the next one of `agent.fallback`, it goes on there, in that conversation;
- the step only reads (`access: read`) or tries things (`access: try`): its agent looks at the work afresh each time
  another agent worked in between. With `show: [since_last]` it is told what the step's last turn on the item said and
  what changed since; like all of `show`, that is added when the step's agent is started, not to a message of yours that
  starts a turn there;
- the step says `conversation: new`. Then every start of its agent is a new conversation, also when the same agent worked
  in the step before. For a step that should judge or write without what came earlier.

<a id="a-step-someone-else-must-do"></a>**A step someone else must do.** With `independent_of: [build]` on a step, the
agent that would take a turn in it is compared with the one whose turn was last done in `build` on this item, and with
every one whose turn there changed the work, however that turn ended (done, stopped by you, failed or cut), also where
that work could not be committed yet. It is refused when it is the same named agent (or the item's own agent both
times), and when it runs the same model where both models are known: the model the named agent is set to, or the one its
account fixes (a model server's). One agent, or one model, does not check its own work. It holds for every turn that starts in the step, the one
`start_agent` begins and one your message begins; a refused start leaves the item waiting for you with why, and a
refused message is answered 409. A step that no agent worked in yet stops nothing, and nothing stops you from moving
the item on yourself. Nothing is checked in a workflow that does not say it. In the picture, a step whose agent only
reads or tries things says so when the same agent wrote the work in a step before it: it then reads its own work, and
goes on in the conversation it wrote it in.

<a id="a-steps-time-limit"></a>**A step's time limit.** A step can say how long an item may stay in it with nothing
running, and where it then goes:

```yaml
  - id: approval
    name: Waiting for my OK
    category: waiting
    stall_after: 3d                # three days with nobody answering
    on_stall: needs-me
```

Workroom looks at the clock, never at what an agent says of itself: the time counts from when the item came into
the step, or from the end of its last turn there when that is later. Past it, the workflow moves the item to
`on_stall` as a move of its own (in the record first as `workflow.stalled`, with what the last turn came to, then
`task.move`; counted against `on_stall`'s `max_visits`), runs that step's `enter` list, and the item says why. A
turn or an action that is running is never cut, and a check the step waits for (`run_check`, `run_quick_check`) counts as running while it
runs; an item from outside that waits to be let in, the items of a
paused project, and one that waits for [an agent you paused](agents.md#pause-an-agent), are not moved. When the move cannot be made, the item waits for you with why, and that stay is not
tried again. It suits a wait nobody answered, an agent's turn that failed and left the item where it was, or a
step that should not hold work for long. On the board every card that is not running and not done says how long it has been in its
step, and on a step with a time limit, its words say where the item goes after it.

<a id="what-a-step-shows-its-agent"></a>**What a step shows its agent.** An agent of a step starts in a
conversation of its own when another agent worked before it (one that [comes back](#an-agent-that-comes-back) to its own
work goes on in its old one), and knows only what it is told and what it reads.
`show` on the step adds to what `start_agent` tells it, in the order the list names them:

| `show:` | What is added |
|---|---|
| `diff` | the change on the item's branch against the commit the branch started from, as a patch, with the two commits; at most 60 KB, and it says when it was cut. What is not committed is not in it |
| `last_message` | the last message of the agent whose turn ended last on this item, without its `OUTCOME:` line, with that agent's name and step; at most 16 KB. Nothing when no turn has ended yet |
| `command_output` | the end (4 KB each) of what the last `run_command` on this item wrote, with its result and the commit it ran on, also when the command ran in an earlier step. When that step ran several commands one after another on the same commit (the tests, then a linter), each one's is told, in order. A command that led straight to this step is told once, with or without this |
| `check` | how the project's check stands for the item's work as it is now: it passed, it failed (with the tests it named and the end of what it wrote), it could not run, it runs right now, or it has not run on this work. An agent never has to take another agent's word for it. A check that led straight to this step is told once, with or without this |
| `notes` | the last note kept in each step the item has been in, oldest first, each with its step and agent: what the planner, the builder and the checker each said last, for a step that comes after all of them. The note `last_message` tells in the same start is not told twice. At most 48 KB in all: the oldest are left out first, and it says how many |
| `since_last` | what the last turn of this same step on the item said, with its agent and when, and what changed in the item's work since the commit that turn ended on, as a patch with the limit of `diff`; where it was cut, the files that changed are named too, at most 200. Nothing when no turn has ended in this step yet. Newer work of the project that came in meanwhile is left out file by file, and it says that it came in: a file only the project changed is not shown, one that both changed is shown whole and named. Files that the newer work changed and in which the item still holds its older text are named, at most 200: newer work in them may be undone. Where the two cannot be told apart, all of it is shown, and it says so. Where the item was finished meanwhile and taken up again, only its change since then is shown. When the commit is gone, the note is told alone, with a line that says so. `last_message` and `notes` do not tell the same note again |

A step with no `show` is told none of these, as before. Each is said to be what it is: the work, another agent's
account, a command's output. None of it is your instruction, and the agent is told so. What another agent said and what
a command wrote stand between two lines with a word drawn for that one telling (`[Start of its output WORD: ...]` and
`[End of its output WORD]`), as [messages between agents](messages.md) do, and only that line ends them: words of yours,
such as "The person chose approve", come after it, never inside. The two lines are about 45 tokens each time. Still, what
one agent writes is read by the next, so a step's prompt should say what to make of it.

**The item's note.** When a turn ends, what the agent said last, without the `OUTCOME:` line, is kept with the
item as its note: the text, the step, the agent, the turn and the commit the turn ended on. `GET /api/tasks/N`
has it as `workflow.note`, and `show: [last_message]` gives it to the next agent. So one agent's findings reach
another with no file in the work to carry them, and nothing of them is left in the work. The next turn that ends
replaces the note; each message stays in the item's conversation. The last note of each step is kept beside it,
one per step, for `show: [notes]`.

<a id="a-step-that-only-reads"></a>**A step that only reads.** With `access: read` on a step, an agent that
starts while the item is in the step gets the item's work to read and nothing to change:

- Its sandbox is made for that one turn, with the working folder read-only in it: a write there fails, whichever
  tool or command tries. The folder is a copy of the item's worktree as it was when the turn started.
- Nothing comes back. When the turn ends, no file is copied out of the sandbox and nothing is committed, so the
  item's branch is where it was; the sandbox and its copy are removed. The step after it starts from the branch.
  The same when Workroom is stopped while the turn runs: at the next start its copy is removed, and nothing of it
  is brought back.
- A request to change a file is refused. With the sandbox on, a command that only looks runs: reading, listing and
  searching files, `git` with look-only subcommands (`log`, `diff`, `show`, `status`, `blame`, `grep`, `ls-files`,
  `ls-tree`, `rev-parse`, `rev-list`, `describe`, `shortlog`, `cat-file`, `merge-base`, `name-rev`, `check-ignore`,
  and `--version`) without options that write or start a program, `awk`/`gawk`/`mawk` without `system`, `getline`,
  `@`, single `|` or `>` after `print`/`printf`, `xargs` before a plain reading program, and non-option patterns (none
  for `uniq`).
  Variables, assignments, `$( )`, escapes, comments, loops, scripts and output to a file stay refused, and a refusal
  names what stopped it. Under the rule `ask`, `git` is refused if the work holds a `HEAD` entry or a `.git` entry below the top or the
  turn shows a folder you shared or another part of the project; with `rules.read_commands = allow` allowed commands run without asking. With the sandbox
  off, only the narrower reading list applies. Every other tool is decided by your rules as in any turn. A named
  agent whose mode accepts edits accepts none here, and one that plans first does not plan here: with nothing it
  could change, there is no plan to approve, so it reads and reports ([agents.md](agents.md)).
- It holds for every turn that starts in the step: the one `start_agent` begins, and one your message begins.
- The project's own instructions (its `CLAUDE.md` and `AGENTS.md`) are given to it as they were before the item's
  changes, so the agent that changed the work has not written them. An agent program that reads instruction files from its
  working folder by itself reads them as the work has them.
- The project's newest version is not brought into the item from here: that would change its branch. Workroom's
  `bring_in_newest` is not among the agent's tools, and is refused with that reason if it is called all the same; the
  branch stays where it is and no update waits. Your own Update works as ever.

The agent is told so. It still has its network list, its sign-in and its conversation, as in any turn: reading
only is about the work, not about what the agent may reach. `run_command` is for running something on the work:
a build or a test writes files, which a reading step's folder does not take.

<a id="a-step-that-tries-things"></a>**A step that tries things.** With `access: try` on a step, an agent that starts
while the item is in the step may change anything in its working folder to try it out, and nothing of it is kept: a
reviewer that has to see a test fail, say, or a writer that tries a shorter version of a letter. What it found is its
last message, which the next step can be shown as after any other step.

- Its sandbox is made for that one turn, with a copy of the item's work as it was when the turn started, and removed
  with it. No file comes back and nothing is committed, however the turn ends: done, stopped by you, failed, or cut when
  Workroom stops. A turn cut that way starts again as one that tries things, and its agent is told that what it had tried
  is gone. The next turn in the step starts from the item's work again.
- A file you attach to a message there is not lost with the copy, nor in a step that only reads: it stays with the item,
  and the next step's agent finds it as you sent it ([agents.md](agents.md#attached-files)).
- It may do what a turn of a step that writes may, and no more: the same sandbox and network list, the same rules and
  your "always allow", and it asks you about the same things. An "always" you give there is a rule like any other: it
  holds later too, in turns that change the real work, and the card says so. The item's mode holds too: one that plans
  first shows you its plan first. Your yes to that plan is for that turn alone, and the item goes on planning first, so
  the next step that changes the work shows you a plan of its own.
- **`run_check` works there**, on the files as they are tried, the quick check too. Its answer and the conversation say
  that it ran on what the agent tried in its copy: how the project's check stands for the item does not change, and
  nothing it builds is kept for a later run.
- **What would outlast the turn is refused or not given.** No file is saved to the project (`project_file_save`), the
  project's newest version is not brought in (`bring_in_newest`, as in a step that only reads), and a tool given to every
  agent is not given to it. Notes in the project's memory, messages to other agents and proposed tasks stay, as in a
  step that only reads. What a command or a tool does outside the working folder is not undone.
- The project's own `CLAUDE.md` and `AGENTS.md` are given to it as they were before the item's changes. An agent program
  that reads those files from its working folder by itself sees the item's version of them, as in a step that only reads.
- **It needs the sandbox.** Where the sandbox is off for the project ([agents.md](agents.md#without-a-sandbox)), no turn
  starts in the step, and the item says why: turn the sandbox on for the project, or choose one of the other two.
- As for every turn, the step the item is in when the turn begins says what it may do. That is also so for your message, or
  another agent's, that waited in line, or whose turn a usage limit or a restart cut, while the item was in another step.
  A turn that a step started doesn't go on in another one ([Moving a task by hand](#moving-a-task-by-hand)).
- When the same conversation goes on in a step that changes the work, its agent is told once, at its first turn there,
  that what it tried is not in its folder.

A version of Workroom from before this word refuses a file that has it, and names the words it knows. An item that is in
such a step already is taken for one in a step that only reads there: its agent can change nothing, and nothing comes
back.

**The outcome an agent reports** is the last line of its last message that is not empty, when that line is
exactly `OUTCOME: word`, with one of the step's own words, letter for letter:

```text
The tests pass and the change is small.

OUTCOME: done
```

A word in the middle of the message, in other letters, with a full stop after it or inside `**` is not an
outcome. A word the step does not have, or no such line, moves nothing by itself: the agent is asked once more
(below), and then the item stays in its step and is shown as needing you, with the reason, and you choose (an
outcome, a move, or a message). Workroom never guesses. A word can only choose among the step's `outcomes`; an
agent cannot name a step, a command or a workflow. (Inside Workroom an outcome is a word and where it came from,
so a tool call of the agent's can report it later in place of the last line.)

The last message is the agent program's own answer. Some models, local ones through Claude Code especially, write
their answer and its outcome line and then end the turn with one more message that holds no words; the answer is
then the last words the model wrote in the turn. A turn that wrote no words at all says what the model did
instead: it only thought (its words stayed in its thinking), it ended right after a tool call, or it sent nothing.
So you can tell a model that said nothing from a message that was lost.

#### When the agent reports no outcome

When an agent's turn reports no outcome the step can follow (no outcome line, a word the step does not have, or no
words at all), the step asks the same agent once more, in the same conversation: Workroom tells it why its turn
reported none and which words it may end with, and reads its answer as any. The step's `ask_again` says how often
this happens in one visit: 1 when not said, at most 3, and 0 never asks (the item waits for you at once). After the
last ask, the reason you are shown says that the agent was asked. Asking again is a turn like any other, with the
same sandbox, rules and budgets, and in the record (`workflow.action`, result `asked again`). An answer that holds no
more than its outcome line leaves the item's note what the agent said before. A turn that did not finish (it failed
or was stopped) is not asked again: the item waits for you, as before.

**An outcome is about one commit.** Workroom keeps the commit a turn started on, which is the one its agent's
work copy holds, and the one the branch was at when the turn had ended: the same commit, or the turn's own commit
on it. A work copy kept from the agent's last turn is used again only while the branch is where that turn left
it; after a commit by hand the turn gets a new copy, of that commit. The word the turn
reports is about that last commit, and it is followed only while the branch is still there when the word is
read. A branch that is somewhere else (you committed on it by hand, updated it from the base branch, or
something moved it while the agent worked) is work the agent did not look at: the word is not followed, the item
stays in its step and waits for you, and the reason starts with "the work changed after the agent looked at
it". The same holds for a command: `ok` and `failed` are about the commit the command ran on. Your own choice of
a word is not held by this: you see the work as it is.

**Where a command runs.** In a sandbox of its own, never on your machine: the same fence an agent runs behind,
with less in it.

- Its working folder holds the files of the item's last commit, as a project's check has them, and nothing else
  of your machine but `/usr` and the tool folders your settings show to agents, read-only. What an agent left
  uncommitted is not there, and what the command writes does not come back to the item's branch (build output is
  kept for the item's next command, until it is more than a sandbox takes: then it goes, and that command builds anew).
- It has **no network at all**: not even the places your agent may reach.
- It is shown no sign-in.
- Its environment is the fence's short list (`PATH`, `HOME`, `TMPDIR`, `LANG`) and three names that say what it
  runs for: `WORKROOM_ITEM_ID`, `WORKROOM_STEP`, `WORKROOM_WORKFLOW`. Nothing of the environment Workroom was
  started with is passed.
- Its words are passed as written: no shell reads them and nothing is filled in.
- The end of what it wrote (32 KB at most) is kept with the item and shown; the record holds its hash, its exit
  code and how long it ran.
- A command starts only after "Before you start" is accepted, as an agent does.

<a id="limits"></a>**Limits.** What runs by itself ends by itself:

- A step takes one item at most `max_visits` times in a round. The next time, the item goes to the step's `on_cap`
  instead; with no `on_cap`, or when that step has had its own tries, it stays where it is and waits for you.
- **A round begins when you decide how the item goes on.** Every step then has its full number of tries again, the
  steps after the one you chose and the one that asks you too, so what is built again is tested and checked again.
  Your own move is never held back; it counts as the first try of the step it leads to. These begin a round:
  - an outcome you choose;
  - a move by hand, and Run this step again;
  - a message that reopens a merged or discarded item;
  - a message in a step whose `comment` list moves the item (`move_to`, say).

  These do not:
  - any other message to an open item. It is words for an agent, not a choice of where the item goes,
    and it leaves the item in its step. An outcome or a move beside it says that a new round should begin;
  - letting in an item from outside, whose first step has not run yet;
  - every move the workflow makes, a step's time limit, a schedule, and whatever an agent does. A loop cannot give
    itself more tries.

  One thing is not yours and begins a round all the same: the project's coordinator sending a task it started
  [back from its last step](coordinator.md#its-own-tasks-again). It may do that a few times for a task and no more.
- At most 20 moves follow one another with no turn of an agent between them: steps whose `move_to` lead in a
  circle stop there.
- A workflow moves one item at most 100 moves in the item's whole life. After that it goes on by your hand only.
- `create_items` makes at most 20 items an action and 50 in all for one item, and items are made two deep: an
  item, the items it made, and the items those made, which make none. Past a limit nothing is made.

At each limit the item stops, waits for you, and says why. When a step's tries are used up, it says so in plain words
where you decide and in its conversation: the step it kept coming back to, how many tries that had, and what went
wrong the last time it was sent back (the end of what the failed command wrote, or what the agent that sent it back
wrote):

```text
It kept coming back to the step “Testing”, which has had 2 tries, the most it may have before you decide. The last
time, Reviewer sent it back from the step “In review” and wrote: “The second page has no date.” Now the step Needs a
decision waits for you to choose: build, stop
```

How often a step really ran is kept beside this and never set back: `visits` counts over the item's whole life, and
the text above gives both counts when they differ. An item that was in a workflow before rounds were kept goes on
with every visit counted, until you next decide about it.

<a id="how-much-is-under-way"></a>**How much is under way.** A workflow can hold work back, so that no more is begun than
you can look at. There are two limits. Neither is on unless you write it, and none of Workroom's examples has one:

```yaml
stop_new_when_waiting: 5           # with 5 items waiting for you, nothing new starts

steps:
  - id: build
    name: Building
    category: active
    max_items: 3                   # at most 3 items in this step at once
```

Both count the items of one project on this workflow; another project on the same workflow counts for itself. The
editor on the Workflows page has a field for each: `max_items` with the step, `stop_new_when_waiting` under Details.

*A full step.* An item the workflow would move into a step with `max_items` items in it stays in the step it is in and
is counted there. Its card and its page say so, with its place: "Waiting for room in Building: 2 ahead of it · At most 3
items may be there at once." It goes on by itself once there is room. An item that waits in a step for the project's
check or for its account counts there like any other.

*Nothing new.* A new item is held in its first step, before anything of it runs, and says why: "Waiting to start: it is
next · 5 items wait for you, and nothing new starts while 5 or more do." It is shown in that step and not counted there.
This holds what a schedule, a webhook whose items need no letting in, a coordinator, another workflow, or the end of the
tasks it was to start after would begin. An item that only comes to rest in a first step where nothing starts by itself
is not held. Work that has begun always goes on.

*In the archive.* An archived item waits and goes on as any other, but takes no place in a step and does not count as
waiting for you: you have put it away.

These count as waiting for you: an item whose step asks you, whose workflow stopped, whose agent asks a question or a
permission, that rests in a step where nothing goes on by itself, or that is done with work still to finish. These do
not: an item that has not begun, waits for room, for a check, for its account or for the machine, or that came from
outside and is not let in.

The rules:

1. **Your hand always goes through.** An item you move, make, start or let in, an outcome you choose, and a move that
   your message to an item sets off at once (a `move_to` in the step's `comment` list) are never held. A step can then
   hold more than its limit ("4 of 3"); nothing is moved out, and nothing else comes in until there is room. What the
   workflow does with the item from there is its own move again, and waits for room like any other: a `move_to` in the
   next step's `enter` list, or the outcome of the turn your message started.
2. **The order**: what you let go first (the button on the item), then work that has begun, then new items; the one that
   has waited longest first. An item that cannot go now, because its project or its agent is paused or a turn runs in it, lets
   those behind it pass. One whose agent you paused while it was in a step keeps its place there.
3. **An item sent back to a step it was in goes there at once**, over the limit if need be, so a test that fails never
   waits behind a full build step.
4. **Nothing waits for ever.** Where items could only wait for one another (two full steps that feed each other, an item
   that waits for items it made while those need its step, tasks that block each other), the one that has waited longest
   goes over the limit. Where every item in a full step waits for you, the others wait, and say so.

**The limits are read from the file as it is now**, not from the version an item was made with: one you change counts at
once, for every item on the workflow. A file that is gone or cannot be used leaves each item the limits of its own
version. When what an item's work holds changes while its move waits, the outcome that moved it was about other work: it
is not followed, and the item waits for you. A step's time limit does not move an item that waits for room, and waiting
is not a try.

An item that you finish while it waits for room stays where it is and shows its place in line to finish instead. If it does
not go in, it is yours to look at. Its workflow still takes it on once there is room, unless its work has changed.

An item that you finish in any other step stays where it is too, until its work is in: in line to finish, and online as a
pull request. A check of its step that passes, a time limit that runs out, and the end of what blocked it or of the items it
made neither move it nor start an agent meanwhile. Once its work is in, if the step's outcomes lead to exactly one final
`done` step, the item moves there (without running anything, as a final step runs nothing); if there are none or two
different ones, it stays where it is. Where it does not go in (you take it out of the line, it does not fit, its
pull request is closed), its workflow takes up what came due. A check that fails is followed at once: the one that Finish
waits for, and any while the work waits online. While that waits, a step you move the item to yourself, or one that such a
failure leads to, does all it says. A Stop ends its wait for a check as well.

An item that waits for room holds no agent and takes nothing. The wait is kept with the item, so a restart changes
nothing about it or the order. It asks nothing of you: it is not in Needs you, and `workroom task wait` goes on waiting.

*A weak spot to know*: when the items that wait for you fall from 5 to 4, every new item that was held may start at the
same moment. A `max_items` on the first step that works prevents that rush.

**On a final step nothing runs.** An item in a `done` or `stopped` step sets nothing off; neither does one you
merged or discarded. A workflow never merges: finishing a task is still your button. The format has no way to say
that coming to a final step should merge the work, and Workroom does not guess it.

**What is left after a final step is said.** An item whose workflow ended in a `done` step with work on its branch
that is not merged is not "ready for you" as before: its head and the task list read "done: finish to merge"
("done: keep its work" for a task in one plain folder whose history Workroom keeps), its board card reads "Finish to
merge" ("Keep the work" in such a folder), Needs you lists it as done in its workflow with Finish (or "Keep the work")
beside it, and the bell's notification of it says "its work waits for you". With no change on its branch there is nothing to finish, and your workflow
has said that it is done: Workroom closes the item there. It reads "closed, nothing to bring in", its answer stays
readable, the record has a `task.done` by the workflow, and a follow-up opens it again. A `stopped` step closes
nothing. `GET /api/state` gives each such item `ended_in`: the step's `step`, `name` and `category`, and
`changed` (its branch holds work since it left the base). Finish, wherever it is offered, asks first: the branch,
the commit, the base branch, and how many commits and files it brings. On the page, choosing a word that ends the workflow
in a `done` step asks Finish's question right away when Finish is offered; choosing "Not yet" leaves the item in that step
with Finish where it is.

**After a restart, what had not begun goes on, and what was cut is not repeated unless you said it may be.** What a
workflow is doing on an item is written to the item before it starts. A command that only waited for its place on this
machine had not begun: it goes on waiting, runs once, and its list goes on after it, with what the commands before it said.
A Workroom that starts and finds an item whose command was cut in the middle leaves it in its step, waiting for you, and says
so, unless the action has `run_again_after_restart: true`: then it runs again from the start, on the same commit. An item that waits for the project's check goes on waiting, and a check the restart cut runs again (one that runs in the project's CI is read on from where it is). An
agent's turn the restart cut goes on by itself in the same conversation, as every cut turn does whose item stays in its step,
and what follows its end (`use_outcome`, say) follows as if it had not been cut; the item's change that the step had shown it is not
sent again: it is told the command that prints it or, where it may not run that without asking (for instance in a step that
only reads with the sandbox off or where `git` may not run), a file in its working folder that holds it as it was shown. Where neither the command
nor the file will do, the whole request is sent again. Only the third cut in a row of one
conversation is left to you. What never ran is not held back: an item whose items all ended while Workroom was stopped, or just
before it stopped, gets its `children_done` at the start, and an item whose blockers all ended meanwhile its `unblocked`. A
Workroom that is told to stop first lets a workflow that is acting come to rest, for a few seconds at most. One that ends in a
crash or a power cut may catch an item between two things: its agent's turn has ended and the workflow has not gone on from it,
or it has moved and its new step's actions have not run. Such an item stays where it is, waits for you, and says so.

**In the record** (every action it can hold is listed in [record.md](record.md)). Everything a workflow does is there under the actor `workflow:ORG/ID`, with the person or the
event that set it off as `principal` (`person`, `turn:N`, `item:N`, `children`, and for an item that was not made
by hand `schedule:ORG/WORKFLOW/ID` or `hook:ID`). Every entry a run of actions writes names it, the ones written
on the way too: the start of the task (`task.start`), the prompt sent (`prompt.send`), a prompt file kept
(`workflow.prompt`). Each action is there as
`workflow.action` (the step, the trigger, the action and its result, and `head`, the commit the item's branch was
at; a followed or refused outcome also has `about`, the commit it was reported of), each move as `task.move`
(with the word followed, `head`, `visits` over the item's whole life, `fresh_round` when it is your decision that begins a
round (it stands on `task.reopen` instead where a message reopens an item that was merged or discarded in a step that
is not final: that item does not move, so there is no `task.move` to hold it), and `capped` when `on_cap` took it: the step it `wanted`, its `visits` in the round and its `max_visits`), each stop that needs you as `workflow.flag`, an item it made as
`task.create` with its `parent`, a kept note as `workflow.note` (its step, turn, commit and hash; the text is in
the item's conversation), and `workflow.interrupted` after a restart. An item that a limit on
[how much is under way](#how-much-is-under-way) holds has `workflow.room` when it begins to wait, when a new item begins
after its wait, and when you let one go first; a move over a full step's limit so that nothing waits for ever has
`over_limit` in its `task.move`. A `start_agent` entry has `shown`: what
the step's `show` added, with the commits of a diff. Your own choices are yours:
`task.move` by `person` with `by: outcome`, `task.comment`, `workflow.stop`. An item's `task.create` names the
account its own agent runs as (`account`) and, for each step of its workflow that names an agent, the account
that agent runs as when the item is made (`step_agents`: `step`, `agent`, `account`); each turn's `turn.end` says
the account it did run as. A turn that no action started and
that another agent than the last one takes is there as `task.agent` (the step, the agent, the account it runs
with, and what it was told first).

## Schedules

A workflow may say when it gets a new item by itself:

```yaml
schedules:
  - id: morning
    cron: "0 9 * * 1-5"            # minute hour day-of-month month day-of-week
    tz: Europe/Berlin              # UTC when not said
    title: Morning look at the inbox
    prompt: Read what came in overnight and sort it.
    project: letters               # a word, never a folder: see below
    agent: builder                 # a named agent of this organization; the project's own when not said
    overlap: skip                  # or allow
    step: build                    # the step its items are made in; the workflow's start when not said
```

| Key | | |
|---|---|---|
| `id` | needed | fixed: the record and the items name the schedule by it |
| `cron` | needed | five fields. Each is `*`, a number, a range `a-b`, a step `*/n` or `a-b/n`, or several split at commas. Months and days of the week may be `jan` to `dec` and `sun` to `sat`; Sunday is 0 or 7. When the day of the month and the day of the week are both narrowed, a day that matches either counts. No seconds, no `@daily` |
| `tz` | | the time zone the line is in, by its name (`Europe/Berlin`). `UTC` when not said |
| `title` | needed | the title of each item |
| `prompt` | | the item's text; its title when not said |
| `project` | needed | the word a project carries in the settings of the machine |
| `agent` | | a named agent of the same organization the item is made to run as, one that a step of the workflow could name. When not said, the item gets what its project's new tasks get ([a workspace may name one](agents.md#a-workspaces-own)) |
| `overlap` | | `skip` (when not said): nothing is made while the item this schedule made last has not ended. `allow`: an item each time, except while the last one waits for [an agent you paused](agents.md#pause-an-agent) |
| `step` | | the step each item is made in, whose `enter` list then runs: a step an item may be moved into by hand (not `manual: false`, not a `done` or `stopped` step). The workflow's `start` when not said |

**Each firing makes a new item**, in this workflow as its file is then, in the workflow's first step (or the
schedule's `step`), whose `enter` list runs as for an item you make. An item that was made before is never run
again by a schedule. A first step with no `enter` list (a `To do` column, say) starts nothing, so the items wait
there until someone moves them: the Schedules page says so on the schedule's row. To have a schedule's items start
at once, name the step that does the work with `step:`. Workroom decides neither for you.

**Nothing fires until this machine says so.** A workflow file holds nothing of the machine, so two things that are
not in it decide whether a schedule fires here:

```sh
workroom config set intake.schedules on                       # off when not set
workroom config project /srv/work/letter set intake letters   # this project carries the word "letters"
```

`intake.schedules` is a setting of the machine (`WORKROOM_INTAKE_SCHEDULES`), off by default: an organization's
folder that you copy from somewhere starts nothing by being there. Turning it on is named in "Before you start",
which asks you again. The word is one more key of the project's table in the settings file (`intake = "letters"`),
set on the page (the Schedules page offers it beside a schedule whose word no project carries, and a project's
settings show it under Schedules), on the command line, in a text editor, or over the API
(`POST /api/projects/N/settings` with `{"key": "intake", "value": "letters"}`, recorded as `project.intake`); exactly one project of the workflow's organization must carry it, or
the schedule makes nothing and says why. The same goes for a workflow of one workspace, while the project is not in that
workspace, and for a schedule that names no agent, while the agent that the project's new tasks get cannot be used. With schedules off no schedule makes an item, at its time or by your
hand.

Every workflow file's schedules fire, so Copy on the page keeps a copied workflow's `schedules:` as comments: each
would otherwise make its item twice, once from each file. Take the `#` off in the copy (and out of the other file)
to fire them from the copy instead. A copy starts as the [workspace](agents.md#a-workspaces-own)'s of its original, and
you may make it for another one or for the whole organization, where its steps name no agent that is the first
workspace's alone.

**A time that passed is not caught up.** Workroom looks at the clock every few seconds while it runs. A time that
passed while it was not running is let pass, and so is one that is more than five minutes old when it next looks
(the machine was asleep): however long it was away, nothing is made for the times in between. Of the times that are
not that old, the newest makes its item, once. A schedule that Workroom sees for the first time, or whose line you
changed, owes nothing from before. When the machine's clock is put back, the next time is worked out from the clock as
it is then. A time that made its item makes no second one as long as the clock was put back by no more than fifteen
minutes in all since; after more, the item was made by a wrong clock, and the right time makes one too.

**Clock changes.** In a named zone, a time that a clock change skips (02:30 on the night the clocks go forward)
happens at the first moment after it; a time that comes twice happens the first time only. A zone the machine
does not know (its names are those of `/usr/share/zoneinfo`) makes nothing, and the list says so.

**Overlap.** With `skip`, a schedule whose last item is not yet in a `done` or `stopped` step (nor merged or
discarded) makes no other. The first skip of a run of skips is in the record (`schedule.skip`); the next ones are
not, so a schedule that fires every minute does not fill it.

**In the record.** A firing is `schedule.fire` by the actor `schedule:ORG/WORKFLOW/ID`, with the item it made, the
time it was due and the version of the workflow; the item is `task.create` by the same actor, and the task keeps
that name as its `source`. `principal` is the schedule itself for the clock and `person` when you fired it.

| | |
|---|---|
| `GET /api/schedules` | every schedule as the files are now: whether schedules are on, when each fires next (UTC), the project it would make its item in (`needs_project` when none of its organization carries the word), why it would make none, the item it made last, and where its items are made (`lands`: the step, and `then`: `starts`, `asks` when the step only waits for you, or `nothing`) |
| `POST /api/schedules/ORG/WORKFLOW/ID/fire` | fire it now: the same as at its time, with you as the principal. Refused while schedules are off |
| `workroom config schedules` | the same list in a terminal, with why one would make nothing; ends with 1 when one would |

What a schedule is not: a way to run a command at a time (it makes an item; what happens then is the workflow's
steps), and not a promise that something ran while the machine was off. Items can also be made from outside, by
a signed request: see [intake.md](intake.md).

## A file that is wrong

A workflow is used whole or not at all. A file that cannot be used is listed with everything that is wrong with it,
each with its line and its step, and no task is made on it; the organization's other workflows still load. The same
goes for a workflow whose agent's file was removed, or was given to another workspace, or whose prompt is gone, and for one
that is for a workspace which is not there or cannot be used. Tasks under way follow the version they were made with.

Six things are said and do not refuse the file: a workflow in which no `done` or `stopped` step can be reached, a
step that nothing leads to and nobody may move an item into, an action written after `start_agent`,
`wait_for_person`, `run_check`, `run_quick_check` or `move_to` in the same list, which is never carried out, a step with
`run_check` whose `outcomes` leave out `ok` or `failed` (beside an agent, `failed`), or one with `run_quick_check` that leaves
out `nothing-found` or `found` (beside an agent, `found`), a project that uses a workflow with one of the two and has no such check, and a step that is not final, names an
`agent` or a `prompt` and has no `start_agent` in any list, so that an item that comes in waits there until you write
to it. The page's Save asks before it writes a workflow with such a step.

`workroom config workflows` lists every workflow of every organization as the files are now, and ends with 1 when one
cannot be used.

## With no file: `simple`

An organization with no workflow file has the built-in workflow `simple`, and a setup from before workflows works as
it did, with nothing to write. It is read from this text, as a file would be:

```yaml
schema: 1
id: simple
name: Basic board
about: To do, doing, done. Its steps follow what you do with the task.
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
    manual: false
    outcomes:
      start: doing
      discard: stopped

  - id: doing
    name: Doing
    category: active
    manual: false
    outcomes:
      merge: done
      discard: stopped

  - id: done
    name: Done
    category: done
    manual: false
    outcomes:
      reopen: doing

  - id: stopped
    name: Stopped
    category: stopped
    manual: false
    outcomes:
      reopen: doing
```

Its steps follow the task; a person does not drag an item between them (`manual: false`), because each of its moves
is something you do with the task, which has rules of its own:

| The task is | Its step |
|---|---|
| new, not started | `todo` |
| an agent is working; work waits for you | `doing` |
| merged | `done` |
| closed, with nothing to bring in | `done` |
| discarded | `stopped` |

So starting a task moves it to `doing`, merging or closing it to `done`, discarding it to `stopped`, and a follow-up that reopens
a merged, closed or discarded task moves it back to `doing`. These moves are in the record as they always were
(`task.start`, `task.merge`, `task.done`, `task.discard`, `task.reopen`); they write no `task.move`.

No file may be named `simple.yaml`. To start from it, copy the text above into a file with another `id`.

## Which workflow a task gets

1. The one named when the task is made (`"workflow": "ID"` in `POST /api/tasks`).
2. Else the project's own: `workflow = "ID"` in the project's table of the settings file, beside `org`
   (`workroom config project DIR set workflow ID`, or `POST /api/projects/N/settings` with
   `{"key": "workflow", "value": "ID"}`).
3. Else its workspace's: `workflow: ID` in the workspace's `workspace.md` ([agents.md](agents.md#a-workspaces-own)).
4. Else the organization's `default.yaml`, when it is there.
5. Else `simple`.

New workflow on the page never writes `default.yaml`: a workflow named Default there becomes `default-2.yaml`, so
making one does not change what every project that names no workflow gets. To make a workflow the default, name
its file `default.yaml` in the organization's `workflows` folder.

A workflow is always one of the task's organization, and everybody's there or for the workspace of the task's project. One that
is not there, cannot be used, or is another workspace's, refuses the task with the reason: a task is never quietly made on another workflow than the one that was meant. Quick chats are always on
`simple`.

Where a project may use more than one workflow, New task shows the one the task gets and can choose another, and the
project's settings say which it is and why (as they do where it names one or it cannot be used); with workspaces they always
do.

## A task keeps the version it was made with

A task's row holds its workflow's id, the SHA-256 of the file as it was when the task was made, the step it is in,
and how often it has been in each step. The file's text and its parsed form are kept in the database under that hash.
So a file that is changed applies to tasks made from then on; a task that is under way keeps following the version it
started with, and a file that is edited into something wrong, or deleted, does not break it. Only the two limits on
[how much is under way](#how-much-is-under-way) are read from the file as it is now.

Tasks from before workflows are on `simple`, in the step their state gives them.

## Starting an item

An item begins its workflow when it is started, whoever starts it: you with Start, `workroom task start`, a project's
coordinator, the Start of a proposed task, or the end of a task it waited for.

- When the workflow's first step does something as an item comes in (it has an `enter` list), the item has begun as soon
  as it is made.
- When it does nothing (a `To do` column, say), the item goes to the first step, in the file's order, that has
  `start_agent` under `enter` and takes items by hand. For whoever is not you, a step that is full lets it wait for room
  ([How much is under way](#how-much-is-under-way)).
- When the item is in a step for work (an `active` one, or one with an `agent` or a `turn_end` list) that starts nothing by
  itself, or when no step has `start_agent` under `enter`, the agent runs on the item's text in the step the item is in.
- While its project is paused, the start is refused and the item stays in its step.
- While its agent [is paused](agents.md#pause-an-agent), nothing is refused: the item goes to its step, and the turn there
  waits until you start the agent again. It is the agent the step runs that counts. A turn of the step that the pause
  stopped is dropped when the item is moved, by you or by the workflow, or when its step is run again; a turn on a message
  of yours [goes on](#moving-a-task-by-hand).
- <a id="while-the-account-rests"></a>While its agent's account [rests after its usage limit](agents.md#accounts), nothing is
  refused either: the item goes to its step, shows "resting until" with the time, and the turn there starts once by itself
  15 seconds after the reset. Where [`agent.fallback`](agents.md#accounts) names several accounts and all of them rest, it
  starts on the one that is free first. That holds for whatever brought the item there: an outcome, a move, a schedule,
  another agent, or your Start. To go on sooner, set another account for the step's agent on the Agents page and run the
  step again, give the item another account where the step names no agent, or move the item. A message you write meanwhile,
  or that waited for the reset already, goes after the step's turn, in a turn of its own; so does a turn on your message that
  the limit had cut. A budget that is used up still
  refuses the start, and so does **Run the agent here** while the account rests.
- When the item came to its step and the agent could not start there, your Start runs that step again, with its prompt.

**Run the agent here** on the item's page runs the agent on the item's text where the item is, and leaves the workflow
aside. A program asks for that with `{"here": true}` in `POST /api/tasks/N/start`.

## Moving a task by hand

`POST /api/tasks/N/move {"step": "ID"}` moves a task to a step of its own workflow, as dragging its card on a board
will. It is the person's move: the record gets `task.move` with the step it left, the step it came to, the workflow
and its hash, and the organization. The task's count of visits to the new step goes up by one, a wait is over, and
the step's `enter` list runs. A turn that the step it left had waiting in line does not start any more, and neither does
it after an outcome you choose; a message that waits stays, for the agent the task has then.

**A step's cut turn ends when its item leaves the step**, whoever moves it and wherever to. A turn that a usage limit, a
restart or [the pause of its agent](agents.md#pause-an-agent) cut, and that was to go on, is dropped at the move, and the
task says so. What it had written is kept.

- **Moved away and back**, the item has no cut turn left. While the account still rests, the step's new start
  [waits for the reset](#while-the-account-rests) and runs the step from its beginning. A step you run again without leaving
  it does the same: its cut turn does not go on, and the task says so. Moved to a step that starts nobody, nothing starts at
  the reset.
- **What you wrote and what other agents sent is no turn of the step.** Such a turn, cut by a limit, a restart or a pause,
  goes on after the move, with the agent of the step the item is in then. Where that step starts its agent, that turn goes
  first, and yours after it. In a final step it does not go on, and the task says that the item has ended. What Workroom
  asks for itself goes on too.
- **What you wrote for a turn of the step** stays with the item when that turn is dropped: your message in a step with a
  `comment` list that starts the agent, or your words with an outcome or a move. The next agent is told them once, with their
  files. Where an agent may have read them before its turn was cut, the next one is told that too, and to look first at
  what is there. The line that says the turn does not go on ends with "What you wrote before goes to the agent that starts
  next."
- **What you say while a turn runs** is kept in the same way where a limit, a restart or a pause cuts that turn: a message
  that went into it ("Send now") with its files, your answer to its agent's question, with the question, and your words with
  a no, with what was asked. The next agent is told each once, in the order you said them, behind the words the turn began
  with. Where a file can't be found any more, the words go and name it. Your own turn that goes on is told them behind its
  request where it goes on in another conversation, such as the next account's after a limit, and so is a turn of the step
  that goes on there. A conversation that has the words already is not told them again.
- **What is not told again:** anything of a turn that you stopped yourself, another agent's message as if it were yours, a
  no without words, a plain yes, or a question you had not answered. What you allowed "always" stays as you gave it.
- **Not covered:** a message the agent had not read yet when its turn was cut is not told again where the turn goes on in
  the same conversation. A message is lost if Workroom ends in the moment between taking it from the line and writing it in
  the conversation. Nor are these words told again where you give the item another account after a limit, where a second
  limit in a row ends the turn, where Workroom starts a turn again because its sign-in was renewed, or behind a command of
  the agent's own, such as `/compact`.
- **Whatever a dropped turn was given before its agent began** is not lost: your words and files go to the next agent,
  once, in the order you said them, and another agent's message waits with the item again.

**Another agent's message that asks for an answer** and waits with the item starts the agent of the step you move it to, or
that your outcome leads to, where nothing starts there by itself. Your own message goes first. In a step that waits for you,
and in a final one, it waits on.

Refused:

- a step the task's workflow (in the task's version) does not have;
- a step with `manual: false`, which is every step of `simple`;
- while an agent's turn is running in the task, or its workflow is acting on it: stop it first;
- a task that is itself merged, closed or discarded, whatever step it stands in: nothing would start, and no agent
  would be told your note. Message it first, which opens it again and brings its worktree back; one that was discarded
  before its agent began is not opened again. Without a note it still goes into a final step, to tidy its card away. A
  task in a `done` step that changed no file is closed there. One that only stands in a `done` or `stopped` column
  with its work not merged can be moved back out;
- a quick chat.

A follow-up to a merged, closed or discarded task reopens it, and on a workflow of your own it also takes the task out of the
final step it stands in, so the steps after the one where work is done run again on the new change (as an issue that
is reopened goes back to an open state). It goes:

1. where the final step's `reopen` word leads, when the step has one (`outcomes: {reopen: build}`), as in `simple`;
2. else to the last step it was in where work is done: an `active` step whose agent may change the work (not
   `access: read` or `access: try`, and not a step that only runs a command or moves the item on);
3. else to the first such step in the file.

A workflow with none of these leaves the task where it is, and says so. The move is the person's, in the record as
`task.move` with `"by": "reopen"`; the step's `enter` list does not run, because the follow-up is the work: it goes to
the step as a message does (its `comment` list, or the step's agent). Workroom adds no step of its own: a review, a
check or a wait happens again only when your workflow leads there from the step the task went back to.

The commits of a merged task that a follow-up reopened are named after that follow-up's first line, not the task's
title, with the title in the body (`More work on "TITLE", after it was merged.`).

A person's move is not held back by `max_visits` or `max_items`, and begins a new round: every step has its full number of tries
again ([Limits](#limits)). The cap is for loops that run by themselves. So does a follow-up that reopens a task, also
one that stood in a step that is not final, which goes on from there: its `task.reopen` in the record then says
`"fresh_round": true`, and the step it stands in has had its first try.

A move can carry a note for the agent: `{"step": "ID", "message": "Keep it under a page."}` (text, at most 4000
characters). It is in the record with the move, said in the item's conversation, and kept with the item until an
agent is started on it by its workflow: that agent is told `The person moved the item from "A" to "B": ...` (or
`ran the step "B" again: ...`), once, as the person's words, as a chosen outcome's message is.

**What you say to an item stays with it until an agent was told it, or the item ends.** That holds for a message with its
files, for an outcome's words and for the note of a move or of running a step again, whatever comes in between: a later
move or outcome, with words or without, adds to what is kept and replaces nothing. All of it goes once, in the order you
said it, to the agent that starts next; where that is by a message of yours, its turn is told the rest with it. So:

- Where a step's list ends without having started an agent (its command failed or cannot run, a check leads nowhere, it
  waits for you, it does nothing on entering), your words are kept. The line that says why the workflow stopped ends with
  "What you wrote before goes to the agent that starts next." Where nothing stopped, a message has that sentence as a line
  of its own, once. An outcome's words stand with the choice, and nothing more is said of them.
- Where the item waits for something of its own, your message waits with it: for a command, for a check, for room in a
  step. When you move the item meanwhile, to whichever step, it goes along.
- A restart of Workroom changes none of this, also where it cuts a command that is not run again: the line that says so
  ends with the same sentence. One moment is not covered: when Workroom ends hard just between two actions of a list, or
  just before the turn of the step's agent begins, a message the list had still to tell is lost. The item then waits for
  you and says that it was cut, without that sentence: send the message again.
- An outcome's words at a step that starts no agent, and then a message of yours: that message's turn is told both, the
  words ahead of it. If that turn is refused, the message goes back in the box and the words stay.
- An item that comes into a final step or is closed drops what is kept, and nothing is said of it. Taken up again, its
  agent is not told it, also not among your earlier words in a new conversation.

What you said counts as told once a turn that holds it has begun, not when that turn gets its place in the line; where that
turn is then cut and dropped, [it is told once more](#moving-a-task-by-hand), to the next agent. A turn
can wait for a paused agent, for room, for a limit, for its model server or for a restart; when it is then replaced by
another, taken out of the line, stopped, left behind by a move or an outcome, or cannot start, the words it waited with
stay with the item, and the conversation says so where the turn left the line and none took its place. The same holds
where a step's agent cannot start at all, for whatever reason (its file or the step's prompt file is missing or broken,
the project is paused, a budget is used up): the line that says why the item stopped then says that your words are
kept, and to run the step again where something else would ask you for them once more. What Workroom asks for itself,
such as combining two versions, is not told them while the step's turn waits: they go to that turn. A message of yours that waits in the line stays a turn of its own, after the
step's. Where no agent of a step starts first, that turn is told your other words with it: those you said before the
message ahead of it, those you said since behind it. The conversation shows the message as you wrote it.

A move to the step the task is in changes nothing, and is refused with 409 where it has a `message`, which nobody would
be told; unless it says `"again": true`: then the step is entered again, as if the task had just come into it. It is the way to run a step once more whose agent could not start (its model
server failed, say) or whose command failed. A message to the task does not do that: it goes to the step's agent
as a message, and sets off neither the step's prompt nor its `enter` list. Running it again is a move like any
other in the record (`task.move` with `"again": true`, the same step as `from` and `to`), adds a visit, and is
refused while a turn is running, out of a final step of a merged or discarded task, and for an item from outside
that waits to be let in (Let it in runs its step). It is allowed in a step with `manual: false`, which the task
reached by itself. `again` with another step than the task's is refused.

Merging and discarding stay the buttons they are: no step does either.

## Choosing an outcome

`POST /api/tasks/N/outcome {"word": "WORD"}` follows one of the words of the step the task is in, as its agent or a
command would have reported it: the task goes where the step's `outcomes` say the word leads, by your hand, and
that step's `enter` list runs. It begins a new round ([Limits](#limits)). Only a word of the task's own step, as its version of the workflow has it, is
taken; any other is refused, and so is every word for a task on `simple`, a task that is merged or discarded, and
a task in which a turn or the workflow is running. A step's words are offered whenever the task rests in it, not
only after `wait_for_person`: that is how you go on from an item that needs you.

## A task's place in its workflow

`GET /api/tasks/N` has `workflow`: the workflow's `id` and `sha`, the `step` (id, name, category, final),
`waiting` (the item waits for you) and `needs_person` (it waits because the workflow could not go on), `why`, `limit` (a
step's tries were used up, and `why` says so),
`offered` (the step's words, each with the step it leads to), `busy` and `running` (what the workflow does on it
now; the answer is of one moment: an item its workflow has just moved into a step has `busy` true until what the
step does on entering has been done, and `busy` can be true with nothing in `running`, while a list of actions runs), `moves` (how many moves the workflow made by itself), `last` (its last actions and their results),
`visits` (how often it came into each step in its whole life), `parent` and `children` (each with its step and whether it has ended), `note` (what the agent of
the last finished turn said), `steps` (each step of its version of the workflow, with `manual` and `final`) and
`can_run_again` (a move with `"again": true` would be taken now). The board has the first eight of
these on each card as `status`. An item that waits for room says so in the `line` of its `task`, as every wait in a line does: `for`
is `step` (a full step) or `start` (nothing new starts now), with `ahead`, `words`, `why`, `since`, and `begins` for an
item that has not begun.

The item's page shows the same above its conversation: the step, why it waits, a button for each offered word
(choosing one says where the item goes and who works on it next, and takes an optional note, which the next agent is told), Run this step again, Move to (the steps
that take an item by hand), Let it in for a held item, and Finish once its workflow has ended in a `done` step.
Each is the request above or the item's own Finish; none adds a step.

## The board

`GET /api/board?project=N` gives the project's board: the steps of its workflow in the board's order (by category:
backlog, active, waiting, done, stopped; inside one category as the file has them), each with its tasks. It shows the
workflow new tasks of the project get; `&workflow=ID` shows another. `elsewhere` counts the project's tasks on other
workflows, so a page can offer those boards. A task that follows an older version of the workflow stands in the
column of the same id; when its step is not in the file any more, it is listed under `strays` with the step's name
from its own version. A step with a limit on its items also has `max_items` and `in_step`, how many it counts, and its
column reads "2 of 3" where the others say how many cards they have.

On the page, a card opens beside the board: its step, its agent, what the agent said last and what happened to it,
a box to message the agent (while a turn runs the message waits, and Send now gives it to the running agent), the
offered words of the step it is in as buttons (each says where the item goes and takes an optional note, as on the item's page), a move with
a note (its picker starts at the step the item is in), and Finish once its workflow has ended in a `done` step with
work to merge. Its address keeps where the board is: `#board?project=N&workflow=ID&card=N`.

## The layout side file

`workflows/.layout/ID.json` holds where you put each box of the graph:

```json
{"schema": 1, "positions": {"todo": {"x": 0, "y": 0}, "build": {"x": 240, "y": 0}}}
```

Only the boxes have places. The way of each arrow is worked out from them every time the graph is drawn: around the
boxes, on a line of its own, crossing another only where it must. While you drag a box its arrows stretch along with it;
one glides to another way when it has to, and all find their best way once you let go.

It is optional and safe to delete. Nothing but drawing reads it: a wrong layout file is said and the boxes are laid
out by the page. A step it names that the workflow does not have is passed over.

## The API

| | |
|---|---|
| `GET /api/orgs/ORG/workflows` | every workflow of the organization, the built-in one first: each with `ok`, or `problem` and `problems` (line, step, text), its `warnings`, the `workspace` it is for (empty or left out: everybody's), and which one new tasks get |
| `GET /api/projects/N/workflows` | the same list with only those project N may use: without the ones for another [workspace](agents.md#a-workspaces-own) (`for_others` counts them) and the ones that cannot be used. With `?to=ORG`, those it could use in that organization, where it would be in no workspace at first |
| `GET /api/orgs/ORG/workflows/ID` | one workflow: the parsed form, the raw `text`, its `sha`, the `layout`, and `edges`, a list of `{from, to, word, kind, back}` so that a graph needs no logic of its own |
| `POST /api/orgs/ORG/workflows` | make one from `{"text": "..."}`; its id is the `id` in the text |
| `GET /api/orgs/ORG/workflows/ID/items` | the items under way in it, in the projects that are in the organization now: `{id, project, title, step, working, moves}`, with the last moves of each, oldest first, as `{n, from, to, word}`. The 200 that came to their step last. A move made after the answer has an `n` above its `last` |
| `POST /api/orgs/ORG/workflows/ID` | replace its text. With `"base_sha"`, refused when the file is not that version any more. A text that gives it to a workspace is refused (409) while something elsewhere [uses it](agents.md#a-workspaces-own) |
| `POST /api/orgs/ORG/workflows/ID/workspace` | `{"workspace": "WORKSPACE"}` gives it to that workspace, an empty one to everybody: only that one line of its text changes. Refused as such a text is, and for the built-in workflow and `default.yaml`; `said` in the answer tells how many open tasks elsewhere go on with it. Two workflows that make tasks on each other go in one request: `with` names the other one. The refusal of one alone has its id under `api`, as `with`, where both together may go |
| `POST /api/orgs/ORG/workflows/ID/layout` | `{"positions": {...}}` |
| `POST /api/orgs/ORG/workflows/ID/remove` | remove the file and its layout. Refused while a project or a workspace names it |
| `GET /api/orgs/ORG/prompts` | the organization's prompts: each file under `prompts/` and each path a step names, with `used_by` (the workflow and step of each), its `sha`, and `problem` when a step could not read it |
| `GET /api/orgs/ORG/prompts?path=P` | one prompt's `text`, `sha` and `used_by`, as a step that names it would read it now; 404 when there is no such file |
| `POST /api/orgs/ORG/prompts` | `{"path": "prompts/NAME.md", "text": "..."}` writes one whole. A file that is there is changed only with `"base_sha"`, the `sha` it was read at, and refused when the file is not that version any more; with `"new": true`, refused when there is a file there |
| `POST /api/orgs/ORG/prompts/remove` | `{"path": "prompts/NAME.md"}`. Refused while a step of the organization's workflows names it, and while an open item follows a version of a workflow whose step names it |
| `GET /api/workflow-examples` | the examples a workflow can start from, each with the named agents and prompt files it names |
| `POST /api/orgs/ORG/workflow-examples/EXAMPLE` | `{"id": "ID", "name": "NAME", "account": "LOGIN"}` (all optional): writes the example's named agents and prompt files where the organization has none of that name, then the workflow under that id and name. `account` is what the agents it makes run as: a kind's word for that kind's own login, or an account's id, and only one a task of the organization may choose now (the agent every project runs, one `agent.kinds` offers, or the one a project of this organization runs by its own settings); left out, they run as what new work runs as when nobody chooses (`agent.default`, else the default login). New workflow asks it, with the first ready login chosen. The answer lists each agent and prompt with `made` true or false. Refused when a workflow of that id is there, the login is not offered, the name is not one line, or the organization has an agent or a prompt of the example's name that a step could not use; written whole or not at all, so the files of one refused part way are taken back |
| `POST /api/projects/N/settings` | `{"key": "workflow", "value": "ID"}`, or `{"key": "workflow", "unset": true}` for the organization's default; recorded as `project.workflow`. `GET /api/projects/N/settings` gives it as `workflow`, and the one new tasks get as `workflow_now` |
| `POST /api/tasks/N/move` | `{"step": "ID"}`; `{"step": "ID", "again": true}` runs the step the task is in once more; `"message"` adds a note the next agent is told |
| `POST /api/tasks/N/outcome` | `{"word": "WORD"}`: one of the words of the step the task is in |
| `POST /api/tasks/N/line/first` | lets an item that waits for room go first; it still waits until there is some |
| `POST /api/tasks/N/stop` | stops the task's running turn, or the command its workflow runs |
| `GET /api/board?project=N` | the board |

A text is checked before it is written, and written exactly as it was sent, comments and spacing included, whole
or not at all. Each change is in the record: `workflow.add`, `workflow.change` and `workflow.remove` with the text,
and `workflow.layout`; for prompts, `prompt.write` (with the text, and the hash of the one it replaced as `was`) and
`prompt.remove` (with the text). A prompt is written or removed from the API only under the organization's
`prompts/` folder, and never through a link: its other files (`org.md`, its named agents, and the settings file of
the built-in one) are changed in their own ways, with their own checks. A prompt can be read wherever a step could
name it. An edge's `kind` is `outcome` (with its `word`), `move_to` or `on_cap`; `back` is true for an
arrow to its own step or to one written earlier in the file.

A file changed by hand, in an editor or by git, is read as it is the next time it is asked for; there is nothing to
reload. The record gets it too: when Workroom reads a workflow file that is not the version it last saw, it writes
`workflow.change` with the actor `file`, the new text, its hash and the hash before (`was`, empty for a file that
was put there), once for each version it sees. No watcher runs for this: the file is looked at where it is read
anyway (a list, a view, a new task, and every few seconds while schedules are on). So every version a task was
made on is in the record; a version that was written and replaced before anything read it is not. The first time
a Workroom with this reads files it has never seen, each is written once.

## What a workflow file cannot do

- Reach or allow anything your settings do not. It has no key for it, and the agents it names are named agents,
  which choose among what the settings allow.
- Read a file outside its organization's folder as a prompt.
- Run anything on the machine itself. A command runs in a sandbox, on the files of the task's last commit, with no
  network, no sign-in and a short environment.
- Start an agent in any way but the one a person's start takes: the same sandbox, the same rules, the same
  "Before you start". A step can only give its agent less (`access: read`), or give it the same and keep nothing of what
  it did (`access: try`).
- Go on for ever by itself: see the limits above.
- Decide that work is merged without you. Merging is not an action of the format.

- Start anything at a time, or name a folder to start it in, without the machine's settings saying so: see
  [Schedules](#schedules).

A workflow file is checked for text that looks like a key, a token or a password, wherever it is in the file: a
word of a command, a step's name, a comment. Each such line is said with the line it is on, and the value itself is
never repeated; a text with one is refused, and no task is made on the file. It goes by shape (a vendor's known
beginning, a long run of letters and digits, a PEM block), so a long hash in a comment is refused too, and a
password that looks like a word is not found. The words "basic" and "bearer" alone are read as prose.

Not done yet, and known: a prompt file is read when it is used, not when the task was made: its text then is kept
under its hash, so a task follows its version of the workflow and the prompt files as they are. A changed workflow
file takes effect for new tasks as soon as it is saved, with no step in which you confirm it; who can write to an
organization's folder can change what its workflows run. The record says afterwards what was changed by hand; it
does not stop it.
