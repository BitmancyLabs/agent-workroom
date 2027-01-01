//! The line of finished work: the order in which the tasks a person finished go into their project.
//!
//! It is not the line of turns that wait for room (`turn_line.rs`), which says when an agent may start, nor that of
//! heavy commands (`check_line.rs`). A person presses Finish; the task's work goes in at once when nothing is ahead of
//! it, as it always did, and else by itself when its turn comes:
//!
//! - **One at a time in a project**, in order ([`Line::begin`]). Projects do not wait for each other.
//! - **What was read, and nothing else** (`seen`): a task whose work changed, or that the person wrote to, leaves the
//!   line and says so. What it was finished with is looked at again under the gate turns start through
//!   (`Engine::merge_seen`).
//! - **A check that still runs at Finish** is waited for, and others pass meanwhile. It passes: the task goes in. It
//!   fails: the task leaves. A check that had failed before the task went into the line was theirs to look past; one that
//!   fails while it stands there is not, however often Finish is pressed meanwhile (`checked`). Nor is one that failed
//!   after the person was asked and before they pressed: that Finish is refused ([`Engine::finish_still_known`]).
//! - **Where the check waits for Finish** (`check::AT_FINISH`), work goes in only with a check of the very commit that
//!   was finished: pressing Finish starts one where there is none, and the task waits for it as for one that still runs.
//!   What the quick check said of it is no check, whatever it was. Work that clashes with what is in the project is
//!   combined first ([`Engine::finish_begins_check`]), so that it is checked once.
//! - **Not known is no answer** ([`Check::Unknown`]): work whose state could not be read waits, and is asked again.
//! - **Work that does not fit** (the same lines) goes to its agent to be combined, and those behind it go on
//!   (`finish_combine.rs`). Two versions of a document only the person can choose from: it leaves, with the reason.
//! - **The person's own edit in the way**, a paused project: the line stands still, says what to do once, and goes on
//!   by itself. Each look asks first, cheaply, whether it is still so (`finish_way`), and changes nothing while it is.
//! - **Only a person** puts work in the line or moves it: these are requests of the page and of `workroom task`, and
//!   no tool of an agent's and no workflow action comes here.
//!
//! Rows (`finish_line`) are in one of these places: `waits`, `going` (it goes in now), `in`, `combines` (its agent
//! combines it with newer work), `left` (it was sent back and waits for the person). A task that leaves by the person's
//! own hand has no row any more. Those that wait or went in one after the other, until nobody waits any more, are one **run** and share its number: rows `in` stay
//! until then, so that who went in together is known. [`Engine::may_go_next`] is asked before each goes in, and
//! [`Engine::run_over`] is told when nobody waits any more: a command after Finish that the next one waits for, and
//! one for the whole run, belong there.
//!
//! **After a restart, and after any error**, the commit in the project is the proof (`finish_landed`): it is looked for
//! among the commits since `tip`, where the project was just before; so nothing goes in before `tip` is kept. There:
//! what follows a finish is done, once, and tried again with every look while something of it fails; its row stays
//! `going` until then, and nobody else goes in. Not there: it did not go in. After a restart it waits at its place
//! again, as every other task does. Where the project cannot be read, one already marked as finished stays `going` too,
//! and one that is not waits (`unread`) and is looked for again before anything else is done.
//!
//! **What a cut finish left staged** in the project belongs to the project (`finish_half`), whatever becomes of the
//! task: nobody goes in over it. It is taken back where it is exactly what that finish staged (`worktree::half_done`);
//! where it is not, nothing is taken back, and the line stands still and asks, on whoever is next. In a plain folder so is
//! what a finish left that met a clash and could not be taken back (`finish_half_found`), as versions before this left some.

use super::*;
use std::time::Instant;

/// The file names a reason or a question lists.
const NAMED: usize = 3;
/// What a copy of the person's edit is called when they have a cut finish taken back over it.
pub(super) const COPY: &str = "as it was at the restart";
/// How a merge the person's own work is in the way of ends its advice.
const GOES_ON: &str = "the line goes on by itself";
/// Why a task left the line when its person sent it a message (`task_times.rs` reads it in the record).
pub(super) const WROTE_TO_IT: &str = "you wrote to it";
/// The kind of reason of one that left as its Finish was refused, by Workroom or by the push of its work.
const REFUSED: &str = "refused";
/// How long a task that did not go in for a fault of Workroom's own (its database) is left before the next try, and how
/// long the newest version online, asked for once for a task in line, is not asked for again.
const FAULT_WAITS: Duration = Duration::from_secs(60);
const ONLINE_HOLDS: Duration = Duration::from_secs(600);
/// How long a task whose work copy cannot be read keeps its place, as that may be over in a moment. Then it leaves.
const UNREAD_HOLDS: Duration = Duration::from_secs(300);

/// What of the line is kept in memory only.
#[derive(Default)]
pub(super) struct Line {
    /// The projects something goes in now. True: something came meanwhile, so look along the line once more.
    pub(super) going: Mutex<HashMap<i64, bool>>,
    /// The run in which a project's newest version online was said not to come in.
    online_told: Mutex<HashMap<i64, i64>>,
    /// The tasks a fault kept out, and those the newest version online was asked for: each with the `since` of its
    /// place, and when.
    faults: Mutex<HashMap<i64, (i64, Instant)>>,
    online: Mutex<HashMap<i64, (i64, Instant)>>,
    /// The tasks whose work copy cannot be read, with the `since` of their place, and when that was first so.
    unread: Mutex<HashMap<i64, (i64, Instant)>>,
    /// Of a project with something half done in it: how its folder looked when that was compared last, and the files
    /// in which it could not be told from an edit.
    compared: Mutex<HashMap<i64, (String, Vec<String>)>>,
    /// The tasks whose agent this Workroom asked to combine them (`finish_combine.rs`). True: it is being asked.
    pub(super) combining: Mutex<HashMap<i64, bool>>,
    /// The tasks whose workflow has something to do once their Finish has ended without their work (`actions/finished.rs`).
    pub(super) held_up: Mutex<HashSet<i64>>,
    /// Where a test ends the finish half way.
    #[cfg(test)]
    pub(super) cut: Mutex<&'static str>,
    /// It was ended there: this Workroom moves no line any more, whatever of it still runs.
    #[cfg(test)]
    ended: Mutex<bool>,
    /// A test has the line looked along the moment a task stands in it.
    #[cfg(test)]
    looked_at: Mutex<bool>,
    /// What a test has in place of [`UNREAD_HOLDS`].
    #[cfg(test)]
    unread_holds: Mutex<Option<Duration>>,
}

/// How long what the person asks for beside the line waits for a look at it to be over.
const ALONE_WAITS: Duration = Duration::from_secs(6);

/// A project whose line moves: nothing else goes in until it is dropped.
pub(super) struct Moving {
    engine: Arc<Engine>,
    project_id: i64,
    /// Given back already: the project may be another's by now.
    free: bool,
}

impl Moving {
    /// Whether nothing came meanwhile. The project is free then.
    fn over(&mut self) -> bool {
        let mut going = lock(&self.engine.finish_line.going);
        match going.get_mut(&self.project_id) {
            Some(again) if *again => {
                *again = false;
                false
            }
            _ => {
                going.remove(&self.project_id);
                self.free = true;
                true
            }
        }
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        if !self.free {
            lock(&self.engine.finish_line.going).remove(&self.project_id);
        }
    }
}

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// The task's Finish did not go in, and `why`: an empty one ends that. Kept in the task itself, not in the line's row,
/// which goes when a workflow follows the failure, and which a start of Workroom reads as a failure nobody followed yet.
/// It holds until the work is in or online, or the person does something about it. `head` is the commit that did not go
/// in, empty for the one the task is at.
pub(super) fn kept_out(c: &Connection, task_id: i64, why: &str, head: &str) -> Result<(), String> {
    db::exec(
        c,
        "UPDATE tasks SET kept_out = CASE ?1 WHEN '' THEN '' \
           ELSE json_object('why', ?1, 'head', COALESCE(NULLIF(?3, ''), head_sha)) END \
         WHERE id = ?2 AND (kept_out != '' OR ?1 != '')",
        params![why, task_id, head],
    )
    .map(|_| ())
}

/// The last of the task's checks that has ended by now, or an older number; 0 for none.
fn last_check_ended(c: &Connection, task_id: i64) -> Result<i64, String> {
    let last = db::one(
        c,
        "SELECT id, state FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
        params![task_id],
    )?
    .unwrap_or(Value::Null);
    Ok(int(&last, "id") - i64::from(last["state"] == "running"))
}

/// Where the project's work is, as the person knows it.
pub(super) fn into_words(project: &Value) -> String {
    if kept::is_kept(project) {
        "your folder".into()
    } else {
        project.base_branch().to_string()
    }
}

