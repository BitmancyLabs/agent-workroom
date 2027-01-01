# Links between tasks

A link says how two tasks go together, in one project or two: one **blocks** another (that one cannot go on until
this one has ended), one **uses** what another makes, or the two are only **related**. Links are records Workroom
keeps, not an agent's words: any task's links can be read and changed by you, and none needs an agent to work.

## What a link does

Only `blocks` changes anything. A task that others block:

- is told in its conversation as each of them ends, and how many still block it;
- shows on the Overview under **Waiting on other tasks**, with what it waits on, and its board card says "waits on a
  task";
- on a workflow of your own, runs its step's `unblocked` list once every task that blocks it has ended
  ([workflows.md](workflows.md)). A task has ended when it is in a final step of its own
  workflow, or was merged or discarded.

Nothing is held back by a link on its own: a blocked task can still be started, moved and finished by you. A workflow
says what waiting means for its items, for example a step with `unblocked: [move_to: build]`.

## Starting after other tasks

A task that has not started can start by itself once other tasks of its project are finished. Use it for work that
builds on other work, or that changes the same files: the price list first, then the offer that quotes it.

- Choose **Starts after** in the task's Links, name tasks when you start one from a terminal
  (`workroom task start --after 12,13`, [task-command.md](task-command.md)), or let the project's coordinator do it
  ([coordinator.md](coordinator.md)). It is a `blocks` link that also starts the task; one that is there already is
  made one, and a link made in any other way starts nothing.
- While it waits, the task says so ("Starts when “Price list” is finished"). It runs no agent, has no copy of the
  project yet, and takes no place among the agents at work. The wait goes on after a restart of Workroom.
- **Finished** means that the other task's work is in the project: you finished it, or it ended as done in its workflow
  with nothing to merge, or it was closed with nothing changed. Work that is done and waits for its Finish is still waited for.
