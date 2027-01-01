# `workroom task`: tasks from a terminal or a script

`workroom task` starts, follows and finishes tasks from outside the page: a script, a scheduled job, an agent outside
Workroom, or you in a terminal. It talks to the Workroom that runs on this machine, and does what the page's own
buttons do, by the same rules.

```sh
cd ~/code/site
workroom task start "Fix the broken link on the start page"
workroom task wait 12
workroom task finish 12
```

## An example: start a task and wait for it

[`examples/run-task.sh`](examples/run-task.sh) starts a task, waits for it, and finishes it when its work is there:

```sh
#!/bin/sh
# Start a task, wait for it, and finish it when its work is there. Needs jq.
# usage: run-task.sh PROJECT TEXT
task=$(workroom task start "$2" --project "$1" --json) || exit 1
id=$(printf '%s\n' "$task" | jq .id)

workroom task wait "$id" --timeout 3600
case $? in
  0) workroom task finish "$id" ;;
  3) echo "Task $id needs you: workroom task show $id" >&2; exit 3 ;;
  4) echo "Task $id is not known to be done after an hour: workroom task show $id" >&2; exit 4 ;;
  *) workroom task show "$id" >&2; exit 1 ;;
esac
```

It merges work nobody has read. Leave the `finish` out to read the diff on the page first.

## The commands

