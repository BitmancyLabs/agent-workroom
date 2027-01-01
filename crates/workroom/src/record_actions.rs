//! Every action the record holds: its name, and what it says in words.
//!
//! An entry of the record names what happened in a short dotted word (`task.create`, `budget.stop`). This is the one
//! list of those words. The page reads it (`GET /api/record/actions`) to say an entry as a sentence, after who did
//! it ("You", "Workroom", the agent): `{field}` in an action's words stands for that field of the entry's `detail`.
//! The page has richer sentences of its own for some actions; every other one is said with the words here, so no
//! entry is shown as its bare name. docs/record.md prints the list as it is here.
//!
//! The tests below hold the list to the program: every action this crate writes to the record is in it, and every
//! action in it is written, by this crate or by the record itself, unless it is kept only so that the entries of
//! earlier versions are still read in words.

use serde_json::{json, Value};

/// Who writes an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Writer {
    /// This program, through the engine or the command line.
    Workroom,
    /// The record itself (the `ledger` crate), or its own command (`workroom record decide`).
    Ledger,
    /// Nothing any more: entries of earlier versions, still read in words.
    Old,
}

impl Writer {
    pub fn word(self) -> &'static str {
        match self {
            Writer::Workroom => "workroom",
            Writer::Ledger => "record",
            Writer::Old => "old",
        }
    }
}

/// One action of the record.
pub struct Action {
    pub name: &'static str,
    /// What happened, said after who did it. `{field}` is that field of the entry's detail.
    pub words: &'static str,
    pub writer: Writer,
}

const fn a(name: &'static str, words: &'static str) -> Action {
    Action {
        name,
        words,
        writer: Writer::Workroom,
    }
}

const fn by_record(name: &'static str, words: &'static str) -> Action {
    Action {
        name,
        words,
        writer: Writer::Ledger,
    }
}

const fn old(name: &'static str, words: &'static str) -> Action {
    Action {
        name,
        words,
        writer: Writer::Old,
    }
}