- When the last one is finished, the task starts, and its copy of the project has their work in it. From then on it
  starts like any other task: it may have to wait for [room](agents.md#how-many-turns-run-at-once), and a paused project,
  an account that rests or "Before you start" holds it back until that has passed. On a workflow of your own, nothing of
  its first step runs before.
- When one of them is discarded, or ends in its workflow without being done, the task does not start by itself any more.
  It says why, and the project's coordinator is told if it made the task.
- **Start it now** starts it without waiting. With the link taken away it waits for that task no more.

It stays inside one project, and a task starts after at most 10 others when it is made.

## Tasks that change the same file

Two unfinished tasks of a project can change the same file. Nothing goes wrong by it: the two changes come together when
both are finished. That is easier when the agents know of it while they work, so Workroom says it early:

- When a turn's work is kept and an open task of the project has changed one of the same files, both conversations say so,
  once for each file. The task's Details name the other task and the files beside its changes, for as long as both are
  open.
- Each agent hears it at the start of its next turn, once, if it may see the other task in `list_peers`
  ([messages.md](messages.md)). No turn starts for it, and nothing is held up. In a step whose agent only reads the work,
  the word waits for the next turn that may change it. An agent that reads conversations finds the line only where it may
  read the other task too.
- The project's coordinator is told, with its next turn, when it made or messaged one of the two.

Whoever makes a task can say beforehand which files or folders it is to change (`changes`, at most 10). The task's
Details show them, `list_peers` and `project_status` give them to the agents, and a coordinator that makes a task hears
which open tasks change the same, so that it can let the new one start after them. It is a word to the others, never a
limit: the task may change any file.

The project's files that a command writes are left out. The project's settings turn it off under **Tasks that change
the same file**; a new project has it on.

## Files that clash with the newest version

While a task is open, others finish theirs and you change files of the project yourself. Under **Changes** in a task's
Details, **Clashes now** says how many of its files would not fit together with the project's newest version by
themselves, and names them; **Review & finish** says it above the buttons, and so does `workroom task show`. Combining
costs an agent's turn, or a choice of yours, so it helps to know before you press Update or Finish
(`engine/clash_count.rs`).

It is counted from the work the task has saved, at the end of its agent's last turn. In a plain folder, what you changed
there counts at once. Two changes to different parts of one text don't clash; two versions of a document or a picture
always do. Files that a command writes don't count. Nothing is said while the project has nothing newer, and nothing is
started, held back or saved for it.

## A file that tasks keep clashing in

Some files are changed by nearly every task: a price list, a calendar, a list each task adds a line to. When the same
file had to be combined in 3 or more of the project's last 10 finished tasks, the project's page says so in one line,
for the worst such file (`engine/clashing_files.rs`). It is counted from the record: an update that met newer work names
the files it met it in, and so does a choice between two versions. Files that a command writes don't count.

**Make a task for it** opens New task, filled in; nothing starts until you create it. The agent looks at how the file is
used and changes it so that two tasks don't meet in it, or says why it is better left. For a document, a spreadsheet or
any file of a plain folder it only proposes. **Don't tell me again about this file** holds for that file in that project.
Otherwise the line goes away by itself once fewer tasks clash there, or the file is gone. It waits for nothing from you,
starts no agent and sends no message.

## Making and removing links

On a task's page, Details has **Links**: each link from that task's side (Waits on, Starts after, Blocks, Related to,
Uses, Used by), the other task opening from its title, and × to take a link away. A task you began from an earlier message
of another ([agents.md](agents.md#starting-a-new-task-from-an-earlier-message)) has that one as **Goes on from**, which has
it as **Gone on in**; nobody makes such a link by hand. Two menus and **Link** make a new one, to any
task in any project.

Refused: a task linked to itself, the same link twice (`relates` is one link whichever side makes it), a quick chat,
a discarded task, more than 50 links on one task, and a `blocks` that would close a loop, so that a task would wait
on itself through others. **Starts after** is also refused on a task that has started, and for a task of another project.

## The API

| Call | What it does |
|---|---|
| `GET /api/tasks/N/links` | The task's links, each from its side (`as`: `blocks`, `blocked_by`, `relates`, `uses`, `used_by`, `goes_on`, `gone_on_in`) with the other task (`task`: `id`, `title`, `state`, `step`, `project_id`, `project`, `ended`), and whether it also starts the task it blocks (`starts`); `blocked` is whether a task that blocks it has not ended |
| `POST /api/tasks/N/links` | Make one: `{"task": M, "as": "blocked_by"}`, from task N's side; `after` is `blocked_by` that also starts task N. Refused (409) where the two are in different organizations |
| `POST /api/tasks` | With `"after": [M, ...]`, the new task starts by itself once those are finished. A `start` of it starts it at once. With `"start": false` they only block it. `"changes": ["prices.txt", "plans/"]` says which files or folders it is to change. `"from": {"task": M, "message": E}` begins it from before the person's message with event E in task M |
| `GET /api/tasks/N` | Its `task` has `same_files`, the open tasks that changed the same files (`task`, `title`, `files`, `count`), and `changes`, what it is to change |
| `POST /api/projects/N/same-files` | `{"on": false}`: nothing is said of tasks that change the same file |
| `GET /api/tasks/N/clashes` | How many of an open task's files clash with the project's newest version now: `count`, the first of them (`files`), whether the project has anything `newer`, and `more` when there were too many to look at them all |
| `GET /api/projects/N/clashes` | `clash`: the `file` the last finished tasks keep clashing in, in how many (`tasks`) `of` them, and the `title` and `prompt` of the task that is offered; null for none |
| `POST /api/projects/N/clashes/quiet` | `{"file": NAME}`: nothing more is said of this file in this project |
| `POST /api/links/ID/remove` | Take one away |

`GET /api/state` has `links`: every link between tasks that are not discarded (`id`, `from`, `to`, `kind`), each
`blocks` link with whether its blocker has ended (`ended`). A link is stored as `from` blocks, relates to, or uses
`to`, or as `begun`: `to` was begun from an earlier message of `from`.

A task that waits to start after others has `line` in `/api/state` and in its own view, as one that waits for room has:
`for` is `after`, and `words` and `why` say what it waits for.

## The record

`project.same_files` when you turn the word on tasks that change the same file on or off, and `project.clash_quiet` when
you don't want to hear of a file that tasks keep clashing in. `task.create` has `from` for a task begun from an earlier
message: that task, the message's event and the commit it begins at. `link.add` and `link.remove`, with the link's tasks and kind, and `starts` for one that starts a task. The start itself is
`task.start`, by whoever asked for the wait, with `principal` `links`; `task.after_gone` says why a task will not start by
itself any more. A workflow's `unblocked` list is recorded as every
workflow action is, with `principal` `links`.
