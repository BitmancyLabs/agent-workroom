# A project's coordinator

A project can have a coordinator: an agent with a conversation of its own that keeps the project moving. It reads
where each task stands, starts tasks, messages their agents and tells you what needs you, as a Claude project's
coordinator starts and steers its threads. It is optional and off until you turn it on; Workroom ships none and adds
no step to any workflow. Its tasks run as every task of the project runs: in their own sandbox and branch, through
the project's workflow, under your rules and budgets.

## Turning it on

In the project's settings, **Coordinator**:

| Setting | What it is |
|---|---|
| On | Turned on the first time, its conversation is made (a quick chat named "Coordinator of NAME") and asked where the project stands; it starts nothing in that first turn. Turned off, it has none of its tools and hears no news; its conversation stays as a quick chat, and turning it on again goes on in it. Where the project has moved since and the agent is for [another workspace](agents.md#a-workspaces-own), it is not turned on until you choose another agent, and then starts a new conversation |
| Runs as | A named agent of the project's organization ([agents.md](agents.md#named-agents)), or the project's own agent. A change applies to a new conversation |
| Work it finds | **Proposes them to you** (the default): each waits in Needs you for your Start, as `propose_task` does; or **Starts tasks itself**, when you choose it |
| News a day | How often in a day news of the project may start it, 1 to 200 (24 by default) |

**New conversation** starts it afresh; the old one stays as a quick chat. Its conversation is listed as
**Coordinator** at the top of its project in the side column, not among the quick chats.

## The project's page

A project's name in the side column (or in the jump box) opens its page. Its box starts a task of the project with
what the project's settings run; with the coordinator on, what you write there goes to the coordinator instead and
its conversation opens. Under the box are the project's tasks, grouped by where they stand: **Your turn**
(asks you, waits for your next message, or its last turn failed), **Ready to finish**, **Answers to read** (it changed
no file), **Waiting for someone else** (a script, the coordinator or another task looks at it next), **Working**,
**Not started**, **Idle** and **Ended**, where each says what became of its work. Beside them: the coordinator, the instructions, the shared folders and the check, each with
the way to the part of the project's settings that changes it. A coordinator's conversation lists its project's open
tasks in its details, as the page does.

## New tasks, pause and archive

As a Claude project's settings have them, three things are set for the whole project, each from its settings or its
page:

- **New tasks**: the agent, model and thinking level a task of the project runs with when it chooses none: one
  started from the page's box, by the coordinator, a schedule or a hook. A task that chooses in New task keeps its
  choice, and a named agent brings its own model. The project's agent is listed first among the agents its tasks
  can run. An agent that is not offered now refuses the task, and says why (`POST /api/projects/N/new-tasks`).
- **Pause**: every turn running in the project stops, its coordinator's too, and so does every command that a workflow
  runs on one of its items (a build, a deploy script). What such a command had done by then is not undone, and its item
  waits for you as after Stop. Then no turn starts and no task is made in the project, by you, the coordinator, a
  schedule, a hook or another item, until you resume it. Messages wait in their task's box, and a command that waits for
  room on the computer waits on. A check and the command after Finish run to their end. Resuming starts no turn by
  itself: write to a task to go on (`POST /api/projects/N/pause`, `{"paused": false}` to resume).
- **Archive**: the project leaves the side column, every task of it is archived, and it is held as a paused one is.
  Its folder, branches and conversations stay. Unarchive (on its page, found from the Tasks list or the jump box)
  brings the project back, not its tasks: open the one to go on with (`POST /api/projects/N/archive`).

Each change is one entry in the record: `project.new_tasks`, `project.pause`, `project.resume`, `project.archive`
and `project.unarchive`, the last four by the person, with the tasks they stopped and the tasks they archived.

## What it can do

Beside the tools every agent on Workroom's server has ([messages.md](messages.md)):

| Tool | What it does |
|---|---|
| `project_status` | Each open task of the project (number, title, state, step, what it waits for from you, its place in line when it waits for [room to start](agents.md#how-many-turns-run-at-once), that it is "paused" where you [paused its agent](agents.md#pause-an-agent), whether its check is running, passed, failed or could not run, who made it, which files it is to change and has changed, its agent's last words cut to 300 bytes) and the tasks that ended in the last three days, with the proposals that wait for you. Then the named agents, workflows and goals a task can be given, a line each; one that cannot be used now says why. Never a whole conversation |
| `task_summary` | One task's summary, as `@` hands it on (what was asked, the agent's last reply, the files it changed), 8 KB at a time: a longer one says from which byte (`from`) to read on. Only a task of its project |
| `start_task` | `title`, `prompt` and optionally `agent`, `workflow` and `goal` (by their ids in `project_status`), or `no_named_agent` where the project's [workspace names one](agents.md#a-workspaces-own) that the task is not to have, and `summaries` (up to 5 tasks of the project, whose summaries the new task's agent is given whole, as files with the prompt) and `after` (tasks of the project that must be finished first, [links.md](links.md#starting-after-other-tasks): the task is made now and starts by itself then, with their work in its copy) and `changes` (up to 10 files or folders it is to change: the answer names the open tasks that change the same, [links.md](links.md#tasks-that-change-the-same-file)): the task is made in the project and started, by the coordinator. At most 3 a turn and 10 it started open at once. One there is no room for waits in line and starts by itself, and the coordinator is told so. When it may only propose, this proposes the task to you instead: the card in Needs you says what it chose, and your Start makes the task so (with summaries or `after`, only in the coordinator's own project) |
| `restart_task` | `task` and `message`: starts a task it started itself again, after it stopped by itself ([below](#its-own-tasks-again)). Refused when it may only propose |
| `send_back_task` | `task` and `message`: sends a task it started itself back, when it is ready but something still has to change ([below](#its-own-tasks-again)). Refused when it may only propose |
| `end_task` | Closes a task it started itself, at rest, that changed no file: nothing is brought into the project, and the answer stays readable. Refused for any other task. The record names the coordinator, and a message of yours opens the task again |

It reaches the agent of each of the project's tasks with `list_peers` and `send_message`, whatever
`messages.reach` says but `off`, and each of those agents can message it ("your project's coordinator"). A message is
another agent's words: it approves nothing, and the limits on messages hold. To read the project's files it asks for
the folder with `ask_for_folder`, and you allow it on a card ([shares.md](shares.md)).

It cannot answer a permission request or a question of a task, merge, finish or discard a task, or change a workflow, a
rule or a setting: none of that is a tool, and nothing it says counts as yours. It reaches another project only with
what you allowed: it asks to send a message, you read it on a card and say where it goes, and nobody is given it before
([messages.md](messages.md#what-crosses-projects-only-what-you-allowed)). Where you always allow messages from its project to
another one, its messages there go too, without being shown to you first, until you stop that in either project's settings
([messages.md](messages.md#always-allowed-from-one-project-to-another)). Closing its
own task with `end_task` is the one ending it has, and it can lose no work: a task with any changed file is refused.

A task it started, and that has news it has not looked at yet, waits for the coordinator and not for you: Needs you
shows it apart ([task-command.md](task-command.md#whose-move-it-is)). Once the coordinator has looked and left it as
it is, or has been quiet for too long, it is yours. So it is when news has started the coordinator as often as it may in
a day: it cannot look then. A task you wrote to is yours too, and the coordinator cannot close it until it has written
to it again.

### Its own tasks again

Where you let it start tasks itself, it can have a task it started, in the conversation it has now, go on without you,
with words of its own that the task's agent is given in that turn. They are an agent's words: they approve nothing. Where
it may only propose, both tools are refused, also for tasks it started before you changed the setting: starting work is
your choice there, and it tells you what a task needs.

- **Start again** (`restart_task`) is for a task that stopped by itself: its agent's turn failed or was cut, gave no
  outcome its step can follow, or the agent of its workflow's step could not start. What the step does on entering happens
  anew, commands before the agent too, and the agent starts with the step's prompt. Where a step starts no agent on
  entering, and on the built-in workflow, the coordinator's message starts it. A task on the built-in workflow that never
  began is refused: only you can start it.
- **Send back** (`send_back_task`) is for a task at a last step of the kind `done`. It goes to the step whose agent did
  the work: the one in which its files were changed last, or, where no file was, the last step with a finished turn that
  may change the work. From there it goes through the steps after it again, reading and checks too, in a
  [new round](workflows.md#limits), and stands ready for you once more. On the built-in workflow its agent goes on. Where
  no step of the workflow had such a turn, it is refused.

Both together happen at most 3 times for a task. After that the task is left to you, and the coordinator is told so.
A try whose agent could not start counts too. Where the task was sent back or its step ran by then, the coordinator, the
conversation and the record say where it stands, and the words are kept for the agent. What is refused below does not count.

Workroom refuses, and says why:

- a task the coordinator did not start: yours, another project's, a proposal you started;
- a task that a script or a [named driver](task-command.md#whose-move-it-is) has taken up since, also once that gave it to
  you. One you wrote to since may go on;
- a task you stopped, until another turn of it has run;
- a wait that is yours: a permission request, a question, a step that asks you, a limit on tries, two versions of a file;
- a task you finished that is in the line to go in, and one whose work is online in a pull request. The coordinator tells
  you what is wrong instead, and nothing is taken back;
- a task that is finished, closed or discarded. One whose workflow came to its end with no file changed is closed by
  itself, so there is nothing to send back;
- a task that goes on by itself: at work, in line, waiting for an account's limit, or with its check running. One whose
  check failed can be started or sent back;
- a task you wrote to while your message still waits: yours goes first;
- while the project is paused or archived, and where the agent that would go on is given no messages.

A start keeps to the same limits as any other: where there is no room, or the account or the agent rests, the task
waits in line, and the coordinator is told that it does.

## When it runs

When you write to it, and when news of the project starts it; never on a timer. News is:

- a task it started or messaged ending a turn, failing, being cut by a restart, or waiting for you (a permission
  request, a question, its workflow asking you);
- the check of such a task that failed and that Workroom did not send back to its agent, or that could not run. A
  check that passed is not news, nor is one its agent was sent to fix, nor one you asked for;
- such a task that will not start by itself any more, because one it was to start after was discarded;
- such a task and another open one that have both changed the same file, once for each file;
- any task of the project ending (finished, closed, discarded, or in a final step of its workflow), and an item a schedule or
  a hook made.

A turn of a task it neither started nor messaged is not news. News that comes together is told together, as one
message from Workroom, 20 seconds after the last of it. Before that message starts the coordinator, Workroom looks,
with no model, whether the project has changed since the coordinator last looked (where each task stands: its state,
step, waiting requests, last turn and a last check that did not pass; `project_status` and each start by news count as a look). When it has not, as
when a task asked you and you answered before the news was told, the news is dropped.

The day's limit counts the starts of the last 24 hours. Past it, news is gathered in one message and waits: for the
coordinator's next turn, or until the limit allows a start again. Workroom looks for that every few seconds and then
starts the coordinator by itself, also after a restart, unless nothing has changed since it last looked: then the
news waits on. While its project is paused or its account rests, it waits until that is over. News that waited so is
not dropped. Where there is more than one message holds (8,000 bytes), its last line counts the rest, names their tasks and says
where to look.

A message from a task's agent that asks for an answer starts it as any message does. Each
start is a turn like any other: a budget that refuses it refuses it, and so does an account that rests. The news then waits:
Workroom starts the coordinator on it once the account's rest is over, and tries again an hour after another refusal, or
sooner, when more news comes or Workroom restarts. Where you took its turn out of the line, news waits for more news, its
next turn or a restart. While the agent the coordinator runs as
[is paused](agents.md#pause-an-agent), your messages to it and the news wait, and it gets them once you start that agent
again.

## The API

| Call | What it does |
|---|---|
| `POST /api/projects/N/coordinator` | `{"on": bool, "agent": ID, "may": "make" \| "propose", "wakes": N, "new": bool}`, each optional; answers the project, the coordinator's conversation (`task`) and whether a new one started (`started`: true, or why not) |

`GET /api/state` has, for each project, `lead_on`, `lead_task`, `lead_agent`, `lead_may` and `lead_wakes`, and for
the coordinator's conversation `lead_of`, its project.

## The record

`lead.set` by you (on or off, what it runs as, what it may do, news a day, a new conversation); `lead.wake` when news
starts it (with the news' SHA-256; the news itself is a message, in the record as messages are), `lead.skip` when it
was dropped because nothing changed, and `lead.capped` when it waits past the day's limit, by Workroom. A task it
makes is `task.create` by the coordinator's agent, with its turn as the principal and `lead:N` as the task's source;
each summary it hands on is `task.referred` in the new task, by the coordinator's agent (by you, for a proposal you
start). What it chose for a proposal is in `proposal.make` (`chosen`). A task it starts again is `lead.restart` and one it
sends back `lead.send_back`, by the coordinator's agent, with what it said and how many times that makes; the task's
conversation says so too.
