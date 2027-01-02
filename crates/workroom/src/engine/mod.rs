//! Tasks, sessions, workspaces, merges.
//!
//! A task belongs to a project (a git repository on this machine). Starting it makes a git worktree on a branch of
//! its own and an author session. A session is one conversation of the agent program; each prompt is a turn, and
//! each turn is one run of the program behind the session's fence (`workroom-fence`), resumed by the program's own
//! conversation id. The agent works on a copy of the worktree with no git metadata in it (git reads a view of the
//! history kept outside it, read-only); when a turn ends the files come back through the fence's one way out and
//! Workroom commits them on the task's branch. Every step is
//! appended to the record. Nothing here reviews a change: a second agent that reads one is a step of a workflow the
//! person wrote (`actions/`).

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use fence::bwrap::Scope;
use fence::session::{Outcome, Session, Start};
use fence::Backend;
use ledger::json::{Map as LMap, Value as LValue};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use store::Store;

use crate::clock::minutes_waited;
pub use crate::clock::now;
use crate::db;
use crate::folders::PROJECT_NOTE_FILES;
use crate::page_reads::{self, Reads};
use crate::people;
use crate::project_folder::{self, WorksIn};
use crate::record_entry::{clip_clean, clip_ends_clean, to_ledger};
use crate::recorder::{Entry, Recorder, Waits};
use crate::rows;
use crate::task_state::TaskState;
use crate::uid;
pub use crate::words::{clip, clip_ends};
use agent::entry::{self, AgentEntry, ToldNetwork};
use agent::guards::{has_token, names_sign_in, redact, say_where, tokens_in_file};
use agent::kinds::{AgentKind, Protocol};
use agent::rules::{self, Decision};
use agent::wall;

mod abilities;
mod access;
mod account_keys;
mod account_runs;
mod account_users;
mod accounts;
mod acp;
mod acp_steer;
mod acp_used;
mod acting;
mod actions;
mod adding;
mod after_finish;
mod agent_notes;
mod agent_pause;
mod agent_stop;
mod agents_page;
mod ahead;
mod allowed;
mod archive;
mod aside;
mod aside_gone;
#[cfg(test)]
mod aside_tests;
mod asking;
mod at_once;
mod attached;
mod attached_folder;
mod attempts;
mod attempts_hidden;
mod attempts_row;
mod attempts_view;
mod backups;
mod base_remote;
mod before_start;
mod begun_from;
mod big_copy;
mod branch_gone;
mod budgets;
mod cargos;
mod chat_files;
mod chats;
mod check;
mod check_ci;
mod check_fix;
mod check_line;
mod check_times;
mod clash_count;
mod clashing_files;
mod clock;
mod combining;
mod command_memory;
mod command_sandbox;
#[cfg(test)]
mod command_sandbox_tests;
mod composer;
mod conversation_file;
mod copilot_login;
mod copy_unread;
mod cut_before;
mod cut_runs;
mod cut_start;
pub mod cuts;
mod discard_keeps;
mod disk_room;
mod done;
mod ended_early;
mod event_words;
mod examples;
mod find_said;
mod finish_combine;
mod finish_command;
mod finish_line;
mod finish_online;
mod finish_parts;
mod finish_pull;
pub(crate) mod for_project;
mod from_message;
mod gate;
mod git_look;
mod git_view;
mod given;
mod glance;
mod goals;
mod going_round;
mod guidance;
mod half_saved;
mod health;
mod holds;
mod how_runs;
mod instructions;
mod intake;
mod kept;
mod kept_for_me;
mod kept_lines;
mod kept_places;
mod kept_save;
mod key_sent;
mod lapses;
mod later;
mod launchers;
mod lead_choices;
mod lead_stands;
mod leads;
mod let_in;
mod letters;
mod levels;
mod links;
mod made;
mod maker;
mod marked_words;
mod mcp;
mod mcp_server;
mod me;
mod memory;
mod memory_watch;
mod messages;
mod model_server;
mod moved;
mod named_files;
mod new_copy;
mod new_task;
mod news;
mod no_sandbox;
mod not_kept;
mod note_origins;
mod notice_row;
mod notices;
mod offers;
mod office;
mod office_files;
mod office_read;
mod on_its_way;
mod opening;
mod org_examples;
mod org_files;
mod orgs;
mod own_lists;
mod own_servers;
mod own_words;
mod packages;
mod part_copies;
mod part_lines;
mod parts;
mod parts_heads;
mod parts_update;
mod parts_worktrees;
mod per_turn;
mod pi_thinking;
pub(crate) mod placing;
pub(crate) use placing::{Placing, Thing};
mod plan_usage;
mod probe;
mod program_runs;
mod project_controls;
mod project_files;
mod prompts;
mod proposals;
mod publish;
mod pull_failed;
mod pull_files;
mod pull_follow;
mod pull_host;
mod pull_key;
mod pull_rules;
mod pull_stands;
mod pull_text;
mod push_refused;
mod quick_after;
mod quick_check;
mod reach;
mod read_once;
mod reading;
#[cfg(test)]
mod reading_cost_tests;
mod ready;
mod record_look;
mod recover;
mod referred;
mod repeats;
mod requests;
pub mod rest;
pub mod restart;
mod room_project;
mod rooms;
mod runs_as;
mod said;
mod said_in_turn;
mod said_upkeep;
mod same_files;
mod sandbox_room;
mod saved;
mod scratch;
pub(crate) mod searcher;
mod server_off;
mod services;
mod serving;
mod session;
mod session_reading;
mod settings_page;
mod setup;
mod shared_answer;
mod shares;
mod shell;
mod sign_in_ends;
mod space;
mod standing;
mod starting;
mod starts_after;
mod stirred;
mod stopping;
mod suggestions;
mod taken_up;
mod taking_back;
mod task_agent;
mod task_facts;
use access::Access;
use no_sandbox::{may_do, reads_only, where_it_runs};
use task_agent::*;
mod line_again;
mod task_parts;
mod task_times;
mod tasks;
mod tidy;
mod times_tools;
pub mod together;
mod told;
pub mod track;
pub mod trials;
mod trials_view;
mod tries;
mod turn;
mod turn_behind;
mod turn_line;
mod under_way;
mod unkeep;
mod update_waits;
mod updating;
mod verdict;
mod versions;
mod wait_for;
mod waits;
mod warm;
mod web;
mod who_runs;
mod whole_check;
pub mod whose_move;
mod words_kept;
mod work_file;
mod workflows;
mod workspaces;
mod writer;
pub use accounts::Afresh;
use proxy::Proxy;
pub(crate) use tasks::stopped;

/// The longest line taken from the agent. A longer one ends the turn.
const MAX_LINE: usize = 16 << 20;
/// How much of an agent's reply or result text is kept in its conversation event.
pub(super) const MAX_SAY_BYTES: usize = 100_000;
/// Worst-case base64 payload for one message's attachments (excluding JSON framing).
#[cfg(test)]
pub(crate) const MAX_ATTACHMENTS_B64: usize = composer::MAX_ATTACHMENTS * composer::MAX_IMAGE_B64;
/// How much patch text the page is given.
const MAX_PATCH: usize = 400_000;
/// Words by which the agent program says its sign-in did not work. A fenced agent cannot renew its sign-in
/// (its network list does not hold the place for that), so when another Claude session of the person renews it while a turn runs, that turn loses its
/// sign-in. The next start of the program reads the renewed one.
const SIGN_IN_LOST: [&str; 3] = [
    "OAuth token",
    "Failed to authenticate",
    "authentication_error",
];
/// How much of a project's instruction files, together, is passed on to the agent.
const MAX_PROJECT_NOTES: usize = 64 * 1024;
/// How long the agent program may keep running after it sent its result, before Workroom ends it.
const RESULT_GRACE_MS: u64 = 8_000;
/// How many stored events are read at a time for a page that connects.
pub const EVENT_BATCH: usize = 5000;
/// How many events of a task the page is given when it opens the task.
const MAX_VIEW_EVENTS: usize = 3000;

/// What the agent is told about where it runs, added to its own system prompt.
const AUTHOR_NOTE: &str = "You are running inside Workroom, in a sandbox. Your working folder is a copy of the task's git \
worktree. Git there reads the project's history read-only (git status, diff and log work); a repository that a \
command or test makes elsewhere, such as in /tmp, is its own. Do not commit, branch or push: when your turn ends Workroom brings your files back, commits them on the task's branch and shows the person the \
diff. Finishing is the person's step: Finish merges the task's branch into the project's base branch and then runs the \
project's own command for after Finish, if it has one; Finish runs no check of its own. {network} Work only inside \
the working folder. A person answers your permission requests and questions in Workroom's page; when you need a decision \
from them, ask with the AskUserQuestion tool. Create and change files with your file tools (Edit, Write), not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while shell commands follow their rule for commands.";
/// What both notes say of git and of Finish, for a project that is a git repository of the person's own.
const GIT_PLACE: &str = "Your working folder is a copy of the task's git worktree. Git there reads the project's history \
read-only (git status, diff and log work); a repository that a command or test makes elsewhere, such as in /tmp, is \
its own. Do not commit, branch or push: when your turn ends Workroom brings your files \
back, commits them on the task's branch and shows the person the diff. Finishing is the person's step: Finish merges the \
task's branch into the project's base branch and then runs the project's own command for after Finish, if it has one; \
Finish runs no check of its own.";
/// What an agent of a plain folder is told in its place: Workroom keeps the folder's history out of the person's
/// sight (`kept.rs`), so the person may never have heard of a commit or a branch, and an agent told of them used
/// those words with the person.
const KEPT_PLACE: &str = "Your working folder is a copy of the person's folder, made for this task. Workroom keeps \
that folder's history for them, out of sight: git there reads it read-only (git status, diff and log work); a \
repository that a command or test makes elsewhere, such as in /tmp, is its own. Do not commit or set up version \
control in the folder. When your turn ends Workroom brings your files back and shows the person what changed. They may \
never have used git: tell them about files and what changed in them, not commits, branches or diffs. Keeping the work \
is the person's step: Keep the work puts your changes into their folder, beside any changes of their own.";

