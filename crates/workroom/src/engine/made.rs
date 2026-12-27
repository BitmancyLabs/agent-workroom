//! Files a command writes: a built page, a lock file, generated code, a picture made from a drawing. When a task and
//! the project's base both changed such a file, no merge of its lines is right, and no agent is needed for it:
//! Workroom combines the rest and runs the command again.
//!
//! - **Set by the person only**, in the project's settings (`POST /api/projects/N/made-files`): which files and folders
//!   a command writes, and the command. It is in the record (`project.made_files`). An agent cannot reach the page's
//!   API, and no workflow action sets it.
//! - **When it runs**: at an update from the base and at Finish, whenever both sides changed any of these files since
//!   they parted, also where git would join them without a clash, for the file would then match neither source. Where
//!   other files clash too, the agent is asked about those alone, and the command runs at the end of its turn
//!   (`tasks.made_due` says so, across a restart).
//! - **How**: what npm, pnpm and Renovate do. The sources are merged first, the made files start as the base has them,
//!   the command runs on that, and only the files the person named are taken from it. All of it happens in a folder
//!   beside the task's worktree and the project (`made/`, `worktree::made`), and the branch, or the base, moves to the
//!   result in one step. Until then nothing changed, so a command that fails, or a restart, leaves nothing half done.
//! - **In a sandbox**, the one the project's setup runs in ([`Engine::run_on_copy`]): the project's tools, no network,
//!   no sign-in, no git. The setup runs before it there, when the project has one, so the packages it needs are there.
//! - **When it does not work** (it fails, runs too long, writes none of a file it should), the task goes the way it
//!   went before there was a command, and the conversation says why.
//!
//! The gate turns start through (`starting.rs`) is let go while the command runs, for other tasks. The task itself is
//! held as a workflow's command holds it (`flowing`, `commands`): a stop ends the command, a restart waits for it, a
//! message waits in line. Whatever moved meanwhile is looked at again before anything is put anywhere.

use std::cell::Cell;
use std::time::Instant;

use worktree::{Choice, Join, Joined, Sides};

use super::check::tail;
use super::setup::MAX_SETUP;
use super::*;

/// The time the made files get before the command runs, in seconds since 1970 (the year 2000): older than any source, so
/// `make` and its like write them again, and still that time after a command that did not write them.
const OLD: u64 = 946_684_800;
/// How much of the end of what the command printed the conversation and the record keep.
const KEPT: usize = 4000;
/// How often the command runs again because the base moved while it ran.
const ROUNDS: usize = 3;
/// How the agent is asked to see to a command that failed: a turn that waits with this is known by it.
const UNMADE_ASK: &str = "Workroom combined your work with the newest ";

/// What the person set: the files and folders, and the command that writes them.
pub(super) struct MadeFiles {
    pub files: Vec<String>,
    pub command: String,
}

impl MadeFiles {
    /// Of a project's row; none when either is not set.
    pub(super) fn of(project: &Value) -> Option<MadeFiles> {
        let files = named_files::named(project["made_files"].as_str().unwrap_or("")).ok()?;
        let command = project["made_command"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        (!files.is_empty() && !command.is_empty()).then_some(MadeFiles { files, command })
    }
}

/// The made files a task still has to have written again, once its agent has combined the others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Due {
    pub files: Vec<String>,
    /// The command failed at the end of a turn already, and the agent was asked to see to it.
    pub asked: bool,
}

impl Due {
    pub(super) fn of(task: &Value) -> Due {
        let kept: Value = task["made_due"]
            .as_str()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or(Value::Null);
        Due {
            files: kept["files"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|f| f.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            asked: kept["asked"] == json!(true),
        }
    }

    fn text(&self) -> String {
        if self.files.is_empty() {
            return String::new();
        }
        json!({"files": self.files, "asked": self.asked}).to_string()
    }
}

/// Why the command did not write the files.
#[derive(Debug, Default)]
pub(super) struct Unmade {
    pub why: String,
    pub output: String,
}

fn unmade(why: impl Into<String>) -> Unmade {
    Unmade {
        why: why.into(),
        output: String::new(),
    }
}

/// What the command wrote, committed.
struct Written {
    commit: String,
    /// The files both sides had changed, or else those it wrote.
    files: Vec<String>,
    /// What else it changed, which was not taken.
    left_out: Vec<String>,
}

enum Made {
    Wrote(Written),
    /// These other files clash too.
    Others(Vec<worktree::Clash>),
    Not(Unmade),
    Stopped,
}

/// Where the files are written again, as the record says it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Update,
    Finish,
    /// At the end of the turn in which the agent combined the rest.
    Turn,
}

impl At {
    fn word(self) -> &'static str {
        match self {
            At::Update => "update",
            At::Finish => "finish",
            At::Turn => "turn",
        }
    }
}

/// One run of the command.
struct Ask<'a> {
    task_id: i64,
    project: &'a Value,
    made: &'a MadeFiles,
    sides: Sides<'a>,
    how: Join,
    at: At,
    choices: &'a BTreeMap<String, Choice>,
    /// The made files both sides changed.
    both: Vec<String>,
    /// Those an earlier update left to be written.
    due: &'a [String],
    /// The message of the commit made of it; none puts it into the turn's own commit.
    message: Option<&'a str>,
    stop: &'a AtomicBool,
}