/// The actions, by what they are about.
pub const ACTIONS: &[Action] = &[
    // Workroom itself, and the record.
    a("workroom.start", "Workroom started"),
    a("workroom.restart_asked", "asked for a restart of Workroom"),
    a("workroom.restart_off", "called off the restart of Workroom"),
    a("workroom.restart", "restarted Workroom"),
    a("workroom.recover", "picked up after a restart"),
    a("workroom.backup", "made the backup {name}"),
    a(
        "database.change",
        "changed its database for this version, after a copy of it: {copy}",
    ),
    a(
        "database.put_back",
        "put a copy of the database back: {copy}",
    ),
    a("workroom.tidy", "tidied up after finished tasks"),
    a(
        "workroom.clear_repeats",
        "cleared {lines} stored lines that agents had sent again ({megabytes} MB)",
    ),
    a(
        "workroom.give_space_back",
        "gave {megabytes} MB of the database's free space back to the disk",
    ),
    by_record(
        "record.repair",
        "finished the record's last entry after a stop cut it short",
    ),
    a(
        "record.waiting_damaged",
        "found {lines} damaged lines among the steps that waited to be written down; the file is kept as {kept_in}",
    ),
    // The page and "Before you start".
    a("page.password_chosen", "chose the page password"),
    a("page.sign_in", "signed in to the page"),
    a("page.sign_out", "signed out of the page"),
    a("page.password_changed", "changed the page password"),
    a(
        "page.password_not_saved",
        "could not save the new page password, so the old one stays",
    ),
    a(
        "page.password_by_code",
        "changed the page password with the backup code, on {device}",
    ),
    a("page.backup_code_made", "made a backup code for the page password"),
    a(
        "page.backup_code_deleted",
        "deleted the backup code for the page password",
    ),
    a(
        "page.backup_code_not_saved",
        "could not save that change of the backup code, so it is as it was",
    ),
    a("page.sign_in_ended", "ended a sign-in to the page: {device}"),
    a(
        "page.other_sign_ins_ended",
        "ended all other sign-ins to the page: {count}",
    ),
    // Never the name itself: it is in the person's row alone (`people.rs`).
    a("person.name", "changed what Workroom calls them"),
    a("consent.accept", "accepted Before you start"),
    a("consent.withdraw", "took back Before you start"),
    // Projects.
    a("project.add", "added a project {name}"),
    a("project.clone", "cloned {url}"),
    a("project.new_folder", "made a new folder {path}"),
    a("project.keep", "began keeping a plain folder's history, in Workroom's own data folder: {path}"),
    a("project.track", "started tracking a folder with git"),
    a("folder.save", "saved the person's own changes to {path} before {before}"),
    a("folder.put", "put {count} files from {from} into {path}"),
    a("folder.take_out", "took files that came from a chat out of {path} again"),
    a(
        "project.base_update",
        "moved the project's {base} forward to {upstream} ({commits} commits)",
    ),
    a(
        "project.base_merge",
        "merged {upstream} into the project's {base} ({commits} commits in, {own} of its own kept)",
    ),
    a(
        "project.base_replace",
        "moved the project's {base} to {upstream} ({commits} commits in); its {own} own are kept as {kept}",
    ),
    a(
        "project.check_command",
        "set the check command to {command}",
    ),
    a(
        "project.after_finish",
        "set the command for after Finish to {command}",
    ),
    a(
        "project.after_group",
        "set the command for all that was finished together to {command}",
    ),
    a(
        "project.after_group_start",
        "started the command for all that was finished together: {command}",
    ),
    a(
        "project.after_group_end",
        "the command for all that was finished together ended: {result}",
    ),
    a(
        "project.task_setup",
        "set the setup run before an agent starts to {command}",
    ),
    a(
        "project.made_files",
        "set the files a command writes to {files}, and the command to {command}",
    ),
    a(
        "project.same_files",
        "turned {on} the word that two tasks changed the same file",
    ),
    a(
        "project.clash_quiet",
        "asked not to be told again that finished tasks clash in {file}",
    ),
    a(
        "project.packages",
        "downloaded the project's Python packages ({count} files)",
    ),
    a(
        "project.check_prepare",
        "set the check's prepare step to {prepare}",
    ),
    a(
        "project.check_carry",
        "set what the check carries in to {carry}",
    ),
    a("project.check_when", "set when the check runs to {when}"),
    a(
        "project.check_fix",
        "set how many times in a row a failed check goes back to the agent to {rounds}",
    ),
    a("project.check_needs", "let the check use {needs}"),
    a("project.check_ci", "set where the check runs to {where}"),
    a(
        "check.tried",
        "ran {command} in the check's sandbox, on its work copy",
    ),
    a("project.quick_check", "set the quick check to {command}"),
    a(
        "project.own_words",
        "asked for a quick check made from {count} sentences of their own",
    ),
    a(
        "check.described",
        "looked at the project's files for the agent that makes the quick check",
    ),
    a(
        "check.shown",
        "tried the quick check made from the person's sentences, before they were asked: {state}",
    ),
    a(
        "project.own_words_yes",
        "said yes to the quick check made from their sentences",
    ),
    a(
        "project.ready_build",
        "set the build made ready for new tasks to {command}",
    ),
    a(
        "project.ready_made",
        "built the project ahead of its tasks with {command}: {state}",
    ),
    a(
        "check.quick",
        "ran the project's quick check {command} on what the task changed: {state}",
    ),
    a(
        "project.rule_removed",
        "took back an \"always allow\" of {tool} in a project",
    ),
    a(
        "task.rule_removed",
        "took back an \"always allow\" of {tool} in a task",
    ),
    a(
        "project.rule_lapsed",
        "an \"always allow\" of {tool} in a project lapsed after {days} days",
    ),
    a("project.org", "put a project in the organization {org}"),
    a(
        "project.workspace",
        "set the workspace a project is in to {workspace}",
    ),
    a(
        "project.left_behind",
        "took back {grants_dropped} \"always allow\" answers and the shared folders of a project that is now in the organization {org}",
    ),
    a(
        "project.together",
        "chose which other projects a project's tasks may change too ({count})",
    ),
    a(
        "project.workflow",
        "set the workflow of a project's new tasks to {workflow}",
    ),
    a(
        "project.intake",
        "set the intake word a project carries to {intake}",
    ),
    a("chats.make", "made the project of quick chats"),
    a("chat.carry", "carried the chat into task {task}"),
    // Settings, accounts, tools and named agents.
    a("settings.set", "set {key} to {value}"),
    a("settings.unset", "set {key} back to the default"),
    a("settings.project.set", "set {key} to {value} in a project"),
    a(
        "settings.project.unset",
        "set {key} in a project back to every project's",
    ),
    a("settings.account.add", "added the account {id}"),
    a("settings.account.change", "changed the account {id}"),
    a("settings.account.remove", "removed the account {id}"),
    a("settings.budget.add", "added the budget {id}"),
    a("settings.budget.change", "changed the budget {id}"),
    a("settings.budget.remove", "removed the budget {id}"),
    a("settings.mcp.add", "added the tool {id}"),
    a("settings.mcp.change", "changed the tool {id}"),
    a(
        "settings.mcp.users",
        "gave the tool {id} to every agent, or took it back (every agent: {every})",
    ),
    a("settings.mcp.remove", "removed the tool {id}"),
    a(
        "settings.mcp.grants_dropped",
        "took out the \"always allow\" answers of the tool {id}, changed in the settings file",
    ),
    a(
        "service.tool_changed",
        "found that the service {id} says something else of its tool {tool}",
    ),
    a(
        "service.tool_choice",
        "chose {choice} for the tool {tool} of the service {id}",
    ),
    a(
        "service.called",
        "called the tool {tool} of the service {service} at {place}",
    ),
    a("account.key.set", "kept a key for the account {account}"),
    a(
        "account.program_run",
        "ran {command} for the account {account} from the page",
    ),
    a(
        "account.program_run_end",
        "the {what} run of the account {account} ended (exit code {exit_code})",
    ),
    a(
        "account.key.remove",
        "removed the key of the account {account}",
    ),
    a("tool.key.set", "kept a key for the tool {tool}"),
    a("tool.key.remove", "removed the key of the tool {tool}"),
    a("tool.sign_in.set", "signed in to the service of the tool {tool}, at {at}"),
    a("tool.sign_in.remove", "signed out of the service of the tool {tool}"),
    a(
        "account.rest",
        "the account {account} reached its usage limit and rests",
    ),
    a("named_agent.add", "added the agent {name}"),
    a("named_agent.change", "changed the agent {name}"),
    a("named_agent.remove", "removed the agent {id}"),
    // An agent nothing starts as until the person starts it again (engine/agent_stop.rs).
    a("agent.pause", "paused the agent {name}"),
    a("agent.resume", "started the agent {name} again"),
    // An agent's notes, by the person (engine/agent_notes.rs), and what agents suggest for them (engine/suggestions.rs).
    a("agent_note.add", "added the note {note} for the agent {agent}"),
    a("agent_note.change", "changed the note {note} of the agent {agent}"),
    a("agent_note.remove", "removed the note {note} of the agent {agent}"),
    a("agent_note.undo", "undid a change of the note {note} of the agent {agent}"),
    a("agent_note.not_done", "did not make a change of the note {note} of the agent {agent} after all ({change})"),
    // And its skills, by the same code.
    a("agent_skill.add", "added the skill {note} for the agent {agent}"),
    a("agent_skill.change", "changed the skill {note} of the agent {agent}"),
    a("agent_skill.remove", "removed the skill {note} of the agent {agent}"),
    a("agent_skill.undo", "undid a change of the skill {note} of the agent {agent}"),
    a("agent_skill.not_done", "did not make a change of the skill {note} of the agent {agent} after all ({change})"),
    a("suggestion.make","suggested something for the agent {agent} ({action})"),
    a("suggestion.approve", "approved suggestion #{suggestion} for the agent {agent} ({action} {note})"),
    a("suggestion.try", "started a trial of suggestion #{suggestion} for the agent {agent} on task {task}"),
    a("suggestion.try_end", "the trial of suggestion #{suggestion} for the agent {agent} on task {task} is over"),
    a("suggestion.done","marked suggestion #{suggestion} for the agent {agent} as done"),
    a("suggestion.dismiss", "dismissed suggestion #{suggestion} for the agent {agent} ({action})"),
    a("goal.add", "added the goal {name}"),
    a("goal.change", "changed the goal {name}"),
    a("goal.remove", "removed the goal {id}"),
    // Tasks.
    a("task.create", "new task: {title}"),
    a("task.goal", "put the task in the goal {goal}"),
    a(
        "task.account_moved",
        "runs as {to} now: the account {from} it ran as was removed",
    ),
    a("link.add", "linked task {from} to task {to} ({kind})"),
    a("request.make", "asked the goal {name}: {title}"),
    a("request.answer", "the request {request} was answered ({outcome})"),
    a("link.remove", "took away the link of task {from} to task {to} ({kind})"),
    a("task.start", "started"),
    a("task.start_failed", "the start failed: {why}"),
    a("task.after_gone", "it does not start by itself any more: {why}"),
    a("task.merge", "finished into {into}"),
    a(
        "finish.line",
        "finished it, and it waits in line to go in, {ahead} ahead of it",
    ),
    a(
        "finish.line.combines",
        "had its agent combine the finished work with newer work: {why}",
    ),
    a(
        "finish.line.combined",
        "found the finished work combined with newer work",
    ),
    a(
        "project.after_combine",
        "set whether combined work goes in without being shown first to {goes_in}",
    ),
    a(
        "project.finish_by",
        "set that finished work goes in {how}",
    ),
    a(
        "task.pull_request",
        "sent the finished work online as pull request #{number} of {repo}, into {into}",
    ),
    a(
        "task.pull_request_rules",
        "told GitHub to merge pull request #{number} of {repo} by itself once its rules are met",
    ),
    a(
        "task.pull_request_held",
        "GitHub does not merge pull request #{number} of {repo} by itself any more",
    ),
    a(
        "task.pull_request_again",
        "let GitHub merge pull request #{number} of {repo} by itself again",
    ),
    a(
        "task.pull_request_added",
        "brought what others added to pull request #{number} into the task",
    ),
    a(
        "task.pull_request_back",
        "took pull request #{number} back",
    ),
    a(
        "task.pull_request_ended",
        "pull request #{number} was {how} online, as GitHub says",
    ),
    a("finish.line.first", "let the finished work go in first"),
    a(
        "finish.line.out",
        "its finished work left the line: {why}",
    ),
    a(
        "finish.line.left",
        "sent the finished work back out of the line: {why}",
    ),
    a(
        "finish.line.go_on",
        "let the line of finished work go on without waiting for the command after Finish",
    ),
    a("finish.line.still", "the line of finished work stands still: {why}"),
    a(
        "finish.line.take_back",
        "had what a cut finish left in the project taken back",
    ),
    a("task.unkeep", "took the task's kept work back out of {path}"),
    a(
        "task.after_finish_start",
        "started the command for after Finish: {command}",
    ),
    a(
        "task.after_finish",
        "the command for after Finish ended: {result}",
    ),
    a(
        "task.setup",
        "ran the project's setup before the agent started: {command}",
    ),
    a(
        "task.made_files",
        "ran the command that writes {files} again: {command}",
    ),
    a("task.push", "pushed {branch} to {remote}"),
    a("task.draft_pr", "opened a draft pull request of {branch} into {into}"),
    a("task.done", "ended it: nothing had changed, so there was nothing to bring in"),
    a("task.hand_over", "gave the next move to the person: {why}"),
    a("task.discard", "discarded"),
    a("side.ask", "asked on the side: {text}"),
    a("side.discard", "discarded a side question"),
    a("try.make", "gave one task to {count} agents"),
    a("try.keep", "kept task {kept}, one of {count} attempts at the same work"),
    a("try.none", "kept none of {count} attempts at the same work"),
    a(
        "try.show",
        "had it shown who did what, before choosing between attempts",
    ),
    a("task.archive", "archived (it left the sidebar's list)"),
    a("task.unarchive", "brought back from the archive"),
    a("task.later", "put aside until later"),
    a("task.later_over", "took up again what was put aside"),
    a("task.update", "updated from the base"),
    a(
        "task.version",
        "settled two versions of {file}, and kept {kept}",
    ),
    a("task.update_waits", "asked for an update from the base when the turn ends"),
    a(
        "task.base_behind",
        "saw the project's {base} behind {upstream} (commits behind: {behind})",
    ),
    a(
        "task.base_fetch_failed",
        "could not fetch {upstream} to compare the project's {base} with it: {why}",
    ),
    a("task.reopen", "reopened"),
    a("task.release", "let the held task go"),
    a("task.move", "moved the task from step {from} to {to}"),
    a("task.comment", "wrote to the task: {text}"),
    a("task.config", "changed how the task runs"),
    a(
        "task.referred",
        "handed on the summary of task {from_task}",
    ),
    a("task.agent", "put the agent {name} on the task"),
    a(
        "task.account_fallback",
        "moved the task to the account {to} while {from} rests",
    ),
    a("task.runs_as", "moved the task from {from} to {to}"),
    // Turns: what an agent was sent, its sandbox, and its work.
    a("prompt.send", "prompt: {text}"),
    a("prompt.steer", "sent while it worked: {text}"),
    a("prompt.queue", "queued a message: {text}"),
    a("prompt.queue.edit", "changed a queued message: {text}"),
    a("prompt.queue.move", "moved a queued message"),
    a("prompt.unqueue", "took back a queued message"),
    a(
        "prompt.key_anyway",
        "chose to send {what} that looks like it holds a key ({begins})",
    ),
    a("turn.line", "waits in line for room, {ahead} ahead of it"),
    a("turn.line.first", "let the waiting task go first"),
    a(
        "turn.line.now",
        "started the waiting task without waiting for room",
    ),
    a("turn.line.out", "took the waiting task out of the line"),
    a("turn.end", "turn ended"),
    a("turn.ended_by_workroom", "ended the turn: {why}"),
    a(
        "turn.server_off",
        "the model server of the account {account} was off when the turn failed",
    ),
    a("session.sandbox", "sandbox up"),
    a("session.stop", "stopped"),
    a(
        "session.git_view",
        "could not lay out the repository's read-only view: {why}",
    ),
    a(
        "session.settings_removed",
        "removed a settings file the agent wrote: {file}",
    ),
    a(
        "session.started_afresh",
        "forgot the conversation had with {from}: {account} runs {to} now",
    ),
    a(
        "session.settings_replaced",
        "put back a settings file of Workroom's the agent changed: {file}",
    ),
    old(
        "session.network_opened",
        "opened {places} for the agent's remote tools",
    ),
    a(
        "wall.unsure",
        "the wall may be weaker: the account's own settings outrank it",
    ),
    a(
        "agent.acp",
        "started {agent} over the Agent Client Protocol",
    ),
    a(
        "agent.mode_refused",
        "stopped the turn: the agent changed its own mode to {mode}",
    ),
    a(
        "agent.goes_round",
        "told the agent that it asked {times} times for this and got the same answer each time: {what}",
    ),
    a(
        "agent.reply_error",
        "the agent's reply was an error: {text}",
    ),
    a("agent.no_reply", "the agent ended its turn without a reply"),
    a(
        "agent.step_limit",
        "the agent stopped at the most steps it takes in one turn",
    ),
    a(
        "agent.cut_off",
        "the agent's reply was cut off at its model's length limit",
    ),
    a(
        "agent.kept_ready",
        "went on in the agent program kept ready since the last turn",
    ),
    a(
        "agent.kept_gone",
        "found the agent program kept ready had ended meanwhile, and started it again",
    ),
    a(
        "agent.sign_in_out",
        "took the agent's sign-in out of the sandbox before the prompt",
    ),
    a(
        "agent.sign_in_left",
        "could not take the agent's sign-in out of the sandbox",
    ),
    a(
        "agent.sign_in_renewed",
        "showed the agent a sign-in renewed during its turn",
    ),
    old(
        "agent.tools_not_offered",
        "did not offer the agent tools it cannot take: {tools}",
    ),
    a("permission.ask", "asks to use {tool}"),
    a("permission.answer", "answered a request to use {tool}"),
    a("permission.rule", "answered by a rule: {what}"),
    a(
        "permission.gone",
        "took away a question the agent stopped waiting for",
    ),
    a(
        "permission.rule_dropped",
        "took out an \"always allow\" of commands that start with {prefix}: it let any code through",
    ),
    a("work.commit", "committed {commit}"),
    a("work.takeback", "brought back {written} files"),
    a("work.left_out", "left build output out of the commit"),
    a(
        "work.cleared",
        "cleared from the task's copy of the project: {paths}",
    ),
    a(
        "builds.cleared",
        "removed files that a run builds again ({size})",
    ),
    a(
        "work.put_back",
        "put back into the task's copy of the project: {paths}",
    ),
    a(
        "work.read_only",
        "the turn only read: nothing to bring back",
    ),
    a(
        "work.token_removed",
        "removed files that held what looks like a sign-in token: {files}",
    ),
    a(
        "work.tried",
        "the turn tried things in a copy: nothing of it is kept",
    ),
    a("work.problem", "problem: {what}"),
    a("check.run", "ran the check on {head}"),
    a("check.stop", "stopped the check that ran"),
    // Budgets (docs/budgets.md).
    a(
        "budget.allow",
        "allowed {turns} more turns past budget {budget}",
    ),
    a("budget.pass", "let a turn past budget {budget}, as allowed"),
    a("budget.warn", "budget {budget} is {percent}% used"),
    a(
        "budget.stop",
        "stopped the turn: budget {budget} is used up",
    ),
    a(
        "budget.unmeasured",
        "budget {budget} cannot count this turn: {why}",
    ),
    a(
        "budget.return",
        "gave back an allowed turn of budget {budget}: the turn did not start",
    ),
    // Messages between agents (docs/messages.md).
    a("message.send", "sent message #{message}"),
    a("message.deliver", "gave message #{message} to the agent"),
    a("message.release", "released held message #{message}"),
    a("message.drop", "dropped message #{message}"),
    a("message.ask", "asked to send a message to another project"),
    a("message.allow", "allowed a message to another project"),
    a(
        "message.refuse",
        "did not allow a message to another project",
    ),
    a(
        "message.ask_close",
        "closed a message to another project: {why}",
    ),
    a(
        "message.always",
        "always allowed messages from one project to another",
    ),
    a(
        "message.always_end",
        "messages from one project to another ask again: {why}",
    ),
    a(
        "message.pass",
        "passed on a message to another project, which is always allowed",
    ),
    // Reading other sessions (docs/messages.md, Reading other sessions).
    a("session.read", "read item {item}'s {part}"),
    // Follow-up tasks an agent proposes (docs/messages.md).
    a("proposal.make", "proposed a task: {title}"),
    a("proposal.accept", "started proposal #{proposal} as a task"),
    a("proposal.dismiss", "dismissed proposal #{proposal}: {title}"),
    a("project.instructions", "set the instructions of project {project}"),
    a("project.describe", "named project {project} {name}"),
    a("memory.write", "saved {name} in the memory of project {project}"),
    a("memory.remove", "took {name} out of the memory of project {project}"),
    a(
        "memory.confirm",
        "said that {name} in the memory of project {project} is still true",
    ),
    a(
        "project.memory_days",
        "set after how many days an unchanged note of project {project} may be out of date: {days}",
    ),
    // What a whole project's new tasks run as, and pausing or archiving it (engine/project_controls.rs).
    a("project.new_tasks", "set what new tasks of project {project} run as"),
    a("project.pause", "paused project {name}"),
    a("project.resume", "resumed project {name}"),
    a("project.archive", "archived project {name}"),
    a("project.unarchive", "brought back project {name}"),
    // A project's files (engine/project_files.rs).
    a("file.add", "added {name} to the files of project {project}"),
    a("file.remove", "took {name} out of the files of project {project}"),
    // A project's coordinator (engine/leads.rs).
    a("lead.set", "set the coordinator of project {name}"),
    a("lead.wake", "gave the coordinator news of project {project}"),
    a("lead.wait", "news waits for the coordinator: {why}"),
    a("lead.skip", "kept news from the coordinator: nothing changed"),
    a("lead.capped", "kept news for the coordinator's next turn: {wakes} a day"),
    a("lead.restart", "started a task of the coordinator's again: {text}"),
    a("lead.send_back", "sent a task of the coordinator's back: {text}"),
    // Folders shared with a task or project, read-only (engine/shares.rs).
    a("share.ask", "asked to read a folder: {what}"),
    a("share.allow", "shared {folder} at {at}"),
    a("share.decline", "said no to sharing: {what}"),
    a("share.add", "shared {folder} at {at}"),
    a("share.remove", "stopped sharing {folder}"),
    // Team chats (docs/team-chats.md).
    a("room.make", "made the team chat {name}"),
    a("room.project", "said what a team chat is about: {name}"),
    a("room.say", "wrote to a team chat: {text}"),
    a("room.stop", "stopped the team chat"),
    a("room.turn", "an agent answered in the team chat"),
    // Organizations, workflows and their prompts (docs/workflows.md).
    a("org.add", "added the organization {org}"),
    a(
        "org.accounts",
        "picked the accounts the new organization {org} may use: {accounts}",
    ),
    a(
        "org.accounts_not_its",
        "kept accounts for a removed organization from the new one of the same id, {org}: {accounts}",
    ),
    a("org.change", "changed the organization {org}"),
    a("org.remove", "removed the organization {org}"),
    a("workspace.add", "added the workspace {name}"),
    a("workspace.change", "changed the workspace {name}"),
    a("workspace.remove", "removed the workspace {name}"),
    a("workflow.add", "added the workflow {id}"),
    a("workflow.change", "changed the workflow {id}"),
    a(
        "workflow.layout",
        "moved the steps of the workflow {id} on its map",
    ),
    a("workflow.remove", "removed the workflow {id}"),
    a("workflow.action", "ran {action} in step {step}: {result}"),
    a(
        "workflow.flag",
        "the workflow stopped and waits for you: {why}",
    ),
    a(
        "workflow.interrupted",
        "a restart cut short what the workflow ran in step {step}",
    ),
    a("workflow.note", "the agent left a note in step {step}"),
    a(
        "workflow.stalled",
        "nothing ran in step {step} for {stall_after}, so the workflow moved the item to {to}",
    ),
    a(
        "workflow.room",
        "by a limit of its workflow, the item {what}",
    ),
    a("workflow.prompt", "told the agent the prompt {path}"),
    a("workflow.stop", "stopped what the workflow ran or waited for"),
    a("prompt.write", "wrote the prompt {path}"),
    a("prompt.remove", "removed the prompt {path}"),
    // Hooks and schedules (docs/intake.md).
    a("hook.add", "added the hook {id}"),
    a("hook.change", "changed the hook {id}"),
    a("hook.remove", "removed the hook {id}"),
    a("hook.secret", "made a new key for the hook {id}"),
    a(
        "hook.receive",
        "took a request of the hook {id} as task {task}",
    ),
    a("hook.refuse", "refused a request of the hook {id}: {why}"),
    a("schedule.fire", "the schedule {schedule} made task {task}"),
    a(
        "schedule.skip",
        "the schedule {schedule} skipped a time: {why}",
    ),
    // Decisions: written by `workroom record decide`; earlier versions kept agents' decisions with a task.
    by_record("decision", "decided ({area}): {choice}"),
    // Earlier versions, which kept agents' decisions and ran a review of their own.
    old(
        "project.decision_level",
        "set how much agents decide alone in {area}",
    ),
    old(
        "project.decision_proposal_put_off",
        "put off the proposal for {area} for 4 weeks",
    ),
    old(
        "project.decision_areas",
        "set the decision areas of a project",
    ),
    old("review.start", "review started"),
    old("review.verdict", "review finished: {verdict}"),
    old("task.sendback", "sent back to the author"),
];

