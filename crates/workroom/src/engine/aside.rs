//! Area: Turns.
//!
//! Side questions: the person asks something about a task beside it, while the task goes on and never sees it.
//!
//! - **A row of its own kind.** A side question is a row of `tasks` with `side_of`, the task it is about, and one
//!   conversation. So it runs as every turn runs: in the same kind of sandbox, behind the same proxy, by the same rules. It
//!   is no task a person sees: `db::SEEN_TASKS` is the one place that says so, and `aside_tests.rs` holds every list to it.
//! - **It continues a copy.** Claude Code is given a copy of the task's conversation file, up to its last whole line,
//!   in the side question's own settings folder, and goes on there under a new name (`--resume ID --fork-session`). The task's
//!   own file is only read. The copy's request begins as the task's last one did, so most of it is cheap to read again
//!   (tests/checks/test_side_copy.py holds that). A program that cannot do this gets the newest of what was said as text,
//!   and so does Claude Code where the file is gone: it deletes old conversations by itself.
//! - **It only reads.** Its sandbox holds the task's files as of the last commit, read-only, and the gate refuses what
//!   changes something (`access: read`, as a step of a workflow has it). It has no tool server and none of Workroom's
//!   tools, and what would ask the person is refused. A copy keeps the system prompt of the original, so all that it must
//!   know is said with the question.
//! - **It runs as the task does**: its account, model and thinking level. What it uses counts on the task (its budgets, its
//!   meter), once.
//! - **It never waits.** With no room, a resting account, a server that is off or a restart to come, it is refused, and says
//!   why. One of a task runs at a time. A restart cuts it for good (`recover.rs`).
//! - Discarding it, or its task, removes it (`aside_gone.rs`). After Finish the answers stay to be read.

use super::*;
use std::ffi::OsStr;
use std::io::{Seek, SeekFrom};

/// Why a side question is not begun while Workroom waits to restart, and while its model server is off.
pub(super) const RESTARTS: &str =
    "Workroom waits to restart, and starts nothing until it has. Ask again after that";
pub(super) const SERVER_OFF: &str =
    "the model server this task runs on doesn't answer. Ask again when it is on";

/// In a side question's `source`, before the name of the conversation its own is a copy of.
const COPY: &str = "copy:";
/// How long a model provider keeps what it read, for the accounts where that is known (a Claude subscription).
const KEPT_SECS: i64 = 60 * 60;
/// The most of its events the page is given.
const MOST_EVENTS: i64 = 2000;

/// The mark that a side question of a task is being asked.
struct Asking<'a> {
    engine: &'a Engine,
    task_id: i64,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        lock(&self.engine.asides).remove(&self.task_id);
    }
}

/// As [`cheap_again`], while the task's agent works.
const AT_WORK: &str = "The task is at work now, so most of it is cheap to read again.";

/// How dear the first question is, by when the agent of the task last worked, `ago` seconds before now: what it read
/// then is kept for an hour. In words for somebody who has never heard of a token.
fn cheap_again(ago: i64) -> String {
    let minutes = ago / 60;
    match ago {
        i64::MIN..=600 => {
            "The task worked a few minutes ago, so most of it is cheap to read again.".into()
        }
        // A little before the hour: the question itself takes a while to get there.
        601..=3300 => format!(
            "The task last worked {minutes} minutes ago, so most of it is cheap to read again."
        ),
        3301..=KEPT_SECS => {
            "The task last worked about an hour ago, so it may have to read everything anew.".into()
        }
        _ => "The task last worked more than an hour ago, so it reads everything anew.".into(),
    }
}

