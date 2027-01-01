# The record's actions

The record (`HOME/record/ledger.ndjson`) holds one entry per step: who acted (`actor`), what happened (`action`), what
it is about (`subject`) and the step's own facts (`detail`). How the record is kept and checked is in
[architecture.md](architecture.md); this page lists every `action` it can hold.

## Which person

A step that a person took has the actor `person` and their id in the detail:

```json
"person_id": "01a2a1f4-ae5c-72f2-a6ba-e0a35bf11ee4"
```

It is the id of a row of the table `people`, a UUID of version 7 that no other Workroom ever gives. The entry has the id and
never the name: a name changes, the record cannot. A person who is removed keeps their row, so an old step still says who.

A step that no person took (`workroom`, an agent, a schedule, a webhook) has the id of the person whose task it is about.
One that a workflow took because a person set it off (`principal` is `person`) has that person's. An entry without the
field is from before Workroom kept this, or about nobody's work, such as a start of Workroom: nothing is filled in afterwards.
An approval of an agent's note that a stop cut, and the next start finishes or gives up, has the person who had approved it.

There is one person so far, the one who runs this computer, and the page's password is theirs. A step taken with a sign-in has
the id of the person whose sign-in it is, and so has the sign-in itself (`page.sign_in`) and choosing the password
(`page.password_chosen`) or changing it with the backup code (`page.password_by_code`, with the kind of device), once it
succeeded: before that a request is nobody's. Wrong passwords and codes are not in the record, and neither is a right one. A
sign-in that the person ends (`page.sign_in_ended`) is named by the kind of device it was made on alone, `device`. Nobody
can say who a person is in a request or in an agent's tool call: a `person_id` there is refused.

## Which task or project

`subject` names a task or a project by its number (`task/12`), which every Workroom counts from 1. Beside it the detail has
the id that this task or project has everywhere, so that an entry read on another computer still means the same thing:

```json
"uid": "01a2a1f4-b0c3-7d11-9a40-5c1e7b0f2d86"
```

It is the row's `uid` ([architecture.md](architecture.md)). An entry about the Workroom itself (`workroom`), such as its
start, has the Workroom's own. An agent that reads a conversation's record is shown neither. Entries from before Workroom kept these ids have none.

## A step written down later

When the record cannot be written for a while (the disk stalls or is full, another program holds the database), Workroom
does one of two things. What a person asks for and what Workroom is about to do is refused: it did not happen, and
nothing says that it did. A step that has happened already, such as a turn's end or a task finished, is kept beside the
record in `HOME/record/waiting.ndjson` (readable by its owner only), and goes into the record, in order, as soon as that
can be written: within seconds, or when Workroom starts again. Such an entry says so in its `detail`:

```json
"late": {"happened": 1798000000000, "id": "0d9f…"}
```

`happened` is when the step happened, in milliseconds as `ts` is; the entry's own `ts` is when it was written down. `id` is what keeps a step from
being written twice after a stop halfway. The page shows the first, with "written down later". While steps wait,
`workroom record verify`, `GET /api/record/verify` (`waiting`) and the page say how many; the file is there only that
long. A line in it that cannot be read is never guessed at: the file is kept as `waiting.damaged-TIME` and the record
says so (`record.waiting_damaged`). A version of Workroom from before this ignores the file; the next one that knows it
writes the steps down.

## A request too long to show

`permission.ask` holds one line of what was asked, in `what`, at most 300 bytes. The person is shown up to 6,000 bytes of
each text of a request, and 60,000 of a plan. Of one that is longer, and so not shown whole, the entry also holds
`bytes` and `sha256`, the length and the checksum of the whole command, or of the whole request where it is no command.

## The actions

The list is one table in the program, `crates/workroom/src/record_actions.rs`. The page reads it from
`GET /api/record/actions` (`{"actions": [{"name", "words", "fields", "writer"}]}`) and says each entry as a sentence
after who did it: "You", "Workroom", or the agent. `{field}` in the words stands for that field of the entry's detail.
For some actions the page says more than these words (whether a check passed, how a request was answered); every
other action is said with the words here, so no entry is shown as its bare name.

