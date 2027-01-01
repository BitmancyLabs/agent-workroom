//! A project's coordinator: an agent the person turns on in the project's settings, with a conversation of its own
//! (a quick chat whose `lead_of` is the project), that starts the project's tasks and steers them, as a Claude
//! project's coordinator starts and steers its threads. It is optional, and Workroom ships none: the person turns it
//! on, picks the named agent it runs as, and says whether it may start tasks itself or only propose them. It only
//! proposes until the person says it may start them ([`may_make`]): starting work, and spending what it costs, is the
//! person's choice, not Workroom's.
//!
//! **What it is given.** Beside the tools every agent on Workroom's server has, a few of its own (`lead_tools`):
//! `project_status` (each open task of the project and those that ended lately, in a line or two: never their
//! conversations; and the named agents, workflows and goals a task can be given, `lead_choices.rs`), `task_summary`
//! (one task's summary, as `@` hands it on, a part at a time), `start_task` (a task made in the project and
//! started, by the coordinator, within its limits, with other tasks' summaries when it hands them on; or a proposal
//! for the person, when it may only propose), `restart_task` and `send_back_task` (a task it made itself, started again
//! after it stopped, or sent back from its last step: `actions/by_lead.rs`; neither when it may only propose) and `end_task` (a task it made itself, closed
//! once it has changed no file: `done.rs`). It reaches the agents of its project's tasks with the message tools, and they reach it the same way
//! (`messages/`): a message is another agent's words, never the person's approval.
//!
//! **What it cannot do.** Answer a permission request or a question, merge, finish or discard a task, close one it did
//! not make or one that changed a file, change a workflow, a rule or a setting: none of that is a tool, and a message
//! approves nothing. Nor reach another project, but by a message the person read and allowed (`messages/crossing.rs`),
//! or in a direction they always allow (`messages/always.rs`).
//! The tasks it starts run as every task of the project does, with its rules, workflow and budgets.
//!
//! **When it runs.** When the person writes to it, and when news of the project starts it, never on a timer. News that
//! starts it ([`Engine::lead_starts_for`]) is of a task it started, or the answer of one it messaged: a turn that ended,
//! failed or waits for the person, a failed check that its agent was not sent (`check_fix.rs`; a check that passes is not
//! news), the task ending; or it is that a task nobody looks after needs the person (`lead_stands.rs`). All other news is
//! kept ([`NEWS_KEPT`]) and goes along with its next start, whoever starts it. News of a task a script or a named driver
//! has taken up is such. News that comes together is told together: it waits [`settle`] for more, in one message from Workroom.
//! Before that message starts the coordinator, a check that runs no model looks whether the project has changed since
//! the coordinator last looked (a digest of where each task stands): when it has not, the news is dropped
//! (`lead.skip`). News starts it at most `lead_wakes` times in a day, the last 24 hours (24 by default); past that it
//! waits (`lead.capped`) for its next turn, or until the clock finds that it may be started again (`leads_tick`): news
//! that waited so is never dropped. The coordinator has looked once it was given the news, not before. Each start is a turn like any other, refused by a budget that refuses it.
//!
//! In the record: `lead.set` by the person (on, off, its agent, what it may do, how often it may be started, a new
//! conversation); `lead.wake` once news has started it, `lead.wait` where that start waits or was refused, `lead.skip` and
//! `lead.capped` by Workroom; the tasks it makes as `task.create` by the
//! coordinator's agent, with its turn as the principal, and those it ends as `task.done`, starts again as `lead.restart`
//! or sends back as `lead.send_back` the same way.

use super::for_project::Put;
use super::maker::{maker_of, Maker};
use super::*;
use crate::marks::quoted;

/// Does the project's coordinator start tasks itself (`make`)? Only when the person chose it: any other value of
/// `lead_may`, and none, is `propose`, so a coordinator never starts work that nobody said it may.
pub(super) fn may_make(project: &Value) -> bool {
    project["lead_may"] == "make"
}

/// What a task's place in line says to an agent: its words, unless they name what only the person is shown (`told`).
fn line_words<'a>(line: &'a Value, or: &'a str) -> &'a str {
    let told = line["told"].as_str().or(line["words"].as_str());
    told.unwrap_or(or)
}

/// How often in a day news of the project may start the coordinator, by default and at most.
pub const LEAD_WAKES: i64 = 24;
pub(super) const MAX_LEAD_WAKES: i64 = 200;
/// How many tasks one turn of the coordinator may start, and how many of those it made may be open at once.
const MAX_MADE_PER_TURN: i64 = 3;
const MAX_MADE_OPEN: i64 = 10;
/// How far back `project_status` lists tasks that ended, and how many tasks it lists at most.
const STATUS_ENDED: i64 = 3 * 86_400;
const MAX_STATUS: usize = 40;
/// How much of a task's last reply `project_status` gives, and of a summary one `task_summary` gives, in bytes.
const STATUS_SAID: usize = 300;
const MAX_SUMMARY: usize = 8_000;
/// The longest news message: past it, more news is counted, not told ([`gathered`]).
const MAX_NEWS: usize = 8_000;
/// How long news whose start was refused waits before the clock tries it again: each try says in the conversation why not.
const REFUSED_WAITS: Duration = Duration::from_secs(3600);
/// The `from_actor` of news that starts the coordinator, and of news that is held: past the day's limit, or refused.
pub(super) const NEWS: &str = "lead:news";
pub(super) const NEWS_WAITS: &str = "lead:note";
/// The same of news that starts nobody: it goes along with the coordinator's next turn. Only once a task in it needs the
/// person, and nobody else looks after that task, does it start the coordinator ([`Engine::leads_tick`]).
pub(super) const NEWS_KEPT: &str = "lead:kept";

/// Whether a message is news of a project for its coordinator.
pub(super) fn is_news(message: &Value) -> bool {
    [NEWS, NEWS_WAITS, NEWS_KEPT].contains(&message["from_actor"].as_str().unwrap_or(""))
}

/// The `from_actor` of the coordinator's words that start a task of its own again, and of those that send one back.
pub(super) const RESTARTS: &str = "lead:again";
pub(super) const SENDS_BACK: &str = "lead:back";
/// How often in its life a task is started again or sent back by its coordinator, both together: after that it is the
/// person's. Three leave room for a passing fault and a correction or two; one that needs more needs somebody else.
pub(super) const MAX_AGAIN: i64 = 3;
/// The longest text that goes with one, in characters.
const MAX_AGAIN_TEXT: usize = 4_000;

/// Is this message one that starts a task again or sends it back?
pub(super) fn starts_again(m: &Value) -> bool {
    matches!(m["from_actor"].as_str(), Some(RESTARTS | SENDS_BACK))
}

/// What a coordinator (`lead`, in its turn `turn`) asks of a task it started: that it goes on after it stopped, or
/// `back` from its last step, with `text`.
pub(super) struct Again<'a> {
    pub task: i64,
    pub lead: i64,
    pub turn: i64,
    pub text: &'a str,
    pub back: bool,
}

/// Who carries that out: the workflows, which are above this file (`actions/by_lead.rs`). The answer is for the
/// coordinator.
pub(super) trait PutsBack {
    fn lead_again(me: &Arc<Self>, ask: &Again) -> R<String>;
}

/// How the last line of a news message begins that counts what did not fit.
const NOT_TOLD: &str = "- And ";
/// How many tasks a news message says the present standing of.
const MAX_STANDS: usize = 12;

/// Where tasks stand, as the page says it: known to a file above this one (`lead_stands.rs`).
pub(super) trait Standings {
    /// Where the task stands now, in words for the coordinator `lead`: whose it is, its check, its Finish, whether it is
    /// online, and that it was sent back since `since`.
    fn stands_now(&self, task: &Value, lead: i64, since: i64) -> String;
    /// Whether one of these tasks needs the person, and nobody else looks after it.
    fn one_needs_the_person(&self, tasks: &[i64]) -> bool;
}

/// The tasks a news message tells of or counts, each once.
fn tasks_in(text: &str) -> Vec<i64> {
    let mut tasks: Vec<i64> = Vec::new();
    for line in text.lines() {
        let told = line
            .strip_prefix("- Task ")
            .and_then(|l| l.split(' ').next());
        let counted = line
            .strip_prefix(NOT_TOLD)
            .and_then(|l| l.split_once("(tasks: ")?.1.split_once(')'))
            .map_or("", |(list, _)| list);
        for id in told.into_iter().chain(counted.split(", ")) {
            if let Some(id) = id.parse().ok().filter(|id| !tasks.contains(id)) {
                tasks.push(id);
            }
        }
    }
    tasks
}

/// Where a project stood when its coordinator last looked, and where it stands now (digests).
pub(super) struct Look {
    project_id: i64,
    before: String,
    now: String,
}

/// The news `text` with one more line, of a task. Past [`MAX_NEWS`] the line is not told but counted, with its task, in a
/// last line that says where to look.
fn gathered(text: &str, line: &str, task: i64) -> String {
    let (told, counted) = match text.rsplit_once('\n') {
        Some((told, last)) if last.starts_with(NOT_TOLD) => (told, last),
        _ if text.len() + line.len() <= MAX_NEWS => return format!("{text}\n{line}"),
        _ => (text, ""),
    };
    let digits = |s: &str| {
        s.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
    };
    let before: u64 = digits(counted.strip_prefix(NOT_TOLD).unwrap_or(""))
        .parse()
        .unwrap_or(0);
    let mut tasks: Vec<String> = counted
        .split_once("(tasks: ")
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(list, _)| list.split(", ").map(String::from).collect())
        .unwrap_or_default();
    if !tasks.contains(&task.to_string()) {
        tasks.push(task.to_string());
    }
    format!(
        "{told}\n{NOT_TOLD}{} more not told here (tasks: {}): project_status says where the project's tasks stand, \
         task_summary what one of them did.",
        before + 1,
        tasks.join(", ")
    )
}

/// How long news waits for more before it is told: 20 seconds, or the milliseconds of `WORKROOM_TEST_LEAD_SETTLE_MS`
/// (`test_hooks.rs`), for the flow check. The variable may name a file that holds them instead, which is read all through
/// the wait: a check so holds news back until it lets it go.
fn settle() -> Duration {
    let told = test_hook!("WORKROOM_TEST_LEAD_SETTLE_MS").and_then(|said| {
        let ms = |text: &str| text.trim().parse().ok();
        ms(&said).or_else(|| ms(&std::fs::read_to_string(&said).ok()?))
    });
    Duration::from_millis(told.unwrap_or(20_000))
}

/// Wait for more news, as long as [`settle`] says.
fn wait_for_more() {
    let began = std::time::Instant::now();
    loop {
        let left = settle().saturating_sub(began.elapsed());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(if cfg!(debug_assertions) {
            left.min(Duration::from_millis(50))
        } else {
            left
        });
    }
}

/// What Workroom's MCP server says of the coordinator's tools at `initialize`.
pub(super) const INSTRUCTIONS: &str = "project_status shows where the project's tasks stand in short, and the \
agents, workflows and goals a task can be given; task_summary gives one task's summary; start_task starts (or \
proposes, when you may only propose) a task in the project you coordinate; restart_task starts a task you started \
again when it has stopped; send_back_task sends one that is ready back with what is wrong (both are refused when you \
may only propose); and end_task closes a task \
you started, once its answer is all there was and no file changed.";