/// The note for an agent of a project: as written for a git repository, or with [`KEPT_PLACE`] in place of
/// [`GIT_PLACE`] for a plain folder whose history Workroom keeps.
pub(in crate::engine) fn for_folder(note: &str, kept: bool) -> String {
    if kept {
        note.replacen(GIT_PLACE, KEPT_PLACE, 1)
    } else {
        note.to_string()
    }
}
/// Where the notes above say what the sandbox's network reaches: [`network_note`] of the agent's own list.
const NETWORK_MARK: &str = "{network}";

/// What the agent is told of the network, from the very list its sandbox is given (`AgentEntry::told_network`): a
/// sentence that said "closed except for your model" while the list held GitHub made an agent tell the person it
/// could not reach what it could.
pub(in crate::engine) fn network_note(told: &ToldNetwork) -> String {
    if told.reaches.is_empty() {
        return "The network is closed: no place outside the sandbox can be reached, by you or by a command you run."
            .to_string();
    }
    let mut note = format!(
        "The network is closed except for these places, which you can reach: {}. Nothing else can be reached; \
         a place on this list can be, so try it before you say it cannot.",
        told.reaches.join(", ")
    );
    if !told.alone.is_empty() {
        let opened = told.opened.join(", ");
        note.push_str(" That is for you yourself, the program Workroom started: ");
        note.push_str(&match (told.opened.is_empty(), told.commands_closed) {
            (true, _) => {
                "a command you run, or a tool that is a program, reaches none of them".to_string()
            }
            (false, false) => {
                format!("a command you run, or a tool that is a program, reaches only {opened}")
            }
            (false, true) => format!(
                "a command you run reaches none of them, and a tool that is a program only {opened}"
            ),
        });
        note.push_str(
            ", and is refused elsewhere. When the work needs such a program to reach a place, say so to the person: \
             the setting agent.commands_egress opens one to them.",
        );
    }
    note
}

/// Where [`AUTHOR_NOTE_ACP`] says how the agent gets a decision from the person.
const DECIDE_MARK: &str = "{decide}";

/// The note for an agent spoken to over the Agent Client Protocol, with how it gets a decision from the person: with
/// Workroom's `ask_user` when it has that tool, else by ending its turn with the question.
pub(in crate::engine) fn with_decide(note: &str, asks: bool) -> String {
    note.replace(
        DECIDE_MARK,
        if asks {
            "ask with Workroom's ask_user tool"
        } else {
            "say so in your reply and end your turn"
        },
    )
}

/// The note for an agent, with what its network reaches and, when it has them, the tools it looks things up on the web
/// with (`web.rs`): the network is closed to its commands all the same.
pub(in crate::engine) fn with_network(
    note: &str,
    told: &ToldNetwork,
    web: Option<&web::WebTools>,
) -> String {
    let mut network = network_note(told);
    if let Some(web) = web {
        network.push(' ');
        network.push_str(&web.note());
    }
    note.replace(NETWORK_MARK, &network)
}

/// Added to either note in a turn that may only read the work (a step with `access: read`).
const READER_NOTE: &str = "\n\nThis turn only reads. Your working folder is read-only in it: you cannot change, add or \
remove a file there, nothing you write anywhere is brought back, and nothing is committed. Requests to change files are \
refused. Commands that only look run: reading, listing and searching files, git log, diff, show, status, blame and grep, \
awk, and pipes of these. Variables, `$( )`, loops, scripts, builds, tests and output to a file are refused. Read what \
you need, and say what you found in your reply.";
/// The same for an agent spoken to over the Agent Client Protocol, which asks the person through its permission
/// requests and has no question tool of Workroom's.
const AUTHOR_NOTE_ACP: &str = "You are running inside Workroom, in a sandbox. Your working folder is a copy of the \
task's git worktree. Git there reads the project's history read-only (git status, diff and log work); a repository \
that a command or test makes elsewhere, such as in /tmp, is its own. Do not commit, branch or push: when your turn ends Workroom brings your files back, commits them on the task's branch and shows the \
person the diff. Finishing is the person's step: Finish merges the task's branch into the project's base branch and \
then runs the project's own command for after Finish, if it has one; Finish runs no check of its own. {network} Work \
only inside the working folder. A person answers your permission requests in Workroom's page; when you need a decision \
from them, {decide}. Create and change files with your file editing tool, not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while shell commands follow their rule for commands.";

/// Why a request was not carried out, with the HTTP status that fits.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    /// Words for a person: what was not done, why, and what they can do.
    pub text: String,
    /// What a program that calls the API can do about it, apart from the words: requests by what they are for.
    /// The answer has it as `api` beside `error`; none for most refusals.
    pub api: Option<Value>,
}

pub type R<T> = Result<T, Refusal>;

pub fn no(status: u16, text: impl Into<String>) -> Refusal {
    Refusal {
        status,
        text: text.into(),
        api: None,
    }
}

/// The last number given to a row of `queued` or of `links` since Workroom started.
static NUMBER_GIVEN: AtomicI64 = AtomicI64::new(0);

/// The number for a new row of `table`: the largest of the time in milliseconds, the highest number there plus one,
/// and the last given plus one. It is given to no row after it while Workroom lives on, so a look at a page that is a
/// few seconds old reaches no row made since (a link, `links.rs`; a waiting message, `composer/queue.rs`). Two that
/// ask at once get different numbers. A number taken and not used is no harm.
pub(in crate::engine) fn new_number(c: &Connection, table: &str) -> Result<i64, String> {
    let highest = db::one(
        c,
        &format!("SELECT COALESCE(MAX(id), 0) AS n FROM {table}"),
        [],
    )?
    .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
    let least = (highest + 1).max(crate::clock::now_ms());
    let after = |last: i64| least.max(last + 1);
    let last = NUMBER_GIVEN
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |last| Some(after(last)))
        .unwrap_or_else(|last| last);
    Ok(after(last))
}

/// What is said when a change needs the settings file and the file as it is cannot be read.
fn unusable(why: String) -> Refusal {
    no(
        409,
        format!("the settings file cannot be used: {why}. Fix it in a text editor or with `workroom config`."),
    )
}

// The statuses of a refusal, by what is wrong (docs/architecture.md, "The HTTP API's answers"):
// - 400 (`bad_input`): the request itself is wrong: its body, its query, an id in its path that is not a number, or
//   a thing its body or query names that is not there.
// - 404 (`not_found`): the thing its path names is not there, or the path is no request of the API.
// - 409 (`conflict`): the request is right, but cannot be done as things are now: a name taken, a thing in use, a
//   file that cannot be used.

/// The thing a request's path names is not there: "there is no KIND ID", with a text id in quotes.
pub fn not_found(kind: &str, id: impl std::fmt::Debug) -> Refusal {
    no(404, format!("there is no {kind} {id:?}"))
}

/// The request is wrong as it was sent: its body, its query, or a thing either names that is not there.
pub fn bad_input(text: impl Into<String>) -> Refusal {
    no(400, text)
}

/// The request cannot be done as things are now.
pub fn conflict(text: impl Into<String>) -> Refusal {
    no(409, text)
}

/// A refusal of a thing that the request's body or query named, not its path: not there is a wrong request (400),
/// not a missing address (404). Every other refusal is as it was.
pub fn named_in_body(r: Refusal) -> Refusal {
    match r.status {
        404 => Refusal { status: 400, ..r },
        _ => r,
    }
}

/// Whether a task whose turn has ended is still as that turn left it: working, with no other turn of it running.
fn as_its_turn_left_it(c: &Connection, task_id: i64) -> Result<bool, String> {
    let sql = "SELECT 1 AS n FROM tasks t WHERE t.id = ?1 AND t.state = 'working' AND NOT EXISTS \
         (SELECT 1 FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = t.id AND u.state = 'running')";
    Ok(db::one(c, sql, params![task_id])?.is_some())
}