`cargo test` holds the table to the program: every action the program writes is in it, every action in it is written
(by Workroom, or by the record itself), unless it is kept to read the entries of earlier versions, and this page
prints it as it is. Another document that names an action names one of these.

<!-- actions: start -->
| Action | In words | Written by |
| --- | --- | --- |
| `workroom.start` | Workroom started | Workroom |
| `workroom.restart_asked` | asked for a restart of Workroom | Workroom |
| `workroom.restart_off` | called off the restart of Workroom | Workroom |
| `workroom.restart` | restarted Workroom | Workroom |
| `workroom.recover` | picked up after a restart | Workroom |
| `workroom.backup` | made the backup {name} | Workroom |
| `database.change` | changed its database for this version, after a copy of it: {copy} | Workroom |
| `database.put_back` | put a copy of the database back: {copy} | Workroom |
| `workroom.tidy` | tidied up after finished tasks | Workroom |
| `workroom.clear_repeats` | cleared {lines} stored lines that agents had sent again ({megabytes} MB) | Workroom |
| `workroom.give_space_back` | gave {megabytes} MB of the database's free space back to the disk | Workroom |
| `record.repair` | finished the record's last entry after a stop cut it short | the record |
| `record.waiting_damaged` | found {lines} damaged lines among the steps that waited to be written down; the file is kept as {kept_in} | Workroom |
| `page.password_chosen` | chose the page password | Workroom |
| `page.sign_in` | signed in to the page | Workroom |
| `page.sign_out` | signed out of the page | Workroom |
| `page.password_changed` | changed the page password | Workroom |
| `page.password_not_saved` | could not save the new page password, so the old one stays | Workroom |
| `page.password_by_code` | changed the page password with the backup code, on {device} | Workroom |
| `page.backup_code_made` | made a backup code for the page password | Workroom |
| `page.backup_code_deleted` | deleted the backup code for the page password | Workroom |
| `page.backup_code_not_saved` | could not save that change of the backup code, so it is as it was | Workroom |
| `page.sign_in_ended` | ended a sign-in to the page: {device} | Workroom |
| `page.other_sign_ins_ended` | ended all other sign-ins to the page: {count} | Workroom |
| `person.name` | changed what Workroom calls them | Workroom |
| `consent.accept` | accepted Before you start | Workroom |
| `consent.withdraw` | took back Before you start | Workroom |
| `project.add` | added a project {name} | Workroom |
| `project.clone` | cloned {url} | Workroom |
| `project.new_folder` | made a new folder {path} | Workroom |
| `project.keep` | began keeping a plain folder's history, in Workroom's own data folder: {path} | Workroom |
| `project.track` | started tracking a folder with git | Workroom |
| `folder.save` | saved the person's own changes to {path} before {before} | Workroom |
| `folder.put` | put {count} files from {from} into {path} | Workroom |
| `folder.take_out` | took files that came from a chat out of {path} again | Workroom |
| `project.base_update` | moved the project's {base} forward to {upstream} ({commits} commits) | Workroom |
| `project.base_merge` | merged {upstream} into the project's {base} ({commits} commits in, {own} of its own kept) | Workroom |
| `project.base_replace` | moved the project's {base} to {upstream} ({commits} commits in); its {own} own are kept as {kept} | Workroom |
| `project.check_command` | set the check command to {command} | Workroom |
| `project.after_finish` | set the command for after Finish to {command} | Workroom |
| `project.after_group` | set the command for all that was finished together to {command} | Workroom |
| `project.after_group_start` | started the command for all that was finished together: {command} | Workroom |
| `project.after_group_end` | the command for all that was finished together ended: {result} | Workroom |
| `project.task_setup` | set the setup run before an agent starts to {command} | Workroom |
| `project.made_files` | set the files a command writes to {files}, and the command to {command} | Workroom |
| `project.same_files` | turned {on} the word that two tasks changed the same file | Workroom |
| `project.clash_quiet` | asked not to be told again that finished tasks clash in {file} | Workroom |
| `project.packages` | downloaded the project's Python packages ({count} files) | Workroom |
| `project.check_prepare` | set the check's prepare step to {prepare} | Workroom |
| `project.check_carry` | set what the check carries in to {carry} | Workroom |
| `project.check_when` | set when the check runs to {when} | Workroom |
| `project.check_fix` | set how many times in a row a failed check goes back to the agent to {rounds} | Workroom |
| `project.check_needs` | let the check use {needs} | Workroom |
| `project.check_ci` | set where the check runs to {where} | Workroom |
| `check.tried` | ran {command} in the check's sandbox, on its work copy | Workroom |
| `project.quick_check` | set the quick check to {command} | Workroom |
| `project.own_words` | asked for a quick check made from {count} sentences of their own | Workroom |
| `check.described` | looked at the project's files for the agent that makes the quick check | Workroom |
| `check.shown` | tried the quick check made from the person's sentences, before they were asked: {state} | Workroom |
| `project.own_words_yes` | said yes to the quick check made from their sentences | Workroom |
| `project.ready_build` | set the build made ready for new tasks to {command} | Workroom |
| `project.ready_made` | built the project ahead of its tasks with {command}: {state} | Workroom |
| `check.quick` | ran the project's quick check {command} on what the task changed: {state} | Workroom |
| `project.rule_removed` | took back an "always allow" of {tool} in a project | Workroom |
| `task.rule_removed` | took back an "always allow" of {tool} in a task | Workroom |
| `project.rule_lapsed` | an "always allow" of {tool} in a project lapsed after {days} days | Workroom |
| `project.org` | put a project in the organization {org} | Workroom |
| `project.workspace` | set the workspace a project is in to {workspace} | Workroom |
| `project.left_behind` | took back {grants_dropped} "always allow" answers and the shared folders of a project that is now in the organization {org} | Workroom |
| `project.together` | chose which other projects a project's tasks may change too ({count}) | Workroom |
| `project.workflow` | set the workflow of a project's new tasks to {workflow} | Workroom |
| `project.intake` | set the intake word a project carries to {intake} | Workroom |
| `chats.make` | made the project of quick chats | Workroom |
| `chat.carry` | carried the chat into task {task} | Workroom |
| `settings.set` | set {key} to {value} | Workroom |
| `settings.unset` | set {key} back to the default | Workroom |
| `settings.project.set` | set {key} to {value} in a project | Workroom |
| `settings.project.unset` | set {key} in a project back to every project's | Workroom |
| `settings.account.add` | added the account {id} | Workroom |
| `settings.account.change` | changed the account {id} | Workroom |
| `settings.account.remove` | removed the account {id} | Workroom |
| `settings.budget.add` | added the budget {id} | Workroom |
| `settings.budget.change` | changed the budget {id} | Workroom |
| `settings.budget.remove` | removed the budget {id} | Workroom |
| `settings.mcp.add` | added the tool {id} | Workroom |
| `settings.mcp.change` | changed the tool {id} | Workroom |
| `settings.mcp.users` | gave the tool {id} to every agent, or took it back (every agent: {every}) | Workroom |
| `settings.mcp.remove` | removed the tool {id} | Workroom |
| `settings.mcp.grants_dropped` | took out the "always allow" answers of the tool {id}, changed in the settings file | Workroom |
| `service.tool_changed` | found that the service {id} says something else of its tool {tool} | Workroom |
| `service.tool_choice` | chose {choice} for the tool {tool} of the service {id} | Workroom |
| `service.called` | called the tool {tool} of the service {service} at {place} | Workroom |
| `account.key.set` | kept a key for the account {account} | Workroom |
| `account.program_run` | ran {command} for the account {account} from the page | Workroom |
| `account.program_run_end` | the {what} run of the account {account} ended (exit code {exit_code}) | Workroom |
| `account.key.remove` | removed the key of the account {account} | Workroom |
| `tool.key.set` | kept a key for the tool {tool} | Workroom |
| `tool.key.remove` | removed the key of the tool {tool} | Workroom |
| `tool.sign_in.set` | signed in to the service of the tool {tool}, at {at} | Workroom |
| `tool.sign_in.remove` | signed out of the service of the tool {tool} | Workroom |
| `account.rest` | the account {account} reached its usage limit and rests | Workroom |
| `named_agent.add` | added the agent {name} | Workroom |
| `named_agent.change` | changed the agent {name} | Workroom |
| `named_agent.remove` | removed the agent {id} | Workroom |
| `agent.pause` | paused the agent {name} | Workroom |
| `agent.resume` | started the agent {name} again | Workroom |
| `agent_note.add` | added the note {note} for the agent {agent} | Workroom |
| `agent_note.change` | changed the note {note} of the agent {agent} | Workroom |
| `agent_note.remove` | removed the note {note} of the agent {agent} | Workroom |
| `agent_note.undo` | undid a change of the note {note} of the agent {agent} | Workroom |
| `agent_note.not_done` | did not make a change of the note {note} of the agent {agent} after all ({change}) | Workroom |
| `agent_skill.add` | added the skill {note} for the agent {agent} | Workroom |
| `agent_skill.change` | changed the skill {note} of the agent {agent} | Workroom |
| `agent_skill.remove` | removed the skill {note} of the agent {agent} | Workroom |
| `agent_skill.undo` | undid a change of the skill {note} of the agent {agent} | Workroom |
| `agent_skill.not_done` | did not make a change of the skill {note} of the agent {agent} after all ({change}) | Workroom |
| `suggestion.make` | suggested something for the agent {agent} ({action}) | Workroom |
| `suggestion.approve` | approved suggestion #{suggestion} for the agent {agent} ({action} {note}) | Workroom |
| `suggestion.try` | started a trial of suggestion #{suggestion} for the agent {agent} on task {task} | Workroom |
| `suggestion.try_end` | the trial of suggestion #{suggestion} for the agent {agent} on task {task} is over | Workroom |
| `suggestion.done` | marked suggestion #{suggestion} for the agent {agent} as done | Workroom |
| `suggestion.dismiss` | dismissed suggestion #{suggestion} for the agent {agent} ({action}) | Workroom |
| `goal.add` | added the goal {name} | Workroom |
| `goal.change` | changed the goal {name} | Workroom |
| `goal.remove` | removed the goal {id} | Workroom |
| `task.create` | new task: {title} | Workroom |
| `task.goal` | put the task in the goal {goal} | Workroom |
| `task.account_moved` | runs as {to} now: the account {from} it ran as was removed | Workroom |
| `link.add` | linked task {from} to task {to} ({kind}) | Workroom |
| `request.make` | asked the goal {name}: {title} | Workroom |
| `request.answer` | the request {request} was answered ({outcome}) | Workroom |
| `link.remove` | took away the link of task {from} to task {to} ({kind}) | Workroom |
| `task.start` | started | Workroom |
| `task.start_failed` | the start failed: {why} | Workroom |
| `task.after_gone` | it does not start by itself any more: {why} | Workroom |
| `task.merge` | finished into {into} | Workroom |
| `finish.line` | finished it, and it waits in line to go in, {ahead} ahead of it | Workroom |
| `finish.line.combines` | had its agent combine the finished work with newer work: {why} | Workroom |
| `finish.line.combined` | found the finished work combined with newer work | Workroom |
| `project.after_combine` | set whether combined work goes in without being shown first to {goes_in} | Workroom |
| `project.finish_by` | set that finished work goes in {how} | Workroom |
| `task.pull_request` | sent the finished work online as pull request #{number} of {repo}, into {into} | Workroom |
| `task.pull_request_rules` | told GitHub to merge pull request #{number} of {repo} by itself once its rules are met | Workroom |
| `task.pull_request_held` | GitHub does not merge pull request #{number} of {repo} by itself any more | Workroom |
| `task.pull_request_again` | let GitHub merge pull request #{number} of {repo} by itself again | Workroom |
| `task.pull_request_added` | brought what others added to pull request #{number} into the task | Workroom |
| `task.pull_request_back` | took pull request #{number} back | Workroom |
| `task.pull_request_ended` | pull request #{number} was {how} online, as GitHub says | Workroom |
| `finish.line.first` | let the finished work go in first | Workroom |
| `finish.line.out` | its finished work left the line: {why} | Workroom |
| `finish.line.left` | sent the finished work back out of the line: {why} | Workroom |
| `finish.line.go_on` | let the line of finished work go on without waiting for the command after Finish | Workroom |
| `finish.line.still` | the line of finished work stands still: {why} | Workroom |
| `finish.line.take_back` | had what a cut finish left in the project taken back | Workroom |
| `task.unkeep` | took the task's kept work back out of {path} | Workroom |
| `task.after_finish_start` | started the command for after Finish: {command} | Workroom |
| `task.after_finish` | the command for after Finish ended: {result} | Workroom |
| `task.setup` | ran the project's setup before the agent started: {command} | Workroom |
| `task.made_files` | ran the command that writes {files} again: {command} | Workroom |
| `task.push` | pushed {branch} to {remote} | Workroom |
| `task.draft_pr` | opened a draft pull request of {branch} into {into} | Workroom |
| `task.done` | ended it: nothing had changed, so there was nothing to bring in | Workroom |
| `task.hand_over` | gave the next move to the person: {why} | Workroom |
| `task.discard` | discarded | Workroom |
| `side.ask` | asked on the side: {text} | Workroom |
| `side.discard` | discarded a side question | Workroom |
| `try.make` | gave one task to {count} agents | Workroom |
| `try.keep` | kept task {kept}, one of {count} attempts at the same work | Workroom |
| `try.none` | kept none of {count} attempts at the same work | Workroom |
| `try.show` | had it shown who did what, before choosing between attempts | Workroom |
| `task.archive` | archived (it left the sidebar's list) | Workroom |
| `task.unarchive` | brought back from the archive | Workroom |
| `task.later` | put aside until later | Workroom |
| `task.later_over` | took up again what was put aside | Workroom |
| `task.update` | updated from the base | Workroom |
| `task.version` | settled two versions of {file}, and kept {kept} | Workroom |
| `task.update_waits` | asked for an update from the base when the turn ends | Workroom |
| `task.base_behind` | saw the project's {base} behind {upstream} (commits behind: {behind}) | Workroom |
| `task.base_fetch_failed` | could not fetch {upstream} to compare the project's {base} with it: {why} | Workroom |
| `task.reopen` | reopened | Workroom |
| `task.release` | let the held task go | Workroom |
| `task.move` | moved the task from step {from} to {to} | Workroom |
| `task.comment` | wrote to the task: {text} | Workroom |
| `task.config` | changed how the task runs | Workroom |
| `task.referred` | handed on the summary of task {from_task} | Workroom |
| `task.agent` | put the agent {name} on the task | Workroom |
| `task.account_fallback` | moved the task to the account {to} while {from} rests | Workroom |
| `task.runs_as` | moved the task from {from} to {to} | Workroom |
| `prompt.send` | prompt: {text} | Workroom |
| `prompt.steer` | sent while it worked: {text} | Workroom |
| `prompt.queue` | queued a message: {text} | Workroom |
| `prompt.queue.edit` | changed a queued message: {text} | Workroom |
| `prompt.queue.move` | moved a queued message | Workroom |
| `prompt.unqueue` | took back a queued message | Workroom |
| `prompt.key_anyway` | chose to send {what} that looks like it holds a key ({begins}) | Workroom |
| `turn.line` | waits in line for room, {ahead} ahead of it | Workroom |
| `turn.line.first` | let the waiting task go first | Workroom |
| `turn.line.now` | started the waiting task without waiting for room | Workroom |
| `turn.line.out` | took the waiting task out of the line | Workroom |
| `turn.end` | turn ended | Workroom |
| `turn.ended_by_workroom` | ended the turn: {why} | Workroom |
| `turn.server_off` | the model server of the account {account} was off when the turn failed | Workroom |
| `session.sandbox` | sandbox up | Workroom |
| `session.stop` | stopped | Workroom |
| `session.git_view` | could not lay out the repository's read-only view: {why} | Workroom |
| `session.settings_removed` | removed a settings file the agent wrote: {file} | Workroom |
| `session.started_afresh` | forgot the conversation had with {from}: {account} runs {to} now | Workroom |
| `session.settings_replaced` | put back a settings file of Workroom's the agent changed: {file} | Workroom |
| `session.network_opened` | opened {places} for the agent's remote tools | earlier versions |
| `wall.unsure` | the wall may be weaker: the account's own settings outrank it | Workroom |
| `agent.acp` | started {agent} over the Agent Client Protocol | Workroom |
| `agent.mode_refused` | stopped the turn: the agent changed its own mode to {mode} | Workroom |
| `agent.goes_round` | told the agent that it asked {times} times for this and got the same answer each time: {what} | Workroom |
| `agent.reply_error` | the agent's reply was an error: {text} | Workroom |
| `agent.no_reply` | the agent ended its turn without a reply | Workroom |
| `agent.step_limit` | the agent stopped at the most steps it takes in one turn | Workroom |
| `agent.cut_off` | the agent's reply was cut off at its model's length limit | Workroom |
| `agent.kept_ready` | went on in the agent program kept ready since the last turn | Workroom |
| `agent.kept_gone` | found the agent program kept ready had ended meanwhile, and started it again | Workroom |
| `agent.sign_in_out` | took the agent's sign-in out of the sandbox before the prompt | Workroom |
| `agent.sign_in_left` | could not take the agent's sign-in out of the sandbox | Workroom |
| `agent.sign_in_renewed` | showed the agent a sign-in renewed during its turn | Workroom |
| `agent.tools_not_offered` | did not offer the agent tools it cannot take: {tools} | earlier versions |
| `permission.ask` | asks to use {tool} | Workroom |
| `permission.answer` | answered a request to use {tool} | Workroom |
| `permission.rule` | answered by a rule: {what} | Workroom |
| `permission.gone` | took away a question the agent stopped waiting for | Workroom |
| `permission.rule_dropped` | took out an "always allow" of commands that start with {prefix}: it let any code through | Workroom |
| `work.commit` | committed {commit} | Workroom |
| `work.takeback` | brought back {written} files | Workroom |
| `work.left_out` | left build output out of the commit | Workroom |
| `work.cleared` | cleared from the task's copy of the project: {paths} | Workroom |
| `builds.cleared` | removed files that a run builds again ({size}) | Workroom |
| `work.put_back` | put back into the task's copy of the project: {paths} | Workroom |
| `work.read_only` | the turn only read: nothing to bring back | Workroom |
| `work.token_removed` | removed files that held what looks like a sign-in token: {files} | Workroom |
| `work.tried` | the turn tried things in a copy: nothing of it is kept | Workroom |
| `work.problem` | problem: {what} | Workroom |
| `check.run` | ran the check on {head} | Workroom |
| `check.stop` | stopped the check that ran | Workroom |
| `budget.allow` | allowed {turns} more turns past budget {budget} | Workroom |
| `budget.pass` | let a turn past budget {budget}, as allowed | Workroom |
| `budget.warn` | budget {budget} is {percent}% used | Workroom |
| `budget.stop` | stopped the turn: budget {budget} is used up | Workroom |
| `budget.unmeasured` | budget {budget} cannot count this turn: {why} | Workroom |
| `budget.return` | gave back an allowed turn of budget {budget}: the turn did not start | Workroom |
| `message.send` | sent message #{message} | Workroom |
| `message.deliver` | gave message #{message} to the agent | Workroom |
| `message.release` | released held message #{message} | Workroom |
| `message.drop` | dropped message #{message} | Workroom |
| `message.ask` | asked to send a message to another project | Workroom |
| `message.allow` | allowed a message to another project | Workroom |
| `message.refuse` | did not allow a message to another project | Workroom |
| `message.ask_close` | closed a message to another project: {why} | Workroom |
| `message.always` | always allowed messages from one project to another | Workroom |
| `message.always_end` | messages from one project to another ask again: {why} | Workroom |
| `message.pass` | passed on a message to another project, which is always allowed | Workroom |
| `session.read` | read item {item}'s {part} | Workroom |
| `proposal.make` | proposed a task: {title} | Workroom |
| `proposal.accept` | started proposal #{proposal} as a task | Workroom |
| `proposal.dismiss` | dismissed proposal #{proposal}: {title} | Workroom |
| `project.instructions` | set the instructions of project {project} | Workroom |
| `project.describe` | named project {project} {name} | Workroom |
| `memory.write` | saved {name} in the memory of project {project} | Workroom |
| `memory.remove` | took {name} out of the memory of project {project} | Workroom |
| `memory.confirm` | said that {name} in the memory of project {project} is still true | Workroom |
| `project.memory_days` | set after how many days an unchanged note of project {project} may be out of date: {days} | Workroom |
| `project.new_tasks` | set what new tasks of project {project} run as | Workroom |
| `project.pause` | paused project {name} | Workroom |
| `project.resume` | resumed project {name} | Workroom |
| `project.archive` | archived project {name} | Workroom |
| `project.unarchive` | brought back project {name} | Workroom |
| `file.add` | added {name} to the files of project {project} | Workroom |
| `file.remove` | took {name} out of the files of project {project} | Workroom |
| `lead.set` | set the coordinator of project {name} | Workroom |
| `lead.wake` | gave the coordinator news of project {project} | Workroom |
| `lead.wait` | news waits for the coordinator: {why} | Workroom |
| `lead.skip` | kept news from the coordinator: nothing changed | Workroom |
| `lead.capped` | kept news for the coordinator's next turn: {wakes} a day | Workroom |
| `lead.restart` | started a task of the coordinator's again: {text} | Workroom |
| `lead.send_back` | sent a task of the coordinator's back: {text} | Workroom |
| `share.ask` | asked to read a folder: {what} | Workroom |
| `share.allow` | shared {folder} at {at} | Workroom |
| `share.decline` | said no to sharing: {what} | Workroom |
| `share.add` | shared {folder} at {at} | Workroom |
| `share.remove` | stopped sharing {folder} | Workroom |
| `room.make` | made the team chat {name} | Workroom |
| `room.project` | said what a team chat is about: {name} | Workroom |
| `room.say` | wrote to a team chat: {text} | Workroom |
| `room.stop` | stopped the team chat | Workroom |
| `room.turn` | an agent answered in the team chat | Workroom |
| `org.add` | added the organization {org} | Workroom |
| `org.accounts` | picked the accounts the new organization {org} may use: {accounts} | Workroom |
| `org.accounts_not_its` | kept accounts for a removed organization from the new one of the same id, {org}: {accounts} | Workroom |
| `org.change` | changed the organization {org} | Workroom |
| `org.remove` | removed the organization {org} | Workroom |
| `workspace.add` | added the workspace {name} | Workroom |
| `workspace.change` | changed the workspace {name} | Workroom |
| `workspace.remove` | removed the workspace {name} | Workroom |
| `workflow.add` | added the workflow {id} | Workroom |
| `workflow.change` | changed the workflow {id} | Workroom |
| `workflow.layout` | moved the steps of the workflow {id} on its map | Workroom |
| `workflow.remove` | removed the workflow {id} | Workroom |
| `workflow.action` | ran {action} in step {step}: {result} | Workroom |
| `workflow.flag` | the workflow stopped and waits for you: {why} | Workroom |
| `workflow.interrupted` | a restart cut short what the workflow ran in step {step} | Workroom |
| `workflow.note` | the agent left a note in step {step} | Workroom |
| `workflow.stalled` | nothing ran in step {step} for {stall_after}, so the workflow moved the item to {to} | Workroom |
| `workflow.room` | by a limit of its workflow, the item {what} | Workroom |
| `workflow.prompt` | told the agent the prompt {path} | Workroom |
| `workflow.stop` | stopped what the workflow ran or waited for | Workroom |
| `prompt.write` | wrote the prompt {path} | Workroom |
| `prompt.remove` | removed the prompt {path} | Workroom |
| `hook.add` | added the hook {id} | Workroom |
| `hook.change` | changed the hook {id} | Workroom |
| `hook.remove` | removed the hook {id} | Workroom |
| `hook.secret` | made a new key for the hook {id} | Workroom |
| `hook.receive` | took a request of the hook {id} as task {task} | Workroom |
| `hook.refuse` | refused a request of the hook {id}: {why} | Workroom |
| `schedule.fire` | the schedule {schedule} made task {task} | Workroom |
| `schedule.skip` | the schedule {schedule} skipped a time: {why} | Workroom |
| `decision` | decided ({area}): {choice} | the record |
| `project.decision_level` | set how much agents decide alone in {area} | earlier versions |
| `project.decision_proposal_put_off` | put off the proposal for {area} for 4 weeks | earlier versions |
| `project.decision_areas` | set the decision areas of a project | earlier versions |
| `review.start` | review started | earlier versions |
| `review.verdict` | review finished: {verdict} | earlier versions |
| `task.sendback` | sent back to the author | earlier versions |
<!-- actions: end -->