/// A conversation's name as the program gave it, when it can be the name of a file.
fn plain_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The file of the conversation `id` in the settings folder `from`, with the names of its folder and its own. The folder
/// is open to an agent, so no link in it is followed.
fn conversation_in(
    from: &Path,
    id: &str,
) -> std::io::Result<Option<(std::os::fd::OwnedFd, String, String)>> {
    use fence::sys::{self, Kind};
    if !plain_name(id) {
        return Ok(None);
    }
    let name = format!("{id}.jsonl");
    let all = match session::login_folder(from, "projects", false) {
        Ok(Some(all)) => all,
        Ok(None) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // One folder for each working folder the program was started in. The newest copy is the conversation.
    let mut found: Option<((i64, u32), std::os::fd::OwnedFd, String)> = None;
    for folder in sys::names_in(&all, 10_000)? {
        let is = sys::meta_at(&all, &folder)?.map(|m| m.kind);
        let (Some(Kind::Dir), Some(shown)) = (is, folder.to_str()) else {
            continue;
        };
        let dir = sys::open_pinned_dir(&sys::pin_at(&all, &folder)?)?;
        if !matches!(sys::meta_at(&dir, OsStr::new(&name))?, Some(m) if m.kind == Kind::File) {
            continue;
        }
        let pin = sys::pin_at(&dir, OsStr::new(&name))?;
        let meta = sys::meta_of(&pin)?;
        if meta.kind == Kind::File && found.as_ref().is_none_or(|(at, _, _)| meta.mtime > *at) {
            found = Some((meta.mtime, pin, shown.to_string()));
        }
    }
    Ok(found.map(|(_, pin, folder)| (pin, folder, name)))
}

/// What Claude Code wrote down with the newest answers of a conversation.
#[derive(Debug, Default, PartialEq)]
pub(super) struct LastRead {
    /// Whether the model provider keeps what it read for an hour: with a subscription it is asked for an hour, else for
    /// five minutes. The last answer that says it counts.
    pub(super) hour: bool,
    /// How much the last answer had read, in tokens: what a copy made now reads first.
    pub(super) tokens: Option<u64>,
}

pub(super) fn last_read(from: &Path, id: &str) -> std::io::Result<LastRead> {
    const END: u64 = 2 << 20;
    let Some((pin, _, _)) = conversation_in(from, id)? else {
        return Ok(LastRead::default());
    };
    let mut file = fence::sys::open_pinned_file(&pin)?;
    let size = fence::sys::meta_of(&pin)?.size;
    file.seek(SeekFrom::Start(size.saturating_sub(END)))?;
    let mut end = Vec::new();
    file.take(END).read_to_end(&mut end)?;
    let (mut hour, mut tokens) = (None, None);
    for line in end.split(|b| *b == b'\n').rev() {
        let Ok(line) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let usage = &line["message"]["usage"];
        let of = |v: &Value| v.as_u64().unwrap_or(0);
        let read = [
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
        ]
        .map(|key| of(&usage[key]))
        .iter()
        .fold(0, |all: u64, n| all.saturating_add(*n));
        // An agent that the task's agent started has read something else.
        if tokens.is_none() && read > 0 && line["isSidechain"] != json!(true) {
            tokens = Some(read);
        }
        let kept = &usage["cache_creation"];
        let (long, short) = (
            of(&kept["ephemeral_1h_input_tokens"]),
            of(&kept["ephemeral_5m_input_tokens"]),
        );
        if hour.is_none() && (long > 0 || short > 0) {
            hour = Some(long > 0);
        }
        if hour.is_some() && tokens.is_some() {
            break;
        }
    }
    Ok(LastRead {
        hour: hour == Some(true),
        tokens,
    })
}

/// Copy the conversation `id` from the settings folder `from` to `to`, up to its last whole line: the program may be
/// writing the next. Both folders are open to an agent, so no link in them is followed. Whether it was there.
pub(super) fn copy_conversation(from: &Path, to: &Path, id: &str) -> std::io::Result<bool> {
    use fence::sys;
    let Some((pin, folder, name)) = conversation_in(from, id)? else {
        return Ok(false);
    };
    let size = sys::meta_of(&pin)?.size;
    let mut read = sys::open_pinned_file(&pin)?.take(size);
    let Some((dir, last)) = session::login_place(to, &format!("projects/{folder}/{name}"), true)?
    else {
        return Ok(false);
    };
    if sys::meta_at(&dir, &last)?.is_some() {
        sys::unlink_at(&dir, &last)?;
    }
    let mut file = sys::create_at(&dir, &last, 0o600)?;
    let (mut buf, mut at, mut whole) = (vec![0u8; 1 << 16], 0u64, 0u64);
    loop {
        let n = read.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        if let Some(end) = buf[..n].iter().rposition(|b| *b == b'\n') {
            whole = at + end as u64 + 1;
        }
        at += n as u64;
    }
    file.set_len(whole)?;
    Ok(whole > 0)
}

impl Engine {
    /// Whether the conversation `resume` that a turn goes on in is the task's, which a side question continues in a copy.
    pub(super) fn is_copy(&self, task_id: i64, resume: &str) -> bool {
        self.task(task_id).is_ok_and(|t| {
            t.side_of != 0 && !resume.is_empty() && t.source.strip_prefix(COPY) == Some(resume)
        })
    }

    /// A side question that would have to wait is refused, with `why`. Nothing for a task.
    pub(super) fn side_never_waits(&self, task_id: i64, why: &str) -> R<()> {
        if self.is_side(task_id) {
            return Err(no(409, format!("Nothing was started: {why}.")));
        }
        Ok(())
    }

    /// Does this agent's program go on in a copy of the task's conversation, which must be there?
    fn copies(agent: &AgentEntry, conversation: &str) -> bool {
        agent.protocol() == Protocol::ClaudeStream && plain_name(conversation)
    }

    /// Why nothing (more) can be asked beside this task.
    fn no_side_question(&self, task: &Value) -> Option<String> {
        let id = task["id"].as_i64().unwrap_or(0);
        if self.is_chat(id) {
            return Some("side questions are for tasks, not for chats".into());
        }
        // The conversation it would go on in has the words of a suggestion that is not approved.
        if !matches!(self.trial_of(id), Ok(None)) {
            return Some(
                "this task was made for a trial, and nothing else reads what it was told".into(),
            );
        }
        match TaskState::of(task) {
            Some(TaskState::Merged | TaskState::Done) => {
                return Some("this task is finished: its side questions stay here to read".into())
            }
            Some(TaskState::Discarded) => return Some("this task is discarded".into()),
            Some(TaskState::New) => return Some("this task has not started yet".into()),
            _ => {}
        }
        if self.has_no_sandbox(id) {
            return Some(
                "this project's agents work without a sandbox, so nothing would hold a side question to only \
                 reading"
                    .into(),
            );
        }
        None
    }

    /// The task of a request about its side questions. A side question has none itself, and is no task to ask for.
    fn task_with_sides(&self, task_id: i64) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        match task["side_of"].as_i64() {
            Some(of) if of != 0 => Err(not_found("task", task_id)),
            _ => Ok(task),
        }
    }

    /// A side question of this task that was not discarded.
    fn side_row(&self, task_id: i64, side: i64) -> R<Value> {
        self.task_with_sides(task_id)?;
        self.side_rows(task_id)?
            .into_iter()
            .find(|s| s["id"] == side)
            .ok_or_else(|| not_found("side question", side))
    }

    /// Ask: a new side question of the task, or (`side`) one more in the conversation of one.
    pub fn ask_aside(self: &Arc<Self>, task_id: i64, side: Option<i64>, body: &Value) -> R<Value> {
        self.require_consent()?;
        let text = body["text"].as_str().unwrap_or("").trim();
        if text.is_empty() {
            return Err(no(400, "say what you want to ask"));
        }
        if rest::is_agent_command(text) {
            return Err(no(
                400,
                "a side question is asked in words: the agent's own commands (/...) work in the task",
            ));
        }
        let task = self.task_with_sides(task_id)?;
        if let Some(why) = self.no_side_question(&task) {
            return Err(no(409, why));
        }
        if self.starts_no_turns() {
            return Err(no(409, format!("Nothing was started: {RESTARTS}.")));
        }
        let had = side.map(|s| self.side_row(task_id, s)).transpose()?;
        if !lock(&self.asides).insert(task_id) {
            return Err(no(409, ONE_AT_A_TIME));
        }
        let _asking = Asking {
            engine: self,
            task_id,
        };
        for s in self.side_rows(task_id)? {
            if self
                .running_session(s["id"].as_i64().unwrap_or(0))?
                .is_some()
            {
                return Err(no(409, ONE_AT_A_TIME));
            }
        }
        let runs = had.as_ref().unwrap_or(&task)["id"].as_i64().unwrap_or(0);
        if let Some(why) = self.no_room_beside(&self.agent_id(runs))? {
            return Err(no(
                409,
                format!("Nothing was started: {why}. Ask again when an agent has ended its turn."),
            ));
        }
        let new = had.is_none();
        let id = match &had {
            Some(s) => s["id"].as_i64().unwrap_or(0),
            None => self.new_side(&task, text)?,
        };
        let began = self.begin_aside(&task, id, text);
        if let Err(e) = began {
            // Nothing was asked: a new one leaves nothing behind.
            if new {
                if let Err(e) = self.unmake_side(id) {
                    eprintln!("workroom: side question {id} is still there: {}", e.text);
                }
            }
            return Err(e);
        }
        self.note(
            task_id,
            "person",
            "side.ask",
            json!({"side": id, "text": clip_clean(text, 2000)}),
        );
        self.sides_changed(task_id);
        Ok(json!({"side": id}))
    }

    /// The rows of a new side question, which runs as its task does.
    pub(super) fn new_side(&self, task: &Value, text: &str) -> R<i64> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let its = self.author_session(task_id)?;
        let of = |key: &str| its[key].as_str().unwrap_or("");
        let agent = self.agent_of_task(task_id)?;
        let conversation = Some(of("agent_session"))
            .filter(|c| Self::copies(&agent, c))
            .unwrap_or("");
        let (source, cost) = match conversation {
            "" => (String::new(), ""),
            c => (format!("{COPY}{c}"), of("agent_cost")),
        };
        self.db(|c| {
            let tx = db::write_tx(c)?;
            let id = db::insert(
                &tx,
                "INSERT INTO tasks (project_id, title, prompt, state, branch, worktree, base_sha, head_sha, kind, runs_program, model, effort, mode, \
                 named_agent, agent_name, agent_notes, org, org_name, org_notes, workspace_name, workspace_notes, workflow, person_id, made_by_id, side_of, source, created_ts) \
                 SELECT project_id, ?2, ?3, 'idle', branch, worktree, base_sha, head_sha, kind, runs_program, model, effort, 'ask', \
                 named_agent, agent_name, agent_notes, org, org_name, org_notes, workspace_name, workspace_notes, ?4, person_id, made_by_id, id, ?5, ?6 FROM tasks WHERE id = ?1",
                params![task_id, subject_line(text, 80), text, crate::workflows::BUILTIN, source, now()],
            )?;
            db::insert(
                &tx,
                "INSERT INTO sessions (task_id, role, agent, agent_session, agent_cost, state, created_ts) \
                 VALUES (?1, 'author', ?2, ?3, ?4, 'idle', ?5)",
                params![id, of("agent"), conversation, cost, now()],
            )?;
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(id)
        })
    }

    /// Take the rows of one that was never asked away again.
    fn unmake_side(&self, side: i64) -> R<()> {
        let sid = self.author_session(side)?["id"].as_i64().unwrap_or(0);
        self.drop_live(sid, true);
        self.drop_login(sid);
        self.db(|c| {
            for gone in [
                "DELETE FROM events WHERE task_id = ?1",
                "DELETE FROM sessions WHERE task_id = ?1 AND NOT EXISTS (SELECT 1 FROM turns WHERE session_id = sessions.id)",
                "DELETE FROM tasks WHERE id = ?1 AND side_of != 0 AND NOT EXISTS (SELECT 1 FROM sessions WHERE task_id = ?1)",
            ] {
                db::exec(c, gone, params![side])?;
            }
            Ok(())
        })
    }

    /// Begin the turn that answers: with the task's files as they are now, and in a copy of its conversation as it is now
    /// where the side question has none of its own yet.
    fn begin_aside(self: &Arc<Self>, task: &Value, side: i64, text: &str) -> R<()> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET (branch, worktree, base_sha, head_sha) = \
                 (SELECT branch, worktree, base_sha, head_sha FROM tasks WHERE id = ?1) WHERE id = ?2",
                params![task_id, side],
            )
        })?;
        let session = self.author_session(side)?;
        let sid = session["id"].as_i64().unwrap_or(0);
        let mut conversation = session["agent_session"].as_str().unwrap_or("");
        let theirs = self.author_session(task_id)?["id"].as_i64().unwrap_or(0);
        let login = |sid: i64| self.home.join("login").join(format!("s{sid}"));
        if self.is_copy(side, conversation) {
            let there = conversation_in(&login(theirs), conversation).map_err(|e| {
                no(
                    500,
                    format!("the task's conversation could not be read: {e}"),
                )
            })?;
            if there.is_none() {
                self.asks_with_text(side, sid)?;
                conversation = "";
            }
        }
        if self.is_copy(side, conversation) {
            crate::fsutil::private_dir(&login(sid)).map_err(|e| no(500, e))?;
            match copy_conversation(&login(theirs), &login(sid), conversation) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(no(
                        409,
                        "the task's conversation has nothing in it yet: ask again in a moment",
                    ))
                }
                Err(e) => {
                    return Err(no(
                        500,
                        format!("the task's conversation could not be copied: {e}"),
                    ))
                }
            }
        }
        let extra = composer::Extra {
            preface: self.side_told(task, side, theirs, sid, conversation)?,
            ..Default::default()
        };
        self.begin_turn_with(sid, text, "person", extra).map(|_| ())
    }

    /// There is no file of the task's conversation to copy (Claude Code deletes old ones by itself): the side question
    /// begins a conversation of its own, and is given the task's as text.
    fn asks_with_text(&self, side: i64, sid: i64) -> R<()> {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            db::exec(
                &tx,
                "UPDATE tasks SET source = '' WHERE id = ?1",
                params![side],
            )?;
            db::exec(
                &tx,
                "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE id = ?1",
                params![sid],
            )?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })
    }

    /// What the side agent is told ahead of a question. All of it, for a copy keeps the system prompt it was made of.
    fn side_told(
        &self,
        task: &Value,
        side: i64,
        theirs: i64,
        sid: i64,
        conversation: &str,
    ) -> R<String> {
        const READS: &str = "You only read: change no file, start and send nothing, and do not go on with the task's \
            work. You have no tools of Workroom's here and no tool server, and the person is asked for no permission: \
            what would need one is refused. Answer in your reply, and end your turn.";
        if !conversation.is_empty() && !self.is_copy(side, conversation) {
            return Ok(format!(
                "One more side question about the same task. The task may have gone on since your copy of its \
                 conversation was made, and you do not know what it did since. Where the question is about that, say so, \
                 and that a new side question would know. {READS}"
            ));
        }
        let head = task["head_sha"].as_str().unwrap_or("");
        let work = |sid: i64| {
            let dir = self.home.join("sessions").join(format!("s{sid}"));
            dir.join("work").to_string_lossy().into_owned()
        };
        let files = format!(
            "Your working folder is {}. It holds the task's files as of its last commit{}: what the task's agent has \
             changed since then is not in it.",
            work(sid),
            match head.get(..12) {
                Some(short) => format!(" ({short})"),
                None => String::new(),
            }
        );
        if !conversation.is_empty() {
            return Ok(format!(
                "This is a side question of the person's about the task above. You are a copy of the task's agent: the \
                 conversation above is the task's so far. The task itself goes on without you, and sees neither this \
                 question nor your answer. {READS} {files} Where the conversation names {}, look in your own folder.",
                work(theirs)
            ));
        }
        let task_id = task["id"].as_i64().unwrap_or(0);
        let said = |id: i64| -> R<String> {
            let (kept, whole) = self.newest_said(id)?;
            let cut = if whole {
                ""
            } else {
                "(the start is left out)\n\n"
            };
            Ok(format!("{cut}{}", kept.join("\n\n")))
        };
        let earlier = said(side)?;
        Ok(format!(
            "This is a side question of the person's about a task that another agent works on, titled {:?}. The task goes \
             on, and sees neither this question nor your answer. {READS} {files}\n\nThe newest part of the task's \
             conversation, as text (\"Me\" is the person, \"Agent\" the task's agent). You may not know what came \
             before it; say so where it matters.\n\n{}{}",
            task["title"].as_str().unwrap_or(""),
            said(task_id)?,
            if earlier.is_empty() {
                String::new()
            } else {
                format!("\n\nWhat was asked and answered on the side before:\n\n{earlier}")
            }
        ))
    }

    /// The open pages read the side questions of the task again. Not kept: the task's conversation has no trace of them.
    fn sides_changed(&self, task_id: i64) {
        self.emit_passing(task_id, "sides", json!({}));
    }

    /// `GET /api/tasks/N/sides`: the task's side questions, whether one can be asked and why not, and what the person is
    /// told before the first.
    pub fn sides_view(&self, task_id: i64) -> R<Value> {
        let task = self.task_with_sides(task_id)?;
        let why = self.no_side_question(&task);
        let sides = self
            .side_rows(task_id)?
            .iter()
            .map(|s| self.side_line(s))
            .collect::<R<Vec<_>>>()?;
        let mut told = json!({
            "files": "It reads the task's files as of the last commit. What the agent has changed since then is not in them.",
        });
        if why.is_none() {
            self.say_before(&task, &mut told);
        }
        Ok(json!({"sides": sides, "why_not": why, "told": told}))
    }

    /// What the first question costs, in words, and how the agent knows the conversation.
    fn say_before(&self, task: &Value, told: &mut Value) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let Ok(agent) = self.agent_of_task(task_id) else {
            return;
        };
        let session = self.author_session(task_id).unwrap_or_default();
        let conversation = session["agent_session"].as_str().unwrap_or("").to_string();
        let login = self
            .home
            .join("login")
            .join(format!("s{}", session["id"].as_i64().unwrap_or(0)));
        if !Self::copies(&agent, &conversation) {
            told["as_text"] = json!(format!(
                "{} can't continue a copy. It gets the newest part of the conversation as text, and may not know what came \
                 before.",
                agent.kind.name()
            ));
            return;
        }
        if matches!(conversation_in(&login, &conversation), Ok(None)) {
            told["as_text"] = json!(
                "There is no file of this conversation to copy: Claude Code deletes old ones by itself after a time. The \
                 side agent gets the newest part of the conversation as text, and may not know what came before."
            );
            return;
        }
        told["cost"] = json!("The side agent reads this whole conversation first, so the first question costs more than the next ones.");
        let read = last_read(&login, &conversation).unwrap_or_default();
        told["tokens"] = json!(read.tokens);
        // Where what was read is not kept for an hour (a key, a model server), nothing is said of time.
        if agent.server.is_some() || !read.hour {
            return;
        }
        if session["state"] == "running" {
            told["again"] = json!(AT_WORK);
            return;
        }
        let worked = self.db(|c| {
            db::one(
                c,
                "SELECT MAX(ts) AS ts FROM events WHERE task_id = ?1 AND kind IN ('say', 'think', 'tool', 'result')",
                params![task_id],
            )
        });
        if let Some(ts) = worked.ok().flatten().and_then(|r| r["ts"].as_i64()) {
            told["again"] = json!(cheap_again(now() - ts));
        }
    }

    /// A side question on a line: what was asked first, whether it is being answered, and how its last answer ended.
    fn side_line(&self, side: &Value) -> R<Value> {
        let id = side["id"].as_i64().unwrap_or(0);
        let sid = self.author_session(id)?["id"].as_i64().unwrap_or(0);
        let turns = db::unknown_costs(self.db(|c| {
            db::rows(
                c,
                "SELECT id, session_id, prompt, state, outcome, cost_usd, no_cost, started_ts, ended_ts FROM turns WHERE session_id = ?1 ORDER BY id",
                params![sid],
            )
        })?);
        Ok(
            json!({"id": id, "title": side["title"], "created_ts": side["created_ts"],
            "running": self.running_session(id)?.is_some(), "speaker": self.speaker(id), "turns": turns}),
        )
    }

    /// `GET /api/tasks/N/sides/M`: one side question with its conversation.
    pub fn side_view(&self, task_id: i64, side: i64) -> R<Value> {
        let row = self.side_row(task_id, side)?;
        let events = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM (SELECT * FROM events WHERE task_id = ?1 ORDER BY id DESC LIMIT ?2) ORDER BY id",
                params![side, MOST_EVENTS],
            )
        })?;
        let mut view = self.side_line(&row)?;
        view["events"] = json!(Self::parse_events(events));
        view["why_not"] = json!(self.no_side_question(&self.row("tasks", task_id)?));
        Ok(view)
    }

    /// Stop the answer that is being given.
    pub fn stop_aside(&self, task_id: i64, side: i64) -> R<Value> {
        self.side_row(task_id, side)?;
        self.stop_running(side)
    }

    /// Discard a side question: what runs of it is stopped, and it is gone.
    pub fn discard_aside(&self, task_id: i64, side: i64) -> R<Value> {
        self.side_row(task_id, side)?;
        self.drop_side(side)?;
        self.note(task_id, "person", "side.discard", json!({"side": side}));
        self.sides_changed(task_id);
        Ok(json!({"ok": true}))
    }
}

const ONE_AT_A_TIME: &str =
    "a side question of this task is being answered: wait for the answer, or stop it first";