/// A task held while its made files are written.
struct Making {
    _claim: actions::Claim,
    engine: Arc<Engine>,
    task_id: i64,
    stop: Arc<AtomicBool>,
}

impl Drop for Making {
    fn drop(&mut self) {
        lock(&self.engine.commands).remove(&self.task_id);
        lock(&self.engine.making).remove(&self.task_id);
    }
}

pub(super) type Held<'a> = MutexGuard<'a, starting::Closing>;

/// What came of the made files at an update from the base.
pub(super) enum AtUpdate {
    /// Nothing to write: the update goes on as it does for any project.
    Nothing,
    /// The command did not write them, which was said: as for any project.
    Failed(Unmade),
    /// Other files clash too: the agent is asked about those.
    Others,
    /// The branch holds both sides and what the command wrote: its commit, the base commit that came in, and what
    /// to say.
    Wrote(String, String, Value),
    /// A turn began meanwhile: the update waits for its end.
    TurnRuns,
}

/// What came of them at Finish.
#[derive(Default)]
pub(super) struct AtFinish {
    /// The base holds the task's work and what the command wrote: its commit.
    pub merged: Option<String>,
    /// The command did not write them, and why: the finish goes on as for any project.
    pub failed: Option<String>,
}

/// A waiting turn's prompt without what it asks about a command that failed, asked once or more: what was joined to it
/// in line, or nothing. None when it does not ask that.
fn without_unmade_ask(prompt: &str) -> Option<&str> {
    let mut left = prompt.strip_prefix(UNMADE_ASK)?;
    loop {
        left = left
            .split_once(turn_line::THEN)
            .map_or("", |(_, rest)| rest);
        match left.strip_prefix(UNMADE_ASK) {
            Some(more) => left = more,
            None => return Some(left),
        }
    }
}

/// Some files in words: at most four are named.
fn some(files: &[String]) -> String {
    match files {
        [] => "files a command writes".to_string(),
        [one] => one.clone(),
        [rest @ .., last] if files.len() <= 4 => format!("{} and {last}", rest.join(", ")),
        _ => format!("{} and {} more", files[..3].join(", "), files.len() - 3),
    }
}

fn them(files: &[String]) -> &'static str {
    if files.len() == 1 {
        "it"
    } else {
        "them"
    }
}

/// Said after the sentence when the command changed files the person did not name.
fn left_out_words(command: &str, left_out: &[String]) -> String {
    if left_out.is_empty() {
        return String::new();
    }
    format!(
        " `{command}` also changed {}, which this project's settings do not name, so {} left out.",
        some(left_out),
        if left_out.len() == 1 {
            "that was"
        } else {
            "those were"
        }
    )
}

/// The other side of an update or a finish, as the person knows it.
fn other_side(project: &Value) -> String {
    if kept::is_kept(project) {
        "your folder".to_string()
    } else {
        project.base_branch().to_string()
    }
}

fn first_big(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Every plain file at or below `made` in `top`, as paths from `top`. Links are not followed.
fn files_at(top: &Path, made: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut look: Vec<String> = made.to_vec();
    while let Some(rel) = look.pop() {
        let Ok(meta) = std::fs::symlink_metadata(top.join(&rel)) else {
            continue;
        };
        if meta.is_file() {
            out.push(rel);
        } else if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(top.join(&rel)) {
                look.extend(
                    entries
                        .flatten()
                        .map(|e| format!("{rel}/{}", e.file_name().to_string_lossy())),
                );
            }
        }
    }
    out
}

fn old_time() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + Duration::from_secs(OLD)
}

/// Whether the command left `file` alone: it is as old as it was made, or, named by itself, still not there.
fn not_written(copy: &Path, made: &[String], file: &str) -> bool {
    match std::fs::symlink_metadata(copy.join(file)) {
        Ok(meta) => meta.modified().is_ok_and(|t| t == old_time()),
        // In a folder a build writes, a name that is gone is one it no longer uses.
        Err(_) => made.iter().any(|m| m == file),
    }
}