| Command | What it does |
|---|---|
| `start TEXT` | Makes a task and starts its agent. `--title`, `--agent`, `--model` and `--workflow` are optional. With `--after 12,13` it starts by itself once those tasks of the project are finished ([links.md](links.md#starting-after-other-tasks)) |
| `ideas` | The follow-up tasks that agents proposed and that wait for you, oldest first: number, since when, project, title and the task that proposed it. `--project` lists those of one project |
| `start --idea N` | Starts the idea N, as Start on the page does: it waits in Needs you no more. A text, `--file` or `--title` beside it takes the place of its own words. It starts in the project it was proposed for, or in `--project`. An idea is started once |
| `list` | The open tasks, newest first, in parts: those that wait for you, for someone else, and for nobody. `--all` adds the finished, closed, discarded and archived ones |
| `show TASK` | Where it stands, what waits for an answer, the check, what went wrong, the agent's last reply |
| `wait TASK` | Returns when the task needs someone or is done. `--timeout SECONDS` limits it |
| `times TASK` | Where its time and money went, from its making until now or its end: each turn, each check, each wait and what it was for, then the sums. It only reads |
| `send TASK TEXT` | Sends the agent a message. While a turn runs, the agent reads it in that turn, or when the turn is over ([agents.md](agents.md#messages-written-while-the-agent-works)). If the turn fails or is stopped, or the project is paused, the message waits with the task until a turn takes it |
| `answer TASK ANSWER...` | Answers what the agent asks: one answer for each question, in quotes. Where it asks one question, the answer can come from `--file FILE`, or from standard input with `-` |
| `answer TASK --allow` or `--deny` | Answers a request to use a tool, or a plan. `--message WHY` goes with `--deny` |
| `choose TASK WORD [TEXT]` | Chooses that outcome of the workflow step the task is in, with words for the next agent if you like |
| `move TASK STEP [TEXT]` or `move TASK --again [TEXT]` | Moves the task to that step of its workflow, by the step's id or name, or runs its present step once more |
| `update TASK` | Brings newer work of the base branch into the task |
| `keep TASK WORD` or `keep TASK FILE=WORD...` | Chooses which version of a file to keep, where an update of the task waits for that: `mine` (the project's version, whoever made it), `agent` (the task's) or `both`. One word is for every file that waits |
| `check TASK` | Runs the project's check on the task's last commit, as "Run the check" on the page does. Use it when a check failed for a reason outside the work, such as a service that was down: only what the check then finds counts. It does not wait for the end; `wait` does. `--stop` stops the check that runs |
| `stop TASK` | Stops what runs or waits to run for the task, as Stop on the page does, and says what that was: a turn, a command of its workflow, a place in a line, or a wait for a check. Finished work that waits in the line leaves it; where it cannot be read whether that work is in the project already, it says so: look there before you finish it again. A turn is only asked to stop: `wait` shows its end. With nothing to stop it ends with 1. It stops no check: `check TASK --stop` does |
| `finish TASK` | Merges it, as Finish on the page does. Closes one that changed no file |
| `done TASK` | Closes a task that changed no file: there is nothing to bring in. Its answer stays readable, and `send` opens it again |
| `hand-over TASK` | Gives the task to the person: the next move is theirs. `--why TEXT` says why, on the page too |

- **The text** of `start`, `send`, `choose` and `move` is an argument, `-` for standard input, or `--file FILE`.
- **When an update waits for a choice** between two versions of a file, `show`, `wait` and `list` say so, however the
  task's last turn ended, and `wait` ends with 3. `show` and `wait` name each file, what each word keeps of it and what is
  then in no file, and print the commands that go on. While the agent works, its turn waits in line or its workflow acts
  on the task, Workroom takes no choice, and the task reads as it does then. `keep` takes a word for every file that waits,
  or sends nothing and ends with 2. The word comes after the last `=`; a name that starts with a dash goes after `--`.
  Where one side removed the file, `both` keeps the changed one. `keep` then says what was kept, and whether the update is
  through or an agent goes on with other files. Where the choice is kept and the update cannot go on, because the project is
  paused for example, `keep` says that and why, and ends with 0: `update` goes on with it once that is put right. Where
  Workroom refuses the choice, `keep` prints its words and ends with 1, as for a task that is finished or not started.
- **To send work back in a workflow**, use `move` or `choose`: at a step where a message starts nothing, `send` reaches
  the task's agent but leaves the task in its step, so the steps after it do not run again.
- **The project** is the one whose folder you are in, or `--project` with its name, folder or id.
- **The agent** is one the project offers, by id or name: an agent program or account (`claude`, `"Claude Code"`), or
  a named agent of its organization. Without it, the project's own agent runs the task. A wrong name lists the right
  ones.
- **The workflow** is the one a new task of the project gets, or `--workflow` with the id or name of another of its
  organization. The task begins in it as after [Start on the page](workflows.md#starting-an-item).
- **The title** is the first line of the text when you give none.
- **Which request is answered:** `show` and `wait` print the command with the request's number, `--request N`. With it,
  the answer goes to what you read, or to nothing when that was answered meanwhile. Without it, the answer goes to the
  one request that waits at that moment, and `answer` says what that was. Several at once need the number.
- **`finish` with others ahead**, or while the task's check runs, puts the task in the project's line of finished work
  and ends with 0: it goes in by itself. `wait` then returns when the work is in, or with 3 when it was sent back
  ([architecture.md](architecture.md#the-path-of-a-task)). So it does where the project's check runs at Finish and has not
  run on this work: `finish` starts it ([quick-check.md](quick-check.md#after-each-turn-with-the-check-at-finish)).
- **A Finish that did not go in** is remembered, also once the agent has mended the work and its workflow has had it read
  again: `show` and `wait` say what kept it out and how to finish it again, and `wait` ends with 3. That is over when you
  finish it again and it goes in, write to its agent, press Update, or close or discard it. Moving the item by hand or
  choosing an outcome does not end it, since the Finish is still owed. Once it is over, the task is `ready` as
  one that was never finished; an older pull request of it may still be open. So it is where another agent's message had
  its agent go on while its pull request was open.
- **`finish` refuses** a task that is not ready, such as one whose check failed or whose quick check found something.
  Where the check failed and the work is not at fault, run `check` again first. `--anyway` finishes it as it is;
  the refusal does not name it while a turn runs or for work that is online, which Workroom does not take with it either.
  Nor does it take a task with an unfinished merge in its folder, where the refusal may still name it.
  Where its check had not passed on what went in, the answer says so, and so do the task's conversation and the record.
  A check that fails while the task stands in line is not looked past, by a second `finish` or by `--anyway`: the task
  leaves the line first, with the reason. One that fails while `finish` is at work refuses it, also with `--anyway`: run
  it again once you know. `finish` ends with 1 where the check it needs could not be started.
  `--head COMMIT` finishes it only if its branch is still at the commit you looked at. `show` prints it so, on its line
  `Commit:`, where the task has work of its own.
- **`finish` in a project whose finished work goes online** (its setting *How finished work goes in*) sends nothing at
  first: it says which pull request it would open, where and with what title and text, and ends with 3. The command it
  prints, with `--head COMMIT`, `--online REPOSITORY` and `--draft NAME`, sends it with those words, and is refused once
  they have changed, or where a program was shown the fixed sentence and a person sends it, or the other way round: it
  says which of the two sent it. Words of your own go in with `--title T --text-file F` in place of `--draft`; with neither, the pull
  request gets the task's title and one fixed sentence. The task is finished once somebody has merged it there: `wait` ends with 0 then,
  and with 3 when it does not go on without you, such as after a check failed there. All of these
  say who merges it: GitHub, somebody, or a person because of a file it changes that the project keeps for one. For such a
  file `wait` goes on while the checks there run, and ends with 3 once only that person's merge is missing.
  Where the work could not be sent, because your own push check on this computer stopped it for example, `show` and
  `wait` print what that check and git said below the reason (`finish_line.printed` with `--json`), until you finish it
  again or write to its agent. It can hold the very name the check found.
- **`finish` on a task whose pull request does not go on without you** does what that needs, or refuses and names it;
  `--anyway` changes nothing there. Where GitHub does not merge it by itself any more, it has GitHub merge it again: it
  first says so and ends with 3, and the command it prints does it. While the project is paused, GitHub is told only once
  you resume it. A title or a text given for a pull request that is open already is not used: `finish` says so
  (`"words_unused": true` with `--json`), sends nothing and prints the command without them.
  One that was closed, or merged into another branch, is finished as any other. After a failed check, a clash, newer
  work or something added there, run `update` first. Where changes were asked for, write to its agent; where a person has
  to merge it, they do that online. `show` and `wait` print the way on after `Take it on:`.
- **To edit the drafted words**, `finish TASK --head COMMIT --save-draft FILE` writes the text to a new file, sends
  nothing and ends with 3. Change the file, and run the command it prints: that has the title, to change there, and the
  file. A file that is there already is left as it is, and it ends with 1; so it does where no pull request would be opened.
- **`finish` and `update` may wait** until the machine has room to run the project's command that writes files again
  ([agents.md](agents.md#heavy-commands-wait-for-each-other)). They say so on standard error, and go on by themselves.
  With `--json` they say nothing meanwhile; `command_waits` of the task's status does.
- **A key in the text** of `start`, `send`, `choose`, `move`, `answer` or `hand-over` stops it: nothing is sent, and it ends with 1 and says
  so. Take the key out, or add `--anyway` to send it as it is ([agents.md](agents.md#a-key-in-a-message)).
- **`done` refuses** a task that changed a file, one that still works or asks something, one that a message from
  another agent waits for, and one with a file in its folder that is not committed.
- **`finish` on a task that changed no file** closes it at once, as `done` does: it takes no place in the line, and
  nothing in the line waits for it. Its `standing` is then `done`, and `merge_commit` is `null`.
- **How to read `times`:** every moment is in exactly one line, so the lines add up to the whole. What ran at the same
  time is named in the line ("at the same time"), and that time counts once: as the agent's where a turn ran beside a
  check. The sums say both: how long checks ran while no agent worked, which is part of "In all", and how long beside a
  turn, which is in the agents' time already. A check has its number in every line; a line of a turn or a check that has
  another one later says "which goes on below". A check that "was ended" or "came to no
  end of its own" says by what where that is kept, cut short where it is long (`--json` has all of it).
  A turn's tokens are told by their kind: read new, read again from the cache, written; a kind that is not known is left
  out, and "Used in all" says how many turns it has nothing of. A wait whose reason the record does not say reads "not
  known", as does a cost no program reported. A turn that the task's workflow was to start while a restart of Workroom
  was waited for is held back: from then until Workroom has restarted, or the restart is called off, the task waits for
  the restart. A task of which no such turn was held back does not: its wait keeps its own reason, or "not known". The
  same holds where something else was to start the turn, such as a message: the record does not say that it was held back.
  A wait that only a restart interrupted is one line with its own reason, or "not known", and counts the time Workroom
  was off, however long that was. "A restart of Workroom" is the reason only where a turn was held back for it, or a turn
  or a check of the task was cut by it, or something else of the task's ended the wait before Workroom was back. An end
  of Workroom that nobody asked for does not cut a wait.
  A task that its workflow, or a person, moved to a step of the kind `done` "waited for its Finish" until a Finish, a
  message, a turn or another move; a check in between has its own line and does not end the wait. Where GitHub stops
  merging its pull request by itself, such a task waits for its Finish again, and once it is sent there again, for its
  pull request. The record does not say when a task without a workflow of its own was ready to finish, so that wait
  reads "not known". After a Finish that left the line because it was refused, the task "waited for someone to take it
  up after its Finish did not go in", until the same things end that, or a step waits for a person's choice. Where its
  agent has it already, or waits for its turn to mend it, it does not wait for someone.
- **On the page,** a task's Details show the same sums of time at their end, under "Where its time went", and what took
  longest: three lines at most, none of them a wait whose reason is not known.
- **What a turn's time went to** is said under its line, indented. It is part of that line's time, not more of it:

  ```text
  2026-12-28 09:12 UTC       36 min 5 s  turn 812 by Ada in the step build, done, cost $4.10, 342 thousand tokens new, 8.1 million from the cache, 23 thousand written
                                           used 41 tools and waited 27 min 3 s for tools; no tool ran for 9 min 2 s; the longest took 17 min 5 s: wait_for, cargo test --locked --workspace
  ```

  Of these 36 minutes, the agent waited 27 for the tools it used: the commands it ran, the files it read, the pages it
  looked up. The rest, 9 minutes in which no tool ran, is mostly the agent itself reading and writing. The two add up
  to the line's time. Each use of a tool counts as one, those of helper agents too, and tools that ran side by side
  count their time once. `wait_for` is the tool in which an agent waits for a check it asked Workroom for
  (`run_check`), a few minutes at a time: all its waits for one check are one here, told by that check's command, or
  as "its own run" and its number where the agent asked for it in another turn. A tool that "did not come back", as
  the turn was stopped or cut, counts until the turn's end; one that "still runs", until now. A turn that "goes on
  below" says in each line what is of that part; a tool at work in two parts has time in both, and is counted only
  where it began. So a part can wait for a tool that the part above counts. The wait for a person's answer has a line
  of its own and is no tool's; but a tool that waits for another agent counts also while that agent waits for a
  person. A turn that ran beside another has nothing said of its tools for that time. Of a turn of which the
  conversation keeps nothing, nothing is said; "Agents worked" says how many such turns there are, where it knows the
  tools of others. Of an attempt whose agent is hidden, neither the tool nor what it was asked is told.
- **The port** is the one of the settings; `--port N` names another.
- **Your name** is `--as NAME`, or `WORKROOM_DRIVER` once for all your commands (below).

## Whose move it is

A task a script starts is the script's to look at when its turn ends, not the person's. So the page and `list` do not
count it as waiting for the person. They show it apart, as "waiting for NAME", with since when it waits and when NAME
was last heard of. The same holds for a task that a project's coordinator or another task made, while that one still has it to look at.

- **Say who you are.** `--as nightly-build`, or `export WORKROOM_DRIVER=nightly-build` in the script. Any
  `workroom task` command under that name, about any task, shows that you are still there.
- **Without a name,** a command at a terminal is the person's, and any other is "a script".
- **Whoever wrote last has the next move.** `start` and `send` make the task yours to look at; a message from the page
  makes it the person's. So does finishing it, when it then waits in the line of finished work: a task that is sent back
  is for whoever finished it.
- **What stops the work is always the person's:** a permission request, a question, a workflow that asks them, a line
  of finished work that stands still for something in their folder.
- **Quiet for too long** (4 hours; `tasks.maker_quiet_hours`, 0 for never): the task is the person's, and says that
  NAME has not looked since then. Your next command makes it yours again.
- **`hand-over`** gives a task to the person at once.
- **Put aside until later** ([notices.md](notices.md#put-aside-until-later)): a task the person has put aside waits for
  nobody meanwhile. `list` has it among those, with "put aside until" and the time; `standing` stays what it was.

A name is one line of up to 60 characters. It cannot be one of Workroom's own words for who has the move (you, person,
script, coordinator, workroom, "a script", "the project's coordinator"), nor hold a character that cannot be seen. Neither
a name nor the reason given with `--why` can hold a character that changes how a line reads. A name is not a sign-in:
any program that runs as you can give any name.

## How a command ends

| Exit code | Meaning |
|---|---|
| 0 | It was done. For `wait`: the work is there (ready to finish, an answer to read, finished, or closed with nothing to bring in) |
| 1 | It could not be done. For `wait`: the task went wrong (a failed or stopped turn with no choice between two versions waiting, a failed check, a quick check that found something, a failed command after Finish, discarded) |
| 2 | The command was called wrongly |
| 3 | `wait` only: the task needs an answer or a decision, such as which version of a file to keep, or was never started |
| 4 | `wait` only: the time is up, and the task still works or could not be read during an update |

A command that changes something reads the task once more after it, to print how it stands. When that fails, such as
because Workroom restarts just then, the thing is done all the same: the command says what was done, that the task could
not be read afterwards and why, and ends with 0. Do not run it again: `workroom task show TASK` looks again. A `start`
that got no more answer once the task was made says that it does not know whether the agent started. Only where Workroom
refuses to start the agent of the task it made does `start` end with 1. It names that task: do not make a second one.

A wait does not end between a turn and what follows it: the check, the workflow's next step, a message in the line, or
a rest until a usage limit resets. It also goes on when Workroom starts again, if it is back within a minute, and while
a turn or a message waits for that restart. It ends with 3 when "Before you start" must be accepted first.
While Workroom says that it is being brought up to date, the wait goes on for as long as that takes; when `--timeout` runs
out meanwhile, it ends with 4 and says on standard error why it could not read the task.

## For a program: `--json`

Every command takes `--json`. It then prints one JSON value on standard output. A refusal is `{"error": WORDS}` on
standard error, with the same exit codes. `list` prints an array of tasks, `ideas` one of ideas, `times` its `lines` and
`sums` (times in seconds since 1970, a wait's reason in `for`; `new_tokens`, `cached_tokens` and `written_tokens` beside
`tokens`, which is all of them; `checks_beside_seconds`; `turns_without_tokens`; what ended a check in `ended_by`; in
the line of a turn `tools_seconds`, `without_tools_seconds`, `tools_used`, `longest_tool` (`seconds`, `tool`, `asked`; `null` where none
took a second) and, in its last line, `tools_not_back`, all `null` where the conversation keeps nothing of the turn; in the
sums `tools_seconds` and `turns_tools_not_known`); every other command prints one task as it stands after
the command.

In both:

| Field | What it holds |
|---|---|
| `id`, `title`, `project`, `project_id`, `created_ts` | The task |
| `standing` | Where it stands, in one word (below) |
| `choice_waits` | `true` while an update of it waits for a choice between two versions of a file that can be made now. `standing` stays what it was, such as `ready` or `failed`: look at this first. `wait` ends with 3 then, whatever `standing` says |
| `needs_you` | `true` when the next move is the person's, also to finish it or to read its answer |
| `move` | Whose move it is: `who` (`you`, `maker`, or empty for nobody), `why`, `maker` (`kind`, `id`, `name`), `since` (when it began to wait for the maker), `seen` (when the maker was last heard of), `quiet` (too long ago), `words`, and, only while `choice_waits`, `choice`: that and the files, in words |
| `runs_as`, `runs_as_name` | The agent program or account that runs it: `claude`, `Claude Code` |
| `agent`, `model` | The named agent and the model, empty when none was chosen |
| `waits` | Why its next turn has not started, when it starts by itself: `for` (`limit`, `consent`, `restart`, `refused`), `words` (the reason, in short), `why` in whole sentences, and `at`, when it starts, if that is known. `null` otherwise |
| `line` | The same for a task in line: `for`, `ahead` (how many are before it), `words` (its place, in short), `why`, and `since`, when it joined. One that starts once other tasks are finished is told the same way, with `for` of `after`. `null` otherwise |
| `state` | The state Workroom stores. Use `standing`: `idle` alone does not say whether the work is done |

For one task also:

| Field | What it holds |
|---|---|
| `waiting` | What waits for an answer. Each has a `kind`: `permission`, `plan` or `question` (with the number `request`), `folder` or `workflow` |
| `workflow` | With `show`, `wait`, `answer`, `choose` and `move`: its `step`, the outcomes that step offers (`offered`: `word`, `to`), and all `steps`. `null` on the built-in workflow |
| `versions` | With `show` and `wait`, only while `choice_waits`: the files that wait (`versions`: `file`, `says`, `theirs` and `ours` with `who` and `removed`, `second`, `went`, `came`), and whether its agent can combine them or bring the change over (`agent`) |
| `kept` | After `keep`: what Workroom said of it, line by line: `text`, and `file` where the line is about one |
| `moved` | After `choose` and `move`: the `step` it was put into, and `agent_started`: `false` when its step ended and started none, `null` while the step still runs and none has started yet |
| `stopped` | After `stop`: a list of what was stopped: `turn`, `turn_keeps_nothing` (its agent only reads or tries things), `starting`, `command`, `command_wait` (it waited for its place), `made_files`, `turn_line`, `check_wait`, `quick_check_wait`, `cut_turn` (cut when Workroom stopped), `finish_line`, `finish_unread` (work being combined with newer work left the line), `finish_not_known` (finished work left the line, and may be in the project already). `null` from an older Workroom |
| `not_read` | Only after a command that did what it was asked and could not read the task afterwards, or a `start` that got no more answer once the task was made: why, in words. Of the other keys there are then only `id` and what the action itself answered (`moved`, `kept`, `stopped`, `merge_commit`, `agent_started`) |
| `agent_started` | Only after a `start` that got no more answer once the task was made: `null`, as whether its agent started is not known |
| `last_reply` | The agent's last words: `ts`, `text`. `null` before it said any |
| `last_turn` | Its last turn that ended: `state`, `outcome` (of one that Workroom's end cut: how often, and whether it goes on by itself), `ended_ts` |
| `clashes` | With `show` only: whether the project has anything the task does not have yet (`newer`), how many of the task's files clash with it (`count`), the first of them (`files`), and whether there were too many to look at them all (`more`) |
| `restart` | With `show` only, while a restart of Workroom waits and would cut something of this task: `until` when at the latest (and `usual`, the time that was set, which is sooner where the restart waits longer for a command like one an earlier restart cut; `cut_before`: it is this task's), whether the restart waits for this task (`waited`: it does for a check or long command that runs, not for a turn), that command in words once it runs (`runs`), whether what is cut begins again by itself (`again`: false for a workflow's command whose step does not let it run again), and how often its turn was cut before (`cuts`). `null` otherwise |
| `check` | `state`, `current` (whether it is about the work as it is now), `command`, `exit_code`, `why`, and the end of the `output` of one that failed, could not run or is not known to have passed. `null` when none ran |
| `quick_check` | Only where the project's check runs at Finish and has not run on the work as it is now: what the quick check after a turn said. `state` (`running`, `waiting`, `nothing`, `found`, `unsure`, `error`), `current`, `command`, `exit_code`, `why`, `output`, and `words`, which also say what one that is `waiting` waits for, and when the full check comes. It is never a check that passed. `null` otherwise. `list` has `state`, `current` and `words` |
| `command_waits` | The command of the task that waits for room on the machine: `words`, `why`. `null` when none does |
| `errors` | What went wrong since the last message: `ts`, `text` |
| `note`, `queued`, `proposals` | The task's note, how many messages wait, the tasks its agent proposes |
| `crossings` | The messages to another project its agent asks to send, each with its whole text, that wait for your yes on the page |
| `branch`, `head`, `page` | Its branch, the branch's last commit, its address on the page |
| `person_merges` | Of a task that rests with Finish on offer, whatever its `standing` says of it (also after a check that failed), in a project where GitHub merges finished work by itself: the file it changes that a person merges all the same, as `prices.csv and 2 more`. `null` otherwise |
| `after_finish` | How the project's command after Finish went: `state`, `text`. `null` when there is none |
| `finish_line` | Its place in the line of finished work: `state` (`waits`, `going`, `combines`: its agent puts it together with newer work, `left`, `online`: in a pull request, whose `url` and `number` it then has, and `newer` where the task has work that is not in it yet), `ahead`, `order` (the lower goes in first), `words`, `why`, `still`, `waits_for` (a command after Finish that the line waits for: `runs`, or `ended` and not well), `kind` (why it left; `combined`: it is combined and waits for you to look at it). `null` when it is not in it |
| `kept_out` | Of a task that is `sent_back` after a check that failed at Finish or on its pull request, after its work was combined for its workflow's reader, or after it was merged online without all of it: `why` its Finish did not go in, and `mended`, whether it has newer work since. `null` otherwise |
| `merge_commit` | After `finish` only: the commit it made, `null` when it waits in line |

The words of `standing`:

| `wait` | Words |
|---|---|
| goes on | `working`, `resting` (a usage limit), `restarting` (Workroom is restarting or was restarted, and the task goes on by itself), `starts_later` (a start was refused, and is tried again), `in_line` (it waits for room to start, or for what `line` says), `waits_for_tasks` (it starts once other tasks are finished), `waits_for_items` (tasks it made), `line_to_finish` (finished, and it goes into the project when its turn comes), `finishing` (the command after Finish runs), `online` (its work is in a pull request that somebody or GitHub merges, or whose checks run: `finish_line.why` says who merges it) |
| ends with 0 | `ready`, `answer` (it changed no file: read `last_reply`), `ended` (its workflow is done, with nothing to merge), `answered` (a quick chat), `finished`, `done` (closed, with nothing to bring in) |
| ends with 3 | `asks`, `before_you_start` ("Before you start" waits to be accepted on the page), `decide` (its workflow waits for you), `held` (work from outside, not let in yet), `not_started`, `sent_back` (finished, but it did not go in, also once its agent has mended it, or its agent combined it with newer work and you have not seen that yet), `online_back` (its pull request does not go on without you: something is in its way, only a person's merge is missing for a file that the project keeps for one, it was closed, or it was merged into another branch), `check_unsure` (its check ended without an error and is not known to have passed: look at it), `agent_paused` (you [paused its agent](agents.md#pause-an-agent), and it goes on once you start that agent again), and `finished` when that is so of the command after Finish |
| ends with 1 | `failed`, `stopped`, `interrupted`, `check_failed`, `quick_check_found` (the quick check after its last turn found something, and the agent is sent it no more), `discarded` |

## Who may use it

Any program that runs as you on this machine, as with the page itself
([architecture.md](architecture.md#the-http-apis-answers)); there is no key. An agent in Workroom's sandbox cannot
reach it. The record names what the command does as done by `person`, as it does for the page: it does not tell the two
apart, except that `done` and `hand-over` also say the driver's name. So an outside agent that you let run `workroom task answer --allow` answers in your place.

What an agent wrote is printed without the characters that move a terminal's cursor or hide words, so a request to
run a command reads as what it is.

## The requests behind it

The command adds no rule of its own. A program can use the API itself:

- `GET /api/tasks?project=N&all=1`: `{"tasks": [...]}`, both parameters optional
- `GET /api/tasks/N/status?wait=SECONDS`: one task. With `wait` (at most 50), the answer comes when the task no longer
  goes on by itself, or when the time is up
- `GET /api/tasks/N/times`: what `times --json` prints
- `POST /api/tasks/N/done` closes a task that changed nothing, `POST /api/tasks/N/hand-over` with `{"why": TEXT}` gives
  it to the person
- The header `Workroom-Driver: name:NAME` on any request says who calls (`script` for one with no name). Without it, it
  is the person

Every change is sent as JSON, also one with no body:

```sh
curl http://127.0.0.1:7480/api/tasks/12/start -H 'content-type: application/json' -d '{}'
```

## What doesn't show

Characters that nobody sees, or that change the order in which others are read, are written out by name (`<U+202E>`) in
what an agent or a person wrote, as on the page. In what an agent asks to do, `show` also says that it did. What a
program printed comes without them.

## What it does not do

- **Discard, archive:** on the page.
- **Let in work from outside, pick a folder an agent asks for, dismiss an idea:** `show`
  says that it waits, and the page answers it. "Always allow" is on the page too.
- **Show the diff:** `git diff` with the task's `branch`, or the page. For a plain folder, `finish` takes every
  changed file; choosing among them is on the page.
- **Show or fetch a version of a file that waits for a choice,** or have the agent look where the change to a removed file
  belongs: on the page. So is the choice that a Finish into a plain folder asks for.
- **Attach files or set a goal at the start:** on the page.
- **Quick chats** are not in the list.
- **Wait for several tasks at once:** run one `wait` for each.
- **Another machine's Workroom:** that needs the page password, which the command does not take.

## How it compares

It follows what similar tools do from the command line, read in their documentation in December 2026: a noun and a
verb (`gh agent-task create`, `paperclipai issue create`, `jules remote new`, `codex cloud exec`), the text as an
argument, from standard input or from a file, words by default and `--json` for programs, and errors as JSON on
standard error.

Two things differ. Most say `create` and `get`; this says `start` and `show`, because the page says Start and the
command also starts the agent. Few have a command that waits, and those tell little by their exit code; here 3 and 4
tell "it needs you" and "the time is up" from "it went wrong".