/// The coordinator's own tools, as `tools/list` gives them. `start_task` says what it does: starts, or proposes.
pub(super) fn lead_tools(may_make: bool) -> Vec<Value> {
    let start = if may_make {
        format!("Make a task in the project you coordinate and start it: its own agent does the work, in a sandbox of its own, on a branch of its own. You may start at most {MAX_MADE_PER_TURN} in one turn and have {MAX_MADE_OPEN} you started open at once. Give it everything its agent needs to know: it has not seen this conversation.")
    } else {
        "Propose a task in the project you coordinate: the person sees it in Needs you and starts it or dismisses it; nothing starts by itself. Give it everything its agent needs to know: it would not see this conversation.".to_string()
    };
    let refused = if may_make {
        ""
    } else {
        "Refused now, as you may only propose: starting work is the person's choice in this project, so tell them what the task needs. Where they let you start tasks: "
    };
    vec![
        json!({
            "name": "project_status",
            "description": "Where the project you coordinate stands: each open task (number, title, where it stands as the person's page says it, step, whose it is, its check, who pressed Finish and where that stands, here and online, that it was sent back since you last heard of it, the files it changes, its agent's last words, cut short) and the tasks that ended in the last three days, with the proposals that wait for the person; then the named agents, workflows and goals start_task takes, by id. Never a task's whole conversation: task_summary gives one task's summary.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        }),
        json!({
            "name": "task_summary",
            "description": format!("One task's summary: where it stands now, what was asked, its agent's last reply and the files it changed, {} KB at a time; a longer one says where to read on. To give a summary to a new task you need not read or repeat it: start_task's summaries hands it on whole.", MAX_SUMMARY / 1000),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": {"type": "integer", "description": "the task's number, from project_status"},
                    "from": {"type": "integer", "minimum": 0, "description": "the byte to read on from, as the part before said"},
                },
                "required": ["task"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "start_task",
            "description": start,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": {"type": "string", "description": "a short title, one line"},
                    "prompt": {"type": "string", "description": "what the task's agent should do"},
                    "agent": {"type": "string", "description": "a named agent to run it as, by its id in project_status; leave it out for what project_status says the project's tasks get. A step of a workflow that names an agent runs as that one"},
                    "no_named_agent": {"type": "boolean", "description": "true: no named agent, but the project's own agent, also where the project's workspace gives its tasks a named one"},
                    "workflow": {"type": "string", "description": "the workflow it goes through, by its id in project_status; leave it out for what project_status says the project's tasks get"},
                    "goal": {"type": "string", "description": "the goal it is in, by its id in project_status"},
                    "summaries": {"type": "array", "items": {"type": "integer"}, "maxItems": lead_choices::MAX_HANDED, "description": "numbers of tasks of the project whose summaries its agent is given, whole, as files with the prompt: hand a report on this way, do not retype it"},
                    "after": {"type": "array", "items": {"type": "integer"}, "maxItems": starts_after::MAX_AFTER, "description": "numbers of tasks of the project that must be finished first: it is made now, starts by itself once their work is in the project, and has that work in its copy. For work that builds on theirs or changes the same files"},
                    "changes": {"type": "array", "items": {"type": "string"}, "maxItems": named_files::MAX_CHANGES, "description": "the files or folders of the project it is expected to change, when you know them: the answer names the open tasks that change the same"},
                },
                "required": ["title", "prompt"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "restart_task",
            "description": format!("{refused}Start a task you started yourself again after it stopped: its agent's turn failed, was cut or gave no outcome, or the agent of its workflow's step could not start. It goes on in the step it is in, as the agent it has. Refused for a task you did not start, one a script or somebody else has taken up since, one that never began on the built-in workflow, one the person stopped, and one that waits for the person's answer or decision. A task that waits for a limit or for room starts by itself. A task is started again or sent back at most {MAX_AGAIN} times in all; then it is left to the person."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": {"type": "integer", "description": "the task's number, from project_status"},
                    "message": {"type": "string", "description": "what its agent is to know or do differently this time, up to 4000 characters. It is your word, not the person's"},
                },
                "required": ["task", "message"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "send_back_task",
            "description": format!("{refused}Send a task you started yourself back when it is ready for the person but something still has to change. It goes to the step whose agent did the work, then through reading and checks again, and is ready again after that. Refused for a task you did not start, one a script or somebody else has taken up since, and once the person has finished it or its work is online in a pull request: tell the person what is wrong then. A task is started again or sent back at most {MAX_AGAIN} times in all; then it is left to the person."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": {"type": "integer", "description": "the task's number, from project_status"},
                    "message": {"type": "string", "description": "what is wrong and what has to change, up to 4000 characters. It is your word, not the person's"},
                },
                "required": ["task", "message"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "end_task",
            "description": "Close a task you started yourself whose answer was all there was to it, once you have read it: it changed no file, so there is nothing to finish. Refused for a task you did not start, and for one that changed any file: that one is the person's to finish. Its conversation stays, and a message from the person opens it again.",
            "inputSchema": {
                "type": "object",
                "properties": {"task": {"type": "integer", "description": "the task's number, from project_status"}},
                "required": ["task"],
                "additionalProperties": false,
            },
        }),
    ]
}

/// What the coordinator is told besides the usual note, instead of a quick chat's.
fn lead_words(name: &str, may_make: bool, wakes: i64, instructions: &str) -> String {
    let start = if may_make {
        "start_task makes a task in the project and starts it"
    } else {
        "start_task proposes a task to the person, who starts it or not (you may only propose)"
    };
    let again = if may_make {
        format!("restart_task starts a task you started again when it has stopped by itself, and send_back_task sends one you started that is ready back with what is wrong (do these yourself rather than ask the person to open the task, at most {MAX_AGAIN} times a task)")
    } else {
        "restart_task and send_back_task are refused, also for a task you started before: starting work is the person's choice here, so tell them which task stopped or what is wrong with one that is ready".to_string()
    };
    let mut text = format!(
        "You are the coordinator of the project {name:?}, set up by the person in Workroom. You do not do the \
project's work yourself: its tasks do, each with an agent, a sandbox and a branch of its own. Your working folder \
is a scratch folder of this conversation's; to read the project's files, ask for its folder with ask_for_folder. \
Your tools, on the server workroom: project_status shows where every task of the project stands, in short, and the \
named agents, workflows and goals there are; task_summary gives one task's summary; {start}, as one of those agents, \
on one of those workflows, with other tasks' summaries handed on, when you say so; end_task closes a task you \
started once you have read its answer and it changed no file (do so: else it waits for the person); {again}; list_peers and send_message reach the agents of the project's \
tasks (needs_reply starts an idle one), and they can message you. Workroom starts you with news of the project \
(marked as Workroom's) when a task you started ends, ends a turn, fails, waits for the person or has a failed check its \
agent was not sent, when a task you messaged has done so with your message, and when a task nobody looks after needs \
the person: at most {wakes} times a day, and never when nothing changed since you last looked. Other news is kept, and \
you are given it with your next turn. A check that passes is not news: project_status says how it stands. The news, \
project_status and task_summary say where a task stands now and whose it is. Tell the person to finish a task only when \
it is theirs or yours and nobody has pressed Finish: never one whose Finish is under way, that is online, or that a \
script or somebody else drives with the task command, who finishes it themselves. Where it says that something is not \
known, say so too. Read summaries, not whole conversations. Nothing you say approves anything: you cannot answer a permission request or a \
question of a task, take a step that waits for the person, start a task the person stopped, merge, finish or discard a \
task, close one that changed a file, or change a workflow, a rule or a setting; say in your reply \
what needs the person. Keep replies short: the person reads this conversation. When news needs nothing from you, \
say so in one line and stop."
    );
    if !instructions.trim().is_empty() {
        text.push_str(&format!(
            "\n\nThe person's instructions for every task of the project {name:?}, which you follow too:\n\n{}",
            instructions.trim()
        ));
    }
    text
}

/// How a task's latest check stands, in words for the coordinator (`Engine::last_check`); empty when it had none.
pub(super) fn check_words(check: &Value) -> String {
    let mut out = match check["state"].as_str() {
        Some("running") => return "its check is running".into(),
        Some(state) => format!("its check {}", check::ended(state)),
        None => return String::new(),
    };
    if check["current"] != json!(true) {
        out.push_str(" on earlier work, not on what is there now");
    }
    let why = check["why"].as_str().unwrap_or("").trim();
    if check["state"] != "passed" && !why.is_empty() {
        out.push_str(&format!(" ({})", clip(&why.replace('\n', " "), 200)));
    }
    out
}

impl Engine {
    /// The project a task coordinates, when it is the conversation of a project's coordinator that is on.
    pub(super) fn lead_project(&self, task_id: i64) -> Option<Value> {
        let task = self.row("tasks", task_id).ok()?;
        let project_id = task["lead_of"].as_i64().filter(|p| *p != 0)?;
        let project = self.row("projects", project_id).ok()?;
        (project["lead_on"] == json!(1) && project["lead_task"].as_i64() == Some(task_id))
            .then_some(project)
    }

    /// Is this task the conversation of a project's coordinator that is on?
    pub(super) fn is_lead(&self, task_id: i64) -> bool {
        self.lead_project(task_id).is_some()
    }

    /// A project's coordinator, when it is on and its conversation is there and not discarded.
    pub(super) fn project_lead(&self, project_id: i64) -> Option<i64> {
        let project = self.row("projects", project_id).ok()?;
        if project["lead_on"] != json!(1) {
            return None;
        }
        let lead = project["lead_task"].as_i64().filter(|t| *t != 0)?;
        let task = self.row("tasks", lead).ok()?;
        (!TaskState::is_closed(&task) && task["lead_of"].as_i64() == Some(project_id))
            .then_some(lead)
    }

    /// The coordinator's note, for its agent's system prompt: instead of a quick chat's.
    pub(super) fn lead_note(&self, task_id: i64) -> Option<String> {
        let project = self.lead_project(task_id)?;
        Some(lead_words(
            project["name"].as_str().unwrap_or(""),
            may_make(&project),
            project["lead_wakes"].as_i64().unwrap_or(LEAD_WAKES),
            project["instructions"].as_str().unwrap_or(""),
        ))
    }

    /// `POST /api/projects/N/coordinator`: `{"on": bool, "agent": ID, "may": "make"|"propose", "wakes": N,
    /// "new": bool}`, each optional. Turned on the first time (or with `new`, or after its conversation was
    /// discarded), the coordinator's conversation is made and started, asked how the project stands.
    pub fn set_coordinator(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "quick chats have no coordinator"));
        }
        let org = self.org_of_project(&project);
        let on = match &body["on"] {
            Value::Null => project["lead_on"] == json!(1),
            Value::Bool(b) => *b,
            _ => return Err(no(400, "on is true or false")),
        };
        let agent = match &body["agent"] {
            Value::Null => project["lead_agent"].as_str().unwrap_or("").to_string(),
            Value::String(s) => s.trim().to_string(),
            _ => {
                return Err(no(
                    400,
                    "agent is a named agent's id, or empty for the project's own agent",
                ))
            }
        };
        if !agent.is_empty() {
            super::agents_page::named_agent(&org, &agent)?;
        }
        let may = match &body["may"] {
            Value::Null if may_make(&project) => "make",
            Value::Null => "propose",
            Value::String(s) if s == "make" || s == "propose" => s.as_str(),
            _ => {
                return Err(no(
                    400,
                    "may is make (it starts tasks itself) or propose (you start them)",
                ))
            }
        };
        let wakes = match &body["wakes"] {
            Value::Null => project["lead_wakes"].as_i64().unwrap_or(LEAD_WAKES),
            v => v
                .as_i64()
                .filter(|n| (1..=MAX_LEAD_WAKES).contains(n))
                .ok_or_else(|| {
                    no(
                        400,
                        format!(
                            "wakes is how often a day news may start it: 1 to {MAX_LEAD_WAKES}"
                        ),
                    )
                })?,
        };
        let fresh = body["new"] == json!(true);
        // Its conversation: kept while it is there, made again when asked or when it was discarded.
        let old = project["lead_task"].as_i64().unwrap_or(0);
        let usable = old != 0
            && self.row("tasks", old).is_ok_and(|t| {
                !TaskState::is_closed(&t) && t["lead_of"].as_i64() == Some(project_id)
            });
        // Turned on again, the project may have moved since: its conversation goes on only as an agent that is for the project.
        let begins = on && project["lead_on"] != json!(1);
        let stale = begins
            && usable
            && self.row("tasks", old).is_ok_and(|t| {
                let its = t["named_agent"].as_str().unwrap_or("");
                super::agents_page::named_agent(&org, its)
                    .is_ok_and(|a| self.may_be_used(&Put::agent(&a), &project).is_err())
            });
        let make = on && (fresh || !usable || stale);
        // While it is on, the agent it has already goes on, wherever its file says it is for by now; one that begins must be
        // for this project.
        // The agent is not given to another workspace between this look and the write (`given.rs`).
        let files = lock(&super::agents_page::SAVING_ORG_FILES);
        if !agent.is_empty() && (make || begins || project["lead_agent"] != agent.as_str()) {
            self.agent_for_project(&project, &agent)?;
        }
        if make {
            // A new conversation needs the person's consent, as any agent's start does: asked before anything changes.
            self.require_consent()?;
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET lead_on = ?1, lead_agent = ?2, lead_may = ?3, lead_wakes = ?4 WHERE id = ?5",
                params![on as i64, agent, may, wakes, project_id],
            )
        })?;
        drop(files);
        let mut started = Value::Null;
        let mut task = old;
        if make {
            if usable {
                // The old conversation goes on as a quick chat of its own; the project has a new coordinator.
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET lead_of = 0 WHERE id = ?1",
                        params![old],
                    )
                });
            }
            let (id, s) = self.make_lead(project_id, &org, &agent)?;
            task = id;
            started = s;
        }
        let mut detail = json!({"project": project_id, "name": project["name"], "on": on, "agent": agent, "may": may,
                   "wakes": wakes, "task": task, "new": make});
        // What a new one is told of its workspace: its `task.create` was written before it was the project's.
        if let Some(t) = self.task(task).ok().filter(|_| make) {
            if !t.workspace_notes.is_empty() {
                detail["workspace_notes"] =
                    json!({"name": t.workspace_name, "notes": t.workspace_notes});
            }
        }
        self.happened(
            "person",
            "lead.set",
            &format!("project/{project_id}"),
            detail,
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(
            json!({"ok": true, "project": self.row("projects", project_id)?, "task": task, "started": started}),
        )
    }

    /// Make the coordinator's conversation and start it: a quick chat of the project's organization, as the named
    /// agent chosen, asked first how the project stands. Gives its number and whether it started (true, or why not).
    fn make_lead(self: &Arc<Self>, project_id: i64, org: &str, agent: &str) -> R<(i64, Value)> {
        let project = self.row("projects", project_id)?;
        let name = project["name"].as_str().unwrap_or("").to_string();
        let mut body = json!({
            "project_id": self.chats_project()?,
            "chat": true,
            "org": org,
            "title": format!("Coordinator of {name}"),
            "prompt": format!("You now coordinate the project {name:?}. Look at where it stands (project_status) and \
                tell me in a few lines what is open and what you would do next. Start nothing yet."),
        });
        if !agent.is_empty() {
            body["agent"] = json!(agent);
        }
        let made = self.create_task(&body)?;
        let id = made["id"].as_i64().unwrap_or(0);
        // A quick chat is in no workspace: this one speaks for the project, so it is told what the project's tasks are.
        let (workspace, notes) = self.workspace_told(project.folder());
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET lead_of = ?1, workspace_name = ?3, workspace_notes = ?4 WHERE id = ?2",
                params![project_id, id, workspace, notes],
            )?;
            db::exec(
                c,
                "UPDATE projects SET lead_task = ?1, lead_seen = '' WHERE id = ?2",
                params![id, project_id],
            )
        })?;
        let started = match self.start_task(id) {
            Ok(_) => json!(true),
            Err(e) => json!(e.text),
        };
        Ok((id, started))
    }

    /// A call of one of the coordinator's own tools. Refused once it is no longer the coordinator of an open project.
    pub(super) fn lead_call(
        self: &Arc<Self>,
        task_id: i64,
        turn_id: i64,
        name: &str,
        args: &Value,
    ) -> R<String> {
        let Some(project) = self.lead_project(task_id) else {
            return Err(no(
                404,
                format!("there is no tool {name:?} here: you coordinate no project now"),
            ));
        };
        let project_id = project["id"].as_i64().unwrap_or(0);
        match name {
            "project_status" => {
                let text = self.project_status(&project, task_id);
                // What it read is what it has seen: news of nothing newer than this starts it no more.
                let seen = self.lead_digest(project_id);
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE projects SET lead_seen = ?1, lead_read_ts = ?3 WHERE id = ?2",
                        params![seen, project_id, now()],
                    )
                });
                Ok(text)
            }
            "task_summary" => {
                let id = args["task"]
                    .as_i64()
                    .ok_or_else(|| no(400, "task: the task's number"))?;
                let from = match &args["from"] {
                    Value::Null => 0,
                    v => v
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or_else(|| no(400, "from: the byte to read on from"))?,
                };
                let task = self.lead_reads(project_id, id)?;
                let text = match self.not_shown_yet(&task) {
                    Some(said) => said,
                    None => self.task_summary(id)?.text,
                };
                let part = lead_choices::part(&text, from, MAX_SUMMARY)?;
                if from > 0 {
                    return Ok(part);
                }
                let stands = self.stands_now(&task, task_id, self.lead_heard(task_id, id, &[]));
                Ok(format!("Where it stands now: {stands}.\n\n{part}"))
            }
            "end_task" => self.lead_end(project_id, task_id, turn_id, args),
            "restart_task" | "send_back_task" => {
                self.lead_goes_on(&project, (task_id, turn_id), args, name == "send_back_task")
            }
            "start_task" => {
                // Looked at before the task is one of them.
                let will = named_files::expected(&args["changes"])?;
                let same = self.overlap_words(&project, &will, &args["after"]);
                let said = self.lead_start(&project, task_id, turn_id, args)?;
                Ok(format!("{said}{same}"))
            }
            _ => Err(no(404, format!("there is no tool {name:?} here"))),
        }
    }

    /// `end_task`: a task this coordinator made itself, closed when it changed no file (`done.rs`).
    fn lead_end(&self, project_id: i64, lead: i64, turn_id: i64, args: &Value) -> R<String> {
        let id = args["task"]
            .as_i64()
            .ok_or_else(|| no(400, "task: the task's number"))?;
        let task = self.lead_task(project_id, id)?;
        if task["source"].as_str() != Some(format!("lead:{lead}").as_str()) {
            return Err(no(
                403,
                "you did not start this task, so it is not yours to close: tell the person",
            ));
        }
        // The person wrote to it, or was given it, or somebody else drives it since: the next move on it is not this
        // coordinator's any more. A message of the coordinator's to it takes it back (`maker_wrote`).
        if maker_of(&task) != Maker::Coordinator(lead) {
            return Err(no(
                403,
                "somebody else has taken this task up since you started it, so it is not yours to close now: tell the person",
            ));
        }
        let principal = format!("turn:{turn_id}");
        acting::with_principal(&principal, || {
            self.mark_done(id, &self.agent_actor(lead), json!({}))
        })?;
        Ok(format!(
            "Closed task {id} \u{201c}{}\u{201d}: it changed no file, so there was nothing to bring in.",
            task["title"].as_str().unwrap_or("")
        ))
    }

    /// `restart_task` and `send_back_task`, for a task this coordinator made itself, where it may start work. Whether the
    /// task may go on is looked at where it is made to (`actions/by_lead.rs`).
    fn lead_goes_on(
        self: &Arc<Self>,
        project: &Value,
        (lead, turn): (i64, i64),
        args: &Value,
        back: bool,
    ) -> R<String> {
        let id = args["task"]
            .as_i64()
            .ok_or_else(|| no(400, "task: the task's number"))?;
        let text = agent::guards::redact(args["message"].as_str().unwrap_or("").trim());
        if text.is_empty() || text.chars().count() > MAX_AGAIN_TEXT {
            return Err(no(
                400,
                format!(
                    "message: what the task's agent is to know, 1 to {MAX_AGAIN_TEXT} characters"
                ),
            ));
        }
        // As the setting stands now, whatever it was when the task was started.
        if !may_make(project) {
            return Err(no(
                403,
                "you may only propose in this project: starting work is the person's choice here, so tell them what this task needs",
            ));
        }
        let task = self.lead_reads(project["id"].as_i64().unwrap_or(0), id)?;
        if task["source"].as_str() != Some(format!("lead:{lead}").as_str()) {
            return Err(no(
                403,
                "you did not start this task, so it is not yours to start again or send back: tell the person",
            ));
        }
        // As `lead_end`, but that one the person only wrote to may go on. `handed`: a driver gave it to the person, who
        // has not written to it since.
        if matches!(maker_of(&task), Maker::Command(_)) || task["handed"] != "" {
            return Err(no(
                403,
                "somebody else has taken this task up since you started it, so it is not yours to start again or send back now: tell the person",
            ));
        }
        let ask = Again {
            task: id,
            lead,
            turn,
            text: &text,
            back,
        };
        acting::with_principal(&format!("turn:{turn}"), || PutsBack::lead_again(self, &ask))
    }

    /// How often a coordinator has started the task again or sent it back, also where its agent did not begin then.
    pub(super) fn lead_agains(&self, task_id: i64) -> i64 {
        self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM messages WHERE to_task = ?1 AND from_actor IN (?2, ?3)",
                params![task_id, RESTARTS, SENDS_BACK],
            )
        })
        .ok()
        .flatten()
        .map_or(MAX_AGAIN, |r| r["n"].as_i64().unwrap_or(MAX_AGAIN))
    }

    /// `start_task`: made in the project and started, by the coordinator; or proposed, when it may only propose.
    fn lead_start(
        self: &Arc<Self>,
        project: &Value,
        lead: i64,
        turn_id: i64,
        args: &Value,
    ) -> R<String> {
        let project_id = project["id"].as_i64().unwrap_or(0);
        let text = |k: &str| args[k].as_str().unwrap_or("").trim().to_string();
        let (title, prompt) = (text("title"), text("prompt"));
        let chosen = self.lead_chosen(project, args)?;
        if !may_make(project) {
            return self.propose(
                lead,
                turn_id,
                &json!({"title": title, "prompt": prompt, "project": project["name"]}),
                Some((project_id, &chosen)),
            );
        }
        if title.is_empty() || title.contains('\n') || title.chars().count() > 200 {
            return Err(no(400, "title: one line of 1 to 200 characters"));
        }
        if prompt.is_empty() || prompt.chars().count() > 16_000 {
            return Err(no(400, "prompt: 1 to 16000 characters"));
        }
        let source = format!("lead:{lead}");
        let since = self
            .turn(turn_id)
            .map(|t| t.started_ts)
            .unwrap_or_else(|_| now());
        let (this_turn, open) = self.db(|c| {
            let n = |row: Option<Value>| row.and_then(|r| r["n"].as_i64()).unwrap_or(0);
            Ok((
                n(db::one(c, "SELECT COUNT(*) AS n FROM seen_tasks WHERE source = ?1 AND created_ts >= ?2", params![source, since])?),
                n(db::one(c, "SELECT COUNT(*) AS n FROM seen_tasks WHERE source = ?1 AND state NOT IN ('merged', 'done', 'discarded')", params![source])?),
            ))
        })?;
        if this_turn >= MAX_MADE_PER_TURN {
            return Err(no(
                429,
                format!("one turn starts at most {MAX_MADE_PER_TURN} tasks"),
            ));
        }
        if open >= MAX_MADE_OPEN {
            return Err(no(
                429,
                format!("{MAX_MADE_OPEN} tasks you started are open already: let some end first, or tell the person"),
            ));
        }
        let actor = self.agent_actor(lead);
        let principal = format!("turn:{turn_id}");
        let (body, referred) = self.with_chosen(
            json!({"project_id": project_id, "title": title, "prompt": prompt}),
            &chosen,
        )?;
        let made = self.create_task_by(
            &body,
            &actor,
            Some(new_task::Made {
                parent: 0,
                for_task: lead,
                principal: &principal,
                source: &source,
                by: "lead",
                hold: None,
            }),
        )?;
        let id = made["id"].as_i64().unwrap_or(0);
        self.note_referred(id, &actor, &referred);
        if chosen["after"].is_array() {
            self.emit(
                lead,
                0,
                "note",
                json!({"text": format!("Made the task “{title}” in {}. It starts by itself after others.", project["name"].as_str().unwrap_or("")), "task": id}),
            );
            let waits = self
                .waits_view(&Default::default())
                .remove(&id)
                .unwrap_or(Value::Null);
            return Ok(format!(
                "Made task {id} \u{201c}{title}\u{201d}. {}. It starts by itself, so do not start it again. You hear when its turn ends, or when it cannot start.",
                line_words(&waits, "What it waited for is finished")
            ));
        }
        let started = acting::with_principal(&principal, || self.start_made(id, &actor));
        // Its workflow has no room for it yet, or begins nothing new (`actions/room.rs`).
        let held = self
            .row("tasks", id)
            .is_ok_and(|t| task_facts::waits_for_room(&t));
        // The workflow's first step does something else first (it asks the person, say), and no agent runs yet.
        let agent_later = started.as_ref().is_ok_and(|v| {
            v["workflow"]["step"]["starts"] == false
                && v["turns"].as_array().is_some_and(Vec::is_empty)
                && !v["task"]["line"].is_object()
                && v["task"]["starts_after_restart"] != true
        });
        // Its first step's agent rests: the step has only begun by now, and its turn comes into the line in a moment.
        let rests = started.as_ref().ok().and_then(|v| {
            let (step, sha) = (&v["workflow"]["step"], v["workflow"]["sha"].as_str()?);
            let its_project = self.project(project_id).ok()?;
            let steps = self.step_accounts(sha, &self.org_of_task(id), its_project.folder());
            let its = steps.iter().find(|s| s["step"] == step["id"]);
            let own = its.and_then(|s| s["account"].as_str());
            let own = own.map_or_else(|| self.agent_id(id), String::from);
            (step["starts"] == true).then(|| self.first_reset(id, own, true))?
        });
        let project = project["name"].as_str().unwrap_or("");
        let said = if rests.is_some() {
            format!("Made the task “{title}” in {project}. It starts by itself once its account's limit has reset.")
        } else if held {
            format!("Made the task “{title}” in {project}. It starts by itself when its workflow has room.")
        } else if agent_later {
            format!("Made the task “{title}” in {project}. Its workflow has begun.")
        } else {
            format!("Started the task “{title}” in {project}.")
        };
        self.emit(lead, 0, "note", json!({"text": said, "task": id}));
        Ok(match started {
            Ok(view) if view["task"]["line"].is_object() => format!(
                "Made task {id} \u{201c}{title}\u{201d}. {}: {}. That is no error: it starts by itself {}, so do not start it again. You hear when its turn ends.",
                view["task"]["line"]["words"].as_str().unwrap_or(""),
                view["task"]["line"]["why"].as_str().unwrap_or("").trim_end_matches('.'),
                if view["task"]["line"]["for"] == "kept" { "then" } else { "when there is room" }
            ),
            Ok(_) if rests.is_some() => format!(
                "Made task {id} \u{201c}{title}\u{201d}. Its account rests until {} after its usage limit, and its next turn starts by itself then. That is no error, so do not start it again. You hear when its turn ends.",
                rest::when(rests.map_or(0, |r| r.1))
            ),
            Ok(view) if view["task"]["starts_after_restart"] == true => format!(
                "Made task {id} \u{201c}{title}\u{201d}. Workroom waits to restart: the task starts by itself once it has, so do not start it again. You hear when its turn ends."
            ),
            Ok(view) if agent_later => format!(
                "Made task {id} \u{201c}{title}\u{201d}. Its workflow has begun in the step “{}”, which starts no agent. Its agent starts in a later step, so do not start it again. You hear when its turn ends.",
                view["workflow"]["step"]["name"].as_str().unwrap_or("")
            ),
            Ok(_) => format!("Made task {id} \u{201c}{title}\u{201d} and started it. You hear when its turn ends."),
            Err(e) => format!("Made task {id} \u{201c}{title}\u{201d}, but it could not start: {}. The person can start it from the task.", e.text),
        })
    }

    /// What `project_status` says: the open tasks and those that ended lately, each in a line or two.
    fn project_status(&self, project: &Value, lead: i64) -> String {
        let project_id = project["id"].as_i64().unwrap_or(0);
        let since = now() - STATUS_ENDED;
        let (rows, said, proposals) = self
            .db(|c| {
                Ok((
                    db::rows(
                        c,
                        "SELECT * FROM seen_tasks WHERE project_id = ?1 AND (state NOT IN ('merged', 'done', 'discarded') \
                         OR id IN (SELECT task_id FROM events WHERE kind = 'state' AND ts >= ?2)) ORDER BY id DESC",
                        params![project_id, since],
                    )?,
                    db::rows(
                        c,
                        "SELECT task_id, data FROM events WHERE id IN (SELECT MAX(e.id) FROM events e JOIN seen_tasks t ON \
                         t.id = e.task_id WHERE t.project_id = ?1 AND e.kind = 'say' GROUP BY e.task_id)",
                        params![project_id],
                    )?,
                    db::rows(
                        c,
                        "SELECT id, title FROM proposals WHERE state = 'open' AND project_id = ?1 ORDER BY id",
                        params![project_id],
                    )?,
                ))
            })
            .unwrap_or_default();
        let last_said: HashMap<i64, String> = said
            .into_iter()
            .map(|r| {
                let data: Value = r["data"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(Value::Null);
                (
                    r["task_id"].as_i64().unwrap_or(0),
                    data["text"].as_str().unwrap_or("").trim().to_string(),
                )
            })
            .collect();
        let (mut open, mut ended) = (Vec::new(), Vec::new());
        let in_line = self.waits_view(&waits::HoldsAll::default());
        let changes = self.who_changes_what(project_id);
        let attempts = self.open_attempts().unwrap_or_default();
        let shown = |t: &&Value| !attempts.contains(&t["id"].as_i64().unwrap_or(0));
        for t in rows.iter().filter(shown).take(MAX_STATUS) {
            let id = t["id"].as_i64().unwrap_or(0);
            let done = self.has_ended(t);
            let mut line = format!(
                "- {id} {}: {}",
                quoted(&self.title_for_agents(t)),
                self.stands_now(t, lead, self.lead_heard(lead, id, &[]))
            );
            if let Some(l) = in_line.get(&id).filter(|l| l["for"] == "after") {
                line.push_str(&format!("; {}", line_words(l, "")));
            } else if let Some(pause) = self
                .paused_in_line(id)
                .or_else(|| self.paused_on(t, false).filter(|_| !done))
            {
                line.push_str(&format!(
                    "; paused: the person has paused its agent, {}, and nothing starts as it until they start it again",
                    pause.name
                ));
            } else if let Some(l) = in_line.get(&id) {
                line.push_str(&format!(
                    "; {} ({}); it starts by itself",
                    l["words"].as_str().unwrap_or(""),
                    l["why"].as_str().unwrap_or("")
                ));
            }
            line.push_str(&Self::changes_words(changes.get(&id)));
            if let Some(s) = last_said.get(&id).filter(|s| !s.is_empty()) {
                line.push_str(&format!(
                    "\n  Its agent said last: {}",
                    quoted(&clip(s, STATUS_SAID))
                ));
            }
            if done {
                ended.push(line);
            } else {
                open.push(line);
            }
        }
        let name = project["name"].as_str().unwrap_or("");
        let wakes = project["lead_wakes"].as_i64().unwrap_or(LEAD_WAKES);
        let mut out = format!(
            "The project {name:?}. You {}. News started you {} of {wakes} times in the last day.\n",
            if may_make(project) {
                "may start tasks"
            } else {
                "propose tasks; the person starts them"
            },
            self.lead_wakes_used(lead),
        );
        out.push_str(&format!("\nOpen tasks ({}):\n", open.len()));
        out.push_str(if open.is_empty() { "None.\n" } else { "" });
        for l in &open {
            out.push_str(l);
            out.push('\n');
        }
        out.push_str(&format!(
            "\nEnded in the last three days ({}):\n",
            ended.len()
        ));
        out.push_str(if ended.is_empty() { "None.\n" } else { "" });
        for l in &ended {
            out.push_str(l);
            out.push('\n');
        }
        if rows.len() > MAX_STATUS {
            out.push_str(&format!(
                "\n({} more not shown: the newest {MAX_STATUS} are.)\n",
                rows.len() - MAX_STATUS
            ));
        }
        if !proposals.is_empty() {
            let list: Vec<String> = proposals
                .iter()
                .map(|p| {
                    format!(
                        "#{} \u{201c}{}\u{201d}",
                        p["id"],
                        p["title"].as_str().unwrap_or("")
                    )
                })
                .collect();
            out.push_str(&format!(
                "\nProposals waiting for the person: {}.\n",
                list.join(", ")
            ));
        }
        out.push_str(&self.lead_choices(project));
        out
    }

    /// How often news started the coordinator in the last day.
    fn lead_wakes_used(&self, lead: i64) -> i64 {
        self.db(|c| at_once::lead_wakes_in(c, Some(lead), now()))
            .ok()
            .and_then(|m| m.get(&lead).copied())
            .unwrap_or(0)
    }

    /// The look a start by news is: where the project stands now, to be kept as what the coordinator has seen once it
    /// has that news ([`Engine::lead_looked`]), and never before.
    pub(super) fn lead_look(&self, lead: i64) -> Option<Look> {
        let project = self.lead_project(lead)?;
        let project_id = project["id"].as_i64()?;
        Some(Look {
            project_id,
            before: project["lead_seen"].as_str().unwrap_or("").to_string(),
            now: self.lead_digest(project_id),
        })
    }

    /// When the coordinator last heard of the task: from news that names it, but for the messages `now` that are being
    /// told, or as it read where all tasks stand. 0: never.
    fn lead_heard(&self, lead: i64, task_id: i64, now: &[i64]) -> i64 {
        let told = self.db(|c| {
            db::rows(
                c,
                "SELECT id, delivered_ts AS ts FROM messages WHERE to_task = ?1 AND state = 'delivered' \
                 AND from_actor IN (?2, ?3, ?4) AND text LIKE '%- Task ' || ?5 || ' \u{201c}%' \
                 UNION ALL SELECT 0, lead_read_ts FROM projects WHERE lead_task = ?1",
                params![lead, NEWS, NEWS_WAITS, NEWS_KEPT, task_id],
            )
        });
        told.unwrap_or_default()
            .iter()
            .filter(|m| !now.contains(&m["id"].as_i64().unwrap_or(0)))
            .filter_map(|m| m["ts"].as_i64())
            .max()
            .unwrap_or(0)
    }

    /// News as its coordinator is told it: what happened, then where each of its tasks stands at this moment, which may
    /// have changed while the news waited. `now`: the messages told together.
    pub(super) fn news_told(&self, message: &Value, now: &[i64]) -> String {
        let text = message["text"].as_str().unwrap_or("");
        let lead = message["to_task"].as_i64().unwrap_or(0);
        let tasks = tasks_in(text);
        let stand: Vec<String> = tasks
            .iter()
            .take(MAX_STANDS)
            .filter_map(|id| {
                let task = self.row("tasks", *id).ok()?;
                let said = self.stands_now(&task, lead, self.lead_heard(lead, *id, now));
                Some(format!("- Task {id}: {said}"))
            })
            .collect();
        if stand.is_empty() {
            return text.to_string();
        }
        let more = match tasks.len().saturating_sub(MAX_STANDS) {
            0 => String::new(),
            n => format!("\n- project_status says it of {n} more."),
        };
        format!(
            "{text}\n\nWhere these tasks stand now:\n{}{more}",
            stand.join("\n")
        )
    }

    /// News started the coordinator: it has seen where its project stands, and the record says that it was given the news.
    pub(super) fn lead_woke(&self, lead: i64, look: &Look, message: &Value) {
        let id = message["id"].as_i64().unwrap_or(0);
        self.lead_looked(look, id);
        self.happened(
            "workroom",
            "lead.wake",
            &subject(lead),
            json!({"project": look.project_id, "message": id, "sha256": ledger::hex::sha256_hex(message["text"].as_str().unwrap_or(""))}),
        );
    }

    /// The coordinator was given the news `message`: the look is what it has seen, unless it has looked itself since
    /// (`project_status`). News that was not given, or waits again, was no look: the next one would drop it.
    pub(super) fn lead_looked(&self, look: &Look, message: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET lead_seen = ?1 WHERE id = ?2 AND lead_seen = ?3 \
                 AND EXISTS (SELECT 1 FROM messages WHERE id = ?4 AND state = 'delivered')",
                params![look.now, look.project_id, look.before, message],
            )
        });
    }

    /// Whether news that is held (`NEWS_WAITS`) may start the coordinator now: nothing runs or starts there by itself, its
    /// project is not paused, and the account that would take the turn (`agent.fallback` too) does not rest. Until then the
    /// news stays as it is. What else refuses a start, such as a budget, is found by trying ([`REFUSED_WAITS`]).
    fn lead_is_free(&self, lead: i64) -> bool {
        !self.in_line(lead) && self.lead_could_start(lead)
    }

    /// The same, but for a place in line, which a start that comes from the line still has.
    fn lead_could_start(&self, lead: i64) -> bool {
        !self.starts_no_turns()
            && self.require_consent().is_ok()
            && self.task_held(lead).is_none()
            && self.receives(lead)
            && !self.turn_to_follow(lead)
            && matches!(self.running_session(lead), Ok(None))
            && self
                .author_session(lead)
                .is_ok_and(|s| !self.waits_for_reset(s["id"].as_i64().unwrap_or(0)))
            && (self.resting(&self.agent_id(lead)).is_none() || self.fallback_to(lead).is_some())
    }

    /// News that is held is told once the day's limit and the coordinator allow it, with nothing new having to happen:
    /// looked at with the clock, so also after a restart and for news that an older Workroom left so. News whose start was
    /// refused is tried again only after [`REFUSED_WAITS`]. News that is kept is told only where a task in it needs the
    /// person by now.
    pub(super) fn leads_tick(&self) {
        let held = self.db(|c| {
            db::rows(
                c,
                "SELECT p.id, lead_wakes, lead_seen, \
                 COALESCE(MAX(CASE WHEN m.from_actor = ?1 THEN m.id END), MAX(m.id)) AS message, MIN(m.from_actor = ?2) AS kept, \
                 group_concat(m.text, char(10)) AS text FROM projects p JOIN messages m \
                 ON m.to_task = p.lead_task WHERE lead_on = 1 AND m.state = 'waiting' AND m.from_actor IN (?1, ?2) GROUP BY p.id",
                params![NEWS_WAITS, NEWS_KEPT],
            )
        });
        let refused = |message: &Value| {
            lock(&self.lead_refused)
                .get(&message.as_i64().unwrap_or(0))
                .is_some_and(|at| at.is_some_and(|at| at.elapsed() < REFUSED_WAITS))
        };
        for project in held.unwrap_or_default() {
            let project_id = project["id"].as_i64().unwrap_or(0);
            let most = project["lead_wakes"].as_i64().unwrap_or(LEAD_WAKES);
            let goes = self.project_lead(project_id).is_some_and(|lead| {
                self.lead_wakes_used(lead) < most
                    && !refused(&project["message"])
                    && self.lead_is_free(lead)
                    && project["lead_seen"].as_str() != Some(&self.lead_digest(project_id))
                    && (project["kept"] != json!(1) || self.kept_news_calls(&project))
            });
            if goes {
                self.lead_soon(project_id);
            }
        }
    }

    /// Whether the news in `text` that is kept starts the coordinator after all: a task in it needs the person, and nobody
    /// else looks after that.
    fn kept_news_calls(&self, news: &Value) -> bool {
        let tasks = tasks_in(news["text"].as_str().unwrap_or(""));
        self.one_needs_the_person(&tasks)
    }

    /// Where the project's tasks stand, as a digest: each open task's state, step, waiting asks, last turn and last
    /// check when that did not pass (one that runs or passed is not news), and the tasks that ended. The same digest means nothing the coordinator would hear of has changed.
    pub(super) fn lead_digest(&self, project_id: i64) -> String {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id, t.state, t.step, t.flow, \
                     (SELECT COUNT(*) FROM permissions p WHERE p.task_id = t.id AND p.state = 'pending') AS asks, \
                     (SELECT MAX(u.id) || ':' || u.state FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = t.id) AS turn, \
                     (SELECT c.id FROM checks c WHERE c.id = (SELECT MAX(id) FROM checks WHERE task_id = t.id) \
                      AND c.state IN ('failed', 'error', 'unsure')) AS bad_check, \
                     (SELECT q.id FROM quick_checks q WHERE q.id = (SELECT MAX(id) FROM quick_checks WHERE task_id = t.id) \
                      AND q.state IN ('found', 'error', 'unsure')) AS bad_quick \
                     FROM seen_tasks t WHERE t.project_id = ?1 AND t.state != 'discarded' ORDER BY t.id",
                    params![project_id],
                )
            })
            .unwrap_or_default();
        let text: Vec<String> = rows
            .iter()
            .map(|r| {
                format!(
                    "{}|{}|{}|{}|{}|{}|{}{}",
                    r["id"],
                    r["state"],
                    r["step"],
                    r["flow"],
                    r["asks"],
                    r["turn"],
                    r["bad_check"],
                    // Nothing where there is none: a digest kept before this was read stays the same.
                    r["bad_quick"]
                        .as_i64()
                        .map_or(String::new(), |q| format!("|quick {q}"))
                )
            })
            .collect();
        ledger::hex::sha256_hex(text.join("\n"))
    }

    /// Did the coordinator start the task, or message its agent?
    fn lead_touched(&self, task: &Value, lead: i64) -> bool {
        task["source"].as_str() == Some(format!("lead:{lead}").as_str())
            || self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT id FROM messages WHERE from_task = ?1 AND to_task = ?2 LIMIT 1",
                        params![lead, task["id"].as_i64().unwrap_or(0)],
                    )
                })
                .ok()
                .flatten()
                .is_some()
    }

    /// Has the task's coordinator to do with it, so that news of it is told ([`Engine::lead_news`])?
    pub(super) fn lead_follows(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            self.project_lead(t["project_id"].as_i64().unwrap_or(0))
                .is_some_and(|lead| self.lead_touched(&t, lead))
        })
    }

    /// Whether somebody looks after the task, so that what waits on it is theirs to see: a script or a named driver of
    /// the task command; a person who made it or wrote to it; of a task another one's workflow made, whoever looks after
    /// that one. Nobody does of what a schedule or a webhook made, nor of what was given to the person.
    pub(super) fn has_a_driver(&self, task: &Value) -> bool {
        let mut task = task.clone();
        // A workflow's tasks make tasks a few deep at most.
        for _ in 0..8 {
            match maker_of(&task) {
                Maker::Command(_) => return true,
                Maker::Coordinator(_) => return false,
                Maker::Person => {
                    let source = task["source"].as_str().unwrap_or("");
                    let by_itself = task["driver"] == ""
                        && (source.starts_with("schedule:") || source.starts_with("hook:"));
                    return !by_itself && task["handed"].as_str().unwrap_or("").is_empty();
                }
                Maker::Task(parent) => match self.row("tasks", parent) {
                    Ok(made_it) => task = made_it,
                    Err(_) => return false,
                },
            }
        }
        false
    }

    /// Whether news of the task starts the coordinator at once: it started the task and no script or named driver has
    /// taken that up, or this is the answer to its message. That both change a file another task changes holds nothing up.
    fn lead_starts_for(&self, task: &Value, lead: i64, kind: &str) -> bool {
        if kind == "same_files" {
            return false;
        }
        let own = task["source"].as_str() == Some(format!("lead:{lead}").as_str());
        if own && !matches!(maker_of(task), Maker::Command(_)) {
            return true;
        }
        // The task's last turn was given a message of the coordinator's.
        kind != "ended"
            && self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT 1 FROM messages WHERE from_task = ?1 AND to_task = ?2 AND delivered_turn > 0 AND delivered_turn = \
                         (SELECT MAX(t.id) FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?2)",
                        params![lead, task["id"].as_i64().unwrap_or(0)],
                    )
                })
                .is_ok_and(|m| m.is_some())
    }

    /// News of a task, for its project's coordinator: `kind` is what happened (`ended`, or a notice's kind: `asks`,
    /// `ready`, `failed`, `interrupted`, `made`; or `check`, from `after_failed_check`, and `same_files`) and `what` the words for it.
    /// It starts the coordinator ([`Engine::lead_starts_for`]) or is kept for its next turn. Of a task the coordinator neither
    /// started nor messaged and that somebody looks after, a turn's end or a request is no news: it is theirs.
    pub(super) fn lead_news(&self, task_id: i64, kind: &str, what: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["lead_of"].as_i64().unwrap_or(0) != 0 || self.is_unkept_attempt(task_id) {
            return;
        }
        let project_id = task["project_id"].as_i64().unwrap_or(0);
        let Some(lead) = self.project_lead(project_id) else {
            return;
        };
        let theirs = matches!(kind, "ready" | "asks") && self.has_a_driver(&task);
        if !self.lead_touched(&task, lead) && (theirs || kind == "same_files") {
            return;
        }
        let starts = self.lead_starts_for(&task, lead, kind);
        // News that starts it joins what is held, which starts it too; what is kept stays apart, as it may wait longer.
        let (mark, or) = match starts {
            true => (NEWS, NEWS_WAITS),
            false => (NEWS_KEPT, NEWS_KEPT),
        };
        // A notice's words start with the task's title, which the line names already.
        let title = task["title"].as_str().unwrap_or("");
        let what = what.trim();
        let what = what
            .strip_prefix(title)
            .map(|w| w.trim_start_matches(':').trim())
            .filter(|w| !w.is_empty())
            .unwrap_or(what);
        // Of an item the person has not let in, only that it is there.
        let what = match (self.not_let_in(&task), TaskState::is_closed(&task)) {
            (false, _) => what,
            (true, false) => "it waits for the person",
            (true, true) => "it is closed, and was never let in",
        };
        let title = quoted(&self.title_for_agents(&task));
        let line = format!("- Task {task_id} {title}: {what}");
        let line = clip(&line.replace('\n', " "), 600);
        let added = self.db(|c| {
            let waiting = db::one(
                c,
                "SELECT id, text FROM messages WHERE to_task = ?1 AND state = 'waiting' AND from_actor IN (?2, ?3) \
                 ORDER BY id DESC LIMIT 1",
                params![lead, mark, or],
            )?;
            match waiting {
                Some(m) => {
                    let text = gathered(m["text"].as_str().unwrap_or(""), &line, task_id);
                    db::exec(
                        c,
                        "UPDATE messages SET text = ?1 WHERE id = ?2",
                        params![text, m["id"].as_i64().unwrap_or(0)],
                    )?;
                    Ok(m["id"].as_i64().unwrap_or(0))
                }
                None => {
                    let row = json!({"from_task": lead, "from_turn": 0, "from_actor": mark, "from_name": "Workroom",
                        "to_task": lead, "text": format!("What happened in the project since you last heard:\n{line}"),
                        "needs_reply": 0, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
                    messages::write_message(c, &row).map(|(id, _)| id)
                }
            }
        });
        // The clock looks whether what is kept needs the person: only once all that follows a turn is known.
        if added.is_ok() && starts {
            self.lead_soon(project_id);
        }
    }

    /// Tell the coordinator its news once more has stopped coming for a while: one look a project at a time.
    pub(super) fn lead_soon(&self, project_id: i64) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        if !lock(&self.lead_settling).insert(project_id) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name(format!("lead-{project_id}"))
            .spawn(move || {
                wait_for_more();
                lock(&me.lead_settling).remove(&project_id);
                me.lead_wake(project_id);
            });
        if spawned.is_err() {
            lock(&self.lead_settling).remove(&project_id);
        }
    }

    /// The news that waits is told: dropped when the project is as the coordinator last saw it, kept past the day's
    /// limit until that allows a start ([`Engine::leads_tick`]) or for its next turn, else given to it, starting it when
    /// it is idle. News that was kept so is never dropped: where nothing has changed, it waits on for the next start.
    pub(super) fn lead_wake(self: &Arc<Self>, project_id: i64) {
        // Workroom waits to restart: the news waits too, before it is marked as seen. The next start looks again.
        if self.starts_no_turns() {
            return;
        }
        let Some(lead) = self.project_lead(project_id) else {
            return;
        };
        let Ok(project) = self.row("projects", project_id) else {
            return;
        };
        let news = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT id, text, from_actor FROM messages WHERE to_task = ?1 AND state = 'waiting' \
                     AND from_actor IN (?2, ?3, ?4) ORDER BY from_actor = ?4, id DESC LIMIT 1",
                    params![lead, NEWS, NEWS_WAITS, NEWS_KEPT],
                )
            })
            .ok()
            .flatten();
        let (Some(news), Some(look)) = (news, self.lead_look(lead)) else {
            return;
        };
        let id = news["id"].as_i64().unwrap_or(0);
        let held = news["from_actor"] != NEWS;
        if held && (look.before == look.now || !self.lead_is_free(lead)) {
            return;
        }
        // What needed the person was settled while the news waited for more.
        if news["from_actor"] == NEWS_KEPT && !self.kept_news_calls(&news) {
            return;
        }
        if look.before == look.now {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE messages SET state = 'dropped', why = ?1 WHERE id = ?2 AND state = 'waiting'",
                    params!["nothing changed since the coordinator last looked", id],
                )
            });
            self.happened(
                "workroom",
                "lead.skip",
                &subject(lead),
                json!({"project": project_id, "message": id, "digest": look.now}),
            );
            return;
        }
        // Its turn has ended and what follows it has not begun: nothing starts it now. The end of that looks again
        // (`messages_after_turn`).
        if self.turn_to_follow(lead) && matches!(self.running_session(lead), Ok(None)) {
            return;
        }
        let most = project["lead_wakes"].as_i64().unwrap_or(LEAD_WAKES);
        if self.lead_wakes_used(lead) >= most {
            // Said when the news began to wait, not again for each line that joins it.
            if !held {
                self.lead_capped(project_id, lead, id, most);
            }
            return;
        }
        if held {
            // It starts the coordinator now, and that start counts.
            self.mark_news(id, NEWS);
        }
        // Shown in the conversation once, not at each try.
        let first = !lock(&self.lead_refused).contains_key(&id);
        if first {
            self.emit(
                lead,
                0,
                "message",
                json!({"id": id, "from": lead, "from_name": "Workroom", "to": lead,
                    "text": clip(news["text"].as_str().unwrap_or(""), 4000), "dir": "in", "state": "waiting"}),
            );
        }
        let said = self.deliver(id);
        self.lead_looked(&look, id);
        if !said.is_empty() {
            eprintln!("workroom: news for the coordinator of project {project_id}: {said}");
        }
        self.lead_was_refused(lead, id, false);
        // That it was given is in the record where it was ([`Engine::lead_woke`], or `message.deliver` for a turn that ran).
        let waits = self
            .row("messages", id)
            .is_ok_and(|m| m["state"] == "waiting");
        if waits && first {
            let why = said.split("; your message").next().unwrap_or("");
            self.happened(
                "workroom",
                "lead.wait",
                &subject(lead),
                json!({"project": project_id, "message": id, "why": clip(why, 400)}),
            );
        }
    }

    /// Mark news that waits as news that starts the coordinator (`NEWS`) or that is held (`NEWS_WAITS`). False when it
    /// waits no more.
    fn mark_news(&self, message: i64, mark: &str) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET from_actor = ?1 WHERE id = ?2 AND state = 'waiting'",
                params![mark, message],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// A turn or message that stood ahead of waiting news left the line without starting: the news is looked at again
    /// with nothing new having to happen, or held when the coordinator takes no messages now.
    pub(super) fn lead_after_line(&self, task_id: i64) {
        let Some(project) = self.lead_project(task_id) else {
            return;
        };
        if !self.receives(task_id) {
            self.lead_hold_waiting(task_id);
            return;
        }
        let waits = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT id FROM messages WHERE to_task = ?1 AND state = 'waiting' AND from_actor = ?2 LIMIT 1",
                    params![task_id, NEWS],
                )
            })
            .ok()
            .flatten()
            .is_some();
        if waits {
            self.lead_soon(project["id"].as_i64().unwrap_or(0));
        }
    }

    /// Hold waiting new news of a coordinator that cannot take messages now, so `leads_tick` starts it once messaging
    /// is turned back on.
    pub(super) fn lead_hold_waiting(&self, task_id: i64) {
        if self.lead_project(task_id).is_none() {
            return;
        }
        self.save_once(&format!("that news for coordinator {task_id} waits"), |c| {
            db::exec(
                c,
                "UPDATE messages SET from_actor = ?1 WHERE to_task = ?2 AND state = 'waiting' AND from_actor = ?3",
                params![NEWS_WAITS, task_id, NEWS],
            )
            .map(|_| ())
        });
    }

    /// News reached the day's limit: it is held, and the record and the conversation say so.
    fn lead_capped(&self, project_id: i64, lead: i64, message: i64, most: i64) {
        self.mark_news(message, NEWS_WAITS);
        self.happened(
            "workroom",
            "lead.capped",
            &subject(lead),
            json!({"project": project_id, "message": message, "wakes": most}),
        );
        self.tell(lead, 0, &format!("News of the project started the coordinator {most} times in the last day, the most it may: the rest waits for its next turn, or until news may start it again."));
    }

    /// Whether the start by the news `message` was refused: it waits, and nothing that goes on there will give it. It is
    /// held then, for the clock to try again ([`Engine::leads_tick`]), or only something new would. `from_line`: the start
    /// that was refused had its place in line, which it leaves.
    pub(super) fn lead_was_refused(&self, lead: i64, message: i64, from_line: bool) -> bool {
        let goes_on = self.starts_no_turns()
            || self.turn_to_follow(lead)
            || !matches!(self.running_session(lead), Ok(None))
            || !from_line && self.in_line(lead);
        let held = !goes_on && self.mark_news(message, NEWS_WAITS);
        // Where the look itself sees what holds it (a rest, a pause), the end of that is enough.
        let at = self.lead_could_start(lead).then(std::time::Instant::now);
        let mut refused = lock(&self.lead_refused);
        if held {
            refused.insert(message, at);
        } else {
            refused.remove(&message);
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine with a project whose coordinator is on, and a task it started: the project, the coordinator, the task.
    fn led(name: &str, settings: &str) -> (testdir::TestDir, Arc<Engine>, i64, i64, i64) {
        let dir = testdir::TestDir::new("wr", name);
        let e = crate::engine::tests::engine_in(&dir, settings);
        let project = e
            .db(|c| project_folder::for_a_test(c, "led", "/tmp/no-such-led"))
            .unwrap();
        let (lead, task) = crate::engine::tests::lead_and_its_task(&e, project);
        (dir, e, project, lead, task)
    }

    /// The coordinator's news: who it is from (which says whether it starts it), how it stands, and its text.
    fn news(e: &Engine, lead: i64) -> Vec<(String, String, String)> {
        let rows = e.db(|c| {
            db::rows(
                c,
                "SELECT from_actor, state, text FROM messages WHERE to_task = ?1 ORDER BY id",
                params![lead],
            )
        });
        let text = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
        rows.unwrap()
            .iter()
            .map(|r| (text(r, "from_actor"), text(r, "state"), text(r, "text")))
            .collect()
    }

    #[test]
    fn news_whose_start_was_refused_is_not_taken_for_looked_at() {
        let (_dir, e, project, lead, task) = led("lead-refused", "");
        e.lead_news(task, "ready", "its turn ended");
        // The coordinator has no conversation here, so its start is refused, as a budget would refuse it.
        e.lead_wake(project);
        e.lead_wake(project);
        let kept = news(&e, lead);
        assert_eq!((kept.len(), kept[0].1.as_str()), (1, "waiting"), "{kept:?}");
    }

    /// News past the day's limit stays as it is until the limit allows a start and the coordinator can take one.
    #[test]
    fn news_that_waited_past_the_limit_goes_once_a_start_is_allowed_and_possible() {
        let (_dir, e, project, lead, task) = led("lead-held", "");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);
             INSERT INTO turns (id, session_id, prompt, state, by, principal, started_ts) VALUES (70, 7, 'p', 'done', 'workroom', 'message:1', 1);
             UPDATE projects SET lead_wakes = 1 WHERE id = {project};
             INSERT INTO messages (id, from_task, from_turn, from_actor, from_name, to_task, text, state, created_ts, delivered_turn, delivered_ts)
             VALUES (1, {lead}, 0, '{NEWS}', 'Workroom', {lead}, 'told', 'delivered', 1, 70, {});",
            now() - 60
        ));
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert_eq!(news(&e, lead)[1].0, NEWS_WAITS, "the limit holds it");
        let goes = || {
            e.leads_tick();
            lock(&e.lead_settling).remove(&project)
        };
        let started_at = |ts: i64| {
            run(&format!(
                "UPDATE messages SET delivered_ts = {ts} WHERE state = 'delivered'"
            ))
        };
        assert!(!goes(), "the one start of the day was a minute ago");
        // The clock was a year ahead when the start was written, and is right again.
        started_at(now() + 365 * 86_400);
        assert!(goes());
        started_at(now() - 90_000);
        for (holds, over) in [
            (
                format!("UPDATE projects SET paused_ts = 1 WHERE id = {project}"),
                format!("UPDATE projects SET paused_ts = 0 WHERE id = {project}"),
            ),
            (
                "UPDATE sessions SET state = 'running'".into(),
                "UPDATE sessions SET state = 'idle'".into(),
            ),
            (
                format!("INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt) VALUES (7, {lead}, 1, 1, 'p')"),
                "DELETE FROM resume_after_limit".into(),
            ),
            // Another task's turn reached the limit of the account that the coordinator runs on too.
            (
                format!("INSERT INTO account_rest (account, until, kind, since) VALUES ('{}', {}, '', 1)", e.agent_id(lead), now() + 3600),
                format!("UPDATE account_rest SET until = {}", now() - 1),
            ),
            (
                format!("UPDATE projects SET lead_seen = '{}' WHERE id = {project}", e.lead_digest(project)),
                format!("UPDATE projects SET lead_seen = 'before' WHERE id = {project}"),
            ),
        ] {
            run(&holds);
            assert!(!goes(), "{holds}");
            // Something else that happens then does not lose it either, nor turn it into news that was tried.
            e.lead_wake(project);
            let kept = news(&e, lead);
            assert_eq!((&*kept[1].0, &*kept[1].1), (NEWS_WAITS, "waiting"), "{holds}");
            run(&over);
            assert!(goes(), "{over}");
        }
    }

    /// The day's limit counts starts by Workroom for news, once per turn. News given in a turn the person or another
    /// agent began, or extra news put into a turn that ran already, starts nothing.
    #[test]
    fn news_given_in_a_turn_of_the_person_s_is_no_start_of_the_day() {
        let (_dir, e, project, lead, task) = led("lead-no-start", "");
        let run = |s: &str| {
            e.db(|c| c.execute_batch(s).map_err(|e| e.to_string()))
                .unwrap()
        };
        let ts = now();
        let msg = |id, from, actor, turn| {
            format!(
            "INSERT INTO messages (id, from_task, from_turn, from_actor, from_name, to_task, text, state, created_ts, delivered_turn, delivered_ts) \
             VALUES ({id}, {from}, 0, '{actor}', 'x', {lead}, 't', 'delivered', 1, {turn}, {ts});"
        )
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'running', 1);
             INSERT INTO turns (id, session_id, prompt, state, by, started_ts) VALUES (70, 7, 'p', 'running', 'person', 1);
             UPDATE projects SET lead_wakes = 1 WHERE id = {project};"
        ));
        let seen = || {
            let p = e.row("projects", project).unwrap();
            let t = e.row("tasks", task).unwrap();
            let (_, rows) = e.at_once(None, |_| Ok(())).unwrap();
            let hears = rows.lead_of(&t, 0).unwrap().hears;
            (e.lead_wakes_used(lead), hears, e.project_status(&p, lead))
        };
        e.lead_news(task, "ready", "its turn ended");
        let mut extra = composer::Extra::default();
        assert_eq!(e.messages_for_turn(lead, 70, &mut extra).len(), 1);
        let (used, _, status) = seen();
        assert_eq!(used, 0, "the person started turn 70");
        assert!(status.contains("News started you 0 of 1 times"), "{status}");
        // Another agent's message started turn 71; a person's turn restarted by Workroom has no principal (73).
        run(&format!(
            "{}{}{}INSERT INTO turns (id, session_id, prompt, state, by, principal, started_ts) VALUES (71, 7, 'p', 'running', 'workroom', 'message:50', 2), (73, 7, 'p', 'running', 'workroom', '', 2);",
            msg(50, task, "agent", 71), msg(51, lead, NEWS, 71), msg(52, lead, NEWS, 73)
        ));
        e.lead_news(task, "ready", "waiting now");
        assert_eq!((seen().0, seen().1), (0, true), "none of those turns count");
        // Two news items in one turn Workroom started for news count as one, reaching the limit of 1.
        run(&format!(
            "{}{}INSERT INTO turns (id, session_id, prompt, state, by, principal, started_ts) VALUES (72, 7, 'p', 'done', 'workroom', 'message:60', 3);",
            msg(60, lead, NEWS, 72), msg(61, lead, NEWS, 72)
        ));
        let (used, hears, status) = seen();
        assert_eq!((used, hears), (1, false), "both news belong to turn 72");
        assert!(status.contains("News started you 1 of 1 times"), "{status}");
    }

    /// News whose start a budget or a resting account refuses is held, with no word that it was given, and tried again by
    /// the clock, not at once.
    #[test]
    fn news_whose_start_was_refused_is_tried_again_later() {
        let (_dir, e, project, lead, task) = led(
            "lead-budget",
            "[budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = 1\nperiod = \"total\"\n",
        );
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        e.db(|c| {
            let sql = format!(
                "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);
                 INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, cost_usd, no_cost)
                 VALUES (70, {lead}, 1, 'done', 'claude', 'claude', 'one', 1, '');"
            );
            c.execute_batch(&sql).map_err(|e| e.to_string())
        })
        .unwrap();
        let shown = |kind: &str| {
            let sql = "SELECT id FROM events WHERE task_id = ?1 AND kind = ?2";
            e.db(|c| db::rows(c, sql, params![lead, kind]))
                .unwrap()
                .len()
        };
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert_eq!(shown("note"), 1, "the budget refuses it, and says so");
        let kept = news(&e, lead);
        assert_eq!((&*kept[0].0, &*kept[0].1), (NEWS_WAITS, "waiting"));
        let recorded = e
            .record_entries(None, Some("lead.wake"), usize::MAX)
            .unwrap();
        assert_eq!(recorded["entries"], json!([]));

        let goes = || {
            e.leads_tick();
            lock(&e.lead_settling).remove(&project)
        };
        assert!(!goes(), "not at the next look");
        // Nor because news that is kept came after it.
        made(&e, task, "source = ''");
        e.lead_news(task, "failed", "its turn failed");
        assert_eq!(news(&e, lead)[1].0, NEWS_KEPT);
        assert!(!goes(), "the news that was refused is what would start it");
        e.db(|c| db::exec(c, "DELETE FROM messages WHERE from_actor = ?1", [NEWS_KEPT]))
            .unwrap();
        for at in lock(&e.lead_refused).values_mut() {
            *at = at.map(|at| at - REFUSED_WAITS);
        }
        assert!(goes());
        e.lead_wake(project);
        assert_eq!((shown("note"), shown("message")), (2, 1));
        assert!(!goes());

        // Refused while its account rests, it goes as soon as that is over.
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        run(&format!(
            "INSERT INTO account_rest (account, until, kind, since) VALUES ('{}', {}, '', 1);
             UPDATE messages SET from_actor = '{NEWS}'",
            e.agent_id(lead),
            now() + 3600
        ));
        e.lead_wake(project);
        assert_eq!(news(&e, lead)[0].0, NEWS_WAITS);
        assert!(!goes());
        run(&format!("UPDATE account_rest SET until = {}", now() - 1));
        assert!(goes());
    }

    /// News that waited in line (a coordinator does for the part of a plan the person keeps), or beside another message, and
    /// is refused when its start comes, is held too.
    #[test]
    fn news_whose_start_is_refused_after_the_line_is_held_too() {
        let (_dir, e, project, lead, task) = led(
            "lead-line",
            "keep_for_me = \"claude=20\"\n[budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = 1\nperiod = \"total\"\n",
        );
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        let plan_used = |percent: f64| {
            let usage = json!({"quotas": [{"name": "Weekly limit", "used_percent": percent, "resets": "2099-01-08T00:00:00Z"}]});
            e.plan_told("claude", &json!({}), &usage, e.plans_void());
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);"
        ));
        plan_used(85.0);
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert!(e.in_line(lead), "the person keeps the rest of the plan");
        assert_eq!(news(&e, lead)[0].0, NEWS, "the line gives it");

        // The budget is used up meanwhile, and then its place comes.
        run(&format!(
            "INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, cost_usd, no_cost)
             VALUES (70, {lead}, 1, 'done', 'claude', 'claude', 'one', 1, '');"
        ));
        plan_used(10.0);
        e.line_soon();
        let by = std::time::Instant::now() + Duration::from_secs(30);
        while e.in_line(lead) {
            assert!(std::time::Instant::now() < by, "it stays in the line");
            std::thread::sleep(Duration::from_millis(10));
        }
        let held = || {
            let kept = news(&e, lead);
            assert_eq!((&*kept[0].0, &*kept[0].1), (NEWS_WAITS, "waiting"));
            let goes = || {
                e.leads_tick();
                lock(&e.lead_settling).remove(&project)
            };
            assert!(!goes(), "not at the next look");
            for at in lock(&e.lead_refused).values_mut() {
                *at = at.map(|at| at - REFUSED_WAITS);
            }
            assert!(goes());
        };
        held();

        // Beside a message that wakes the coordinator, the end of a turn starts it on both at once.
        run(&format!(
            "UPDATE messages SET from_actor = '{NEWS}';
             INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, needs_reply, state, created_ts)
             VALUES ({task}, 0, 'agent:a', 'A', {lead}, 'which one?', 1, 'waiting', 1);"
        ));
        lock(&e.lead_refused).clear();
        e.messages_after_turn(lead);
        held();
    }

    /// A coordinator's queued message waiting in line: returns its queued row id.
    fn queue_in_line(e: &Engine, lead: i64, text: &str) -> i64 {
        let q = e
            .db(|c| composer::queue_message(c, lead, text, "{}", false))
            .unwrap();
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, queued, \
                 prompt, preface, request, by, principal, extra, again, chain, hop) \
                 VALUES (?1, 7, 1, 1, 'message', 'claude', 0, ?2, '', '', '', 'person', '', '{}', '', 0, 0)",
                params![lead, q],
            )
        })
        .unwrap();
        q
    }

    /// News that arrived while a queued message to the coordinator waited in line goes by itself when that message is
    /// taken back, and stays quiet while another queued message stays ahead of it or when the person took the turn out.
    #[test]
    fn news_behind_a_dropped_queued_message_goes_by_itself() {
        let (_dir, e, project, lead, task) = led("lead-drop-queued", "");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        e.db(|c| {
            c.execute_batch(&format!(
                "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);"
            ))
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let first = queue_in_line(&e, lead, "first");
        let second = e
            .db(|c| composer::queue_message(c, lead, "second", "{}", false))
            .unwrap();
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert!(e.in_line(lead));
        assert_eq!(
            (&*news(&e, lead)[0].0, &*news(&e, lead)[0].1),
            (NEWS, "waiting")
        );

        // While the second queued message still stands ahead of it, dropping the first leaves it in line.
        e.queued_drop(lead, first).unwrap();
        assert!(e.in_line(lead));
        e.leads_tick();
        assert!(!lock(&e.lead_settling).contains(&project));

        // Dropping the last queued message frees the coordinator and wakes the waiting news with nothing new happening.
        e.queued_drop(lead, second).unwrap();
        assert!(!e.in_line(lead));
        assert!(
            lock(&e.lead_settling).remove(&project),
            "waiting news wakes when the queued message ahead of it is taken back"
        );

        // Taking a turn out of the line by hand keeps the news quiet until something new, its next turn or a restart.
        let _third = queue_in_line(&e, lead, "third");
        assert!(e.out_of_line(lead).unwrap());
        assert!(!e.in_line(lead));
        assert!(
            !lock(&e.lead_settling).contains(&project),
            "taking the turn out of the line does not wake news by itself"
        );
    }

    /// News that waited behind a queued message wakes by itself when that message is refused or already gone.
    #[test]
    fn news_behind_a_refused_queued_message_goes_by_itself() {
        let (_dir, e, project, lead, task) = led(
            "lead-refused-queued",
            "[budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = 1\nperiod = \"total\"\n",
        );
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        e.db(|c| {
            c.execute_batch(&format!(
                "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);
                 INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, cost_usd, no_cost)
                 VALUES (70, {lead}, 1, 'done', 'claude', 'claude', 'one', 1, '');"
            ))
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let q = queue_in_line(&e, lead, "hello");
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert!(e.in_line(lead));
        assert_eq!(
            (&*news(&e, lead)[0].0, &*news(&e, lead)[0].1),
            (NEWS, "waiting")
        );

        // The budget refuses the queued message when its place in line comes: the news is looked at again.
        e.send_from_line(lead, q, "");
        assert!(!e.in_line(lead));
        assert!(
            lock(&e.lead_settling).remove(&project),
            "waiting news wakes when the queued message ahead of it is refused"
        );

        // And when the queued message is already gone when its place in line comes.
        let gone = queue_in_line(&e, lead, "gone");
        e.db(|c| db::exec(c, "DELETE FROM queued WHERE id = ?1", params![gone]))
            .unwrap();
        e.send_from_line(lead, gone, "");
        assert!(!e.in_line(lead));
        assert!(
            lock(&e.lead_settling).remove(&project),
            "waiting news wakes when the queued message ahead of it is already gone"
        );
    }

    /// News left as new across a restart while messaging is turned off is held so the clock wakes it once messaging
    /// comes back.
    #[test]
    fn news_kept_across_restart_while_messaging_is_off_goes_when_it_returns() {
        let (_dir, e, project, lead, task) = led("lead-off-restart", "");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);
             UPDATE tasks SET agent_messages = 'off' WHERE id = {lead};"
        ));
        assert!(!e.receives(lead));
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        // As after a restart or a called-off restart (`flow_recover_waiting`): `messages_after_turn` runs.
        e.messages_after_turn(lead);
        let goes = || {
            e.leads_tick();
            lock(&e.lead_settling).remove(&project)
        };
        assert!(!goes(), "messaging is still off");
        assert_eq!(
            (&*news(&e, lead)[0].0, &*news(&e, lead)[0].1),
            (NEWS_WAITS, "waiting")
        );

        run(&format!(
            "UPDATE tasks SET agent_messages = '' WHERE id = {lead}"
        ));
        assert!(e.receives(lead));
        assert!(goes(), "news wakes once messaging is turned back on");
    }

    /// News waiting in line as `wake` when messaging is turned off is held when its place comes, and goes once
    /// messaging is turned back on.
    #[test]
    fn news_in_line_when_messaging_turns_off_goes_when_it_returns() {
        let (_dir, e, project, lead, task) = led("lead-line-off", "keep_for_me = \"claude=20\"\n");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        let plan_used = |percent: f64| {
            let usage = json!({"quotas": [{"name": "Weekly limit", "used_percent": percent, "resets": "2099-01-08T00:00:00Z"}]});
            e.plan_told("claude", &json!({}), &usage, e.plans_void());
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);"
        ));
        plan_used(85.0);
        e.lead_news(task, "ready", "its turn ended");
        lock(&e.lead_settling).clear();
        e.lead_wake(project);
        assert!(e.in_line(lead), "the person keeps the rest of the plan");
        assert_eq!(news(&e, lead)[0].0, NEWS, "the line gives it");

        run(&format!(
            "UPDATE tasks SET agent_messages = 'off' WHERE id = {lead}"
        ));
        assert!(!e.receives(lead));
        plan_used(10.0);
        e.line_soon();
        let by = std::time::Instant::now() + Duration::from_secs(30);
        while e.in_line(lead) {
            assert!(std::time::Instant::now() < by, "it stays in the line");
            std::thread::sleep(Duration::from_millis(10));
        }
        let goes = || {
            e.leads_tick();
            lock(&e.lead_settling).remove(&project)
        };
        assert_eq!(
            (&*news(&e, lead)[0].0, &*news(&e, lead)[0].1),
            (NEWS_WAITS, "waiting"),
            "news is held when messaging is off as its place comes"
        );
        assert!(!goes(), "messaging is still off");

        run(&format!(
            "UPDATE tasks SET agent_messages = '' WHERE id = {lead}"
        ));
        assert!(e.receives(lead));
        assert!(goes(), "news wakes once messaging is turned back on");
    }

    /// The news of a turn that was cut before its agent had begun waits again, and is not dropped as seen meanwhile.
    #[test]
    fn news_that_a_cut_turn_gives_back_was_no_look() {
        gives_back("lead-cut", "source = source", NEWS);
        gives_back("lead-cut-kept", "source = ''", NEWS_KEPT);
    }

    fn gives_back(name: &str, whose: &str, mark: &str) {
        let (_dir, e, project, lead, task) = led(name, "");
        made(&e, task, whose);
        e.lead_news(task, "failed", "its turn failed");
        assert_eq!(news(&e, lead)[0].0, mark);
        let digest = e.lead_digest(project);
        e.db(|c| {
            let sql = format!(
                "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1);
                 INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (70, 7, 'p', 'failed', 1);
                 UPDATE messages SET state = 'delivered', delivered_turn = 70, delivered_ts = 5;
                 UPDATE projects SET lead_seen = '{digest}' WHERE id = {project};"
            );
            c.execute_batch(&sql).map_err(|e| e.to_string())?;
            cut_before::messages_back_in(c, 70, &[])
        })
        .unwrap();
        let kept = news(&e, lead);
        assert_eq!(kept[0].1, "waiting");
        assert_eq!(e.row("projects", project).unwrap()["lead_seen"], "");
    }

    #[test]
    fn news_past_what_one_message_holds_is_counted_with_its_tasks() {
        let (_dir, e, _project, lead, task) = led("lead-long", "");
        let long = "x".repeat(500);
        for _ in 0..30 {
            e.lead_news(task, "ready", &long);
        }
        let kept = news(&e, lead);
        let text = &kept[0].2;
        let told = text.matches(&long).count();
        let last = text.lines().last().unwrap_or("");
        assert!(told > 5 && text.len() < MAX_NEWS + 400, "{told}");
        assert!(
            last.starts_with(&format!(
                "- And {} more not told here (tasks: {task})",
                30 - told
            )),
            "{last}"
        );
    }

    #[test]
    fn the_coordinator_is_told_what_it_may_do_and_what_it_may_not() {
        let make = lead_words("Shop", true, 24, "Keep pages fast.");
        assert!(make.contains("start_task makes a task in the project and starts it"));
        assert!(make.contains("at most 24 times a day"));
        assert!(make.contains("Nothing you say approves anything"));
        assert!(make.contains("Keep pages fast."));
        let propose = lead_words("Shop", false, 3, "");
        assert!(propose.contains("you may only propose"));
        assert!(!propose.contains("instructions for every task"));
        let tools = lead_tools(true);
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(
            names,
            [
                "project_status",
                "task_summary",
                "start_task",
                "restart_task",
                "send_back_task",
                "end_task"
            ]
        );
        // It does these itself, and is told where that ends.
        for said in [
            "restart_task starts a task you started again",
            "send_back_task sends one you started that is ready back",
            "at most 3 times a task",
            "take a step that waits for the person, start a task the person stopped",
        ] {
            assert!(make.contains(said), "{said}");
        }
        // One that may only propose is told that they are refused, in its instructions and by each tool.
        assert!(propose.contains("restart_task and send_back_task are refused"));
        assert!(!propose.contains("do these yourself"));
        for (may, refused) in [(true, false), (false, true)] {
            for t in &lead_tools(may)[3..5] {
                let said = t["description"].as_str().unwrap();
                assert_eq!(said.starts_with("Refused now"), refused, "{said}");
            }
        }
        assert!(tools
            .iter()
            .all(|t| t["inputSchema"]["additionalProperties"] == false));
        assert!(lead_tools(false)[2]["description"]
            .as_str()
            .unwrap()
            .starts_with("Propose"));
    }

    #[test]
    fn a_check_is_said_as_it_stands() {
        let said = |state: &str, current: bool, why: &str| {
            check_words(&json!({"state": state, "current": current, "why": why}))
        };
        assert_eq!(check_words(&Value::Null), "");
        assert_eq!(said("running", true, ""), "its check is running");
        assert_eq!(said("passed", true, "it ended with 0"), "its check passed");
        assert_eq!(
            said("failed", true, "1 test failed: a::b"),
            "its check failed (1 test failed: a::b)"
        );
        assert_eq!(
            said("unsure", true, "only its last part decided"),
            "its check is not known to have passed (only its last part decided)"
        );
        assert_eq!(
            said("passed", false, ""),
            "its check passed on earlier work, not on what is there now"
        );
    }

    /// Makes the task another's: how it was made and who drives it, as its row says it.
    fn made(e: &Engine, task: i64, set: &str) {
        e.db(|c| {
            db::exec(
                c,
                &format!("UPDATE tasks SET {set} WHERE id = ?1"),
                params![task],
            )
        })
        .unwrap();
    }

    #[test]
    fn news_of_what_others_drive_starts_nobody_and_goes_along_once() {
        let (_dir, e, project, lead, task) = led("lead-others", "");
        for (who, set) in [
            ("the person", "source = ''"),
            ("a script", "source = '', driver = 'script'"),
            ("a script that took it up", "driver = 'name:nightly'"),
        ] {
            e.db(|c| db::exec(c, "DELETE FROM messages", [])).unwrap();
            made(&e, task, &format!("source = 'lead:{lead}', driver = ''"));
            made(&e, task, set);
            e.lead_news(task, "failed", "its turn failed");
            e.lead_news(task, "ended", "ended: discarded");
            assert!(!lock(&e.lead_settling).contains(&project), "{who}");
            e.leads_tick();
            assert!(!lock(&e.lead_settling).contains(&project), "{who}");
            let kept = news(&e, lead);
            assert_eq!(kept.len(), 1, "{who}: {kept:?}");
            assert_eq!((&*kept[0].0, &*kept[0].1), (NEWS_KEPT, "waiting"), "{who}");
            // News of the coordinator's own task does not take it in, and both go with the same start.
            made(&e, task, &format!("source = 'lead:{lead}', driver = ''"));
            e.lead_news(task, "ready", "its turn ended");
            assert!(lock(&e.lead_settling).remove(&project), "{who}");
            let marks: Vec<String> = news(&e, lead).into_iter().map(|n| n.0).collect();
            assert_eq!(marks, [NEWS_KEPT, NEWS], "{who}");
        }
    }

    #[test]
    fn a_task_nobody_looks_after_starts_it_only_while_it_needs_the_person() {
        let (_dir, e, project, lead, task) = led("lead-nobody", "");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let run = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        run(&format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, {lead}, 'author', 'claude', 'idle', 1),
             (8, {task}, 'author', 'claude', 'idle', 1);
             INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (70, 7, 'p', 'done', 1), (80, 8, 'p', 'done', 1);"
        ));
        let calls = || {
            e.leads_tick();
            lock(&e.lead_settling).remove(&project)
        };
        made(&e, task, "source = 'schedule:o/w/daily'");
        e.lead_news(task, "ready", "its turn ended");
        assert!(!calls(), "a turn that ended needs nobody at once");
        run("UPDATE turns SET state = 'failed' WHERE id = 80");
        assert!(calls(), "a failed turn that nobody looks at");
        run("UPDATE turns SET state = 'done' WHERE id = 80");
        let ask = format!("INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) VALUES ({task}, 8, 80, 'r', 'Bash', '{{}}', 'pending', 1)");
        run(&ask);
        assert!(calls(), "a request that waits");
        // Answered while the news waited for more: it stays kept.
        run("UPDATE permissions SET state = 'allowed'");
        e.lead_wake(project);
        let kept = news(&e, lead);
        assert_eq!((&*kept[0].0, &*kept[0].1), (NEWS_KEPT, "waiting"));
        run("UPDATE permissions SET state = 'pending'");
        for driver in ["script", "person"] {
            made(&e, task, &format!("driver = '{driver}'"));
            assert!(!calls(), "{driver} looks after it");
        }
        made(&e, task, "handed = '{\"name\":\"nightly\",\"why\":\"\"}'");
        assert!(calls(), "it was given to the person");
    }

    #[test]
    fn the_answer_of_a_task_it_messaged_starts_it_and_a_later_turn_does_not() {
        let (_dir, e, project, lead, task) = led("lead-answer", "");
        made(&e, task, "source = ''");
        let sql = format!(
            "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (8, {task}, 'author', 'claude', 'idle', 1);
             INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (80, 8, 'p', 'done', 1);
             INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, state, created_ts, delivered_turn, delivered_ts)
             VALUES ({lead}, 1, 'agent', 'lead', {task}, 'do it', 'delivered', 1, 80, 1);"
        );
        e.db(|c| c.execute_batch(&sql).map_err(|e| e.to_string()))
            .unwrap();
        e.lead_news(task, "ready", "its turn ended");
        assert!(lock(&e.lead_settling).remove(&project), "the answer");
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (81, 8, 'p', 'done', 2)",
                [],
            )
        })
        .unwrap();
        e.lead_news(task, "ready", "its turn ended");
        assert!(
            !lock(&e.lead_settling).contains(&project),
            "a later turn is somebody else's"
        );
    }

    #[test]
    fn a_start_that_was_refused_is_in_the_record_as_that() {
        let (_dir, e, project, _lead, task) = led("lead-refused-record", "");
        e.lead_news(task, "ready", "its turn ended");
        e.lead_wake(project);
        e.lead_wake(project);
        let said = |action: &str| {
            let found = e.record_entries(None, Some(action), usize::MAX).unwrap();
            found["entries"].as_array().unwrap().len()
        };
        assert_eq!((said("lead.wake"), said("lead.wait")), (0, 1));
    }

    #[test]
    fn the_tasks_of_a_news_message_are_read_out_of_it() {
        let text = "What happened:\n- Task 12 \u{201c}a - Task 3 b\u{201d}: failed\n- Task 12 \u{201c}a\u{201d}: ended\n\
                    - And 4 more not told here (tasks: 12, 40): project_status says";
        assert_eq!(tasks_in(text), [12, 40]);
    }
}