fn some_files(files: &[String]) -> String {
    let named: Vec<&str> = files.iter().take(NAMED).map(String::as_str).collect();
    match files.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

/// A refusal of a Finish as the reason a task left the line: without what it says first of nothing having happened.
fn reason(words: &str) -> String {
    let said = [
        "Not finished, and nothing changed: ",
        "Not sent, and nothing changed: ",
        "Not finished yet, and nothing changed. ",
        "Not finished: ",
        "Not kept yet: ",
        "Not kept: ",
        "Not merged: ",
    ]
    .iter()
    .find_map(|p| words.strip_prefix(p))
    .unwrap_or(words);
    said.trim_end_matches('.').to_string()
}

/// The commits the project got since just before the task of `row` began to go in.
fn finish_commits(row: &Value, project: &Value) -> Result<Vec<(String, String)>, String> {
    worktree::commits_after(
        Path::new(project.folder()),
        text(row, "tip"),
        project.base_branch(),
    )
}

/// Why nothing can be done in the project's folder now, where it cannot be read: a disk that is not there, say.
pub(super) fn folder_away(project: &Value) -> Option<String> {
    let base = project.base_branch();
    worktree::head_of(Path::new(project.folder()), base).err()?;
    Some(if kept::is_kept(project) {
        "the project's folder cannot be read now".into()
    } else {
        format!("the project's folder, or {base} in it, cannot be read now")
    })
}

/// Why it is not known whether the work of a task that waits is in the project already.
fn not_known(project: &Value) -> String {
    not_known_for(project, folder_away(project).as_deref())
}

fn not_known_for(project: &Value, away: Option<&str>) -> String {
    match away {
        Some(what) => format!(
            "{what}, so it is not known whether this task's work is in already. It was at {}. Workroom looks again by \
             itself once the folder is back there (a link to where it is now works too). If it is gone for good, \
             archive the project",
            project.folder()
        ),
        None => "it cannot be read whether this task's work is in the project already. Look there, and take this task \
                 out of the line. If its work is not there, finish it again"
            .into(),
    }
}

/// Why a task that waits to learn whether its work is in an unreadable project folder is not let go yet.
fn unread_away_why(project: &Value, what: &str) -> String {
    format!(
        "Workroom cannot tell yet whether this task's work is already in the project, because {what}. It was at {}. \
         It looks again by itself once the folder is back there (a link to where it is now works too). Once it knows, \
         the task is finished, or it waits in line again and you can do this then. If the folder is gone for good, \
         archive the project",
        project.folder()
    )
}

const UNREAD_LOOKING_STILL: &str =
    "The line stands still: Workroom is looking now whether this task's work is already in the project";
const UNREAD_LOOKING_WHY: &str =
    "Workroom can read the project's folder now and is looking whether this task's work is already in it. \
     Try again in a moment";
const UNREAD_PROJECT_WHY: &str =
    "Workroom cannot tell yet whether this task's work is already in the project, because the project could not be \
     read. Try again in a moment";

/// Where the check of a task in the line stands, for the work the person read.
#[derive(Debug, PartialEq, Eq)]
enum Check {
    /// None that matters runs or failed.
    Fine,
    Runs,
    /// A restart of Workroom ended it.
    Cut,
    /// The project's work goes in only checked, and nothing has checked this commit (`check::AT_FINISH`).
    Needed,
    /// It is not known whether there is work to check: something could not be read, or a turn is at the work. It waits,
    /// and is asked again.
    Unknown,
    Failed(String),
}

/// Whether there is work of a task in the line to check.
enum Work {
    /// What was finished is there, and changes something.
    There,
    /// It changes nothing, or is not what was finished any more, which is said where its turn comes (`finish_next`).
    None,
    /// It cannot be read now, or a turn is at it.
    Unknown,
}

/// Whether a task's work is in the project, looked up there.
pub(super) enum Landed {
    No,
    /// It is, and all that follows a finish is done: the answer to a Finish.
    In(Value),
    /// It is, and something of what follows could not be done yet, for this reason.
    Owed(String),
    /// It cannot be read now.
    Unread,
}

/// Whether its work goes online, as the person was shown when they finished it.
fn online(row: &Value) -> bool {
    !text(row, "goes").is_empty()
}

/// What comes of one that is to go online, and who merges it there.
fn online_why(row: &Value) -> String {
    let (_, rules) = pull_rules::goes_where(text(row, "goes"));
    let who = finish_pull::who_merges_it(rules, text(row, "person_merges"));
    format!("It goes online by itself, as a pull request. {who}, and then it comes in here")
}

/// Whether what was noted for the task at this place in the line is younger than `holds`.
fn lately(of: &Mutex<HashMap<i64, (i64, Instant)>>, row: &Value, holds: Duration) -> bool {
    lock(of)
        .get(&int(row, "task_id"))
        .is_some_and(|(since, at)| *since == int(row, "since") && at.elapsed() < holds)
}

fn note_now(of: &Mutex<HashMap<i64, (i64, Instant)>>, row: &Value) {
    lock(of).insert(int(row, "task_id"), (int(row, "since"), Instant::now()));
}

/// Do `f`, a part of this row's finish, as whoever pressed Finish.
fn pressed_by<T>(row: &Value, f: impl FnOnce() -> T) -> T {
    people::by(people::of(row), f)
}

impl Engine {
    // ------------------------------------------------------------------ the rows

    pub(super) fn finish_rows(&self, project_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM finish_line WHERE project_id = ?1 ORDER BY pos, task_id",
                params![project_id],
            )
        })
        .unwrap_or_default()
    }

    /// Whether the task waits in the line or goes in now.
    pub(super) fn in_finish_line(&self, task_id: i64) -> bool {
        self.finish_row(task_id)
            .is_some_and(|r| ["waits", "going"].contains(&text(&r, "state")))
    }

    /// Whether the task's work goes into the project now, or is in and what follows that is still to be done.
    pub(super) fn finish_goes_on(&self, task_id: i64) -> bool {
        self.finish_row(task_id)
            .is_some_and(|r| text(&r, "state") == "going")
    }

    /// Whether the task was sent back out of the line, and the person has not acted on it since.
    pub(super) fn left_finish_line(&self, task_id: i64) -> bool {
        self.finish_row(task_id)
            .is_some_and(|r| text(&r, "state") == "left")
    }

    /// Put a task from one place into another; false when it was not there.
    fn finish_move(&self, task_id: i64, from: &str, to: &str) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = ?1, parts = parts + (parts > 0 AND ?1 = 'going') \
                 WHERE task_id = ?2 AND state = ?3",
                params![to, task_id, from],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// The task's work is in, and not one of those a command for all that went in together is for.
    fn finish_forget(&self, task_id: i64) {
        self.save_once(&format!("that task {task_id} left the finish line"), |c| {
            db::exec(
                c,
                "DELETE FROM finish_line WHERE task_id = ?1 AND state = 'going'",
                params![task_id],
            )
            .map(|_| ())
        });
    }

    /// The task's work is in, since now.
    fn finish_is_in(&self, task_id: i64, from: &str) {
        let is_in = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'in', unread = 0, went = ?1 WHERE task_id = ?2 AND state = ?3",
                params![now(), task_id, from],
            )
        });
        if is_in.is_ok_and(|n| n > 0) {
            self.finish_group_next_said(task_id);
        }
    }

    // ------------------------------------------------------------------ Finish

    /// The part `id` of a task did not go into its project: no row of it stays there.
    pub(super) fn finish_part_out(&self, id: i64) {
        self.save_once(&format!("that part {id} left the finish line"), |c| {
            db::exec(
                c,
                "DELETE FROM finish_line WHERE task_id = ?1 AND state IN ('waits', 'going')",
                params![id],
            )
            .map(|_| ())
        });
    }

    /// The part `id` is in, and with it those that went into its project in one run may be all there are.
    pub(super) fn finish_part_is_in(&self, id: i64, project_id: i64) {
        self.finish_is_in(id, "going");
        self.run_over(project_id);
        self.finish_group(project_id, &self.finish_rows(project_id));
    }

    /// The person's Finish of the commit `seen`: it goes in now when nothing is ahead of it, else it takes its place.
    pub(super) fn finish_or_wait(
        &self,
        task_id: i64,
        seen: &str,
        choices: Option<&Value>,
        says: &str,
    ) -> R<Value> {
        // Or it may be in already, which is looked for first.
        if self.finish_row(task_id).is_some_and(|r| {
            text(&r, "state") == "going" || (text(&r, "state") == "waits" && int(&r, "unread") != 0)
        }) {
            self.finish_soon();
            return self.finish_waits(task_id);
        }
        let (project, moving) = {
            let _gate = self.starting.of(task_id);
            let (_, project) = self.ready_to_finish(task_id, seen)?;
            self.finish_is_online(task_id, seen)?;
            // The line is taken before the task stands in it: a look of the clock or of a turn's end would find the task
            // there first, take it in itself, and leave the person with "in line" though nothing is ahead.
            let moving = self.finish_begin(int(&project, "id"));
            self.finish_put(task_id, &project, seen, choices, says)?;
            #[cfg(test)]
            if *lock(&self.finish_line.looked_at) {
                self.finish_soon();
            }
            (project, moving)
        };
        let project_id = int(&project, "id");
        // Who was at the line then may be done by now, or looks once more and finds the task.
        let moving = moving.or_else(|| self.finish_begin(project_id));
        // Also while the line stands still, or others go in: it may be done by the time its turn comes.
        if let Some(row) = self.finish_row(task_id) {
            if self.finish_check(&row) == Check::Needed {
                let its_line = moving.is_some() && self.may_go_next(&project);
                let asked = its_line && !self.finish_any_ahead(&row);
                if let Some(why) = self.finish_begins_check(&row, &project, its_line, asked) {
                    self.finish_put_back(task_id);
                    self.run_over(project_id);
                    drop(moving);
                    self.line_changed();
                    return Err(why);
                }
            }
        }
        // Someone goes in now: the line is looked along again when that is done.
        let Some(moving) = moving else {
            return self.finish_waits(task_id);
        };
        let row = self.finish_row(task_id).unwrap_or(Value::Null);
        // What goes online takes its time, and nobody waits for it at the page. Also one whose check ended badly just now:
        // the line sends it back, with the reason. And one that finds a
        // half-done change in the project: the line says so, with what can be done about it.
        if online(&row)
            || self.finish_check(&row) != Check::Fine
            || self.finish_any_ahead(&row)
            || self.finish_half_left(&project).is_some()
            || !self.finish_command_lets(project_id, task_id)
            || self.parts_wait(task_id).is_some()
        {
            drop(moving);
            self.finish_soon();
            return self.finish_waits(task_id);
        }
        let Some(beside) = self.finish_beside(task_id, project_id) else {
            drop(moving);
            return self.finish_waits(task_id);
        };
        let done = self.finish_goes(&row, &project, true).or_else(|why| {
            match self.finish_landed(task_id) {
                Landed::In(done) => Ok(done),
                Landed::Owed(what) => Err(no(
                    500,
                    format!(
                        "The task's work is in {}, but what follows could not be done yet: {what}. Workroom tries it \
                         again by itself; do not finish it again.",
                        into_words(&project)
                    ),
                )),
                Landed::Unread => Err(no(
                    500,
                    format!(
                        "{}. It could not be read whether the task's work is in {}: the line looks again by itself.",
                        why.text.trim_end_matches('.'),
                        into_words(&project)
                    ),
                )),
                // Its workflow says what follows, or may (not known is no "no"), so nothing is asked first: it is
                // combined as one that waited in line.
                Landed::No
                    if why.api.as_ref().is_some_and(|a| {
                        a["combine"].is_object() || a["both_changed"].is_array()
                    }) && !self.finish_asks_first(task_id) =>
                {
                    self.finish_refused(&row, &project, &why);
                    self.finish_waits(task_id)
                }
                Landed::No => {
                    // As it is refused with nobody in line: the answer says why, and nothing stays of it.
                    self.finish_put_back(task_id);
                    Err(why)
                }
            }
        });
        self.run_over(project_id);
        self.finish_group(project_id, &self.finish_rows(project_id));
        drop(moving);
        drop(beside);
        self.line_changed();
        self.finish_soon();
        done
    }

    /// A place at the end of the line. A task that waits already keeps the one it has.
    fn finish_put(
        &self,
        task_id: i64,
        project: &Value,
        seen: &str,
        choices: Option<&Value>,
        says: &str,
    ) -> R<()> {
        let project_id = int(project, "id");
        // A choice between two versions holds for the versions the person saw.
        let choices = match choices.filter(|c| !c.is_null()) {
            Some(files) => {
                let tip = worktree::head_of(Path::new(project.folder()), project.base_branch())
                    .map_err(|e| no(409, e))?;
                json!({"tip": tip, "files": files}).to_string()
            }
            None => String::new(),
        };
        let again = self.finish_failed_for(project_id) == Some(task_id);
        let goes = self.finish_goes_to(task_id, project);
        let held = self.held_files(task_id, project);
        self.pull_words_sent(task_id, says)?;
        // An earlier Workroom writes none, and is refused by the database: it would take the task alone (`db/together.rs`).
        let parts = i64::try_from(self.parts_of(task_id)?.len()).unwrap_or(1);
        self.db(|c| {
            // The last check that had ended when the task went into the line: what it said the person knew. A task that
            // stands there already keeps what was known then: how a check ended since is told when the task leaves.
            let checked = last_check_ended(c, task_id)?;
            // One that was combined and shown keeps its place, and how often that was so.
            let shown = db::one(
                c,
                "SELECT pos, rounds FROM finish_line WHERE task_id = ?1 AND state = 'left' AND kind = ?2",
                params![task_id, finish_combine::COMBINED],
            )?
            .unwrap_or(Value::Null);
            // The line stands still for its own command, which its new work may put right: it goes in before the others.
            let first = if again {
                db::one(c, "SELECT MIN(pos) - 1 AS pos FROM finish_line", [])?
            } else {
                None
            };
            let pos = first.as_ref().unwrap_or(&shown)["pos"].as_i64();
            let run = db::one(
                c,
                "SELECT run FROM finish_line WHERE project_id = ?1 AND state IN ('waits', 'going') LIMIT 1",
                params![project_id],
            )?;
            let run = match run {
                Some(r) => int(&r, "run"),
                None => {
                    let last = db::one(c, "SELECT COALESCE(MAX(run), 0) AS n FROM finish_line", [])?;
                    now().max(last.map_or(0, |r| int(&r, "n")) + 1)
                }
            };
            db::exec(
                c,
                "DELETE FROM finish_line WHERE task_id = ?1 AND state NOT IN ('waits', 'going')",
                params![task_id],
            )?;
            db::exec(
                c,
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, checked, rounds, person_id, goes, parts, says, person_merges) \
                 VALUES (?1, ?2, COALESCE(?8, (SELECT COALESCE(MAX(pos), 0) + 1 FROM finish_line)), ?3, ?4, 'waits', ?5, ?6, ?7, ?9, ?10, ?11, ?12, ?13, ?14) \
                 ON CONFLICT (task_id) DO UPDATE SET seen = excluded.seen, choices = excluded.choices, \
                   kind = '', person_id = excluded.person_id, goes = excluded.goes, says = excluded.says, person_merges = excluded.person_merges",
                params![task_id, project_id, now(), run, seen, choices, checked, pos, int(&shown, "rounds"), people::at_hand(), goes, parts, says, held],
            )
        })?;
        if !choices.is_empty() {
            self.read_version_notices(task_id);
        }
        Ok(())
    }

    /// The answer to a Finish that has to wait, said in the task too.
    fn finish_waits(&self, task_id: i64) -> R<Value> {
        let place = self.finish_view().remove(&task_id).unwrap_or(Value::Null);
        if place["state"] == "waits" {
            self.note(
                task_id,
                "person",
                "finish.line",
                json!({"ahead": place["ahead"], "head": self.finish_row(task_id).map(|r| r["seen"].clone())}),
            );
            self.tell(
                task_id,
                0,
                &if place["still"] == true || place["online"] == true {
                    format!("{}. {}.", text(&place, "words"), text(&place, "why"))
                } else {
                    format!(
                        "{}. It goes in by itself when its turn comes.",
                        text(&place, "words")
                    )
                },
            );
        }
        self.line_changed();
        // One that was sent back at once, as its check could not be started, stands in no line.
        Ok(json!({"ok": true, "in_line": place["state"] != "left", "finish_line": place}))
    }

    // ------------------------------------------------------------------ who goes next

    pub(super) fn finish_begin(&self, project_id: i64) -> Option<Moving> {
        #[cfg(test)]
        if *lock(&self.finish_line.ended) {
            return None;
        }
        let engine = self.me.get().and_then(std::sync::Weak::upgrade)?;
        let mut going = lock(&self.finish_line.going);
        if let Some(again) = going.get_mut(&project_id) {
            *again = true;
            return None;
        }
        going.insert(project_id, false);
        drop(going);
        Some(Moving {
            engine,
            project_id,
            free: false,
        })
    }

    /// Whether nobody moves this project's line just now. It only watches: [`Engine::finish_begin`] makes the one at it
    /// look once more, so who asks for it again and again keeps a slow look from ever being over.
    pub(super) fn finish_is_free(&self, project_id: i64) -> bool {
        !lock(&self.finish_line.going).contains_key(&project_id)
    }

    /// The same for what the person asks for beside the line: a look at it is soon over, and is waited for.
    pub(super) fn finish_alone(&self, project_id: i64) -> R<Moving> {
        let since = std::time::Instant::now();
        while since.elapsed() < ALONE_WAITS {
            if self.finish_is_free(project_id) {
                if let Some(alone) = self.finish_begin(project_id) {
                    return Ok(alone);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(conflict(
            "finished work goes into the project now; try again when it is in",
        ))
    }

    fn finish_check(&self, row: &Value) -> Check {
        let task_id = int(row, "task_id");
        let busy = lock(&self.checking).contains_key(&task_id);
        let last = self.db(|c| {
            db::one(
                c,
                "SELECT id, head, command, state, why FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        });
        // Not read is not passed: it waits, and is asked again.
        let (Ok(last), Ok(project)) = (last, self.row("projects", int(row, "project_id"))) else {
            return Check::Runs;
        };
        let last = last.unwrap_or(Value::Null);
        let must = self
            .row("tasks", task_id)
            .is_ok_and(|task| self.check_is(&task, &project, check::AT_FINISH));
        // One of other work, or none: only what is about to begin matters, or that it is to be checked.
        if last["head"] != row["seen"] {
            return if busy {
                Check::Runs
            } else if must {
                self.finish_to_check(row)
            } else {
                Check::Fine
            };
        }
        let new = int(&last, "id") > int(row, "checked");
        match text(&last, "state") {
            "running" => Check::Runs,
            "error" if new && text(&last, "why") == check::CUT_BY_A_STOP => {
                if busy {
                    Check::Runs
                } else {
                    Check::Cut
                }
            }
            // Stopped before its end, as its step had no need of it: it says nothing of the work, so one is run for this.
            check::NOT_NEEDED if new => {
                if busy {
                    Check::Runs
                } else {
                    Check::Cut
                }
            }
            "failed" if new => Check::Failed(check_fix::DID_NOT_PASS.into()),
            // It ended after the person finished the task, so they have not seen it: they decide, not the line.
            "unsure" if new => Check::Failed("its check is not known to have passed".into()),
            "error" if new => Check::Failed(format!(
                "its check could not run: {}",
                clip(&push_refused::without_details(text(&last, "why")), 200)
            )),
            // It ran on this commit, and the person knew what it said when they pressed Finish. Not one that was ended
            // before it said anything, nor one with another command than the project's now.
            _ if must
                && (!self.is_check_now(task_id, &project, text(&last, "command"))
                    || text(&last, "state") == check::NOT_NEEDED
                    || [check::CUT_BY_A_STOP, check::STOPPED].contains(&text(&last, "why"))) =>
            {
                if busy {
                    Check::Runs
                } else {
                    self.finish_to_check(row)
                }
            }
            _ => Check::Fine,
        }
    }

    /// Where a task stands whose work goes in only checked, and that no check has looked at.
    fn finish_to_check(&self, row: &Value) -> Check {
        match self.finish_work(row) {
            Work::There => Check::Needed,
            Work::None => Check::Fine,
            Work::Unknown => Check::Unknown,
        }
    }

    fn finish_work(&self, row: &Value) -> Work {
        let Ok(task) = self.row("tasks", int(row, "task_id")) else {
            return Work::Unknown;
        };
        let task = self.counted(task);
        // One that is finished or given up has its work in, or none that goes in.
        if TaskState::is_closed(&task) {
            return Work::None;
        }
        if task["state"] != TaskState::Idle {
            return Work::Unknown;
        }
        let (wt, seen) = (Path::new(text(&task, "worktree")), text(row, "seen"));
        match worktree::head(wt) {
            // Files that cannot be compared are taken for a change.
            Ok(head)
                if head == seen
                    && (!worktree::same_files(wt, text(&task, "base_sha"), seen)
                        || self.parts_differ(int(row, "task_id"))) =>
            {
                Work::There
            }
            Ok(_) => Work::None,
            // Its work copy is not there at all: it leaves for that.
            Err(_) if !wt.is_dir() => Work::None,
            Err(_) => Work::Unknown,
        }
    }

    /// Why a task leaves whose work copy could not be read at any look for [`UNREAD_HOLDS`]; none before that, or where
    /// it is not known for another reason: a turn is at the work, or the database could not be read.
    fn finish_unread(&self, row: &Value) -> Option<String> {
        let task_id = int(row, "task_id");
        let of = &self.finish_line.unread;
        let failed = self
            .row("tasks", task_id)
            .ok()
            .filter(|t| t["state"] == TaskState::Idle)
            .and_then(|t| worktree::head(Path::new(text(&t, "worktree"))).err());
        let Some(why) = failed else {
            lock(of).remove(&task_id);
            return None;
        };
        // Known for this place in the line, however long ago that began.
        if !lately(of, row, Duration::MAX) {
            note_now(of, row);
        }
        let holds = UNREAD_HOLDS;
        #[cfg(test)]
        let holds = lock(&self.finish_line.unread_holds).unwrap_or(holds);
        if lately(of, row, holds) {
            return None;
        }
        lock(of).remove(&task_id);
        Some(format!(
            "its work copy could not be read for {} minutes: {}",
            UNREAD_HOLDS.as_secs() / 60,
            clip(reason(&why).as_str(), 200)
        ))
    }

    /// `GET /api/tasks/ID/diff`: what a task changed ([`Engine::diff`]), and what the confirm of Finish says of it:
    /// `check_first`, that the project's check runs on this work first and the task waits for it, and `online`, where the
    /// work is sent (null where it goes into the project here). `not_passed`: that its check did not pass on this work
    /// (`Engine::not_passed`), where Finish waits for no check that could still say so. `left_behind`: that not all its
    /// agent wrote is in it, and where that is (null where it is). `checked`: the last check that had
    /// ended, for the Finish to send back ([`Engine::finish_still_known`]). It is read first: a check that ends while the
    /// rest is read counts as not told.
    pub fn diff_to_finish(&self, task_id: i64) -> R<Value> {
        let checked = self.db(|c| last_check_ended(c, task_id))?;
        let mut diff = self.diff(task_id)?;
        diff["checked"] = json!(checked);
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", int(&task, "project_id"))?;
        diff["online"] = self.finish_online_ask(&task, &project);
        diff["check_first"] =
            json!(self.finish_checks_first(task_id, &project, text(&diff, "head")));
        if diff["check_first"] == false
            && self.finish_check_now(task_id, &project, text(&diff, "head")) != Check::Runs
        {
            diff["not_passed"] = self.not_passed(task_id, text(&diff, "head"));
        }
        diff["left_behind"] = json!(self.not_brought_back(task_id));
        Ok(diff)
    }

    /// Refuse a Finish whose question spoke of an older check (`checked` in the request) than one of the same commit that
    /// did not pass since: nobody was told of that one. A request without the number is let by, and so is a task that stands
    /// in the line: its row keeps what was known.
    pub(super) fn finish_still_known(&self, task_id: i64, project: &Value, body: &Value) -> R<()> {
        let (head, Some(told)) = (text(body, "head"), body["checked"].as_i64()) else {
            return Ok(());
        };
        if self.in_finish_line(task_id) {
            return Ok(());
        }
        let row =
            json!({"task_id": task_id, "project_id": project["id"], "seen": head, "checked": told});
        match self.finish_check(&row) {
            // One that a person stopped says nothing of the work.
            Check::Failed(why) if self.not_passed(task_id, head)["state"] != check::NOT_NEEDED => {
                Err(no(
                    409,
                    format!(
                        "Not finished: {}. It ended after you looked. Look again, then finish.",
                        why.trim_end_matches('.')
                    ),
                ))
            }
            _ => Ok(()),
        }
    }

    /// How the check stands for a task that goes into the line now: whatever a check has said by now is known.
    fn finish_check_now(&self, task_id: i64, project: &Value, head: &str) -> Check {
        self.finish_check(
            &json!({"task_id": task_id, "project_id": project["id"], "seen": head, "checked": i64::MAX}),
        )
    }

    /// Whether Finish has the project's check run first on the task's work at `head`, as it stands now: what the page
    /// says before the person presses it. Only where the check waits for Finish.
    pub(super) fn finish_checks_first(&self, task_id: i64, project: &Value, head: &str) -> bool {
        self.row("tasks", task_id)
            .is_ok_and(|task| self.check_is(&task, project, check::AT_FINISH))
            && matches!(
                self.finish_check_now(task_id, project, head),
                Check::Runs | Check::Needed
            )
    }

    /// Why a task that waits cannot go in yet for a reason of its own, in words that follow "In line to finish: ".
    /// Others pass it meanwhile.
    fn finish_held(&self, row: &Value) -> Option<String> {
        let check = self.finish_check(row);
        if matches!(check, Check::Runs | Check::Cut | Check::Needed) {
            return Some("waits for its check".into());
        }
        let task_id = int(row, "task_id");
        self.finish_busy(task_id)
            .or_else(|| {
                (check == Check::Unknown)
                    .then_some("its work cannot be read now, and Workroom looks again by itself")
            })
            .map(str::to_string)
            .or_else(|| self.parts_wait(task_id))
    }

    /// The same, but for its check: its agent works, or its workflow does.
    pub(super) fn finish_busy(&self, task_id: i64) -> Option<&'static str> {
        let works = self
            .row("tasks", task_id)
            .is_ok_and(|t| t["state"] == TaskState::Working)
            || !matches!(self.running_session(task_id), Ok(None))
            || self.bringing_back(task_id)
            || lock(&self.following).contains_key(&task_id);
        if works {
            return Some("waits until its agent has ended its turn");
        }
        self.not_while_flowing(task_id)
            .is_err()
            .then_some("waits for its workflow")
    }

    /// Whether another task has its turn before this one: one that goes in, or that waits before it and could go.
    fn finish_any_ahead(&self, row: &Value) -> bool {
        self.finish_rows(int(row, "project_id")).iter().any(|r| {
            r["task_id"] != row["task_id"]
                && int(r, "pos") < int(row, "pos")
                && match text(r, "state") {
                    "going" => true,
                    "waits" => self.finish_held(r).is_none(),
                    _ => false,
                }
        })
    }

    /// Why nothing goes into the project now, whoever is next.
    pub(super) fn finish_stands(&self, project_id: i64) -> Option<String> {
        self.finish_halts(project_id)
            .or_else(|| match self.finish_command(project_id) {
                Ok(Some(_)) if self.finish_comes_again(project_id).is_some() => None,
                Ok(out) => out.map(|out| self.finish_command_words(&out)),
                Err(e) => Some(format!(
                    "What the line waits for cannot be read: {}",
                    e.text
                )),
            })
    }

    /// The same but for a command after Finish, which work that is sent online does not wait for.
    pub(super) fn finish_halts(&self, project_id: i64) -> Option<String> {
        if self.starts_no_turns() {
            return Some("Workroom waits to restart, and the line goes on after it".into());
        }
        let project = self.project(project_id).ok()?;
        if project.paused_ts > 0 && project.archived_ts == 0 {
            return Some("The line stands still while the project is paused".into());
        }
        self.project_held(project_id, 0)
    }

    /// Whether the next one may go in now: also not before the command after Finish of the one before it has ended
    /// (`finish_command.rs`).
    fn may_go_next(&self, project: &Value) -> bool {
        self.finish_line_stands(project).is_none()
    }

    /// Why the project's line stands now, if it does.
    fn finish_line_stands(&self, project: &Value) -> Option<String> {
        if finish_pull::goes_online(project) {
            self.finish_halts(int(project, "id"))
        } else {
            self.finish_stands(int(project, "id"))
        }
    }

    /// Nobody waits in the project's line any more, so its run is over: which tasks went in together is forgotten. Not
    /// where a command is still to run once for all of them (`finish_group`), which forgets them itself.
    fn run_over(&self, project_id: i64) {
        self.save_once(
            &format!("that the finish run of project {project_id} ended"),
            |c| {
                db::exec(
                    c,
                    &format!(
                        "DELETE FROM finish_line WHERE project_id = ?1 AND state = 'in' AND NOT EXISTS \
                         (SELECT 1 FROM finish_line WHERE project_id = ?1 AND state IN ('waits', 'going')) AND NOT EXISTS \
                         (SELECT 1 FROM {} WHERE id = ?1 AND after_group != '')",
                        project_folder::ROWS
                    ),
                    params![project_id],
                )
                .map(|_| ())
            },
        );
    }

    /// Let every project's line go on, each in a thread of its own. Called with the clock's look every few seconds and
    /// at the end of every turn (`Engine::line_soon`), and when something about a line changed.
    pub(super) fn finish_soon(&self) {
        if self.starts_no_turns() {
            return;
        }
        let projects = self
            .db(|c| {
                db::rows(
                    c,
                    &format!(
                        "SELECT DISTINCT f.project_id FROM finish_line f JOIN {} p ON p.id = f.project_id \
                         WHERE f.state IN ('waits', 'going', 'combines') OR (f.state = 'in' AND p.after_group != '')",
                        project_folder::ROWS
                    ),
                    [],
                )
            })
            .unwrap_or_default();
        for p in &projects {
            let Some(mut moving) = self.finish_begin(int(p, "project_id")) else {
                continue;
            };
            let _ = std::thread::Builder::new()
                .name("finish-line".into())
                .spawn(move || loop {
                    moving.engine.finish_walk(moving.project_id);
                    if moving.over() {
                        break;
                    }
                });
        }
    }

    /// Let those go in whose turn it is, one after the other, until none can.
    fn finish_walk(&self, project_id: i64) {
        // A row that goes in with nobody at it: a fault ended that, or something of its finish is still to be done. It
        // is looked at as after a restart, and nobody passes it.
        for row in self.finish_rows(project_id) {
            if text(&row, "state") == "going" && !pressed_by(&row, || self.finish_recover(&row)) {
                return;
            }
        }
        // A row that waits to learn whether its work is in already: ask that before anything stops the line (a pause,
        // a command it waits for, another task ahead), as for one that is `going`. Nothing new goes in here.
        if !self.finish_look_unread(project_id) {
            return;
        }
        // Before anybody else: one that is combined by now goes in ahead of all that came later.
        if let Ok(project) = self.row("projects", project_id) {
            self.finish_combined(&project);
        }
        loop {
            // The first of those that are in may have waited long enough by now, and the line may wait for that.
            self.finish_group(project_id, &self.finish_rows(project_id));
            let Ok(project) = self.row("projects", project_id) else {
                break;
            };
            if !self.may_go_next(&project) {
                break;
            }
            let Some(row) = self.finish_next(&project) else {
                break;
            };
            // Whether it is in already could not be read: that is asked again before anything else.
            if int(&row, "unread") != 0 {
                self.finish_look_unread(project_id);
                break;
            }
            if let Some(what) = folder_away(&project) {
                self.finish_stands_still(&row, &what);
                break;
            }
            // What is in the way still is: nothing is tried, and nothing said that was said. What is sent online goes
            // past the project's folder.
            let mut beside = Vec::new();
            if !online(&row) {
                // Not with a finish's own, which is next: that would ask for the line, and this is at it.
                if let Err(why) = worktree::take_back_undo(Path::new(project.folder()), COPY) {
                    self.finish_stands_still(
                        &row,
                        &format!("An Undo that was cut off could not be taken back: {why}"),
                    );
                    break;
                }
                if let Some(half) = self.finish_half_left(&project) {
                    self.finish_stands_still(&row, &self.finish_half_words(&half, &row, &project));
                    break;
                }
                // The next look asks again where one of the other projects' lines moves just now.
                match self.finish_beside(int(&row, "task_id"), project_id) {
                    Some(held) => beside = held,
                    None => break,
                }
                if !self.finish_way_is_free(&row, &project) {
                    break;
                }
            }
            if lately(&self.finish_line.faults, &row, FAULT_WAITS) {
                break;
            }
            if let Err(why) = pressed_by(&row, || self.finish_goes(&row, &project, false)) {
                if !self.finish_refused(&row, &project, &why) {
                    break;
                }
            }
            let others = !beside.is_empty();
            drop(beside);
            if others {
                self.finish_soon();
            }
            self.run_over(project_id);
            self.line_changed();
        }
        self.run_over(project_id);
        let rows = self.finish_rows(project_id);
        self.finish_group(project_id, &rows);
        if let Some(next) = rows.iter().find(|r| text(r, "state") == "waits") {
            self.finish_command_says(next);
        }
    }

    /// The first that can go in. Those whose work is not what the person read, or whose check failed, leave.
    fn finish_next(&self, project: &Value) -> Option<Value> {
        let project_id = int(project, "id");
        // With the line at a stand for a command that failed, only the task it was for, finished again.
        let only = self
            .finish_comes_again(project_id)
            .filter(|_| !finish_pull::goes_online(project));
        for row in self.finish_rows(project_id) {
            if text(&row, "state") != "waits"
                || only.is_some_and(|task| task != int(&row, "task_id"))
            {
                continue;
            }
            // Its work may be in, and its work copy gone: whether it is comes before all that is asked of one that waits.
            if int(&row, "unread") != 0 {
                return Some(row);
            }
            let task_id = int(&row, "task_id");
            let check = self.finish_check(&row);
            // Of one that is fine it is known below whether its copy can be read.
            if !matches!(check, Check::Unknown | Check::Fine) {
                lock(&self.finish_line.unread).remove(&task_id);
            }
            match check {
                Check::Failed(why) => {
                    self.finish_leaves(&row, &why, "check");
                    continue;
                }
                // Its run began with the engine (`checks_after_restart`), unless it could not.
                Check::Cut => {
                    if let Err(e) = self.finish_check_again(task_id) {
                        let why = format!("its check could not run again: {}", e.text);
                        self.finish_leaves(&row, &why, "check");
                    }
                    continue;
                }
                // Its work is being changed, and it leaves for that: nothing is checked that will not go in.
                Check::Needed => {
                    if self.finish_busy(task_id).is_none() {
                        if let Ok(project) = self.row("projects", project_id) {
                            pressed_by(&row, || {
                                self.finish_begins_check(&row, &project, true, false)
                            });
                        }
                    }
                    continue;
                }
                // With the project's folder away the line stands still, and says so.
                Check::Unknown => {
                    let project = self.row("projects", project_id).unwrap_or(Value::Null);
                    if let Some(what) = folder_away(&project).filter(|_| !project.is_null()) {
                        lock(&self.finish_line.unread).remove(&task_id);
                        self.finish_stands_still(&row, &what);
                        return None;
                    }
                    if let Some(why) = self.finish_unread(&row) {
                        self.finish_leaves(&row, &why, "changed");
                    }
                    continue;
                }
                Check::Runs => continue,
                Check::Fine => {}
            }
            // Not `finish_held`, which reads the check again: one that failed between the two reads would be neither
            // running nor known to have failed, and its work would go in.
            if self.finish_busy(task_id).is_some() || self.parts_wait(task_id).is_some() {
                lock(&self.finish_line.unread).remove(&task_id);
                continue;
            }
            let Ok(task) = self.row("tasks", task_id) else {
                continue;
            };
            if task["state"] == TaskState::Merged {
                // It is in already, and its work copy is gone: nothing of it changed.
                self.finish_is_in(task_id, "waits");
                continue;
            }
            if task["state"] != TaskState::Idle {
                lock(&self.finish_line.unread).remove(&task_id);
                continue;
            }
            // An attempt that an earlier Workroom put here leaves: the person chooses first, and nobody waits behind it.
            if let Err(why) = self.not_an_attempt(task_id, "finished") {
                if why.status < 500 {
                    self.finish_leaves(&row, &reason(&why.text), REFUSED);
                }
                continue;
            }
            let wt = Path::new(text(&task, "worktree"));
            let head = worktree::head(wt).unwrap_or_default();
            // With the project's folder away, the work copy of a repository cannot be read either: it did not change.
            if head.is_empty() {
                if let Some(what) = folder_away(project) {
                    lock(&self.finish_line.unread).remove(&task_id);
                    self.finish_stands_still(&row, &what);
                    return None;
                }
                // The folder is back since, or it is the copy alone: that says nothing of the work, and is asked again.
                if wt.is_dir() {
                    if let Some(why) = self.finish_unread(&row) {
                        self.finish_leaves(&row, &why, "changed");
                    }
                    continue;
                }
            }
            lock(&self.finish_line.unread).remove(&task_id);
            let named = self.names_parts(task_id, wt, &head);
            if head != text(&row, "seen")
                || worktree::merge_head(wt).is_some()
                || matches!(named, Ok(false))
                || self.parts_in_two(task_id).is_some()
            {
                self.finish_leaves(&row, "its work changed", "changed");
                continue;
            }
            return Some(row);
        }
        None
    }

    /// The work of `row` is to be checked before it goes in: start that. Work that clashes with what is in the project
    /// by now would need another check once it is combined, so it is combined first and checked then. `its_line`: whoever
    /// asks is at the line, which may go on; without that a clash is left to who is. `asked`: the person who pressed
    /// Finish is there for the answer, with nobody ahead. A choice between two versions is then theirs at once: this is
    /// the refusal that asks for it, as where nothing is to be checked.
    fn finish_begins_check(
        &self,
        row: &Value,
        project: &Value,
        its_line: bool,
        asked: bool,
    ) -> Option<Refusal> {
        if its_line && !lately(&self.finish_line.online, row, ONLINE_HOLDS) {
            note_now(&self.finish_line.online, row);
            self.finish_newest(row, project);
        }
        let Some(why) = self.finish_does_not_fit(row, project) else {
            self.finish_is_checked(row);
            return None;
        };
        let choice = why
            .api
            .as_ref()
            .is_some_and(|a| a["both_changed"].is_array());
        if asked && choice && self.finish_asks_first(int(row, "task_id")) {
            return Some(why);
        }
        if its_line && self.finish_move(int(row, "task_id"), "waits", "going") {
            self.finish_refused(row, project, &why);
        }
        None
    }

    /// A Finish that was refused with its answer: nothing of it stays.
    fn finish_put_back(&self, task_id: i64) {
        self.save_once(
            &format!("that refused task {task_id} left the finish line"),
            |c| {
                db::exec(
                    c,
                    "DELETE FROM finish_line WHERE task_id = ?1 AND state IN ('waits', 'going')",
                    params![task_id],
                )
                .map(|_| ())
            },
        );
    }

    /// Start the check that a task's work needs to go in. Where it cannot be started, the task leaves with the reason, and
    /// that is kept as a check that could not run: a person who finishes it again has seen it, and goes past it.
    fn finish_is_checked(&self, row: &Value) {
        let task_id = int(row, "task_id");
        let Err(e) = self.finish_check_again(task_id) else {
            return;
        };
        let person = self.person_for("workroom", "", task_id);
        self.save_once(
            &format!("that the check of task {task_id} could not run"),
            |c| {
                db::exec(
                    c,
                    "INSERT INTO checks (task_id, project_id, head, command, by, state, why, started_ts, ended_ts, person_id) \
                     SELECT ?1, id, ?2, check_command, 'workroom', 'error', ?3, ?4, ?4, ?6 FROM project_rows WHERE id = ?5",
                    params![task_id, text(row, "seen"), e.text, now(), int(row, "project_id"), person],
                )
                .map(|_| ())
            },
        );
        let why = format!("its check could not run: {}", e.text);
        self.finish_leaves(row, &why, "check");
    }

    pub(super) fn finish_check_again(&self, task_id: i64) -> R<()> {
        let me = self.me.get().and_then(std::sync::Weak::upgrade);
        me.map_or(Ok(()), |me| me.start_check(task_id, "workroom"))
    }

    // ------------------------------------------------------------------ going in

    /// Whether the project's folder can take the task's work now. If not, the task waits. With something of the
    /// person's in the way the line stands still and says so. A look that failed says nothing, as nothing is known: the
    /// next one asks again.
    fn finish_way_is_free(&self, row: &Value, project: &Value) -> bool {
        let way = self.finish_way(row, project);
        if matches!(way, Ok(None)) {
            return true;
        }
        self.finish_move(int(row, "task_id"), "going", "waits");
        if let Ok(Some(why)) = way {
            self.finish_stands_still(row, &reason(&why));
        }
        false
    }

    /// What of the person's is in the way of the task's work in the project's folder now, if anything. It only looks,
    /// and leaves nothing in the project. The edits in a plain folder are in nobody's way: they are saved first. What
    /// is left out of what is saved (a `.env`, say) is, in both kinds of project.
    fn finish_way(&self, row: &Value, project: &Value) -> R<Option<String>> {
        let (folder, base, seen) = (
            Path::new(project.folder()),
            project.base_branch(),
            text(row, "seen"),
        );
        let task_id = int(row, "task_id");
        let own = if kept::is_kept(project) {
            worktree::takes_a_keep(folder, base, seen, GOES_ON).err()
        } else {
            let task = self.counted(self.row("tasks", task_id)?);
            match worktree::takes_a_finish(folder, base, text(&task, "base_sha"), seen, GOES_ON) {
                Err(worktree::NotMerged::Other(why)) => Some(why),
                // A clash is the task's to settle, not the folder's.
                Err(worktree::NotMerged::Clash(_)) | Ok(()) => None,
            }
        };
        match own {
            Some(why) => Ok(Some(why)),
            None => self.finish_way_beside(task_id, GOES_ON),
        }
    }

    /// The task's work goes in now. `at_once`: in the person's own request, with nobody ahead.
    fn finish_goes(&self, row: &Value, project: &Value, at_once: bool) -> R<Value> {
        let (task_id, seen) = (int(row, "task_id"), text(row, "seen"));
        let begins = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'going', tip = '', still = '', unread = 0, parts = parts + (parts > 0) \
                 WHERE task_id = ?1 AND state = 'waits'",
                params![task_id],
            )
        })?;
        if begins == 0 {
            return Err(conflict("this task does not wait in line any more"));
        }
        self.line_changed();
        // Another way than the person was shown, or to another place, it does not go.
        let goes = self.finish_goes_to(task_id, project);
        if goes != text(row, "goes") {
            return Err(finish_pull::another_way(&goes));
        }
        // It leaves the line then, in the same step that keeps the pull request.
        if online(row) {
            return self.finish_sends(row, project);
        }
        // Nothing is followed online any more: of a Finish that never got as far as a pull request, or of one that ended there
        // without its work coming in.
        if self
            .pull_row(task_id)
            .is_some_and(|r| text(&r, "state") == "sending" || pull_stands::over(&r))
        {
            self.pull_forget(task_id)?;
        }
        if at_once || !lately(&self.finish_line.online, row, ONLINE_HOLDS) {
            note_now(&self.finish_line.online, row);
            self.finish_newest(row, project);
        }
        let kept: Value = serde_json::from_str(text(row, "choices")).unwrap_or(Value::Null);
        if !at_once && !kept.is_null() {
            self.finish_choice_holds(&kept, project)?;
        }
        let choices = Some(&kept["files"]).filter(|c| !c.is_null());
        self.parts_go_in(task_id, project, seen, choices)?;
        let ran = std::cell::Cell::new(false);
        let done = self.merge_seen(task_id, seen, choices, &ran);
        if ran.get() {
            self.after_making(task_id);
        }
        let done = done?;
        self.finish_cut_here("told");
        self.finish_is_in(task_id, "going");
        Ok(done)
    }

    /// Bring the newest version online in first, where the project allows that. Where it cannot come in, the task
    /// goes in all the same, and one task of the run says so.
    fn finish_newest(&self, row: &Value, project: &Value) {
        let task_id = int(row, "task_id");
        let Some(note) = self.base_up_first(task_id, project, base_remote::Look::Finish) else {
            return;
        };
        if note.is_null() {
            return;
        }
        if note["warn"] == json!(true) {
            let mut told = lock(&self.finish_line.online_told);
            if told.insert(int(project, "id"), int(row, "run")) == Some(int(row, "run")) {
                return;
            }
        }
        self.emit(task_id, 0, "note", note);
    }

    /// The versions a person chose from are still the ones in the folder.
    fn finish_choice_holds(&self, kept: &Value, project: &Value) -> R<()> {
        let folder = Path::new(project.folder());
        self.save_kept(project, "finished work went in")?;
        let now = worktree::head_of(folder, project.base_branch()).map_err(|e| no(409, e))?;
        let chosen = kept["files"].as_object();
        let moved: Vec<String> = chosen
            .into_iter()
            .flat_map(|m| m.keys())
            .filter(|f| {
                worktree::version_at(folder, text(kept, "tip"), f)
                    != worktree::version_at(folder, &now, f)
            })
            .cloned()
            .collect();
        if moved.is_empty() {
            return Ok(());
        }
        Err(Refusal {
            api: Some(json!({"both_changed": moved})),
            ..conflict(format!(
                "{} changed again after you chose which version to keep: choose again",
                some_files(&moved)
            ))
        })
    }

    /// Keep where the project is just before the task goes in: what is looked from to tell whether it went in. Where
    /// that cannot be read or kept, it does not go in.
    pub(super) fn finish_from(&self, task_id: i64, repo: &Path, base: &str) -> R<()> {
        let tip = worktree::head_of(repo, base).map_err(|e| no(409, e))?;
        let kept = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET tip = ?1 WHERE task_id = ?2 AND state = 'going'",
                params![tip, task_id],
            )
        })?;
        if kept == 0 {
            return Err(conflict("this task does not wait in line any more"));
        }
        Ok(())
    }

    /// A task whose turn it was ended with an error. Whether the next one may try.
    fn finish_refused(&self, row: &Value, project: &Value, why: &Refusal) -> bool {
        let (task_id, seen) = (int(row, "task_id"), text(row, "seen"));
        // The error may have come after its work went in.
        match self.finish_landed(task_id) {
            Landed::No => {}
            Landed::In(_) => return true,
            Landed::Owed(_) | Landed::Unread => return false,
        }
        // A fault of Workroom's own says nothing about the work: it keeps its place, and is tried again.
        if why.status >= 500 {
            note_now(&self.finish_line.faults, row);
            self.finish_move(task_id, "going", "waits");
            let is_in = match self.parts_of(task_id) {
                Ok(parts) if parts.is_empty() => "Nothing of it is in",
                // What each project has by then is in the task's conversation.
                _ => "Not all of it is in",
            };
            let why = why.text.trim_end_matches('.');
            self.finish_stands_still(
                row,
                &format!("this task's work could not be put in ({why}). {is_in}, and Workroom tries again by itself"),
            );
            return false;
        }
        let ask = |key: &str| why.api.as_ref().map(|a| a[key].clone()).unwrap_or_default();
        let files = |v: &Value| -> Vec<String> {
            let list = v.as_array().into_iter().flatten();
            list.filter_map(|f| f.as_str().map(str::to_string))
                .collect()
        };
        let combine = ask("combine");
        if combine.is_object() {
            let clash = files(&combine["files"]);
            let words = match combine["why"].as_str() {
                Some(_) => reason(&why.text),
                None => format!(
                    "newer work in {} changed the same {}: {}",
                    combine["in"]
                        .as_str()
                        .map_or_else(|| into_words(project), |name| format!("the project {name}")),
                    if clash.len() == 1 { "file" } else { "files" },
                    some_files(&clash)
                ),
            };
            if !self.finish_combines(row, project, &words, "clash") {
                self.finish_leaves(row, &words, "clash");
            }
            return true;
        }
        if ask("both_changed").is_array() {
            let words = reason(&why.text);
            let words = words.split(". Choose for each").next().unwrap_or(&words);
            // Its agent puts two versions together where there are two; one that one side removed is the person's
            // choice, and so is one they chose for before. Where a reader is to see the result, or may be, that choice is
            // made in the task's copy too, not in the project.
            let leads = self.combined_leads(task_id).unwrap_or(true);
            let agent = ask("agent") == true;
            let kind = if agent { "choice" } else { "choose" };
            if !(agent || leads) || !self.finish_combines(row, project, words, kind) {
                self.finish_leaves(row, words, "choice");
            }
            return true;
        }
        // Nobody has read it, and it may not go in so any more (`merge_seen`).
        if !self.may_go_unseen(task_id, project) {
            self.finish_combined_is_shown(row, project);
            return true;
        }
        // What a person took back does not come again by waiting.
        if let Err(why) = self.parts_still_allowed(task_id, int(project, "id")) {
            self.finish_leaves(row, &reason(&why.text), REFUSED);
            return true;
        }
        // Something of the task's own came between: it waits, and is looked at again with the next look.
        if self.ready_to_finish(task_id, seen).is_err() {
            self.finish_move(task_id, "going", "waits");
            return false;
        }
        // Something of the person's came into the way since the look before.
        if !online(row) && !self.finish_way_is_free(row, project) {
            return false;
        }
        let printed = ask("printed");
        let printed = printed.as_str().unwrap_or("");
        self.finish_leaves_with(row, &reason(&why.text), REFUSED, printed);
        true
    }

    /// The line stands still for something only the person can put right. Each reason is said once for a place in the
    /// line, to the project's coordinator too, and a look that finds the same one again changes nothing.
    pub(super) fn finish_stands_still(&self, row: &Value, why: &str) {
        let task_id = int(row, "task_id");
        let words = format!("The line stands still: {why}");
        let now = self.finish_row(task_id);
        if now.is_some_and(|r| text(&r, "state") == "waits" && text(&r, "still") == words) {
            return;
        }
        let key = format!("finish-still-{task_id}-{}: {why}", int(row, "since"));
        let said = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM notices WHERE key = ?1",
                params![key.as_str()],
            )
        });
        self.save_may_lose(
            &format!("why task {task_id} waits in the finish line"),
            |c| {
                db::exec(
                    c,
                    "UPDATE finish_line SET still = ?1 WHERE task_id = ?2 AND state = 'waits'",
                    params![words, task_id],
                )
                .map(|_| ())
            },
        );
        // Not known whether it was said is not a reason to say it with every look.
        if matches!(said, Ok(None)) {
            let told_in = self.told_in(task_id);
            self.emit(
                told_in,
                0,
                "note",
                json!({"text": format!("{words}."), "warn": true}),
            );
            self.note(
                task_id,
                "workroom",
                "finish.line.still",
                json!({"why": why}),
            );
            self.notice(notices::Notice {
                key,
                kind: "failed",
                task_id: told_in,
                room_id: 0,
                title: "Finished work waits for you".into(),
                body: words,
            });
        }
        self.line_changed();
    }

    /// The task is sent back: it is the person's again, with the reason.
    pub(super) fn finish_leaves(&self, row: &Value, why: &str, kind: &str) {
        self.finish_leaves_with(row, why, kind, "");
    }

    /// The same, with what a failed push `printed`. That may hold the very name a push check found: it goes into the
    /// conversation and the task's status ([`Engine::finish_place`]), and into nothing else that is told or recorded here.
    fn finish_leaves_with(&self, row: &Value, why: &str, kind: &str, printed: &str) {
        let task_id = int(row, "task_id");
        let short = push_refused::without_details(why);
        // Only the note that has the words points to them.
        let noted = if printed.is_empty() { &short } else { why };
        let mut note = json!({"text": format!("Left the line: {noted}. Nothing of it went in."), "warn": true});
        if !printed.is_empty() {
            note["output"] = json!(printed);
        }
        let why = short.as_str();
        // Which commit that is: its agent may have the failure already, and have mended it by now.
        // Of combined work that no check failed on, the one the task is at.
        let (of, key) = match (text(row, "state"), why) {
            ("combines", check_fix::COMBINED_DID_NOT_PASS) => (self.last_check(task_id), "head"),
            ("combines", _) => (Value::Null, ""),
            _ => (row.clone(), "seen"),
        };
        let left = self.db(|c| {
            let both = db::write_tx(c)?;
            let left = db::exec(
                &both,
                "UPDATE finish_line SET state = 'left', why = ?1, kind = ?2, printed = ?4 WHERE task_id = ?3 AND state IN ('waits', 'going', 'combines')",
                params![why, kind, task_id, printed],
            )?;
            if left > 0 && kind == "check" {
                kept_out(&both, task_id, why, text(&of, key))?;
            }
            both.commit().map_err(|e| e.to_string())?;
            Ok(left)
        });
        if !left.is_ok_and(|n| n > 0) {
            return;
        }
        self.note(
            task_id,
            "workroom",
            "finish.line.left",
            json!({"why": why, "head": row["seen"]}),
        );
        self.emit(task_id, 0, "note", note);
        let title = self.row("tasks", task_id).unwrap_or(Value::Null);
        let mut key = format!("finish-left-{task_id}-{}", int(row, "since"));
        // It names the choice that waits, and is the one entry of it.
        if matches!(kind, "choice" | "choose") {
            let asks = self.choice_asks(&title);
            key += &notices::of_versions(asks.first().map_or(0, |a| int(a, "id")));
        }
        self.notice(notices::Notice {
            key,
            kind: "failed",
            task_id,
            room_id: 0,
            title: format!("{} did not go in", text(&title, "title")),
            body: format!("Left the line: {why}."),
        });
        self.line_changed();
    }

    /// See [`kept_out`].
    pub(super) fn finish_kept_out(&self, task_id: i64, why: &str) {
        self.save_once(
            &format!("why task {task_id} was kept out of finishing"),
            |c| kept_out(c, task_id, why, ""),
        );
    }

    // ------------------------------------------------------------------ what the person does

    /// The task leaves the line by the person's own hand, or what is kept of its being sent back goes. `why` is said
    /// in its conversation when it waited. What left, when it waited (a key of [`stopped`]): one that goes in now, or
    /// waits to learn whether its work is in an unreadable project folder, stays.
    pub(super) fn finish_let_go(&self, task_id: i64, why: &str) -> Option<&'static str> {
        let Some(row) = self.finish_row(task_id) else {
            self.finish_kept_out(task_id, "");
            return None;
        };
        let unread = text(&row, "state") == "waits" && int(&row, "unread") != 0;
        let allow_unread = unread && self.finish_unread_hold(&row).is_none();
        if unread && !allow_unread {
            return None;
        }
        let gone = self
            .db(|c| {
                db::exec(
                    c,
                    "DELETE FROM finish_line WHERE task_id = ?1 \
                     AND (state IN ('left', 'combines') OR (state = 'waits' AND (unread = 0 OR (?2 AND since = ?3))))",
                    params![task_id, allow_unread, int(&row, "since")],
                )
            })
            .is_ok_and(|n| n > 0);
        if !gone {
            return None;
        }
        self.finish_kept_out(task_id, "");
        lock(&self.finish_line.combining).remove(&task_id);
        let mut left = None;
        if text(&row, "state") != "left" {
            self.note(
                task_id,
                "person",
                "finish.line.out",
                json!({"why": why, "head": row["seen"]}),
            );
            // Work that its workflow's reader is to see, or may be, is not to be finished past them.
            let unread = text(&row, "state") == "combines"
                && !matches!(self.combined_leads(task_id), Ok(false));
            let (what, then) = if allow_unread {
                (
                    stopped::FINISH_NOT_KNOWN,
                    "It is not known whether what you finished is in the project already. Look there before you finish it again",
                )
            } else if unread {
                (stopped::FINISH_UNREAD, "Nothing of it went in")
            } else {
                (stopped::FINISH_LINE, "Finish it again when you like")
            };
            self.tell(task_id, 0, &format!("Left the line: {why}. {then}."));
            left = Some(what);
        }
        self.line_changed();
        self.finish_soon();
        left
    }

    /// The person wrote to the task's agent: what they finished is not what they want any more.
    pub(super) fn finish_written_to(&self, task_id: i64) {
        self.finish_let_go(task_id, WROTE_TO_IT);
        self.pull_hold(task_id, pull_rules::WROTE);
    }

    /// The task is closed with nothing to bring in: what is kept of its being sent back goes. One that waits in the line
    /// is never closed (`done.rs`), and nothing here has the line looked along: closing brings no work in, of any task.
    pub(super) fn finish_closed(&self, task_id: i64) {
        self.save_once(
            &format!("that closed task {task_id} left the finish line"),
            |c| {
                db::exec(
                    c,
                    "DELETE FROM finish_line WHERE task_id = ?1 AND state = 'left'",
                    params![task_id],
                )
                .map(|_| ())
            },
        );
    }

    /// The person had the task brought up to date: what it was sent back for is being seen to. One that waits is
    /// looked at for its work as always.
    pub(super) fn finish_updated(&self, task_id: i64) {
        self.finish_kept_out(task_id, "");
        if self.left_finish_line(task_id) && !self.finish_combines_again(task_id) {
            self.finish_let_go(task_id, "you updated it");
        }
    }

    /// The person's Stop. What left the line, when the task waited in it. Refused when it waits to learn whether its work
    /// is in a project whose folder cannot be read.
    pub(super) fn finish_stopped(&self, task_id: i64) -> R<Option<&'static str>> {
        if !self.in_finish_line(task_id) && !self.finish_combining(task_id) {
            return Ok(None);
        }
        let left = self.finish_let_go(task_id, "you stopped it");
        if left.is_some() {
            return Ok(left);
        }
        if let Some(why) = self.finish_unread_refusal(task_id) {
            return Err(conflict(why));
        }
        Ok(None)
    }

    pub(super) fn finish_waits_or_not(&self, task_id: i64) -> R<Value> {
        self.row("tasks", task_id)?;
        match self.finish_row(task_id) {
            Some(r) if text(&r, "state") == "waits" => Ok(r),
            Some(r) if text(&r, "state") == "going" => {
                Err(conflict("this task's work is going in now"))
            }
            _ => Err(conflict("this task does not wait in line any more")),
        }
    }

    /// The person lets one go first: it is the next to go in.
    pub fn finish_first(&self, task_id: i64) -> R<Value> {
        let row = self.finish_waits_or_not(task_id)?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET pos = (SELECT MIN(pos) - 1 FROM finish_line) WHERE task_id = ?1 AND state = 'waits'",
                params![task_id],
            )
        })?;
        // Whoever the line stands still for now says so itself.
        self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET still = '' WHERE project_id = ?1 AND state = 'waits' AND unread = 0",
                params![int(&row, "project_id")],
            )
        })?;
        self.happened("person", "finish.line.first", &subject(task_id), json!({}));
        self.line_changed();
        self.finish_soon();
        self.task_view(task_id)
    }

    /// The person takes one out of the line.
    pub fn finish_out(&self, task_id: i64) -> R<Value> {
        if !self.finish_combining(task_id) {
            self.finish_waits_or_not(task_id)?;
        }
        if self.finish_let_go(task_id, "you took it out").is_none() {
            let why = self
                .finish_unread_refusal(task_id)
                .unwrap_or_else(|| "this task's work is going in now".into());
            return Err(conflict(why));
        }
        self.task_view(task_id)
    }

    /// The person says that what a cut finish left in the project may be taken back, though Workroom cannot tell it
    /// from an edit of theirs. The files as they are now are kept beside. Asked for on any task the line stands still
    /// for: what is left there need not be of that one.
    pub fn finish_take_back(&self, task_id: i64) -> R<Value> {
        let row = self.finish_waits_or_not(task_id)?;
        let project = self.row("projects", int(&row, "project_id"))?;
        let project_id = int(&project, "id");
        let Some(moving) = self.finish_begin(project_id) else {
            return Err(conflict("the line is moving; look again"));
        };
        let Some(half) = self.finish_half(project_id) else {
            return Err(conflict("nothing half done is left to take back"));
        };
        let repo = Path::new(project.folder());
        let not_back = |e: String| no(409, format!("It could not be taken back: {e}"));
        let found = match self.finish_compare(&half, &project) {
            worktree::HalfDone::Nothing => None,
            worktree::HalfDone::Ours => Some(Vec::new()),
            worktree::HalfDone::Unsure(files) if files.is_empty() => {
                Some(worktree::staged(repo).map_err(not_back)?)
            }
            worktree::HalfDone::Unsure(files) => Some(files),
        };
        if let Some(files) = found {
            // A merge that is not that finish's is the person's own, whatever they pressed: into a repository none of
            // Workroom's stays in progress.
            let its = kept::is_kept(&project).then(|| text(&half, "seen"));
            if worktree::merge_head(repo).is_some_and(|m| Some(m.as_str()) != its) {
                return Err(conflict(
                    "a merge of your own is in progress in the project folder: finish or abort it there",
                ));
            }
            let copies = worktree::take_back_beside(repo, &files, COPY).map_err(not_back)?;
            // After it, as only then it is known what the copies are called.
            self.happened(
                "person",
                "finish.line.take_back",
                &subject(task_id),
                json!({"files": files, "copies": copies, "of": half["task_id"]}),
            );
            if !copies.is_empty() {
                self.tell(
                    task_id,
                    0,
                    &format!(
                        "Taken back. What was there is kept beside as {}.",
                        copies.join(", ")
                    ),
                );
            }
        }
        self.finish_half_gone(project_id)?;
        drop(moving);
        self.line_changed();
        self.finish_soon();
        self.task_view(task_id)
    }

    // ------------------------------------------------------------------ after a restart

    /// At a start: what went in when the last Workroom ended is brought to its end, before anything else can happen
    /// to it. `rows`: theirs, as the start found them (`recover::LeftByStop`).
    pub(super) fn finish_after_restart(&self, rows: &[Value]) {
        for row in rows {
            // Its command after Finish begins here and may be over at once: who watches it looks along the line then. One
            // that is at the line already begins with this very row.
            let Some(_moving) = self.finish_begin(int(row, "project_id")) else {
                continue;
            };
            pressed_by(row, || self.finish_recover(row));
            self.run_over(int(row, "project_id"));
        }
    }

    /// A plain folder that was left half merged comes free at a start, also with nobody in its line. Beside the start: a
    /// folder may be slow to read.
    pub(super) fn finish_halves_at_start(&self) {
        let sql = format!("SELECT * FROM {} p", project_folder::ROWS);
        // Nothing is lost where they cannot be read: the next save in each folder tries it again.
        let projects = self.db(|c| db::rows(c, &sql, [])).unwrap_or_default();
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("finish-halves".into())
            .spawn(move || {
                for project in projects.iter().filter(|p| kept::is_kept(p)) {
                    // Its disk may be away: the next save tries it again, and says so.
                    let _ = me.kept_comes_free(project);
                }
            });
    }

    /// Whether the work of a task that began to go in is in the project, whatever its finish ended with. Where it is,
    /// what follows a finish is brought to its end; until that is so its row stays `going`, with what is left to do.
    pub(super) fn finish_landed(&self, task_id: i64) -> Landed {
        // Read again: only now does it hold where the project was just before.
        let read = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM finish_line WHERE task_id = ?1",
                params![task_id],
            )
        });
        let row = match read {
            Ok(Some(row)) => row,
            Ok(None) => return Landed::No,
            Err(_) => return Landed::Unread,
        };
        // Nothing goes in before that is kept (`finish_from`).
        if text(&row, "tip").is_empty() {
            return Landed::No;
        }
        let (Ok(task), Ok(mut project)) = (
            self.row("tasks", task_id),
            self.row("projects", int(&row, "project_id")),
        ) else {
            return Landed::Unread;
        };
        // It went in unread, as no command ran after Finish then: one set since is not for it.
        let unseen = text(&row, "kind") == finish_combine::COMBINED;
        if unseen {
            for command in ["after_finish", "after_group"] {
                project[command] = json!("");
            }
        }
        // The commit of a task's work in another project is named after the task.
        let whose = self.told_in(task_id);
        // It is marked as finished after its work is in (`went_in`), and one that is reopened is not any more: so it is
        // known to be in, without a look at the project.
        let marked = task["state"] == TaskState::Merged;
        let set = |command: &str| !text(&project, command).trim().is_empty();
        let own_to_come =
            || set("after_finish") && !self.after_finish_began(task_id, int(&row, "since"));
        let was = text(&task, "merge_sha");
        // The person took it back out of the project, or changed it there: its own command does not run for that by
        // itself. One for all that was finished together is for the others too.
        let not_there = || {
            if own_to_come() {
                self.after_finish_not_run(
                    task_id,
                    &format!(
                        "Its work went into {}, and is not there as it went in any more. So the project's command after \
                         Finish did not run. Run it again if you want it all the same.",
                        into_words(&project)
                    ),
                );
            }
            self.finish_over(&row, unseen);
            Landed::In(json!({"ok": true, "merge_commit": was, "changed": false}))
        };
        let (folder, base) = (Path::new(project.folder()), project.base_branch());
        let sha = match finish_commits(&row, &project) {
            Ok(after) => {
                let its = after
                    .iter()
                    .find(|(_, message)| versions::finished_task(message) == Some(whose));
                match its {
                    Some((sha, _)) => sha.clone(),
                    // No commit of its own where nothing of it was new, or one written anew since.
                    None if marked && worktree::still_holds(folder, base, was, &after) => {
                        was.into()
                    }
                    None if marked => return not_there(),
                    None => return Landed::No,
                }
            }
            // What follows needs the project's folder all the same, and waits for it. Where nothing does, it is over.
            Err(_) if marked => {
                if let Some(what) = folder_away(&project) {
                    let own = own_to_come();
                    if own || set("after_group") {
                        if self.finish_owes(&row, &what) {
                            let command = if own {
                                "command after Finish"
                            } else {
                                "command for all that was finished together"
                            };
                            self.finish_owes_said(&row, &project, &what, command);
                        }
                        return Landed::Owed(what);
                    }
                    self.own_words_went_in(task_id, was);
                    self.finish_over(&row, unseen);
                    return Landed::In(json!({"ok": true, "merge_commit": was, "changed": true}));
                }
                if !worktree::still_holds(folder, base, was, &[]) {
                    return not_there();
                }
                was.into()
            }
            Err(_) => {
                // It cannot be told whether it is in: never a second time.
                self.finish_waits_again(task_id, true);
                self.finish_stands_still(&row, &not_known(&project));
                return Landed::Unread;
            }
        };
        let (head, since) = (text(&row, "seen"), Some(int(&row, "since")));
        match self.went_in(&task, &project, head, &sha, &BTreeMap::new(), since) {
            Ok(done) => {
                self.finish_over(&row, unseen);
                Landed::In(done)
            }
            Err(e) => {
                let what = e.text.trim_end_matches('.').to_string();
                if self.finish_owes(&row, &what) {
                    eprintln!("workroom: what follows the finish of task {task_id}: {what}");
                }
                Landed::Owed(what)
            }
        }
    }

    /// All that follows the finish is done. `unseen`: it went in unread.
    fn finish_over(&self, row: &Value, unseen: bool) {
        let task_id = int(row, "task_id");
        if unseen {
            self.finish_forget(task_id);
        } else {
            self.finish_is_in(task_id, "going");
        }
        if !text(row, "still").is_empty() {
            self.read_settled_notices(task_id);
        }
    }

    /// Keep what of the finish is still to be done, and why it could not be. Whether that is news.
    fn finish_owes(&self, row: &Value, what: &str) -> bool {
        let task_id = int(row, "task_id");
        if text(row, "still") == what {
            return false;
        }
        self.save_may_lose(
            &format!("what finish step of task {task_id} still waits"),
            |c| {
                db::exec(
                    c,
                    "UPDATE finish_line SET still = ?1 WHERE task_id = ?2 AND state = 'going'",
                    params![what, task_id],
                )
                .map(|_| ())
            },
        );
        self.line_changed();
        true
    }

    /// Only the person can put that right, so they are told, in the task too.
    fn finish_owes_said(&self, row: &Value, project: &Value, what: &str, command: &str) {
        let task_id = self.told_in(int(row, "task_id"));
        let words = format!(
            "Its work is in {}, but {what}. The project's {command} waits until it can be, and starts by itself",
            into_words(project)
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("{words}."), "warn": true}),
        );
        self.notice(notices::Notice {
            key: format!("finish-owed-{task_id}-{}", int(row, "since")),
            kind: "failed",
            task_id,
            room_id: 0,
            title: "Finished work waits for its project's folder".into(),
            body: words,
        });
    }

    /// Look again at any row waiting to learn whether its work is in the project, before anything that stops the line
    /// (a pause, a command it waits for, another task ahead). Returns false when the walk must stop here.
    fn finish_look_unread(&self, project_id: i64) -> bool {
        let Ok(project) = self.row("projects", project_id) else {
            return true;
        };
        for row in self.finish_rows(project_id) {
            if text(&row, "state") != "waits" || int(&row, "unread") == 0 {
                continue;
            }
            if finish_commits(&row, &project).is_err() {
                self.finish_stands_still(&row, &not_known(&project));
                continue;
            }
            if !self.finish_move(int(&row, "task_id"), "waits", "going")
                || !pressed_by(&row, || self.finish_recover(&row))
            {
                return false;
            }
        }
        true
    }

    /// Why a row at `waits` with `unread != 0` cannot be let go yet, as `(line_why, refusal_why)`.
    /// Checks `folder_away` before `finish_commits` (and again if `finish_commits` fails), so a folder that returns
    /// or vanishes between the two is never mistaken for a missing `tip`. A project row that cannot be read refuses too.
    fn finish_unread_hold(&self, row: &Value) -> Option<(String, String)> {
        if text(row, "state") != "waits" || int(row, "unread") == 0 {
            return None;
        }
        let Ok(project) = self.row("projects", int(row, "project_id")) else {
            return Some((
                format!("The line stands still: {UNREAD_PROJECT_WHY}"),
                UNREAD_PROJECT_WHY.into(),
            ));
        };
        let away = |what: &str| {
            (
                format!(
                    "The line stands still: {}",
                    not_known_for(&project, Some(what))
                ),
                unread_away_why(&project, what),
            )
        };
        if let Some(what) = folder_away(&project) {
            return Some(away(&what));
        }
        if finish_commits(row, &project).is_ok() {
            return Some((UNREAD_LOOKING_STILL.into(), UNREAD_LOOKING_WHY.into()));
        }
        folder_away(&project).map(|what| away(&what))
    }

    /// Why a task cannot be let go of just now because its commit has not been read yet.
    fn finish_unread_refusal(&self, task_id: i64) -> Option<String> {
        let row = self.finish_row(task_id)?;
        let (_, refusal) = self.finish_unread_hold(&row)?;
        if refusal == UNREAD_LOOKING_WHY {
            self.finish_soon();
        }
        Some(refusal)
    }

    /// Whether the line stands still on `row` for something only the person can put right. While it is not known whether
    /// its work is in, `still` is of the last look: a folder that is away now is theirs to bring back (or the project to
    /// archive), and where Workroom can look again it does so by itself.
    pub(super) fn finish_stands_on(&self, row: &Value) -> bool {
        match self.finish_unread_hold(row) {
            Some((_, why)) if why == UNREAD_LOOKING_WHY => false,
            Some((_, why)) if why != UNREAD_PROJECT_WHY => true,
            _ => text(row, "state") == "waits" && !text(row, "still").is_empty(),
        }
    }

    /// If `row` waits to learn whether its work is in the project, why the line stands still for it.
    fn finish_away_why(&self, row: &Value) -> Option<String> {
        self.finish_unread_hold(row).map(|(still, _)| still)
    }

    /// A task whose work is in the project with something of its finish still to be done, or whose work may be in a
    /// project whose folder cannot be read now (or has not been looked at yet), is no task to write to, close, discard
    /// or run after Finish on.
    pub(super) fn finish_not_owed(&self, task_id: i64) -> R<()> {
        let Some(r) = self.finish_row(task_id) else {
            return Ok(());
        };
        if text(&r, "state") == "going" && !text(&r, "still").is_empty() {
            return Err(conflict(format!(
                "this task's work is in the project already, and Workroom is still bringing its finish to an end: {}",
                text(&r, "still")
            )));
        }
        if let Some((_, refusal)) = self.finish_unread_hold(&r) {
            if refusal == UNREAD_LOOKING_WHY {
                self.finish_soon();
            }
            return Err(conflict(refusal));
        }
        Ok(())
    }

    /// One that was going in waits at its place again.
    fn finish_waits_again(&self, task_id: i64, unread: bool) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'waits', still = '', unread = ?1 WHERE task_id = ?2 AND state = 'going'",
                params![i64::from(unread), task_id],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// A row that was going in with nobody at it any more: its work is in the project, or it is not. Whether that is
    /// settled, so that the line may go on.
    fn finish_recover(&self, row: &Value) -> bool {
        let task_id = int(row, "task_id");
        match self.finish_landed(task_id) {
            Landed::In(_) => return true,
            Landed::Owed(_) | Landed::Unread => return false,
            Landed::No => {}
        }
        // Work in another project waits for no turn there: its task does, in its own project's line.
        let part = self.is_part(task_id);
        if text(row, "tip").is_empty() {
            if part {
                self.finish_part_out(task_id);
                return true;
            }
            return self.finish_waits_again(task_id, false);
        }
        let Ok(project) = self.row("projects", int(row, "project_id")) else {
            return false;
        };
        // What it left staged is the project's from now on: kept before the task has its place back.
        let kept = self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO finish_half (project_id, task_id, seen, was, tip) \
                 SELECT f.project_id, f.task_id, f.seen, t.base_sha, f.tip FROM finish_line f \
                 JOIN tasks t ON t.id = f.task_id WHERE f.task_id = ?1",
                params![task_id],
            )
        });
        if kept.is_err() {
            return false;
        }
        if part {
            self.finish_part_out(task_id);
            return true;
        }
        if !self.finish_waits_again(task_id, false) {
            return false;
        }
        match self.finish_half_left(&project) {
            Some(half) => {
                self.finish_stands_still(row, &self.finish_half_words(&half, row, &project))
            }
            None => self.tell(
                task_id,
                0,
                "Workroom was restarted while this task's work went in. Nothing of it is in yet: it starts again by itself.",
            ),
        }
        true
    }

    // ------------------------------------------------------------------ what a cut finish left

    /// What a cut finish left in the project, as it is known.
    fn finish_half(&self, project_id: i64) -> Option<Value> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM finish_half WHERE project_id = ?1",
                params![project_id],
            )
        })
        .ok()
        .flatten()
    }

    /// Nothing of it is there any more.
    fn finish_half_gone(&self, project_id: i64) -> R<()> {
        lock(&self.finish_line.compared).remove(&project_id);
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM finish_half WHERE project_id = ?1",
                params![project_id],
            )
        })?;
        Ok(())
    }

    /// The half-done change that stands in the project and cannot be told from an edit of the person's, with its
    /// `files`. None: there was none, or it was exactly the finish's own and is taken back. It is compared, which
    /// writes the whole project out once more, only when the folder does not look as it did the last time.
    pub(super) fn finish_half_left(&self, project: &Value) -> Option<Value> {
        let project_id = int(project, "id");
        let known = self.finish_half(project_id);
        let mut half = known.or_else(|| self.finish_half_found(project))?;
        let repo = Path::new(project.folder());
        let look = worktree::look_of(repo).ok();
        let known = lock(&self.finish_line.compared)
            .get(&project_id)
            .filter(|(at, _)| Some(at) == look.as_ref())
            .map(|(_, files)| files.clone());
        let whole = || vec!["the project folder".to_string()];
        // No file: it is the finish's own. Git may not be able to take it back at once, as while another git holds the
        // index, so that is tried again at each look.
        let files = known.or_else(|| match self.finish_compare(&half, project) {
            worktree::HalfDone::Nothing => None,
            worktree::HalfDone::Ours => Some(Vec::new()),
            worktree::HalfDone::Unsure(files) if files.is_empty() => Some(whole()),
            worktree::HalfDone::Unsure(files) => Some(files),
        });
        let files = files.filter(|f| !f.is_empty() || worktree::take_back(repo).is_err());
        let Some(files) = files else {
            let _ = self.finish_half_gone(project_id);
            return None;
        };
        let named = match files.is_empty() {
            true => json!(whole()),
            false => json!(files),
        };
        let named = named.to_string();
        if text(&half, "files") != named {
            self.save_may_lose(
                &format!("the files left half finished in project {project_id}"),
                |c| {
                    db::exec(
                        c,
                        "UPDATE finish_half SET files = ?1 WHERE project_id = ?2",
                        params![named, project_id],
                    )
                    .map(|_| ())
                },
            );
            half["files"] = json!(named);
        }
        if let Some(look) = look {
            lock(&self.finish_line.compared).insert(project_id, (look, files));
        }
        Some(half)
    }

    /// What stands half merged in a plain folder though no finish was cut: one met a clash and could not be taken back. The
    /// history is Workroom's own, so the merge is too. In a repository it may be one the person began, which nothing tells
    /// for sure from Workroom's: there only what was written down of a finish is ever taken back.
    fn finish_half_found(&self, project: &Value) -> Option<Value> {
        if !kept::is_kept(project) {
            return None;
        }
        let (repo, project_id) = (Path::new(project.folder()), int(project, "id"));
        let seen = worktree::merge_head(repo)?;
        let tip = worktree::head(repo).ok()?;
        // Of a part of another project's task too.
        let sql = "SELECT * FROM tasks WHERE project_id = ?1 AND branch != '' ORDER BY id DESC";
        let tasks = self.db(|c| db::rows(c, sql, params![project_id])).ok()?;
        let task = tasks.into_iter().find(|t| {
            let branch = format!("refs/heads/{}", text(t, "branch"));
            worktree::is_ancestor(repo, &seen, &branch).unwrap_or(false)
        })?;
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO finish_half (project_id, task_id, seen, was, tip) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![project_id, int(&task, "id"), seen, text(&task, "base_sha"), tip],
            )
        })
        .ok()?;
        self.finish_half(project_id)
    }

    fn finish_compare(&self, half: &Value, project: &Value) -> worktree::HalfDone {
        let sides = worktree::Sides {
            repo: Path::new(project.folder()),
            was: text(half, "was"),
            base: project.base_branch(),
            tip: text(half, "tip"),
            work: text(half, "seen"),
            made: &[],
        };
        let how = if kept::is_kept(project) {
            worktree::Join::Keep
        } else {
            worktree::Join::Finish
        };
        let beside = format!("cut-t{}", int(half, "task_id"));
        worktree::half_done(&sides, how, &self.home.join("made").join(beside))
            .unwrap_or_else(|_| worktree::HalfDone::Unsure(Vec::new()))
    }

    /// Why the line stands still over it, as the task of `row` says it: the change may be another task's.
    pub(super) fn finish_half_words(&self, half: &Value, row: &Value, project: &Value) -> String {
        if let (true, Err(away)) = (
            kept::is_kept(project),
            worktree::is_in_place(Path::new(project.folder())),
        ) {
            return away;
        }
        let whose = if half["task_id"] == row["task_id"] {
            "this task's work".to_string()
        } else {
            let of = self
                .row("tasks", int(half, "task_id"))
                .unwrap_or(Value::Null);
            format!("the work of \"{}\"", text(&of, "title"))
        };
        let files: Vec<String> = serde_json::from_str(text(half, "files")).unwrap_or_default();
        let to_do = if kept::is_kept(project) {
            ""
        } else {
            ". Commit it or put it back there, and the line goes on by itself"
        };
        format!(
            "Workroom did not get to the end while it put {whose} in, and cannot tell its own half-done change from an edit of \
             yours in {}. Nothing was taken back{to_do}",
            some_files(&files)
        )
    }

    /// In a test, the finish ends here as if Workroom had been stopped. A debug build does so too for the flow check,
    /// once, where the file named by `WORKROOM_TEST_FINISH_CUT_FILE` holds this place's name; a release build is
    /// compiled without it, as the other test hooks are (`test_hooks.rs`).
    pub(super) fn finish_cut_here(&self, at: &str) {
        #[cfg(test)]
        if *lock(&self.finish_line.cut) == at {
            *lock(&self.finish_line.cut) = "";
            // While the line is still held: afterwards who watches a command after Finish could take it at once, and go
            // on beside the Workroom that the test starts next.
            *lock(&self.finish_line.ended) = true;
            panic!("the finish is cut at {at}, on purpose");
        }
        if let Some(file) = test_hook!("WORKROOM_TEST_FINISH_CUT_FILE") {
            if std::fs::read_to_string(&file).is_ok_and(|t| t.trim() == at) {
                let _ = std::fs::remove_file(&file);
                std::process::abort();
            }
        }
    }

    // ------------------------------------------------------------------ how it reads

    /// A task's place as its status has it, for whoever asks for that one task: of a refused push, with what that
    /// `printed`. The view of all tasks leaves it out, as the page has it in the conversation.
    pub(super) fn finish_place(&self, task_id: i64) -> Value {
        let mut place = self.finish_view().remove(&task_id).unwrap_or_default();
        if place["state"] == "left" && place["kind"] == REFUSED {
            place["printed"] = self.finish_row(task_id).unwrap_or_default()["printed"].take();
        }
        place
    }

    /// Every task of the line with what is shown of it: its place (`state`: `waits`, `going` or `left`), how many are
    /// `ahead` of it, both in words, its number in the `order` they go in, whether the line stands `still` on it for
    /// something of the person's, and whether that is a half-done change they can have taken back (`cut`).
    pub(super) fn finish_view(&self) -> HashMap<i64, Value> {
        let mut view = HashMap::new();
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM finish_line WHERE state != 'in' ORDER BY project_id, pos, task_id",
                    [],
                )
            })
            .unwrap_or_default();
        for lines in rows.chunk_by(|a, b| a["project_id"] == b["project_id"]) {
            let project_id = int(&lines[0], "project_id");
            let project = self.row("projects", project_id).unwrap_or(Value::Null);
            let still = lines
                .iter()
                .any(|r| text(r, "state") == "waits" && !text(r, "still").is_empty());
            let stands = self.finish_line_stands(&project);
            let all_online = finish_pull::goes_online(&project);
            let again = self.finish_comes_again(project_id).is_some();
            let out = self.finish_command(project_id).ok().flatten();
            let out = out.filter(|_| !again && !all_online);
            let half = self
                .finish_half(project_id)
                .filter(|h| !all_online && !text(h, "files").is_empty());
            let mut ahead = 0;
            for (n, r) in lines.iter().enumerate() {
                let own = text(r, "still");
                let waits = text(r, "state") == "waits";
                let away = waits.then(|| self.finish_away_why(r)).flatten();
                // The one that goes in is the first, also where it passed one that waits for its check.
                let order = if text(r, "state") == "going" {
                    0
                } else {
                    n + 1
                };
                let (words, why, its) = match text(r, "state") {
                    "going" if online(r) && own.is_empty() => {
                        ahead += 1;
                        ("Being sent online now".into(), online_why(r), 0)
                    }
                    "going" => {
                        ahead += 1;
                        let into = into_words(&project);
                        if own.is_empty() {
                            (format!("Going into {into} now"), String::new(), 0)
                        } else {
                            let why = format!(
                                "What follows could not be done yet: {own}. Workroom tries it again by itself"
                            );
                            (format!("Its work is in {into}"), why, 0)
                        }
                    }
                    "combines" => {
                        let (words, why) = self.finish_combine_place(r, &project);
                        (words, why, 0)
                    }
                    "left" if text(r, "kind") == finish_combine::COMBINED => {
                        let (words, why) = self.finish_combine_place(r, &project);
                        (words, why, 0)
                    }
                    "left" => (
                        format!("Left the line: {}", text(r, "why")),
                        String::new(),
                        0,
                    ),
                    _ => {
                        let held = self.finish_held(r);
                        let words = match (held.clone(), &out) {
                            (Some(for_it), _) => for_it,
                            (None, Some(out)) if ahead == 0 => self.finish_command_place(out),
                            (None, _) => task_facts::place_words(ahead),
                        };
                        let its = ahead;
                        ahead += usize::from(held.is_none());
                        let why = match (&away, &stands, &half) {
                            (Some(why), _, _) => why.clone(),
                            _ if !own.is_empty() => own.to_string(),
                            (_, Some(why), _) => why.clone(),
                            (_, None, Some(half)) => {
                                let why = self.finish_half_words(half, r, &project);
                                format!("The line stands still: {why}")
                            }
                            (_, None, None) if still => "The line stands still".into(),
                            (_, None, None) if online(r) => online_why(r),
                            (_, None, None) => "It goes in by itself".into(),
                        };
                        let words = if online(r) && held.is_none() && ahead == 1 {
                            "Being sent online".to_string()
                        } else {
                            format!("In line to finish: {words}")
                        };
                        (words, why, its)
                    }
                };
                view.insert(
                    int(r, "task_id"),
                    json!({"state": r["state"], "ahead": its, "words": words, "why": why, "since": r["since"],
                        "order": order, "online": online(r), "still": waits && (!own.is_empty() || away.is_some()), "cut": waits && half.is_some(), "stays": away.is_some(), "kind": r["kind"],
                        // What the person may do about the command the line waits for: go on without it, and run one
                        // that did not end well again.
                        "waits_for": out.as_ref().filter(|_| waits).map(|o| if o.ended.is_some() { "ended" } else { "runs" }),
                        "waits_run": out.as_ref().filter(|_| waits).map(|o| o.name())}),
                );
            }
        }
        self.pull_view(&mut view);
        view
    }
}

#[cfg(test)]
#[path = "finish_line_tests.rs"]
pub(super) mod tests;