/// A task's state and note, written: the step a task on the built-in workflow is in follows its state.
fn task_state(c: &Connection, task_id: i64, state: TaskState, note: &str) -> Result<(), String> {
    // All of it or nothing: a state that could not be saved leaves the item what it had.
    if c.is_autocommit() {
        let tx = db::write_tx(c)?;
        task_state(&tx, task_id, state, note)?;
        return tx.commit().map_err(|e| format!("database: {e}"));
    }
    db::exec(
        c,
        "UPDATE tasks SET state = ?1, note = ?2 WHERE id = ?3",
        params![state.as_str(), note, task_id],
    )?;
    // Nothing more starts on a closed task: it leaves the line of those that wait for room.
    if state.closed() {
        // Nor is it put aside any more (`later.rs`), or owed another Finish.
        db::exec(
            c,
            "UPDATE tasks SET later = '', kept_out = '' WHERE id = ?1 AND (later != '' OR kept_out != '')",
            params![task_id],
        )?;
        db::exec(
            c,
            "DELETE FROM turn_line WHERE task_id = ?1",
            params![task_id],
        )?;
        db::exec(
            c,
            "DELETE FROM turn_behind WHERE task_id = ?1",
            params![task_id],
        )?;
        words_kept::drop_said(c, task_id)?;
        let new_copy = "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = ?2";
        db::exec(c, new_copy, params![task_id, words_kept::NEW_COPY])?;
        // The files attached to its messages were kept for its turns (`composer/item_files.rs`).
        db::exec(
            c,
            "DELETE FROM item_files WHERE task_id = ?1",
            params![task_id],
        )?;
    }
    // Nor does a discarded one wait to go into the project; and one taken up again is not in it with what comes now.
    if state == TaskState::Discarded {
        db::exec(
            c,
            "DELETE FROM pull_requests WHERE task_id = ?1",
            params![task_id],
        )?;
    }
    let gone = match state {
        TaskState::Merged => "",
        TaskState::Discarded => "DELETE FROM finish_line WHERE task_id = ?1",
        _ => "DELETE FROM finish_line WHERE task_id = ?1 AND state = 'in'",
    };
    if !gone.is_empty() {
        db::exec(c, gone, params![task_id])?;
    }
    workflows::follow_builtin(c, task_id, state)
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The same value with every long string cut, for an event that is shown.
fn clip_value(v: &Value, max: usize) -> Value {
    each_text(v, &|s| clip(s, max))
}

/// `v` with every text in it, at any depth, as `f` gives it back.
fn each_text(v: &Value, f: &dyn Fn(&str) -> String) -> Value {
    match v {
        Value::String(s) => Value::String(f(s)),
        Value::Array(a) => Value::Array(a.iter().map(|x| each_text(x, f)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), each_text(x, f)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether a text in `v`, at any depth, was cut for length ([`clip_value`]).
fn is_cut(v: &Value) -> bool {
    match v {
        Value::String(s) => s.ends_with(crate::words::CLIPPED),
        Value::Array(a) => a.iter().any(is_cut),
        Value::Object(o) => o.values().any(is_cut),
        _ => false,
    }
}

/// One line that says what a tool call is about, for the record.
/// The "always allow" rows of a project or a task, as the page shows them: what each covers, in words.
fn allowed_rows(rows: Vec<Value>) -> Value {
    rows.iter()
        .map(|r| {
            let g = rules::Grant {
                tool: r["tool"].as_str().unwrap_or("").into(),
                prefix: r["prefix"].as_str().unwrap_or("").into(),
                project: true,
            };
            json!({"id": r["id"], "tool": g.tool, "prefix": g.prefix, "words": g.words(), "created_ts": r["created_ts"],
                "until_ts": r["until_ts"]})
        })
        .collect()
}

/// Put on a request, as the page shows it, the words offered for "always allow" when it runs a command, under the
/// task's grants and its agent's rules (`rules::suggest_prefixes`): `prefix`, the one that would let the command
/// through alone; `prefixes`, every one offered, which would do it together; and `still_asks`, the commands of the line
/// that keep asking whatever is allowed. Words that hold a character nobody sees are not offered. `cut`: part of what it
/// asks is not shown.
fn say_offer(
    request: &mut Value,
    tool: &str,
    input: &Value,
    (grants, rules): &(Vec<rules::Grant>, rules::Rules),
) {
    // By the rules the gate decides such a request by. One in a turn that only reads is refused there, never asked.
    let (command, rules) = rules::command_and_rules(tool, input, rules, false);
    let offer = command
        .map(|c| rules::suggest_prefixes(tool, &c, grants, &rules))
        .filter(|o| {
            o.words
                .iter()
                .all(|w| crate::unseen::written_out_exactly(w) == *w)
        })
        .unwrap_or_default();
    let alone = match (&offer.words[..], &offer.still_asks[..]) {
        ([one], []) => Some(one),
        _ => None,
    };
    request["cut"] = json!(is_cut(input));
    request["prefix"] = json!(alone);
    request["prefixes"] = json!(offer.words);
    request["still_asks"] = offer.still_asks.iter().map(|c| clip(c, 120)).collect();
}

/// What the agent calls a request of no kind Workroom knows, on one line, as it is stored (`ask_person`, gate.rs).
fn called(tool: &str, stored: &Value) -> Option<String> {
    let called = stored["called"]
        .as_str()
        .filter(|_| tool == rules::UNNAMED_TOOL)?;
    Some(crate::marks::in_header(called, "")).filter(|c| !c.is_empty())
}

fn summarize(tool: &str, input: &Value) -> String {
    let pick = |key: &str| input[key].as_str().map(str::to_string);
    let text = match tool {
        "Bash" => pick("command"),
        "Write" | "Edit" | "Read" | "MultiEdit" => pick("file_path"),
        "NotebookEdit" => pick("notebook_path").or_else(|| pick("file_path")),
        "WebFetch" => pick("url"),
        "WebSearch" => pick("query"),
        "AskUserQuestion" => input["questions"][0]["question"]
            .as_str()
            .map(str::to_string),
        // The plan's first line that says something, usually its title.
        rules::PLAN_TOOL => Some(
            input["plan"]
                .as_str()
                .and_then(|p| p.lines().map(str::trim).find(|l| !l.is_empty()))
                .map_or("plan (no plan text was sent)".to_string(), |l| {
                    format!("plan: {}", l.trim_start_matches('#').trim())
                }),
        ),
        _ => None,
    };
    clip(&text.unwrap_or_else(|| input.to_string()), 300)
}

/// End every process of a systemd scope at once. `systemctl stop` alone asks them to end with a signal that the
/// first process of a sandbox does not act on, and then waits a minute and a half before it ends them; a stop that
/// meets a sandbox while it is still being set up would hang that long. This is always called first.
fn kill_unit(unit: &str) {
    systemctl(&["kill", "--signal=SIGKILL", unit]);
}

/// End the agent's program and everything started under it. The program leads a process group of its own (see
/// `drive`), so a sandbox that bubblewrap was still setting up when the stop came, and that its "die with the
/// parent" does not cover yet, ends too: where there is no systemd scope, nothing else would end it. The group is
/// ended only while the program has not been waited for, since until then its number cannot be given to another
/// process.
pub(super) fn end_program(child: &Mutex<Child>) {
    let mut child = lock(child);
    if let Ok(None) = child.try_wait() {
        kill_group(&child);
    }
    let _ = child.kill();
}

impl Live {
    /// End the turn's program ([`end_program`]). With no sandbox nothing ends with it what left its group, as a command
    /// of Claude Code's does, so every process below it is ended first.
    fn end_program(&self, child: &Mutex<Child>) {
        if self.open.is_some() {
            let mut child = lock(child);
            if let Ok(None) = child.try_wait() {
                fence::pause::end_tree(child.id(), OPEN_TREE_WAIT);
            }
        }
        end_program(child);
    }
}

/// How long the processes of a program with no sandbox are given to hold still before they are ended as they are.
const OPEN_TREE_WAIT: Duration = Duration::from_millis(500);
/// How long the output of a program with no sandbox is waited for once it has ended: something it left running may hold
/// it open.
const LEFT_WAIT: Duration = Duration::from_secs(2);

/// End the process group that `child` leads (it was started with `process_group(0)`), so that what it started ends
/// with it. Only for a program that has not been waited for yet: until then its number, and so its group's, cannot
/// be given to another process.
fn kill_group(child: &Child) {
    if let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

/// One line read from an agent program's output, at most `max` bytes, into `buf` (emptied first).
enum Line {
    Read,
    /// The output ended, or could not be read.
    End,
    /// Longer than `max`: the rest of it is not read.
    TooLong,
}

fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> Line {
    buf.clear();
    match reader.take(max as u64 + 1).read_until(b'\n', buf) {
        Ok(0) | Err(_) => Line::End,
        Ok(_) if buf.len() > max => Line::TooLong,
        Ok(_) => Line::Read,
    }
}

/// Take a scope that has ended out of systemd's list. A scope whose program was ended while the scope was still
/// being made is kept there as "failed" until someone clears it; Workroom clears its own.
fn forget_unit(unit: &str) {
    systemctl(&["reset-failed", unit]);
}

/// End what may be left of the scope of a turn's program that was killed, once the program has been waited for.
///
/// A stop may kill the program while it still asks systemd for the scope. systemd then puts the dead program, which
/// nothing had waited for yet, into the scope, never hears that the scope is empty, and keeps it as active for good; the
/// order to end it that came with the stop was too early to find it. Now that the program has been waited for, nothing can
/// be put into the scope any more.
///
/// Only before the session is said to be idle: the next turn's scope may have the same name.
fn end_killed_unit(unit: &str) {
    // Not waited for: a scope with nothing in it ends at once.
    systemctl(&["stop", "--no-block", unit]);
}

/// Ask this user's systemd for something. What it says is not read: the scope may be gone already.
fn systemctl(args: &[&str]) {
    let program = test_hook!("WORKROOM_TEST_SYSTEMCTL");
    let _ = Command::new(program.as_deref().unwrap_or(fence::session::SYSTEMCTL))
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// How the words begin that say that the agent's program takes nothing any more.
const NOT_WRITTEN: &str = "could not write to the agent";

/// Write one line to the program's input. Only the input's own lock is held while the write may block.
fn write_line(stdin: &Mutex<Option<ChildStdin>>, line: &str) -> Result<(), String> {
    let mut guard = lock(stdin);
    let pipe = guard.as_mut().ok_or("the agent's input is closed")?;
    pipe.write_all(format!("{line}\n").as_bytes())
        .and_then(|_| pipe.flush())
        .map_err(|e| format!("{NOT_WRITTEN}: {e}"))
}

/// The first line of a text as a short subject (a commit's, a chat's name), with nothing added but the cut mark.
///
/// A line that is too long is cut between words, at the last space that keeps at least half of it, so no word is
/// cut in two; a line with no such space (one long word, a URL) is cut where it must be.
fn subject_line(text: &str, max: usize) -> String {
    let first = text.lines().next().unwrap_or("").trim();
    if first.len() <= max {
        return first.to_string();
    }
    let mut at = max;
    while at > 0 && !first.is_char_boundary(at) {
        at -= 1;
    }
    let cut = &first[..at];
    // Cut just before a space, it ends on a whole word already.
    let cut = match cut.rfind(char::is_whitespace) {
        _ if first[at..].starts_with(char::is_whitespace) => cut,
        Some(space) if space >= max / 2 => &cut[..space],
        _ => cut,
    };
    let cut = cut.trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—(".contains(c));
    format!("{cut}…")
}

fn subject(task_id: i64) -> String {
    format!("task/{task_id}")
}

fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 32 {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// The name a task's branch gets; where the repository has it already, a number follows (`worktree_and_session`).
fn branch_name(task_id: i64, title: &str) -> String {
    format!("workroom/t{task_id}-{}", slug(title))
        .trim_end_matches('-')
        .to_string()
}

/// Write the settings that keep the sign-in from the agent's tools. The folder holds this one file and nothing else:
/// the agent program merges whatever other settings it finds beside it.
fn write_wall(home: &Path) -> Result<(), String> {
    let dir = home.join("wall");
    let fail = |e: std::io::Error| format!("cannot write the wall's settings: {e}");
    for entry in std::fs::read_dir(&dir).map_err(fail)? {
        let path = entry.map_err(fail)?.path();
        if path.file_name() != Some(std::ffi::OsStr::new("managed-settings.json")) {
            return Err(format!(
                "{} does not belong in the wall's settings folder; move it away and start Workroom again",
                path.display()
            ));
        }
    }
    let file = dir.join("managed-settings.json");
    let text = format!("{:#}\n", wall::settings(home)?);
    // Left alone when it is right: the agent program reloads its settings when the file changes.
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file())
        && std::fs::read_to_string(&file).is_ok_and(|now| now == text)
    {
        return Ok(());
    }
    // Written beside the folder, not in it: the agent program reads every file it finds there.
    let opts = crate::fsutil::WriteOpts {
        private: true,
        fsync: false,
        temp_in: Some(home),
    };
    crate::fsutil::write_atomic(&file, text.as_bytes(), opts).map_err(fail)
}

/// What Workroom was started with.
pub struct Config {
    pub fence_bin: PathBuf,
    /// This program, shown inside the sandbox for the check before every tool call (`wall.rs`).
    pub program_bin: PathBuf,
    /// The agents as the settings said when this program started. The engine reads them again when the settings file
    /// changes (`Engine::agents`).
    pub agents: crate::settings::Agents,
    /// The settings file as it was before `agents` were read from it: what comes until the engine is open can take
    /// minutes, and a change in them is read then.
    pub(crate) settings_seen: Seen,
    /// The settings given on the command line (`--home`, `--port`), and every setting as this program started with
    /// it. The Settings panel compares the file with them to say what a restart would change: only where the page is
    /// served from (`settings::Setting::at_start`).
    pub flags: Vec<(&'static str, String)>,
    pub settings_at_start: Vec<crate::settings::Resolved>,
    /// The port the page listens on (the one it was given, or the one the system chose for `--port 0`); none where
    /// no page is served.
    pub page_port: Option<u16>,
}

struct TurnHandle {
    /// The program's input, with a lock of its own: a write that blocks (a program that does not read) must not
    /// hold up a stop, or an answer to another request.
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Child>>,
    /// The systemd scope the program runs in, when there is one.
    unit: Option<String>,
    /// Permission requests a person has not answered yet, by our id.
    pending: HashMap<i64, Pending>,
    /// The same requests as the gate decided them, kept to be decided again when the person allows more.
    held: HashMap<i64, Arc<gate::Held>>,
}

/// A request of the agent's that waits for a person, with what is needed to answer it.
#[derive(Clone)]
enum Pending {
    /// Claude Code's: its request id and the full input.
    Claude { request_id: String, input: Value },
    /// An ACP agent's: the JSON-RPC id of its request and the options it offered.
    Acp { id: Value, options: Vec<Value> },
    /// What a tool of Workroom's own asks (`ask_user`, `asking.rs`; the web tools, `web.rs`): the call that waits for
    /// the answer, which is handed `{"answers": ...}`, `{"allowed": true}` or `{"declined": TEXT}`.
    Workroom {
        to: std::sync::mpsc::SyncSender<Value>,
    },
}

/// A session's fence and what runs in it now. It lives as long as this Workroom process: after a restart the next
/// turn makes a new fence over the same folders.
pub struct Live {
    /// Which session it is, and of which task.
    sid: i64,
    task_id: i64,
    fence: Mutex<Session>,
    /// It has no sandbox, by the person's choice (`no_sandbox.rs`).
    open: Option<no_sandbox::Open>,
    /// Why Workroom ended the turn that runs, when it did for a reason of its own; cleared as the next one starts.
    ended_for: Mutex<Option<String>>,
    /// The outcome of the turn that runs, where Workroom ended it early as its step had no need of it any more
    /// (`ended_early.rs`); cleared by a person's stop, and as the next one starts.
    ended_early: Mutex<Option<String>>,
    egress: Option<Proxy>,
    /// The agent program it was made for, for what is said when that is only a launcher (`launchers.rs`).
    started: launchers::Started,
    /// How much the model thinks in the turn that runs or starts, for Pi (`pi_thinking.rs`).
    pi_thinks: Mutex<Option<pi_thinking::PiThinks>>,
    turn: Mutex<Option<TurnHandle>>,
    /// A person asked to stop the turn that is running or starting. The turn's thread reads it around the start
    /// of the program, so a stop that comes before the program exists still ends it.
    stop_asked: AtomicBool,
    /// The program kept running after its result and Workroom ended it.
    lingered: AtomicBool,
    /// The person approved the agent's plan in the turn that runs (they allowed `rules::PLAN_TOOL`): the task left
    /// plan mode, and the turn's requests to change files are no longer refused for it.
    plan_approved: AtomicBool,
    /// A Claude Code turn that takes a person's message while it runs (it reads it in as soon as its tool calls
    /// end, as Claude Code does in a terminal): the turn's own context, until its last answer.
    steerable: Mutex<Option<TurnCtx>>,
    /// Steering state for an ACP agent's running program (`acp_steer.rs`), kept across warm turns.
    steering: Mutex<acp_steer::Steering>,
    /// The sign-in of an agent other than Claude Code, shown only until its conversation is open. None: Claude Code,
    /// no sign-in, or one that is shown for the whole turn.
    sign_in: Option<entry::SignInShown>,
    /// What the sandbox was made of (`session::fence_of`). A session whose agent's settings changed since gets a new
    /// sandbox before its next turn.
    built_for: String,
    /// The person's folders the sandbox shows (`shares.rs`), as they were when it was made: what the agent is told of
    /// them is said from these, so it is never told of one that came or went while the work was copied in.
    shares: Vec<Value>,
    /// The tools (MCP servers) the sandbox was made with, as they were then: what the turns in it have, whoever they
    /// are given to in the settings by then ([`Engine::agent_in_turn`]).
    given: Vec<agent::mcp::McpServer>,
    /// What this session has open at the services among them (`services.rs`).
    services: services::OfSession,
    /// The commit the work copy holds: the one the task's worktree was at when it was handed in, then the one each
    /// turn that brought its work back left the branch at, when that is the turn's own commit on it. A turn starts
    /// on this commit (`turns.head_start`): what its agent sees. A sandbox whose worktree has moved to another one
    /// since is made anew before the next turn.
    handed_from: Mutex<String>,
    /// The copies of the other projects the task changes too (`turn/keep_parts.rs`), each with the commit it holds, as
    /// `handed_from` says it of the work copy.
    parts: Mutex<Vec<part_copies::PartCopy>>,
    /// The next turn gets a new sandbox: this one's work copy holds a file a turn was refused for (`own_lists.rs`),
    /// which the person puts right in the task's worktree.
    remake: AtomicBool,
    /// The program kept ready after the last turn, held still (`warm.rs`); none when programs are not kept.
    warm: Mutex<Option<warm::Kept>>,
    /// The project's setup ran on this sandbox's work copy and ended with 0, or the project has none (`setup.rs`):
    /// it is not run again before the next turn in this sandbox.
    set_up: AtomicBool,
    /// The turn whose program may be kept after its answer: its answer asks for that ([`Live::park`]) instead of
    /// closing the program's input. 0: none.
    may_park: AtomicI64,
    /// The last turn whose answer asked for its program to be kept. A late ask of an earlier turn's, in the same
    /// program kept since, is lower than the turn that runs and ends nothing.
    park: AtomicI64,
    /// The ACP agent's requests that a rule refused in the turn that runs, each as what it asked and why it was
    /// refused. ACP carries no words with a refusal, so an agent that stops on one is told them after the turn
    /// (`acp.rs`, `refusal_follow_up`).
    refused: Mutex<Vec<(String, String)>>,
    /// How many messages, a person's or an agent's, went into turns while they ran ([`Live::went_in`]).
    messages_in: AtomicUsize,
}

impl Live {
    /// So many messages just went into the turn that runs, as `steer` and `steer_messages` say it: an agent that was
    /// told something is not going round any more (`going_round.rs`). Gives the number back.
    fn went_in(&self, messages: usize) -> usize {
        self.messages_in.fetch_add(messages, Ordering::SeqCst);
        messages
    }

    /// The turn that runs or starts is to end: a person asked for that, or Workroom ended it itself. Its thread asks around
    /// the start of the program, so an end that comes before there is a program still ends it.
    fn is_ended(&self) -> bool {
        self.stop_asked.load(Ordering::SeqCst) || lock(&self.ended_for).is_some()
    }
}

#[derive(Clone)]
struct TurnCtx {
    /// The rules the turn started with. A request is decided by the stricter of these and the rules as they are now.
    rules: agent::rules::Rules,
    sid: i64,
    task_id: i64,
    turn_id: i64,
    turn_no: i64,
    role: String,
    prompt: String,
    resume: String,
    /// Where the resumed conversation's own total stood when its last turn was over, as Workroom kept it (nothing for a
    /// new one). The program may start from another (`budgets::Count`).
    total_before: crate::budgets::Total,
    /// The agent program the turn runs, the account it runs as, and whether it runs on a model server of the person's
    /// own: what the meter needs to say why a turn reported no cost, and plan usage which account the turn used.
    kind: AgentKind,
    account: String,
    own_server: bool,
    /// Why no cost of its turns is kept, empty where one is (`budgets::no_price`).
    no_price: &'static str,
    /// That server's address as the account gives it, empty for none: what a failed turn's words name in place of
    /// the sandbox's bridge to it.
    server_url: String,
    model: String,
    /// The thinking level chosen for the task; empty leaves it to the agent.
    effort: String,
    mode: String,
    /// What the step the task was in when the turn started lets an agent do with the work (`access.rs`): change it,
    /// only read it, or try things in a copy of which nothing is kept.
    access: Access,
    /// The commit the turn started on: the one its work copy holds (`Live::handed_from`); empty when it could not
    /// be read.
    head: String,
    worktree: PathBuf,
    /// Files and images that go with the prompt, and files of the work copy it points at.
    extra: composer::Extra,
    /// The turn runs with no sandbox (`Live::open`).
    open: Option<no_sandbox::Open>,
    /// The person's folders the turn's sandbox shows (`Live::shares`).
    shares: Vec<Value>,
    /// The other projects' copies the turn can change (`Live::parts`).
    parts: Vec<part_copies::PartCopy>,
    /// The rows of `budget_allowed` whose turns a person allowed past a stop this turn used: given back when its
    /// program never starts.
    allowed: Vec<i64>,
    /// What the turn's agent was told for taking the item over from another agent (`agent_for_turn`), empty when
    /// it took nothing over: told again by a retry that starts a new conversation.
    switch_told: String,
    /// Who started the turn (the record's actor of its prompt), and what set that off (the record's principal),
    /// for a start again of it by Workroom after its account's usage limit cut it.
    by: String,
    principal: Option<String>,
    /// Who started it, or for whom it runs (`crate::people`).
    person: String,
    /// How often the turn's account's sign-in was made void when the turn started (`kept_for_me.rs`).
    plan_void: u64,
}

#[cfg(test)]
impl TurnCtx {
    /// A turn's context with nothing in it, for tests of what reads one.
    fn for_tests() -> TurnCtx {
        TurnCtx {
            rules: agent::rules::Rules::default(),
            sid: 1,
            task_id: 1,
            turn_id: 1,
            turn_no: 1,
            role: "author".into(),
            prompt: String::new(),
            resume: String::new(),
            total_before: crate::budgets::Total::default(),
            kind: AgentKind::Claude,
            account: "claude".into(),
            own_server: false,
            no_price: "",
            server_url: String::new(),
            model: String::new(),
            effort: String::new(),
            mode: "ask".into(),
            access: Access::Writes,
            head: String::new(),
            worktree: PathBuf::new(),
            extra: composer::Extra::default(),
            open: None,
            shares: Vec::new(),
            parts: Vec::new(),
            allowed: Vec::new(),
            switch_told: String::new(),
            by: "person".into(),
            principal: None,
            person: String::new(),
            plan_void: 0,
        }
    }
}

/// What the model's messages in a turn held (`TurnEnd::parts`).
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
struct Parts {
    texts: usize,
    thoughts: usize,
    tools: usize,
    last: &'static str,
}

impl Parts {
    /// One more part of the model's: `text` with words, `blank` text, `thinking` or `tool_use`.
    fn saw(&mut self, kind: &'static str) {
        match kind {
            "text" => self.texts += 1,
            "thinking" => self.thoughts += 1,
            "tool_use" => self.tools += 1,
            _ => {}
        }
        self.last = kind;
    }

    fn silence(&self) -> crate::workflows::Silence {
        crate::workflows::Silence::of(self.texts, self.thoughts, self.tools, self.last)
    }
}

#[derive(Default)]
struct TurnEnd {
    outcome: Option<Outcome>,
    result: Option<Value>,
    stderr: String,
    error: Option<String>,
    said: String,
    /// What the model's messages in this turn held, for why a turn left no words (`workflows::Silence`): how many
    /// parts held words, thinking and tool calls, and what the last part was (`text`, `blank`, `thinking`,
    /// `tool_use`).
    parts: Parts,
    /// The calls of the program's own web tools, by their id, each with what it asks for: their answers are text from
    /// outside (`note_origins.rs`).
    own_web: HashMap<String, String>,
    /// The last calls, the agent's and each helper's, among which equal ones are counted.
    rounds: going_round::Rounds,
    init_seen: bool,
    /// The program wrote a line on its output, whatever it said.
    heard: bool,
    /// The turn went to a program kept ready from the last one: nothing started, so no start is said.
    kept: bool,
    /// The page was told the model is thinking (Claude Code's `thinking_tokens`): once a turn.
    thinking_said: bool,
    /// Claude Code: the tokens of its conversation after its last answer, and the model that gave it.
    context: Option<(i64, String)>,
    /// What the turn has used, for the meter (`budgets/`), counted as it goes, and when the program is asked for more
    /// of it (`turn/count.rs`); the model that answered last; and an ACP agent's last word on what its conversation
    /// has cost so far (an amount and its unit). Each is none or empty when the program did not say.
    count: crate::budgets::Count,
    asking: turn::Asking,
    /// What the turn had cost at its last answer (`result`): a turn can have several, each shown with its own.
    answer_cost: f64,
    model: String,
    acp_cost: Option<(f64, String)>,
    /// How far Copilot CLI's own lines on what it used were read (`acp_used.rs`).
    records: acp_used::Records,
    /// Where an ACP agent's turn stands.
    acp: acp::AcpTurn,
    /// The program said its account's usage limit refused it (`rest.rs`).
    limit: Option<rest::Limit>,
    /// The account whose plan the numbers in its messages are of, from the program's start on.
    plan_of: Option<plan_usage::from_turn::PlanOf>,
    /// The program was kept ready after its answer, held still (`warm.rs`), instead of being ended.
    parked: bool,
    /// The agent stopped without a word after a rule refused one of its requests, or its reply was cut off at its
    /// model's length limit: what Workroom tells it in a turn of its own, which starts at once after this one.
    follow_up: Option<String>,
    /// The reply was cut off at the model's length limit (the follow-up, if any, asks the agent to go on).
    cut_off: bool,
    /// The agent's answer came, and failed the turn as it was: it stopped at its most steps, say.
    answered: bool,
}

/// Shared state and locks for the running Workroom server.
///
/// Lock ordering (audited: no cycles; never acquire an outer lock while holding an inner one):
/// - `starting` is the outermost lifecycle gate (turn start, merge, update, reopen, discard,
///   restart). It may acquire any lock below; none below may acquire `starting`. A turn's start lets it go while its
///   task's files are copied, with the task marked (`starting.rs`): then only what is about that task, and a restart,
///   waits for it.
/// - `room` is taken under `starting` or alone, and may acquire `flowing`, `bringing`, and the leaf locks.
/// - `hub`, `offers`, and `awaiting` may call `self.db(...)` while held (`emit`, `keep_offer`,
///   `steer_messages`). `db` is a leaf and calls no other `Engine` lock, and so is the lock in `reads`, taken instead of it.
/// - `offers` may acquire `offered`, a leaf like those below, which is let go before anything is written.
/// - `verified` may acquire `record_checked` (both under `ledger::record::read_lock`).
/// - `seeding`, `ready`, `firing`, `flowing`, `checking`, `own_words_trials`, `following`, and `to_follow` are independent operation gates.
///   `quick_after` is a leaf lock. `quick_begins` may acquire `quick_after`, `hub` and the leaf locks, and nobody who
///   holds one of those waits for it.
/// - A copy of a ready-made build (`ahead.rs`) has locks of its own. Its `work` is taken before `ready` and `db`, as it is
///   decided whether the copy is made, so nobody who holds one of those waits for a piece of it. `ahead` may be taken under
///   `ready`, and acquires only a copy's `stands` and `source` and the lock of the runs' lines in `check_line`, which
///   are leaf locks. A thread at the lowest priority
///   takes none of `Engine`'s locks, and of a copy's only what it needs for a piece.
/// - The locks of `finish_line` are leaf locks. A project that is marked in it moves its line: whoever marked it may
///   acquire `starting` and all below, and nobody waits for a mark.
/// - `db`, `live`, `retried`, `refusal_told`, `cut_off_told`, `consent_word`, `agents`, `commands`, `making`, `intake`,
///   `backup_next`, `changed_files`, `clash_counts`, `restarting`, `servers_off`, `tidied`, `lead_settling`, `room_goes`,
///   `lead_refused`, `paused_looks`, `sign_in_looks`, `not_saved`, those in `disk_room` and in `moves`, and the marks in `starting` are leaf locks.
/// - `plan_looks` acquires `db` and nothing else. The line takes it under `room` (`kept_found`).
/// - `recorder` has locks of its own (`recorder.rs`), which are leaves too: it calls nothing of `Engine` under them.
/// - Outside `Engine`, `SAVING_ORG_FILES` is always acquired before `SAVING_SETTINGS`. The lock of a press of Pause or Start
///   again on an agent (`agent_stop.rs`) is taken with nothing held, before any other.
/// - Reading the agents (`agents()`, and all that asks it, such as `agent_of_task`) is allowed under every lock but
///   `db`, the recorder's and `agents`: any read may be the first to see a changed settings file, and in its caller's stack
///   it takes these three only, one after the other. Nothing that takes another lock may be added to it.
/// - What a changed file sets off for the tasks (`settle_programs`) acquires `room`, `hub`, the marks in `starting` and
///   leaf locks. So it is called with no lock held but `starting`; a read of the agents leaves it to a thread that
///   holds none (`settle_soon`).
pub struct Engine {
    pub home: PathBuf,
    /// The person who runs this computer (`people::own`). Read once: only a database put back, with Workroom stopped,
    /// names another.
    pub own_person: String,
    pub cfg: Config,
    db: Mutex<Connection>,
    /// The connection the page's main answers are read on (`page_reads.rs`).
    reads: Reads,
    /// The searches of what was said that pages have under way (`find_said.rs`).
    finding: find_said::Finding,
    /// The index that search asks first (`said_index.rs`, tended by `said_upkeep.rs`).
    said_index: crate::said_index::Care,
    /// The record, and the steps that wait to go into it.
    recorder: Arc<Recorder>,
    hub: Mutex<Vec<SyncSender<(i64, String)>>>,
    live: Mutex<HashMap<i64, Arc<Live>>>,
    /// Whether a turn's work copy was found to hold `HEAD` or `.git`, cached per turn id (`git_look.rs`).
    git_repos: Mutex<HashMap<i64, bool>>,
    /// The tasks whose turn the last stop cut and whose work is still being brought back (`recover.rs`).
    bringing: Mutex<HashMap<i64, recover::Bringing>>,
    starting: starting::Gate,
    /// The sign-ins to services that wait for the person to come back from their browser.
    connecting: services::Connecting,
    /// The places turns take on their account and on the machine while they start (`turn_line.rs`).
    room: Mutex<turn_line::Room>,
    /// What the line shows, made once for all who ask at the same time (`Engine::line_as_shown`).
    line_shown: shared_answer::Shared<HashMap<i64, Value>>,
    /// Tells who waits for a task that something happened to it (`standing.rs`).
    stirred: stirred::Stirred,
    /// The model servers of the person's own that were found off (`own_servers.rs`).
    servers_off: own_servers::ServersOff,
    /// When the accounts were asked how much of their plan is used, for the turns that wait for it (`kept_for_me.rs`).
    plan_looks: Mutex<kept_for_me::Looks>,
    /// When the accounts were asked until when they are signed in (`sign_in_ends.rs`).
    sign_in_looks: Mutex<sign_in_ends::Looks>,
    /// The pause that the line found last to hold each task's turn (`agent_pause.rs`).
    paused_looks: Mutex<HashMap<i64, agent_pause::Pause>>,
    /// The order in which finished work goes into its project (`finish_line.rs`).
    finish_line: finish_line::Line,
    /// The pull requests that finished work went online in (`pull_follow.rs`).
    pulls: finish_pull::Pulls,
    /// The restart that was asked for and waits for the commands that run to end; no turn starts meanwhile
    /// (`restart.rs`).
    restarting: Mutex<restart::Restarting>,
    /// Sessions whose turn Workroom has started again once by itself, after the sign-in was lost in it.
    retried: Mutex<HashSet<i64>>,
    /// Sessions whose agent Workroom has told, in a turn it started by itself, why a rule refused a request the
    /// agent stopped on. Once in a row: an agent that stops again on a refusal is left to the person.
    refusal_told: Mutex<HashSet<i64>>,
    /// Sessions whose agent's reply reached its model's length limit, with how many times in a row Workroom asked it
    /// to go on (`acp.rs`, `after_cut_off`).
    cut_off_told: Mutex<HashMap<i64, u32>>,
    /// The last check of the whole record, and the record and its anchor copy's database as they were when it ran.
    verified: Mutex<Option<((Seen, Seen), Value)>>,
    /// Where the last check that found the record intact stood, for the next to go on from (`report::verify_since`).
    record_checked: Mutex<Option<ledger::report::Checked>>,
    /// The record's last word about consent, and the record file as it was when it was read.
    consent_word: Mutex<Option<(Seen, Option<crate::consent::Last>)>>,
    /// "Before you start" was refused to somebody since the clock last looked: work may wait for it (`consent_again`).
    consent_refused: AtomicBool,
    /// Tasks whose check runs now, each with who asked for another meanwhile (the person, or Workroom), if anyone.
    checking: Mutex<HashMap<i64, Option<check::AskedBy>>>,
    /// The checks a person can end now, by their task: set, the check ends (`Engine::stop_check`).
    check_stops: Mutex<HashMap<i64, check::Stop>>,
    /// Tasks whose quick check Workroom runs after a turn now (`quick_after.rs`). Never in `checking`: it is no check.
    quick_after: Mutex<HashMap<i64, quick_after::Runs>>,
    /// Held while one of these is looked for and begun, so that one work never gets two.
    quick_begins: Mutex<()>,
    /// The trials that are made of quick checks from a person's sentences: the task, and whether how it goes on hangs on
    /// it (`own_words.rs`).
    own_words_trials: Mutex<Vec<(i64, bool)>>,
    /// The agents' own runs of a check (`run_check`), a line for each task.
    check_line: check_line::Lines,
    /// The sandboxes whose commands may be paused while memory is short (`memory_watch.rs`).
    memory_watch: Arc<memory_watch::Watch>,
    /// Held while an agent or the person changes a project's memory or files: a change is looked at, recorded and
    /// written whole before the next, since calls of one agent, and of several, come side by side.
    keeping: Mutex<()>,
    /// Tasks with a turn that runs, or has ended while what follows it (the check, the workflow, a waiting message)
    /// has not begun yet, each with how many such turns (`standing.rs`).
    following: Mutex<HashMap<i64, usize>>,
    /// Turns that run or have ended and whose task's workflow has not taken up their end, each with its task
    /// ([`Engine::turn_to_follow`]).
    to_follow: Mutex<HashMap<i64, i64>>,
    /// Held while a new check copy is seeded from its project's seed, and while a merge puts a new seed in its place
    /// (`check.rs`): a copy is never seeded from two seeds at once.
    seeding: Mutex<()>,
    /// Held while a project's ready-made build is copied for a task, and while a new one takes its place (`ready.rs`).
    ready: Mutex<()>,
    /// A ready-made build is being made: one at a time.
    making_ready: AtomicBool,
    /// The copies of ready-made builds that are made, or lie ready, for tasks that have made no run yet (`ahead.rs`), by
    /// the task.
    ahead: Mutex<HashMap<i64, Arc<ahead::Copying>>>,
    /// What each agent said it offers, at Workroom's start or in a turn, by the agent's name, program and words, as
    /// the `agent_offers` table keeps it (see `probe`).
    offered: Mutex<probe::Offered>,
    /// Held while one of them changes, until the table has it.
    offers: Mutex<probe::Offers>,
    /// The agents as the settings file says now, the file as it was when they were read, and why the file as it is
    /// now could not be used, when it could not (the agents before it stay).
    agents: Mutex<(Seen, Arc<crate::settings::Agents>, Option<String>)>,
    /// Held while what a changed settings file no longer allows is taken back ([`Engine::agents`]).
    taking_back: taking_back::TakingBack,
    half_saved: half_saved::HalfSaved,
    /// Tasks whose workflow is acting now (`actions/`): one chain of actions at a time for each.
    flowing: Mutex<HashSet<i64>>,
    /// How often a task was put into `flowing` or taken out of it, counted while `flowing` is held: a read that
    /// finds it unchanged afterwards knows that `flowing` stood still meanwhile ([`Engine::with_acted_on`]).
    flow_changes: AtomicUsize,
    /// Held while it is decided whether a workflow has room for an item, until the item is there (`actions/room.rs`).
    step_room: Mutex<()>,
    /// Items that are let go into a step now, and are not there yet: their place is taken (`actions/room.rs`).
    room_goes: Mutex<HashSet<i64>>,
    /// Tasks whose workflow runs a command now, each with the flag that stops it.
    commands: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    /// Tasks whose workflow's command waits for its place, each with the number of the wait that a thread asks for
    /// (`actions/command_wait.rs`).
    command_waiters: Mutex<HashMap<i64, i64>>,
    /// Tasks whose made files are written again now, at an update or a finish (`made.rs`): each is in `flowing` and in
    /// `commands` too, and this tells it from a workflow's.
    making: Mutex<HashSet<i64>>,
    /// Tasks whose update that waited for a turn's end is made now, each by one thread (`update_waits.rs`).
    updating: Mutex<HashSet<i64>>,
    /// Schedules' next times and hooks' counts, in memory (`intake.rs`).
    intake: Mutex<intake::Intake>,
    /// Held while a schedule or a hook makes an item: one at a time.
    firing: Mutex<()>,
    /// The scratch folders of the sandboxes that run, for the look at the free space (`scratch.rs`).
    scratches: scratch::Watch,
    /// This engine, for what starts a thread from a place that has only `&self`.
    me: std::sync::OnceLock<std::sync::Weak<Engine>>,
    /// The calls of `send_message` that wait for the answer to their message (`messages/`): the answer goes to the
    /// waiting call, not into the turn.
    awaiting: Mutex<messages::Awaiting>,
    /// When the next daily backup is due (`backups.rs`); 0 before the first look.
    backup_next: Mutex<i64>,
    /// A backup is being made now.
    backing_up: AtomicBool,
    /// The one-time clearing of lines agents had sent again, and the space given back (`space.rs`).
    space: space::Space,
    /// What the clock thread has done lately (`clock.rs`): when it last got on, whether a look is under way, and
    /// how many looks in a row failed. `health` reads it.
    clock_seen: health::ClockSeen,
    /// Which of the parts that are held for a moment only could not be had at the last looks of the thread that watches them (`health.rs`).
    held_seen: health::HeldSeen,
    /// What happened and could not be saved yet (`saved.rs`).
    unsaved: saved::Unsaved,
    /// When this engine started.
    started_ts: i64,
    /// When merged tasks' worktrees and branches were last looked at (`tidy.rs`); 0 before the first look.
    tidied: Mutex<i64>,
    /// What the person was told of each task whose Discard was refused (`discard_keeps.rs`).
    not_saved: Mutex<HashMap<i64, discard_keeps::Told>>,
    /// What the looks for room on the disk keep between them (`disk_room.rs`).
    disk_room: disk_room::Room,
    /// Projects whose coordinator's news waits a while for more before it is told (`leads.rs`).
    lead_settling: Mutex<HashSet<i64>>,
    /// The news whose start was refused, by its message, and when, where only trying again tells whether it goes now
    /// (`leads.rs`).
    lead_refused: Mutex<HashMap<i64, Option<std::time::Instant>>>,
    /// What is kept between two looks at whose move the tasks wait for (`whose_move.rs`).
    moves: whose_move::Moves,
    /// Tasks whose wait for other tasks is being looked at or ended (`starts_after.rs`).
    after_looking: Mutex<HashSet<i64>>,
    /// The files each open task has changed, as last read (`same_files.rs`).
    changed_files: Mutex<HashMap<i64, same_files::Changed>>,
    /// Tasks beside which something is being asked now (`aside.rs`): one side question of a task at a time.
    asides: Mutex<HashSet<i64>>,
    /// The changes of agents' notes that the database does not have to their end yet (`agent_notes.rs`).
    note_changes: Mutex<agent_notes::Unended>,
    /// How many files of a task clash with the newest version of its project, as last worked out (`clash_count.rs`).
    clash_counts: Mutex<HashMap<i64, clash_count::Counted>>,
}

/// What a set of files looked like: which file each is, its size and its modification and status-change times.
/// Any write to a file changes its status-change time, and its owner cannot set that time back, so an answer worked
/// out from these files still holds while `Seen` is the same. A file that is not there is `None`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Seen(Vec<Option<[i64; 7]>>);

impl Seen {
    /// The settings file, taken before it is read: a change from then on is one that was not read.
    pub(crate) fn of_settings() -> Seen {
        let file = crate::settings::file_path();
        // Where it is a link (a folder of dotfiles), also the file it leads to, which a change changes.
        let to = file.as_ref().and_then(|p| p.canonicalize().ok());
        Seen::of(&file.into_iter().chain(to).collect::<Vec<_>>())
    }

    /// The same without the status-change time, for SQLite's files: a reader that opens the database changes that
    /// time on its write-ahead log without writing to it. A write still moves the modification time.
    pub(crate) fn written(paths: &[PathBuf]) -> Seen {
        let mut s = Seen::of(paths);
        for m in s.0.iter_mut().flatten() {
            m[5] = 0;
            m[6] = 0;
        }
        s
    }

    pub(crate) fn of(paths: &[PathBuf]) -> Seen {
        use std::os::unix::fs::MetadataExt;
        Seen(
            paths
                .iter()
                .map(|p| {
                    std::fs::symlink_metadata(p).ok().map(|m| {
                        [
                            m.dev() as i64,
                            m.ino() as i64,
                            m.size() as i64,
                            m.mtime(),
                            m.mtime_nsec(),
                            m.ctime(),
                            m.ctime_nsec(),
                        ]
                    })
                })
                .collect(),
        )
    }
}

/// How often [`Engine::with_acted_on`] reads before it gives up on a moment in which no run of actions begins or
/// ends.
const STEADY_TRIES: usize = 3;

/// The tasks a workflow was acting on at the moment some rows were read.
pub(in crate::engine) struct ActedOn {
    on: HashSet<i64>,
    /// No such moment was found: every task counts.
    unsteady: bool,
}

impl ActedOn {
    /// Was a workflow acting on this task then?
    pub(in crate::engine) fn has(&self, task: &Value) -> bool {
        self.unsteady || self.on.contains(&task["id"].as_i64().unwrap_or(0))
    }
}

impl Engine {
    /// Read tasks' rows together with which of them a workflow is acting on, as one moment.
    ///
    /// A move writes a task's row more than once (the new step, then what that step does on entering), and the run of
    /// actions that makes it holds the task in `flowing` from before the first of these writes until after the last.
    /// Rows read first and `flowing` asked afterwards show a task read between two such writes as one at rest, in its
    /// new step and not yet waiting for anyone. So the count of what went into `flowing` and out of it is read with
    /// `flowing` before the rows, and again after: where it has not moved, no run began or ended while the rows were
    /// read, and `flowing` as it was says which of them are in the middle of one. Where it has moved, the rows are
    /// read again; where it moves at each of [`STEADY_TRIES`] reads, every task counts as acted on, for this answer.
    ///
    /// Not covered: a new task, whose row is there a moment before the run for its first step holds it.
    fn with_acted_on<T>(&self, mut read: impl FnMut() -> R<T>) -> R<(T, ActedOn)> {
        let mut tries = 0;
        loop {
            let (changes, on) = {
                let flowing = lock(&self.flowing);
                (self.flow_changes.load(Ordering::SeqCst), flowing.clone())
            };
            let rows = read()?;
            tries += 1;
            let steady = self.flow_changes.load(Ordering::SeqCst) == changes;
            if steady || tries == STEADY_TRIES {
                let on = if steady { on } else { HashSet::new() };
                return Ok((
                    rows,
                    ActedOn {
                        on,
                        unsteady: !steady,
                    },
                ));
            }
        }
    }

    /// What `f` gives of the database. Inside another such call it may be refused (`page_reads::Inside`).
    #[track_caller]
    fn db<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> R<T> {
        let at = std::panic::Location::caller();
        let _inside = page_reads::Inside::begin(at).map_err(|e| no(500, e))?;
        match self.reads.take(f) {
            Ok(read) => read,
            Err(f) => f(&lock(&self.db)),
        }
        .map_err(|e| no(500, e))
    }

    fn row(&self, table: &str, id: i64) -> R<Value> {
        let (from, kept_as) = match table {
            "projects" => (project_folder::ROWS, Some("a project's row")),
            "tasks" => (table, Some(read_once::TASK)),
            _ => (table, None),
        };
        let read = || {
            self.db(|c| {
                db::one(
                    c,
                    &format!("SELECT * FROM {from} WHERE id = ?1"),
                    params![id],
                )
            })?
            .ok_or_else(|| not_found(table.strip_suffix('s').unwrap_or(table), id))
        };
        match kept_as {
            Some(what) => read_once::once(what, id, read),
            None => read(),
        }
    }

    /// A task's row, typed (`rows.rs`): a column named wrong is an error where [`Engine::row`] would give null.
    fn task(&self, id: i64) -> R<rows::Task> {
        read_once::once(read_once::TASK_TYPED, id, || {
            self.db(|c| {
                db::typed_one(
                    c,
                    "SELECT * FROM tasks WHERE id = ?1",
                    params![id],
                    rows::Task::from_row,
                )
            })?
            .ok_or_else(|| not_found("task", id))
        })
    }

    /// A project's row, typed as [`Engine::task`] is.
    fn project(&self, id: i64) -> R<rows::Project> {
        read_once::once("a project, typed", id, || {
            self.db(|c| {
                db::typed_one(
                    c,
                    &format!("SELECT * FROM {} WHERE id = ?1", project_folder::ROWS),
                    params![id],
                    rows::Project::from_row,
                )
            })?
            .ok_or_else(|| not_found("project", id))
        })
    }

    /// A turn's row, typed as [`Engine::task`] is.
    fn turn(&self, id: i64) -> R<rows::Turn> {
        self.db(|c| {
            db::typed_one(
                c,
                "SELECT * FROM turns WHERE id = ?1",
                params![id],
                rows::Turn::from_row,
            )
        })?
        .ok_or_else(|| not_found("turn", id))
    }

    fn set_task(&self, task_id: i64, state: TaskState, note: &str) {
        if let Err(e) = self.db(|c| task_state(c, task_id, state, note)) {
            eprintln!(
                "workroom: that task {task_id} is {} now could not be saved: {}",
                state.as_str(),
                e.text
            );
        }
        self.task_is(task_id, state, note);
    }

    /// The same where a turn has ended: tried again until it is saved (`saved.rs`). What a person did meanwhile
    /// stands: one that was discarded since the turn itself was saved, or whose next turn began, is not what it left.
    /// Gives whether the task is what the turn left: what else is only right then must not be done otherwise.
    fn set_task_for_sure(&self, task_id: i64, state: TaskState, note: &str) -> bool {
        let set = Cell::new(true);
        self.save(&format!("the end of a turn of task {task_id}"), |c| {
            if !as_its_turn_left_it(c, task_id)? {
                set.set(false);
                return Ok(());
            }
            task_state(c, task_id, state, note)
        });
        if set.get() {
            self.task_is(task_id, state, note);
        }
        set.get()
    }

    /// Say that a task's state is another one now, to the open pages and to who waits for it.
    fn task_is(&self, task_id: i64, state: TaskState, note: &str) {
        self.emit(
            task_id,
            0,
            "state",
            json!({"state": state.as_str(), "note": note}),
        );
        // An item that another made has ended: the one that made it may be waiting for that.
        if state.closed() {
            self.child_ended(task_id);
            self.messages_to_ended(task_id);
        }
    }

    /// Store an event and send it to every open page.
    pub fn emit(&self, task_id: i64, session_id: i64, kind: &str, mut data: Value) -> i64 {
        if let ("note", Some(said)) = (kind, data["text"].as_str()) {
            data["text"] = json!(self.once_kept(task_id, said));
        }
        let ts = now();
        let text = data.to_string();
        let words = crate::said_index::KINDS
            .contains(&kind)
            .then(|| event_words::to_index(kind, &data));
        // The event is numbered and sent to the pages under one lock, so they get events in the order of their
        // numbers. A page's stream drops an event numbered at or below the last it sent (it was sent from the store
        // already), so an event that one thread numbered first and another overtook on the way would be lost to every
        // page that is open, until it reads the task again.
        let mut hub = lock(&self.hub);
        let on_its_way = on_its_way::KINDS.contains(&kind);
        let write = |c: &Connection| {
            crate::said_index::write(&self.said_index, c, words.as_deref(), |c| {
                c.execute(
                        "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![ts, task_id, session_id, kind, text],
                    )?;
                Ok(c.last_insert_rowid())
            })
        };
        let wrote = match on_its_way {
            true => self.db_on_its_way(write),
            false => self.db(write),
        };
        let id = wrote.unwrap_or_else(|e| {
            let what = format!("a line of the conversation of task {task_id}");
            self.unsaved.lost(&what, &e.text);
            0
        });
        let line = json!({"id": id, "ts": ts, "task_id": task_id, "session_id": session_id, "kind": kind, "data": data})
            .to_string();
        // A page that has fallen this far behind is let go: it connects again and is sent what it missed.
        hub.retain(|tx| tx.try_send((id, line.clone())).is_ok());
        drop(hub);
        // What an agent says and does on its way changes nothing of where its task stands.
        if !on_its_way {
            self.stirred.stir(task_id);
        }
        // An ask answered or cancelled, an item that moved on: what the bell told of it is settled, and read.
        if task_id != 0 && matches!(kind, "state" | "answer") {
            self.read_settled_notices(task_id);
        }
        id
    }

    /// A line from Workroom itself in a conversation: `session_id` is 0 when it is about the task and no one session.
    pub(in crate::engine) fn tell(&self, task_id: i64, session_id: i64, text: &str) {
        self.emit(task_id, session_id, "note", json!({"text": text}));
    }

    /// The same for something that went wrong: the page shows the line as a failure.
    pub(in crate::engine) fn tell_failed(&self, task_id: i64, session_id: i64, text: &str) {
        self.emit(
            task_id,
            session_id,
            "note",
            json!({"text": text, "error": true}),
        );
    }

    /// Whether a restart waits (`restart.rs`): until it happens or is called off, no turn starts and no command that
    /// takes long.
    pub fn restart_closes(&self) -> bool {
        lock(&self.restarting).waiting.is_some()
    }

    /// Whether a restart waits, so that no turn starts.
    fn starts_no_turns(&self) -> bool {
        self.restart_closes()
    }

    /// The open pages read the lines again, and the task they show: that of turns, of heavy commands or of finished work.
    fn line_changed(&self) {
        self.emit(0, 0, "state", json!({"line": true}));
    }

    /// Tells the open pages what is under way now, without keeping it: no number, nothing in the store, nothing
    /// sent again to a page that connects later. For what only matters while it lasts, such as a sandbox being made
    /// for the turn a message is about to start.
    pub fn emit_passing(&self, task_id: i64, kind: &str, data: Value) {
        let line = json!({"id": 0, "ts": now(), "task_id": task_id, "session_id": 0, "kind": kind, "data": data, "passing": true})
            .to_string();
        let mut hub = lock(&self.hub);
        hub.retain(|tx| tx.try_send((0, line.clone())).is_ok());
    }

    pub fn subscribe(&self) -> Receiver<(i64, String)> {
        let (tx, rx) = sync_channel(20_000);
        lock(&self.hub).push(tx);
        rx
    }

    /// Write a step to the record before it happens. An error means that it is not there: the caller refuses, and the
    /// step does not happen. For one that has happened already, [`Engine::happened`].
    pub fn rec(
        &self,
        actor: &str,
        action: &str,
        subject: &str,
        detail: Value,
    ) -> Result<(), String> {
        self.recorder
            .ask(self.entry(actor, action, subject, detail))
            .map(|_| ())
    }

    /// Write a step that has happened to the record. It is never lost: while the record cannot take it, it is kept
    /// beside it and goes in as soon as it can (`recorder.rs`).
    pub(crate) fn happened(&self, actor: &str, action: &str, subject: &str, detail: Value) {
        self.recorder
            .happened(self.entry(actor, action, subject, detail));
    }

    /// A step as the record keeps it: no key in its detail, and who set it off and which organization it is in.
    fn entry(&self, actor: &str, action: &str, subject: &str, detail: Value) -> Entry {
        debug_assert!(
            crate::record_actions::find(action).is_some(),
            "{action} is not in the list of the record's actions (record_actions.rs)"
        );
        let mut detail: LMap = match to_ledger(&detail) {
            LValue::Object(m) => m,
            _ => LMap::new(),
        };
        // An entry written while a workflow's list of actions runs says who or what set that run off.
        if !detail.contains_key("principal") {
            if let Some(principal) = acting::acting_for() {
                detail.insert("principal".into(), LValue::Str(principal));
            }
        }
        // An entry about a task or a project says which organization it happened in, unless its writer said so.
        if !detail.contains_key("org") {
            // Read beside whatever waits to write: a step that happened is kept at once, not after them.
            if let Some(org) = page_reads::reading(|| self.org_of_subject(subject, &detail)) {
                detail.insert("org".into(), LValue::Str(org));
            }
        }
        // Its number means this task here alone; this id, everywhere.
        if let Some(id) = page_reads::reading(|| self.uid_of_subject(subject)) {
            detail.insert(uid::FIELD.into(), LValue::Str(id));
        }
        // And which person did it, or whose task it is about. Never a caller's word: it is said here alone.
        debug_assert!(
            !detail.contains_key(people::FIELD),
            "{action} names a person itself"
        );
        let principal = match detail.get("principal") {
            Some(LValue::Str(p)) => p.clone(),
            _ => String::new(),
        };
        let task_id = subject
            .strip_prefix("task/")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        let person = page_reads::reading(|| self.person_for(actor, &principal, task_id));
        if !person.is_empty() {
            detail.insert(people::FIELD.into(), LValue::Str(person));
        }
        Entry {
            actor: actor.into(),
            action: action.into(),
            subject: subject.into(),
            detail,
        }
    }

    /// Record a step of a running session, which has happened.
    fn note(&self, task_id: i64, actor: &str, action: &str, detail: Value) {
        self.happened(actor, action, &subject(task_id), detail);
    }

    fn frame(&self, ctx: &TurnCtx, dir: &str, body: &str) {
        let body = redact(body);
        // The flow tests read the lines whole, to see that no agent was told what it must not be (`flowlib.py`).
        let body = match test_hook!("WORKROOM_TEST_WHOLE_LINES") {
            Some(_) => body.into_owned(),
            None => kept_lines::kept(dir, &body),
        };
        let body = clip(&body, 1 << 20);
        let wrote = self.db_on_its_way(|c| {
            db::exec(
                c,
                "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![now(), ctx.sid, ctx.turn_id, dir, body],
            )
            .map(|_| ())
        });
        if let Err(e) = wrote {
            let task = ctx.task_id;
            eprintln!(
                "workroom: a raw line of task {task} could not be saved (may be lost): {}",
                e.text
            );
        }
    }
}

fn allow_response(request_id: &str, input: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "allow", "updatedInput": input}}})
}

fn deny_response(request_id: &str, message: &str) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "deny", "message": message}}})
}

#[cfg(test)]
pub(crate) mod tests;