/// The action of this name.
pub fn find(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|x| x.name == name)
}

/// The detail fields an action's words name, in order.
pub fn fields(words: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = words;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        out.push(&after[..close]);
        rest = &after[close + 1..];
    }
    out
}

/// The list as the page reads it: `GET /api/record/actions`.
pub fn json() -> Value {
    let list: Vec<Value> = ACTIONS
        .iter()
        .map(|x| json!({"name": x.name, "words": x.words, "fields": fields(x.words), "writer": x.writer.word()}))
        .collect();
    json!({ "actions": list })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_script::{name_in_source, sources};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    /// The functions that write an entry, and which of their arguments is the action (counted from 0). A function
    /// that takes the action and hands it on to one of these is listed too, so that its callers are read.
    const WRITERS: &[(&str, usize)] = &[
        ("rec", 1),
        ("happened", 1),
        ("note", 2),
        ("append_as_person", 1),
        ("append", 1),
        ("hook_save", 2),
        ("save_mcp", 2),
        ("save_budgets", 2),
        ("save_accounts", 2),
        ("save_project_setting", 3),
        ("let_in", 2),
    ];

    /// The list as docs/record.md prints it, between its two markers.
    pub fn doc_table() -> String {
        let mut out = String::from("| Action | In words | Written by |\n| --- | --- | --- |\n");
        for x in ACTIONS {
            let by = match x.writer {
                Writer::Workroom => "Workroom",
                Writer::Ledger => "the record",
                Writer::Old => "earlier versions",
            };
            out += &format!(
                "| `{}` | {} | {by} |\n",
                x.name,
                x.words.replace('|', "\\|")
            );
        }
        out
    }

    #[derive(Clone, PartialEq, Debug)]
    enum Tok {
        Str(String),
        Ident(String),
        Punct(char),
    }

    /// Rust source as tokens, enough to find calls and their string arguments: comments are left out, and strings
    /// (plain, byte and raw) are one token each.
    fn lex(s: &str) -> Vec<(Tok, usize)> {
        let b = s.as_bytes();
        let n = b.len();
        let mut out = Vec::new();
        let mut i = 0;
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        while i < n {
            let c = b[i];
            if s[i..].starts_with("//") {
                i = s[i..].find('\n').map_or(n, |j| i + j);
            } else if s[i..].starts_with("/*") {
                let mut depth = 0;
                while i < n {
                    if s[i..].starts_with("/*") {
                        depth += 1;
                        i += 2;
                    } else if s[i..].starts_with("*/") {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
            } else if (c == b'r' || (c == b'b' && b.get(i + 1) == Some(&b'r')))
                && (i == 0 || !word(b[i - 1]))
                && {
                    let j = i + if c == b'b' { 2 } else { 1 };
                    let hashes = b[j..].iter().take_while(|&&x| x == b'#').count();
                    b.get(j + hashes) == Some(&b'"')
                }
            {
                let j = i + if c == b'b' { 2 } else { 1 };
                let hashes = b[j..].iter().take_while(|&&x| x == b'#').count();
                let start = j + hashes + 1;
                let end = format!("\"{}", "#".repeat(hashes));
                let stop = start + s[start..].find(&end).expect("an unclosed raw string");
                out.push((Tok::Str(s[start..stop].to_string()), i));
                i = stop + end.len();
            } else if c == b'"'
                || (c == b'b' && b.get(i + 1) == Some(&b'"') && (i == 0 || !word(b[i - 1])))
            {
                let at = i;
                i += if c == b'b' { 2 } else { 1 };
                let mut text = String::new();
                while b[i] != b'"' {
                    if b[i] == b'\\' {
                        text.push_str(&s[i..i + 2]);
                        i += 2;
                    } else {
                        let ch = s[i..].chars().next().unwrap();
                        text.push(ch);
                        i += ch.len_utf8();
                    }
                }
                out.push((Tok::Str(text), at));
                i += 1;
            } else if c == b'\'' {
                // A character ('x', '\n', '\u{..}') or a lifetime ('a).
                if b.get(i + 1) == Some(&b'\\') {
                    i += 2 + s[i + 2..].find('\'').unwrap() + 1;
                } else {
                    let ch = s[i + 1..].chars().next().unwrap();
                    if s[i + 1 + ch.len_utf8()..].starts_with('\'') {
                        i += 2 + ch.len_utf8();
                    } else {
                        i += 1;
                    }
                }
            } else if word(c) && !c.is_ascii_digit() {
                let len = b[i..].iter().take_while(|&&x| word(x)).count();
                out.push((Tok::Ident(s[i..i + len].to_string()), i));
                i += len;
            } else if c.is_ascii_whitespace() || c.is_ascii_digit() || !c.is_ascii() {
                i += s[i..].chars().next().unwrap().len_utf8();
            } else {
                out.push((Tok::Punct(c as char), i));
                i += 1;
            }
        }
        out
    }

    fn opens(t: &Tok) -> bool {
        matches!(t, Tok::Punct('(' | '[' | '{'))
    }
    fn closes(t: &Tok) -> bool {
        matches!(t, Tok::Punct(')' | ']' | '}'))
    }

    /// The arguments of the call whose `(` is at `k`, each as its tokens.
    fn args(t: &[(Tok, usize)], k: usize) -> Vec<Vec<(Tok, usize)>> {
        let mut depth = 0;
        let mut cur = Vec::new();
        let mut all = Vec::new();
        for x in &t[k..] {
            if opens(&x.0) {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            if closes(&x.0) {
                depth -= 1;
                if depth == 0 {
                    all.push(cur);
                    return all;
                }
            }
            if depth == 1 && x.0 == Tok::Punct(',') {
                all.push(std::mem::take(&mut cur));
                continue;
            }
            cur.push(x.clone());
        }
        all
    }

    /// The expression that starts at `k`: up to the `,` or `;` that ends it, or the bracket that closes around it.
    fn expr(t: &[(Tok, usize)], k: usize) -> Vec<(Tok, usize)> {
        let mut depth = 0;
        let mut cur = Vec::new();
        for x in &t[k..] {
            if opens(&x.0) {
                depth += 1;
            }
            if closes(&x.0) {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            if depth == 0 && matches!(x.0, Tok::Punct(',' | ';')) {
                break;
            }
            cur.push(x.clone());
        }
        cur
    }

    /// The strings an expression can be: itself, or a branch of an `if` or a `match`. Those that index a value
    /// (`e["action"]`) or are handed to a call (`.unwrap_or("")`) are left out.
    fn strings(e: &[(Tok, usize)]) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        let mut parens = 0;
        for (i, (tok, at)) in e.iter().enumerate() {
            match tok {
                Tok::Punct('(') => parens += 1,
                Tok::Punct(')') => parens -= 1,
                Tok::Str(s) if parens == 0 => {
                    let indexes = i > 0
                        && e[i - 1].0 == Tok::Punct('[')
                        && e.get(i + 1).map(|x| &x.0) == Some(&Tok::Punct(']'));
                    if !indexes {
                        out.push((s.clone(), *at));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Every action a source file writes, as written there, with its line: the action argument of a call to one
    /// of the `WRITERS`, the value of a field `action:` (an entry made to be written) and of a `let action =`.
    fn written_in(source: &str) -> Vec<(String, usize)> {
        let t = lex(source);
        let mut found = Vec::new();
        for k in 0..t.len() {
            let next = |d: usize| t.get(k + d).map(|x| &x.0);
            let lits = match &t[k].0 {
                Tok::Ident(name) if next(1) == Some(&Tok::Punct('(')) => {
                    let def = k > 0 && t[k - 1].0 == Tok::Ident("fn".into());
                    match WRITERS.iter().find(|(w, _)| w == name) {
                        Some((_, at)) if !def => args(&t, k + 1)
                            .get(*at)
                            .map(|a| strings(a))
                            .unwrap_or_default(),
                        _ => continue,
                    }
                }
                Tok::Ident(name)
                    if name == "action"
                        && next(1) == Some(&Tok::Punct(':'))
                        && next(2) != Some(&Tok::Punct(':')) =>
                {
                    strings(&expr(&t, k + 2))
                }
                Tok::Ident(name)
                    if name == "let"
                        && next(1) == Some(&Tok::Ident("action".into()))
                        && next(2) == Some(&Tok::Punct('=')) =>
                {
                    strings(&expr(&t, k + 3))
                }
                _ => continue,
            };
            for (s, at) in lits {
                found.push((s, source[..at].matches('\n').count() + 1));
            }
        }
        found
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Every action written by the program's source ([`sources`]), with where.
    fn written() -> BTreeMap<String, Vec<String>> {
        let mut files = Vec::new();
        for folder in sources() {
            rust_files(&folder, &mut files);
        }
        let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for f in files {
            if f.ends_with("record_actions.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            for (action, line) in written_in(&text) {
                let at = format!("{}:{line}", name_in_source(&f));
                all.entry(action).or_default().push(at);
            }
        }
        all
    }

    #[test]
    fn the_reader_finds_actions_where_they_are_written() {
        let source = r#"
            fn rec(&self, actor: &str, action: &str) {}
            fn f(&self) {
                // self.rec("person", "in.a_comment", s, d);
                self.rec("person", "one.two", &subject(1), json!({"x": "not.this"}));
                let _ = me.note(task_id, "workroom", "three.four", json!({}));
                keys_cli::set_recorded(h, |detail| append(data, "five.six", detail));
                let e = Entry { action: "seven.eight", subject: "s", detail };
                let c = Change { action: if on { "nine.ten" } else { "eleven.twelve" }, subject };
                let action = if on { "thirteen" } else { "fourteen" };
                let was = e["action"] == "not.read";
                let last = Last { action: e["action"].as_str().unwrap_or("not.either").to_string() };
                let ch = '"'; let s = r"x"; let l: &'static str = "nor.this";
            }
        "#;
        let names: Vec<String> = written_in(source).into_iter().map(|(s, _)| s).collect();
        assert_eq!(
            names,
            [
                "one.two",
                "three.four",
                "five.six",
                "seven.eight",
                "nine.ten",
                "eleven.twelve",
                "thirteen",
                "fourteen"
            ]
        );
    }

    #[test]
    fn every_action_written_is_in_the_list() {
        let missing: Vec<String> = written()
            .into_iter()
            .filter(|(a, _)| find(a).is_none())
            .map(|(a, at)| format!("{a} (written at {})", at.join(", ")))
            .collect();
        assert!(
            missing.is_empty(),
            "actions written to the record that are not in record_actions.rs ACTIONS; add each with its words:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn every_action_in_the_list_is_written_or_kept_for_old_entries() {
        let written = written();
        let ledger_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ledger/src");
        let mut files = Vec::new();
        rust_files(&ledger_src, &mut files);
        let ledger: String = files
            .iter()
            .map(|f| std::fs::read_to_string(f).unwrap())
            .collect();
        for x in ACTIONS {
            match x.writer {
                Writer::Workroom => assert!(
                    written.contains_key(x.name),
                    "{} is in the list as written by Workroom, and nothing writes it: take it out, or mark it old",
                    x.name
                ),
                Writer::Ledger => assert!(
                    ledger.contains(&format!("\"{}\"", x.name)),
                    "{} is in the list as written by the record, and the ledger crate does not name it",
                    x.name
                ),
                Writer::Old => assert!(
                    !written.contains_key(x.name),
                    "{} is marked old, and is written at {:?}",
                    x.name,
                    written[x.name]
                ),
            }
        }
    }

    #[test]
    fn each_action_is_listed_once_with_words() {
        let mut seen = BTreeSet::new();
        for x in ACTIONS {
            assert!(seen.insert(x.name), "{} is listed twice", x.name);
            assert!(
                x.name.split('.').all(
                    |w| !w.is_empty() && w.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
                ),
                "{} is not a dotted lower-case name",
                x.name
            );
            assert!(!x.words.trim().is_empty(), "{} has no words", x.name);
            assert_eq!(
                x.words.matches('{').count(),
                x.words.matches('}').count(),
                "{}: a {{field}} is not closed",
                x.name
            );
            for f in fields(x.words) {
                assert!(
                    !f.is_empty() && f.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'),
                    "{}: {{{f}}} is not a field name",
                    x.name
                );
            }
        }
        assert_eq!(
            fields("moved from {from} to {to}"),
            ["from", "to"],
            "the fields of a sentence, in order"
        );
        let served = json();
        let first = &served["actions"][0];
        assert_eq!(first["name"], ACTIONS[0].name);
        assert_eq!(served["actions"].as_array().unwrap().len(), ACTIONS.len());
    }

    /// The actions as other places in this repository name them, checked against the list, so that a renamed
    /// action is not left behind there: docs/record.md prints the whole list, and every other document that names
    /// an action names one that is in it.
    #[test]
    fn the_documents_name_the_actions_as_they_are() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let record = std::fs::read_to_string(root.join("docs/record.md")).unwrap();
        let (start, end) = ("<!-- actions: start -->\n", "<!-- actions: end -->");
        let printed = record
            .split_once(start)
            .and_then(|(_, rest)| rest.split_once(end))
            .map(|(table, _)| table)
            .expect("docs/record.md has the two markers around the list");
        assert!(
            printed == doc_table(),
            "docs/record.md does not print the list as it is; put this between its markers:\n{}",
            doc_table()
        );
        // Words of other kinds that a document writes the same way: settings keys, two files, and fields of the API's
        // views. Every other `noun.verb` whose noun is one of the actions' is an action, and must be one.
        let settings: BTreeSet<&str> = crate::settings::SETTINGS.iter().map(|s| s.key).collect();
        let not_actions = [
            "org.md",
            "workspace.md",
            "workflow.held",
            "workflow.choice",
            "workflow.reply_to",
            "budget.api",
        ];
        let nouns: BTreeSet<&str> = ACTIONS
            .iter()
            .map(|x| x.name.split('.').next().unwrap())
            .collect();
        let mut docs: Vec<PathBuf> = std::fs::read_dir(root.join("docs"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "md"))
            .collect();
        docs.push(root.join("README.md"));
        let mut wrong = Vec::new();
        for doc in docs {
            let text = std::fs::read_to_string(&doc).unwrap();
            for quoted in text.split('`').skip(1).step_by(2) {
                let shaped = quoted.contains('.')
                    && quoted.split('.').all(|w| {
                        !w.is_empty() && w.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
                    });
                if !shaped
                    || settings.contains(quoted)
                    || not_actions.contains(&quoted)
                    || !nouns.contains(quoted.split('.').next().unwrap())
                {
                    continue;
                }
                if find(quoted).is_none() {
                    wrong.push(format!("{}: `{quoted}`", doc.display()));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "documents name actions the record does not have:\n{}",
            wrong.join("\n")
        );
    }
}