impl Engine {
    /// `POST /api/projects/N/made-files` with `{"files": "one a line", "command": "..."}`: both, or both empty for
    /// none. The answer's `not_there` names the files the project's folder does not have, which may be a slip.
    pub fn set_made_files(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "a quick chat has no files a command writes"));
        }
        let (Some(files), Some(command)) = (body["files"].as_str(), body["command"].as_str())
        else {
            return Err(no(
                400,
                "send {\"files\": \"one a line\", \"command\": \"...\"}; both empty means none",
            ));
        };
        let files = named_files::named(files).map_err(|e| no(400, e))?;
        let command = command.trim();
        if command.len() > MAX_SETUP || command.contains('\0') {
            return Err(no(
                400,
                format!("the command is one shell command of at most {MAX_SETUP} bytes"),
            ));
        }
        if files.is_empty() != command.is_empty() {
            return Err(no(
                400,
                if command.is_empty() {
                    "name the command that writes these files too"
                } else {
                    "name the files this command writes too"
                },
            ));
        }
        let kept = files.join("\n");
        let mut row = if project.made_files == kept && project.made_command == command {
            self.row("projects", project_id)?
        } else {
            self.save_project_setting(
                project_id,
                &project_folder::set("made_files = ?1, made_command = ?2", 3),
                params![kept, command, project_id],
                "project.made_files",
                json!({"project": project_id, "files": files.join(", "), "command": command}),
            )?
        };
        let top = Path::new(project.folder());
        row["not_there"] = json!(files
            .iter()
            .filter(|f| std::fs::symlink_metadata(top.join(f)).is_err())
            .collect::<Vec<_>>());
        Ok(row)
    }

    /// Whether made files of this task are written again now.
    pub(super) fn is_making(&self, task_id: i64) -> bool {
        lock(&self.making).contains(&task_id)
    }

    /// Whether an update of this task may run the project's command, and so take long.
    pub(super) fn may_make(&self, task_id: i64) -> bool {
        self.task(task_id)
            .and_then(|t| self.row("projects", t.project_id))
            .is_ok_and(|p| MadeFiles::of(&p).is_some())
    }

    /// Whether an update left made files of this task to be written, and the project has a command that writes them.
    pub(super) fn made_waits(&self, task_id: i64) -> bool {
        self.may_make(task_id)
            && self
                .row("tasks", task_id)
                .is_ok_and(|t| !Due::of(&t).files.is_empty())
    }

    /// Hold the task while its made files are written.
    fn start_making(&self, task_id: i64) -> R<Making> {
        let claim = self.flow_claim(task_id)?;
        let engine = claim.engine();
        let stop = Arc::new(AtomicBool::new(false));
        lock(&self.making).insert(task_id);
        lock(&self.commands).insert(task_id, stop.clone());
        self.emit_passing(task_id, "state", json!({"making": true}));
        Ok(Making {
            _claim: claim,
            engine,
            task_id,
            stop,
        })
    }

    /// Join the two sides beside them, run the command there, and commit what it wrote of the made files. Nothing of
    /// the task's branch or the project changes.
    fn make_again(&self, ask: &Ask) -> Made {
        let mut started = Instant::now();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!("{}-t{}-{nanos}", ask.at.word(), ask.task_id);
        let dir = self.home.join("made").join(name);
        let end = self.make_at(ask, &dir, &mut started).unwrap_or_else(|no| {
            if ask.stop.load(Ordering::SeqCst) {
                Made::Stopped
            } else {
                Made::Not(no)
            }
        });
        worktree::drop_join(ask.sides.repo, &dir);
        let mut told = json!({"command": ask.made.command, "at": ask.at.word(), "base": ask.sides.base,
            "duration_ms": started.elapsed().as_millis() as i64});
        match &end {
            Made::Others(_) => return end,
            Made::Wrote(w) => {
                told["ok"] = json!(true);
                told["files"] = json!(some(&w.files));
                told["left_out"] = json!(w.left_out);
                told["commit"] = json!(w.commit);
            }
            Made::Not(no) => {
                told["ok"] = json!(false);
                told["files"] = json!(some(&ask.both));
                told["why"] = json!(clip(&no.why, 600));
                told["output"] = json!(no.output);
            }
            Made::Stopped => {
                told["ok"] = json!(false);
                told["files"] = json!(some(&ask.both));
                told["why"] = json!("it was stopped by a person");
            }
        }
        self.note(ask.task_id, "workroom", "task.made_files", told);
        end
    }

    /// `started` is set again once the run has its place on the machine: a wait is not its time.
    fn make_at(&self, ask: &Ask, dir: &Path, started: &mut Instant) -> Result<Made, Unmade> {
        let s = &ask.sides;
        let ready = match worktree::join(s, ask.how, dir, &ask.both, ask.choices).map_err(unmade)? {
            Joined::Clash(files) => return Ok(Made::Others(files)),
            Joined::Ready(files) => files,
        };
        let mut must = ready;
        must.extend(ask.due.iter().cloned());
        must.sort();
        must.dedup();
        let named = &ask.made.files;
        let setup = ask.project["task_setup"].as_str().unwrap_or("").trim();
        let mut commands = vec![ask.made.command.as_str()];
        if !setup.is_empty() {
            commands.insert(0, setup);
        }
        // One place on this machine for the setup and the command (`check_line.rs`). No command that has a place waits
        // for these files, so this cannot wait for itself; a stop ends the wait.
        let what = "The command that writes files again";
        let gone = || ask.stop.load(Ordering::SeqCst);
        let Some(_place) = self.heavy_place(ask.task_id, what, &gone, &|| {}) else {
            return Ok(Made::Stopped);
        };
        *started = Instant::now();
        let open = self.with_no_sandbox(ask.task_id, "workroom");
        // Minutes may pass: the conversation says what goes on, and then, on a line of its own, what came of it.
        self.tell(
            ask.task_id,
            0,
            &format!(
                "Running `{}` to write {} again, {}.",
                ask.made.command,
                some(&must),
                if open.is_some() {
                    "with no sandbox"
                } else {
                    "in a sandbox of its own with no network"
                }
            ),
        );
        let mut unwritten = Vec::new();
        let (mut ends, back) = self
            .run_on_copy(
                &self.home.join("setups").join(format!("m{}", ask.task_id)),
                ("made", open.as_ref()),
                &self.project_agent(ask.project),
                dir,
                &commands,
                (ask.stop, None),
                |copy| {
                    for f in files_at(copy, named) {
                        let _ = std::fs::File::open(copy.join(&f))
                            .and_then(|f| f.set_modified(old_time()));
                    }
                },
                |copy| {
                    unwritten = must
                        .iter()
                        .filter(|f| not_written(copy, named, f))
                        .cloned()
                        .collect();
                },
            )
            .map_err(unmade)?;
        let ran = ends.len() == commands.len();
        let Some(end) = ends.pop().filter(|_| ran) else {
            return Ok(Made::Stopped);
        };
        let output = tail(&redact(&end.output), KEPT);
        let not = |why: String| Unmade {
            why,
            output: output.clone(),
        };
        if !end.ok {
            let before = ends
                .pop()
                .filter(|e| !e.ok)
                .map(|e| format!(" (the project's setup before it failed too: {})", e.why))
                .unwrap_or_default();
            return Err(not(format!("{}{before}", end.why)));
        }
        let receipt = back.map_err(|e| {
            not(format!(
                "its files could not be taken out of the sandbox: {e}"
            ))
        })?;
        if let Some((f, why)) = receipt
            .report()
            .left_out
            .iter()
            .find(|(f, _)| worktree::is_made(named, f))
        {
            return Err(not(format!("{f} could not be taken from it: {why}")));
        }
        if !unwritten.is_empty() {
            return Err(not(format!("it did not write {}", some(&unwritten))));
        }
        let wrote = worktree::take_made(dir, named).map_err(not)?;
        // As with an agent's work: nothing shaped like a sign-in token goes into a commit.
        for f in &wrote.made {
            let at = dir.join(f);
            let small =
                std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file() && m.len() <= (8 << 20));
            let text = small.then(|| std::fs::read(&at).ok()).flatten();
            let text = text.unwrap_or_default();
            let (found, _) = tokens_in_file(&String::from_utf8_lossy(&text), "");
            if !found.is_empty() {
                return Err(not(format!(
                    "{} holds what looks like a sign-in token, so it was not taken",
                    say_where(f, &found)
                )));
            }
        }
        if ask.stop.load(Ordering::SeqCst) {
            return Ok(Made::Stopped);
        }
        let commit = match ask.message {
            Some(message) => worktree::conclude(s, ask.how, dir, message),
            None => worktree::amend(dir),
        }
        .map_err(not)?;
        Ok(Made::Wrote(Written {
            commit,
            files: if must.is_empty() { wrote.made } else { must },
            left_out: wrote.left_out,
        }))
    }

    /// Say that the command did not write the files, why, and what happens instead.
    /// What the command printed goes with the note, for the page to fold away.
    fn say_unmade(
        &self,
        task_id: i64,
        sid: i64,
        files: &[String],
        command: &str,
        no: &Unmade,
        then: &str,
    ) {
        self.emit(task_id, sid, "note", json!({
            "text": format!("Workroom could not write {} again with `{command}`: {}. {then}", some(files), no.why),
            "warn": true, "made": "failed", "output": no.output,
        }));
    }

    /// Keep which made files are still to be written for a task, or that none are.
    pub(super) fn keep_due(&self, task_id: i64, due: &Due) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET made_due = ?1 WHERE id = ?2",
                params![due.text(), task_id],
            )
        });
    }

    // ------------------------------------------------------------------ an update from the base

    /// The made files at an update from the base at `tip`, which is ready to be merged in. `held` is the gate, let go
    /// while the command runs; `ran` is set when it was. `message` is the update's commit's.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn made_at_update<'a>(
        &'a self,
        mut held: Held<'a>,
        task: &Value,
        project: &Value,
        tip: &str,
        by: &str,
        message: &str,
        ran: &Cell<bool>,
    ) -> R<(Held<'a>, AtUpdate)> {
        let Some(made) = MadeFiles::of(project) else {
            return Ok((held, AtUpdate::Nothing));
        };
        let task_id = task["id"].as_i64().unwrap_or(0);
        let due = Due::of(task);
        let (repo, wt) = (
            Path::new(project.folder()),
            Path::new(task["worktree"].as_str().unwrap_or("")),
        );
        let base = project.base_branch();
        let mut tip = tip.to_string();
        let mut work = worktree::head(wt).map_err(|e| no(409, e))?;
        let mut last = unmade("the project kept changing while it ran");
        let mut files = due.files.clone();
        for _ in 0..ROUNDS {
            let sides = Sides {
                repo,
                was: task["base_sha"].as_str().unwrap_or(""),
                base,
                tip: &tip,
                work: &work,
                made: &made.files,
            };
            let both = match sides.both_made() {
                Ok(both) => both,
                Err(e) => {
                    last = unmade(e);
                    break;
                }
            };
            if both.is_none() && due.files.is_empty() {
                return Ok((held, AtUpdate::Nothing));
            }
            let theirs = both.is_some();
            files = both.clone().unwrap_or_default();
            files.extend(due.files.iter().cloned());
            files.sort();
            files.dedup();
            let making = self.start_making(task_id)?;
            // Kept until it is made: a restart in the middle makes it again (`update_waiting`).
            let person = self.person_for(by, "", task_id);
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET update_after = ?1, update_person_id = ?3 WHERE id = ?2",
                    params![by, task_id, person],
                )
            })?;
            drop(held);
            ran.set(true);
            let end = self.make_again(&Ask {
                task_id,
                project,
                made: &made,
                sides,
                how: Join::Update,
                at: At::Update,
                choices: &BTreeMap::new(),
                both: both.unwrap_or_default(),
                due: &due.files,
                message: Some(message),
                stop: &making.stop,
            });
            held = self.starting.of(task_id);
            drop(making);
            self.update_waits_no_more(task_id);
            if self.running_session(task_id)?.is_some() {
                return Ok((held, AtUpdate::TurnRuns));
            }
            let now = self.row("tasks", task_id)?;
            if now["state"] != TaskState::Idle {
                return Err(no(409, "the task was ended meanwhile"));
            }
            match end {
                Made::Stopped => {
                    return Err(no(
                        409,
                        "Not updated: you stopped the command that writes files again. Nothing changed.",
                    ))
                }
                Made::Others(_) => return Ok((held, AtUpdate::Others)),
                Made::Not(no) => {
                    last = no;
                    break;
                }
                Made::Wrote(w) => {
                    let (head, at) = (worktree::head(wt), worktree::head_of(repo, base));
                    let (head, at) = (
                        head.map_err(|e| no(409, e))?,
                        at.map_err(|e| no(409, e))?,
                    );
                    if head != work || at != tip {
                        (work, tip) = (head, at);
                        continue;
                    }
                    worktree::forward(wt, &work, &w.commit).map_err(|e| no(409, e))?;
                    self.keep_due(task_id, &Due::default());
                    self.unmade_no_more(task_id);
                    let other = other_side(project);
                    let it = them(&w.files);
                    let files = some(&w.files);
                    let command = &made.command;
                    let said = if theirs {
                        format!("Updated from {other}: this task and {other} had both changed {files}, so Workroom combined the rest and wrote {it} again with `{command}`.")
                    } else {
                        format!("Workroom wrote {files} again with `{command}`, from the combined files.")
                    };
                    let note = json!({"text": format!("{said}{}", left_out_words(command, &w.left_out)),
                        "made": "wrote", "left_out": w.left_out});
                    return Ok((held, AtUpdate::Wrote(w.commit, tip, note)));
                }
            }
        }
        let then = if due.files.is_empty() {
            "The update went on without it, as for files no command writes."
        } else {
            "The agent is asked to see to it."
        };
        self.say_unmade(task_id, 0, &files, &made.command, &last, then);
        Ok((held, AtUpdate::Failed(last)))
    }

    /// In the merge that is in progress in a task's worktree: leave only the files that need a mind to the agent, and
    /// keep that the made ones are written when it is done. Gives those left; all of `files` where that did not work.
    pub(super) fn made_after_the_rest(
        &self,
        task: &Value,
        project: &Value,
        files: Vec<String>,
    ) -> Vec<String> {
        let Some(made) = MadeFiles::of(project) else {
            return files;
        };
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let Ok((ours, others)) = worktree::settle_made(wt, &made.files) else {
            return files;
        };
        let mut due = Due::of(task);
        due.asked = false;
        due.files.extend(ours);
        // Joined by git without a clash, they match neither side's sources: also to be written.
        let both = Sides {
            repo: wt,
            was: task["base_sha"].as_str().unwrap_or(""),
            base: "",
            tip: &worktree::merge_head(wt).unwrap_or_default(),
            work: &worktree::head(wt).unwrap_or_default(),
            made: &made.files,
        }
        .both_made();
        due.files.extend(both.ok().flatten().unwrap_or_default());
        due.files.sort();
        due.files.dedup();
        self.keep_due(task["id"].as_i64().unwrap_or(0), &due);
        others
    }

    /// What an agent asked to combine files is told of the ones a command writes.
    pub(super) fn due_told(&self, task_id: i64) -> String {
        let told = || {
            let task = self.row("tasks", task_id).ok()?;
            let project = self
                .row("projects", task["project_id"].as_i64().unwrap_or(0))
                .ok()?;
            let due = Due::of(&task).files;
            let made = MadeFiles::of(&project).filter(|_| !due.is_empty())?;
            Some(format!(
                "\n{} written by a command, not by hand: leave {} as {} now. When your turn ends, Workroom runs \
                 `{}` itself on the combined files and takes the result.",
                if due.len() == 1 {
                    format!("{} is", due[0])
                } else {
                    format!("{} are", due.join(", "))
                },
                them(&due),
                if due.len() == 1 { "it is" } else { "they are" },
                made.command
            ))
        };
        told().unwrap_or_default()
    }

    /// What the agent is told when the command did not write the files after its turn, or at an update after it.
    pub(super) fn unmade_told(&self, files: &[String], project: &Value, no: &Unmade) -> String {
        let command = project["made_command"].as_str().unwrap_or("").trim();
        format!(
            "{UNMADE_ASK}{}, and then ran `{command}` to write {} again. It did not \
             work: {}.\n\nWhat it printed last:\n{}\n\nUntil it does, {} {} from before your work and not of the combined \
             files. If something in the combined files makes the command fail, put that right and end your turn: \
             Workroom runs the command again then. If the command cannot work in Workroom's sandbox, write {} yourself \
             the way the project does, and say in your reply what stood in the way.",
            other_side(project),
            some(files),
            no.why,
            if no.output.trim().is_empty() { "(nothing)" } else { no.output.trim() },
            some(files),
            if files.len() == 1 { "is" } else { "are" },
            them(files),
        )
    }

    /// The command has written the files now. A turn that was to see to its failure ([`Engine::unmade_told`]) and has
    /// not begun, in line for room or held for a restart, is not needed: it goes, and only what was joined to it
    /// stays. Where a workflow waits for that turn's end, the turn stays too, and is told that this is done.
    fn unmade_no_more(&self, task_id: i64) {
        let waits = self.db(|c| {
            db::one(
                c,
                "SELECT prompt, since FROM turn_line WHERE task_id = ?1 AND how = 'turn' \
                 UNION ALL SELECT prompt, since FROM resume_after_limit WHERE task_id = ?1 AND held = 1",
                params![task_id],
            )
        });
        let Ok(Some(row)) = waits else {
            return;
        };
        let Some(left) = without_unmade_ask(row["prompt"].as_str().unwrap_or("")) else {
            return;
        };
        let left = if left.is_empty() && self.flow_starts(task_id) {
            "The files a command writes are written again now: nothing is left to do about them. Go on from where you \
             were, and end your turn as your step asks."
        } else {
            left
        };
        if left.is_empty() {
            // What the person wrote since it waits was to go after that turn: it goes now. Not what they wrote before,
            // while another turn ran.
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE queued SET rest = 1 WHERE task_id = ?1 AND created_ts >= ?2",
                    params![task_id, row["since"].as_i64()],
                )
            });
            self.leave_line(task_id);
            self.drop_resume(task_id);
            return;
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET prompt = ?1 WHERE task_id = ?2",
                params![left, task_id],
            )?;
            db::exec(
                c,
                "UPDATE resume_after_limit SET prompt = ?1 WHERE task_id = ?2 AND held = 1",
                params![left, task_id],
            )
        });
    }

    // ------------------------------------------------------------------ the end of the agent's turn

    /// At the end of a turn whose work is committed: when an update left made files to be written and the rest is
    /// combined, run the command on it. Gives the commit the turn left, and what the agent is told when the command
    /// did not work the first time.
    pub(super) fn made_after_turn(
        &self,
        ctx: &TurnCtx,
        commit: String,
        stop: &AtomicBool,
    ) -> (String, Option<String>) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let Ok(task) = self.row("tasks", task_id) else {
            return (commit, None);
        };
        let task = self.counted(task);
        let due = Due::of(&task);
        if due.files.is_empty() || worktree::merge_head(&ctx.worktree).is_some() {
            return (commit, None);
        }
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null);
        let Some(made) = MadeFiles::of(&project) else {
            // Taken out of the settings meanwhile: the files are the base's, and nobody writes them.
            self.keep_due(task_id, &Due::default());
            self.emit(task_id, sid, "note", json!({"text": format!("{} {} still as the project has {}: the command that writes {} was taken out of the project's settings.",
                first_big(&some(&due.files)), if due.files.len() == 1 { "is" } else { "are" }, them(&due.files), them(&due.files)), "warn": true}));
            return (commit, None);
        };
        let Ok(work) = worktree::head(&ctx.worktree) else {
            return (commit, None);
        };
        let base = project.base_branch();
        let at = task["base_sha"].as_str().unwrap_or("");
        let message = format!("Write {} again (Workroom)", some(&due.files));
        // A turn leaves one commit on the branch (`workflows::commit_of_turn`): into its own, where it made one.
        let own = !commit.is_empty() && commit == work;
        let end = self.make_again(&Ask {
            task_id,
            project: &project,
            made: &made,
            sides: Sides {
                repo: &ctx.worktree,
                was: at,
                base,
                tip: at,
                work: &work,
                made: &made.files,
            },
            how: Join::Update,
            at: At::Turn,
            choices: &BTreeMap::new(),
            both: Vec::new(),
            due: &due.files,
            message: (!own).then_some(message.as_str()),
            stop,
        });
        let failed = match end {
            // Still to be written: the next update, finish or turn does it.
            Made::Stopped => return (commit, None),
            Made::Others(files) => {
                let files: Vec<String> = files.into_iter().map(|c| c.file).collect();
                unmade(format!("{} still clash", files.join(", ")))
            }
            Made::Not(no) => no,
            Made::Wrote(w) => match worktree::forward(&ctx.worktree, &work, &w.commit) {
                Err(e) => unmade(e),
                Ok(()) => {
                    self.keep_due(task_id, &Due::default());
                    let text = format!(
                        "Workroom wrote {} again with `{}`, from the files the agent combined.{}",
                        some(&w.files),
                        made.command,
                        left_out_words(&made.command, &w.left_out)
                    );
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": text, "made": "wrote", "left_out": w.left_out}),
                    );
                    // The sandbox's copy has the files from before the command: the next turn gets a new one.
                    self.drop_live(sid, true);
                    let commit = if w.commit == work { commit } else { w.commit };
                    return (commit, None);
                }
            },
        };
        if due.asked {
            self.keep_due(task_id, &Due::default());
            self.say_unmade(task_id, sid, &due.files, &made.command, &failed,
                "This was the second time, so they stay as the agent left them: look at them before you finish.");
            return (commit, None);
        }
        self.keep_due(
            task_id,
            &Due {
                files: due.files.clone(),
                asked: true,
            },
        );
        self.say_unmade(
            task_id,
            sid,
            &due.files,
            &made.command,
            &failed,
            "The agent is asked to see to it.",
        );
        (
            commit,
            Some(self.unmade_told(&due.files, &project, &failed)),
        )
    }

    // ------------------------------------------------------------------ Finish

    /// The made files at Finish: when they are to be written, the base moves to one commit with the task's work and
    /// what the command wrote. `seen` is the commit the person looked at. `held` and `ran` as at an update.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn made_at_finish<'a>(
        &'a self,
        mut held: Held<'a>,
        task: &Value,
        project: &Value,
        seen: &str,
        message: &str,
        choices: &BTreeMap<String, Choice>,
        ran: &Cell<bool>,
    ) -> R<(Held<'a>, AtFinish)> {
        let Some(made) = MadeFiles::of(project) else {
            return Ok((held, AtFinish::default()));
        };
        let task_id = task["id"].as_i64().unwrap_or(0);
        let due = Due::of(task);
        let kept = kept::is_kept(project);
        let repo = Path::new(project.folder());
        let base = project.base_branch();
        let other = other_side(project);
        let mut last = unmade("the project kept changing while it ran");
        let mut files = due.files.clone();
        for _ in 0..ROUNDS {
            let tip = worktree::head_of(repo, base).map_err(|e| no(409, e))?;
            let sides = Sides {
                repo,
                was: task["base_sha"].as_str().unwrap_or(""),
                base,
                tip: &tip,
                work: seen,
                made: &made.files,
            };
            let both = match sides.both_made() {
                Ok(both) => both,
                Err(e) => {
                    last = unmade(e);
                    break;
                }
            };
            if both.is_none() && due.files.is_empty() {
                return Ok((held, AtFinish::default()));
            }
            files = both.clone().unwrap_or_default();
            files.extend(due.files.iter().cloned());
            files.sort();
            files.dedup();
            // Asked before the command runs: what stands in the way of the merge does so already.
            let again = "finish again";
            worktree::takes_a_finish(repo, base, sides.was, seen, again)
                .map_err(|e| no(409, e.words("the task", base)))?;
            let making = self.start_making(task_id)?;
            drop(held);
            ran.set(true);
            let end = self.make_again(&Ask {
                task_id,
                project,
                made: &made,
                sides,
                how: if kept { Join::Keep } else { Join::Finish },
                at: At::Finish,
                choices,
                both: both.unwrap_or_default(),
                due: &due.files,
                message: Some(message),
                stop: &making.stop,
            });
            held = self.starting.of(task_id);
            drop(making);
            match end {
                Made::Stopped => {
                    return Err(no(
                        409,
                        "Not finished, and nothing changed: you stopped the command that writes files again.",
                    ))
                }
                Made::Others(files) if kept => {
                    let why = worktree::KeepRefused::BothChanged(files);
                    return Err(self.keep_refused(why, task, project, seen));
                }
                Made::Others(files) => {
                    let files: Vec<String> = files.into_iter().map(|c| c.file).collect();
                    let who = self.who_changed_at_finish(task, project, seen, &files);
                    return Err(tasks::combine_first(base, &files, false, &who));
                }
                Made::Not(no) => {
                    last = no;
                    break;
                }
                Made::Wrote(w) => {
                    self.ready_to_finish(task_id, seen)?;
                    self.save_kept(project, &format!("task {task_id}'s work was kept"))?;
                    match worktree::finish_forward(repo, base, &tip, &w.commit, again) {
                        Ok(()) => {}
                        Err(_) if worktree::head_of(repo, base).is_ok_and(|h| h != tip) => continue,
                        Err(e) => return Err(no(409, e.words("the task", base))),
                    }
                    self.keep_due(task_id, &Due::default());
                    let command = &made.command;
                    self.emit(task_id, 0, "note", json!({"text": format!(
                        "This task and {other} had both changed {}, so Workroom combined the rest and wrote {} again with `{command}`.{}",
                        some(&w.files), them(&w.files), left_out_words(command, &w.left_out)),
                        "made": "wrote", "left_out": w.left_out}));
                    let done = AtFinish {
                        merged: Some(w.commit),
                        failed: None,
                    };
                    return Ok((held, done));
                }
            }
        }
        // The task holds these as the base had them, not as its own work needs them: they do not go in like that.
        if !due.files.is_empty() {
            let then = "Nothing was finished.";
            self.say_unmade(task_id, 0, &files, &made.command, &last, then);
            let mut refused = tasks::combine_first(base, &due.files, true, "");
            refused.text = format!(
                "Not finished, and nothing changed: {} still {} to be written again with `{}`, and that did not work: {}. \
                 Update asks the agent to see to it; then finish again.",
                some(&due.files),
                if due.files.len() == 1 { "has" } else { "have" },
                made.command,
                last.why
            );
            if let Some(api) = refused.api.as_mut() {
                api["combine"]["why"] = json!(refused.text);
            }
            return Err(refused);
        }
        self.ready_to_finish(task_id, seen)?;
        self.save_kept(project, &format!("task {task_id}'s work was kept"))?;
        self.say_unmade(
            task_id,
            0,
            &files,
            &made.command,
            &last,
            "Finish went on without it, as for files no command writes.",
        );
        let failed = format!(
            "Workroom could not write {} again with `{}`: {}.",
            some(&files),
            made.command,
            last.why
        );
        Ok((
            held,
            AtFinish {
                merged: None,
                failed: Some(failed),
            },
        ))
    }

    // ------------------------------------------------------------------ after a restart

    /// At a start: what the last Workroom was writing when it ended goes. An update makes it again (`update_after`)
    /// and a turn goes on; a finish goes in again from its place in the line (`finish_line.rs`), and where it has none
    /// the person is told that nothing went in.
    pub(super) fn drop_cut_making(self: &Arc<Self>) {
        let Ok(entries) = std::fs::read_dir(self.home.join("made")) else {
            return;
        };
        let mut left = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let mut parts = name.split('-');
            let (at, task) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            let task_id: i64 = task
                .strip_prefix('t')
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            let repo = self
                .task(task_id)
                .and_then(|t| Ok((self.project(t.project_id)?.folder().to_string(), t.state)));
            if let Ok((_, state)) = &repo {
                // One that waits in the project's line starts again by itself (`finish_line.rs`).
                let again = self.in_finish_line(task_id);
                if at == At::Finish.word() && *state == *TaskState::Idle.as_str() && !again {
                    self.emit(task_id, 0, "note", json!({"text": "Workroom was restarted while it finished this task. Nothing went into the project: finish it again.", "warn": true}));
                }
            }
            left.push((e.path(), repo.map(|(path, _)| path).unwrap_or_default()));
        }
        if left.is_empty() {
            return;
        }
        // As large as the project and its packages: beside the open page.
        let _ = std::thread::Builder::new()
            .name("cut-making".into())
            .spawn(move || {
                for (dir, repo) in left {
                    if repo.is_empty() {
                        let _ = std::fs::remove_dir_all(&dir);
                    } else {
                        worktree::drop_join(Path::new(&repo), &dir);
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_has_made_files_only_with_both_the_files_and_the_command() {
        let of = |files: &str, command: &str| {
            MadeFiles::of(&json!({"made_files": files, "made_command": command})).is_some()
        };
        assert!(of("a", "make a"));
        assert!(!of("a", " ") && !of("", "make a") && !of("", ""));
        assert!(MadeFiles::of(&json!({})).is_none());
    }

    #[test]
    fn what_is_due_is_kept_as_text_and_nothing_is_empty() {
        let due = Due {
            files: vec!["a".into()],
            asked: true,
        };
        assert_eq!(Due::of(&json!({"made_due": due.text()})), due);
        assert_eq!(Due::default().text(), "");
        assert_eq!(Due::of(&json!({"made_due": ""})), Due::default());
    }

    #[test]
    fn a_waiting_turn_keeps_only_what_was_joined_to_the_failed_command() {
        let (ask, then) = (format!("{UNMADE_ASK}main, and so on"), turn_line::THEN);
        assert_eq!(without_unmade_ask(&ask), Some(""));
        assert_eq!(without_unmade_ask(&format!("{ask}{then}{ask}")), Some(""));
        assert_eq!(
            without_unmade_ask(&format!("{ask}{then}{ask}{then}say more")),
            Some("say more")
        );
        assert_eq!(without_unmade_ask("say more"), None);
    }

    /// A turn that is not needed any more lets go only what was written since it waits: not a message that an earlier
    /// turn held back for the person.
    #[test]
    fn a_turn_not_needed_any_more_lets_go_only_what_was_written_since_it_waits() {
        let dir = testdir::TestDir::new("wr", "unmade-no-more");
        let e = crate::engine::tests::engine_in(&dir, "");
        let ask = format!("{UNMADE_ASK}main, and so on");
        e.db(|c| {
            c.execute_batch(&format!(
                "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 't', 'p', 'idle', 1);
                 INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal,
                   extra, again, chain, hop) VALUES (1, 1, 1, 100, 'turn', 'claude', 0, '{ask}', '', '', 'workroom', '', '{{}}', '', 0, 0);
                 INSERT INTO queued (task_id, text, created_ts) VALUES (1, 'before', 99), (1, 'since', 100);"
            ))
            .map_err(|e| e.to_string())
        })
        .unwrap();
        e.unmade_no_more(1);
        let promised = e.db(|c| db::rows(c, "SELECT text FROM queued WHERE rest = 1", []));
        assert_eq!(promised.unwrap(), [json!({"text": "since"})]);
        assert!(!e.in_line(1));
    }

    #[test]
    fn files_are_said_in_words_a_few_of_them() {
        let f = |n: usize| (0..n).map(|i| format!("f{i}")).collect::<Vec<_>>();
        assert_eq!(some(&f(1)), "f0");
        assert_eq!(some(&f(3)), "f0, f1 and f2");
        assert_eq!(some(&f(6)), "f0, f1, f2 and 3 more");
        assert_eq!(left_out_words("make", &[]), "");
        assert!(left_out_words("make", &f(1)).ends_with("so that was left out."));
    }
}
