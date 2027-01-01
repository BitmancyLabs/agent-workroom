//! What happens at a start after the last one ended while agents were working.
//!
//! A restart (an update, a crash, a restart from the page) ends the agents' programs: their input and output were
//! this process's. What each had written is brought back and committed, and the cut turn starts again by itself as
//! soon as Workroom is up, in the same conversation, with the request as it first was (`resume_after_limit` with
//! `why = 'restart'`, started by `resume_tick`). So nobody has to notice and send a follow-up. A turn that ends nobody
//! asked for cut [`cuts::MOST_CUTS_IN_A_ROW`] times in a row is not started again by itself (something about it may be
//! what stops Workroom): the person is told that it needs them. One cut on purpose always goes on (`cuts.rs`).
//!
//! The page does not wait for any of it. Bringing work back copies files, as many as the agent wrote: with a build
//! folder of gigabytes in one task, a start that did it first gave no answer for over a minute, and the update that
//! had caused it was taken for broken. So a start only reads which turns were cut ([`Engine::cut_turns`]) and opens;
//! each task's work comes back beside that ([`Engine::bring_back`]), some tasks at once, so a large one does not hold
//! up the others. Until its work is back a task counts as one whose turn still runs: a message to it waits in line,
//! and nothing merges, discards or starts on a half-copied folder. `GET /api/health` says how many are left.

use super::cuts::{times, MOST_CUTS_IN_A_ROW};
use super::turn::holds_work;
use super::*;

/// What the agent is told when the turn a restart of Workroom cut starts again.
#[cfg(test)]
pub(super) fn restart_prompt(request: &str, access: Access, committed: bool) -> String {
    let written = not_kept::written_so_far(false, committed);
    prompt_again(request, access, written, &[], &[])
}

/// What the agent is told when the turn a restart of Workroom cut starts again. `written`: what became of what it had
/// written (`written_so_far`). `asked`: the questions it had asked the person that nobody had answered. `runs`: the
/// checks it had asked for that ended with the restart.
fn prompt_again(
    request: &str,
    access: Access,
    written: &str,
    asked: &[String],
    runs: &[cut_runs::CutRun],
) -> String {
    if super::rest::is_agent_command(request) {
        return request.trim().to_string();
    }
    let kept = match access {
        Access::Reads => "",
        Access::Tries => {
            " What you had tried in your working folder is gone with that copy: the folder is made anew from the item's work."
        }
        Access::Writes => written,
    };
    let go_on = if access.tries() {
        "Go on from what you had found, and try again only what you still need."
    } else {
        "Go on from where you were: look at what is already done before you do a step again."
    };
    let asked = if asked.is_empty() {
        String::new()
    } else {
        format!(
            " You had asked the person this, and the question went with the restart before they answered, so ask it again if you still need the answer: \"{}\".",
            asked.join("\" and \"")
        )
    };
    let runs = cut_runs::told(runs);
    format!("Workroom was restarted while you worked on your last turn, so that turn was cut off.{kept}{asked}{runs} {go_on} The request was:\n\n{request}")
}

/// What the person is told of a cut turn that tried things in a copy: each says that what it tried is gone.
fn said_of_tried(again: bool, asked: bool, stopped: bool, given_up: bool) -> &'static str {
    if again && asked {
        "Workroom was restarted while this turn waited for your answer, and the question went with it. What the agent had tried in its copy is gone, as at any end of such a turn. The agent goes on with the turn by itself, and asks again if it still needs the answer."
    } else if again {
        "Workroom was restarted while this turn ran. What the agent had tried in its copy is gone, as at any end of such a turn; it goes on with the turn by itself, in a new copy."
    } else if stopped {
        "Workroom was restarted while this turn ran, and a person stopped it before the agent went on. What the agent had tried in its copy is gone; the item's work is as it was. Send a follow-up to go on."
    } else if given_up {
        "This needs you: Workroom stopped at least three times while this work ran, and nobody had asked it to. The work may be the cause, so Workroom does not start it again by itself. The turn tried things in a copy, and nothing of that is kept. Send a follow-up to go on."
    } else {
        "Workroom was stopped while this turn ran. The agent's processes are gone, and so is what it had tried in its copy. Send a follow-up to resume the conversation."
    }
}

/// What the person is told of a cut turn that wrote. `outside`: that not all of it was brought back, and where it is
/// (`Engine::and_not_brought_back`); empty where it was.
fn said_of_written(again: bool, asked: bool, given_up: bool, outside: &str) -> String {
    let back = match outside {
        "" => " What the agent had written was brought back.",
        outside => outside,
    };
    if again && asked {
        let kept = match outside {
            "" => " What the agent had written was kept.",
            outside => outside,
        };
        format!("Workroom was restarted while this turn waited for your answer, and the question went with it.{kept} The agent goes on with the turn by itself, and asks again if it still needs the answer.")
    } else if again && outside.is_empty() {
        "Workroom was restarted while this turn ran. What the agent had written was brought back, and the agent goes on with the turn by itself.".into()
    } else if again {
        format!("Workroom was restarted while this turn ran.{outside} The agent goes on with the turn by itself.")
    } else if given_up {
        format!("This needs you: Workroom stopped at least three times while this work ran, and nobody had asked it to. The work may be the cause, so Workroom does not start it again by itself.{back} Send a follow-up to go on.")
    } else if outside.is_empty() {
        "Workroom was stopped while this turn ran. The agent's processes are gone; what it had written was brought back. Send a follow-up to resume the conversation.".into()
    } else {
        format!("Workroom was stopped while this turn ran. The agent's processes are gone.{outside} Send a follow-up to resume the conversation.")
    }
}

/// The questions of a request to the person, from its row.
pub(super) fn questions_in(row: &Value) -> Vec<String> {
    let input: Value = row["input"]
        .as_str()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| q["question"].as_str())
        .map(|q| clip(q, 1000))
        .collect()
}

/// How many tasks' work is brought back at once, and how many turns Workroom starts at once by itself
/// (`starting::side_by_side`): a copy keeps the disk busy, and more side by side end no sooner.
pub(super) const AT_ONCE: usize = 4;

/// How long a start goes on trying to read what the last stop left.
const READ_FOR: Duration = Duration::from_secs(3);

/// `read`, again and again until it succeeds, or has failed for `limit`.
fn tried_for<T>(limit: Duration, mut read: impl FnMut() -> R<T>) -> R<T> {
    let began = std::time::Instant::now();
    loop {
        match read() {
            Err(_) if began.elapsed() < limit => std::thread::sleep(Duration::from_millis(200)),
            done => return done,
        }
    }
}

/// What the last stop left, in rows, as the start found it ([`Engine::left_by_stop`]).
pub(super) struct LeftByStop {
    /// Whose checks ran, and who had asked for each.
    pub(super) checks: Vec<Value>,
    turns: Vec<Value>,
    /// What the turns had asked the person, with no answer yet.
    questions: Vec<Value>,
    /// The tasks that say their agent works, and have no turn that runs.
    resting: Vec<Value>,
    /// The work that was going into its project.
    pub(super) finishes: Vec<Value>,
    /// The items whose workflow was doing something, or stood between two things.
    pub(super) flows: Vec<Value>,
    /// The team chats that waited for an answer.
    pub(super) rooms: Vec<Value>,
    /// The newest check there was (0: none).
    pub(super) last_check: i64,
}

/// A turn the end of the last Workroom cut.
pub(super) struct CutTurn {
    turn: i64,
    sid: i64,
    unit: String,
    access: Access,
    /// Not one of a review that an earlier version ran in a sandbox of its own: that wrote nothing to bring back,
    /// and its session is closed.
    author: bool,
    /// The questions it had asked the person, which wait for an answer no more.
    asked: Vec<String>,
    /// Workroom was ending the turn itself, for this reason, or the person was stopping it then (`end_by_workroom`):
    /// it was over but for its end being saved. Empty for any other.
    ended_why: String,
    /// It was ending it as its agent was paused (`agent_stop.rs`): the turn is kept.
    paused: bool,
}

impl CutTurn {
    /// The person had stopped it.
    fn was_stopped(&self) -> bool {
        self.ended_why == turn::STOPPED_BY_PERSON
    }
}

/// A task whose cut turns are being brought back.
#[derive(Default)]
pub(super) struct Bringing {
    /// The person stopped it meanwhile: its turn does not start again by itself.
    stopped: bool,
    /// Whether it starts again is decided: a stop from here on is one of the turn that goes on.
    settled: bool,
}

/// What is left to do for one task: its cut turns, oldest first, and who asked for the check that was cut with them.
struct Job {
    task_id: i64,
    turns: Vec<CutTurn>,
    check_by: Option<check::AskedBy>,
}

/// `WORKROOM_TEST_SLOW_BRING_BACK` (`TASK:MILLISECONDS`, more of them with commas; `test_hooks.rs`) makes a task's work
/// take that long to bring back, so the flow check sees what happens meanwhile.
fn test_slow(task_id: i64) {
    let of_this = |said: String| {
        let mut each = said.split(',').filter_map(|one| one.split_once(':'));
        let (_, ms) = each.find(|(task, _)| task.parse() == Ok(task_id))?;
        Some(ms.to_string())
    };
    crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_BRING_BACK").and_then(of_this));
}

impl Engine {
    /// At a start, before the page opens: which turns were running when the last Workroom ended, by task. Quick: it
    /// only reads and marks rows. Each task named here counts as working until [`Self::bring_back`] is done with it.
    pub(super) fn cut_turns(&self, left: &LeftByStop) -> Vec<(i64, Vec<CutTurn>)> {
        let mut cut: Vec<(i64, Vec<CutTurn>)> = Vec::new();
        for r in &left.turns {
            let task_id = r["task_id"].as_i64().unwrap_or(0);
            let one = CutTurn {
                asked: left
                    .questions
                    .iter()
                    .filter(|q| q["turn_id"] == r["turn"])
                    .flat_map(questions_in)
                    .collect(),
                turn: r["turn"].as_i64().unwrap_or(0),
                sid: r["session_id"].as_i64().unwrap_or(0),
                unit: r["unit"].as_str().unwrap_or("").to_string(),
                access: Access::of_row(r),
                author: r["role"] == "author",
                ended_why: r["ended_why"].as_str().unwrap_or("").to_string(),
                paused: r["ended_kind"] == agent_pause::PAUSE
                    && r["ended_why"] != turn::STOPPED_BY_PERSON,
            };
            match cut.iter_mut().find(|(t, _)| *t == task_id) {
                Some((_, turns)) => turns.push(one),
                None => cut.push((task_id, vec![one])),
            }
        }
        lock(&self.bringing).extend(cut.iter().map(|(t, _)| (*t, Bringing::default())));
        // What a cut turn asked has nobody left to hear the answer.
        self.save_once("permissions cancelled by a stop", |c| {
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE state = 'pending' \
                 AND turn_id IN (SELECT id FROM turns WHERE state = 'running')",
                params![now()],
            )
            .map(|_| ())
        });
        // Their rows of the meter keep what was counted as they ran, and say of the rest that it is not known.
        // `meter_recover` starts its own transaction per row, so it cannot run inside `save_once`'s `write_tx`.
        if let Err(why) = self.db(|c| crate::budgets::meter_recover(c, now())) {
            self.unsaved.lost("meter entries cut by a stop", &why.text);
        }
        // A session that says it runs with no turn that does.
        self.save_once("sessions left running by a stop", |c| {
            db::exec(
                c,
                "UPDATE sessions SET state = CASE role WHEN 'author' THEN 'idle' ELSE 'ended' END \
                 WHERE state = 'running' AND id NOT IN (SELECT session_id FROM turns WHERE state = 'running')",
                [],
            )
            .map(|_| ())
        });
        self.tasks_at_rest(&left.resting);
        cut
    }

    /// What the last stop left. Read whole by the start before it changes any of it, because what takes one part up
    /// writes to the rows that tell of it: `forget_running_checks` marks the checks, `cut_turns` cancels the questions
    /// and sets the tasks at rest, `finish_after_restart` moves the finishes on. Nothing between the read and its use
    /// changes the turns, checks and finishes read: nothing else runs yet, and none of these writes a turn's state. An
    /// item's `flows` or a room may be changed by then (by a finish that went on, say): `flow_recover` and
    /// `rooms_after_restart` look again at each. What can't be read is
    /// tried again for a few seconds; then the start ends, and the next one finds all of it as it was.
    pub(super) fn left_by_stop(&self) -> Result<LeftByStop, String> {
        tried_for(READ_FOR, || self.read_left()).map_err(|e| {
            format!("Workroom does not start, as it could not read what its last stop left: {}. Nothing of that was changed: the next start finds it as it was.", e.text)
        })
    }

    fn read_left(&self) -> R<LeftByStop> {
        self.db(|c| {
            let read = |what: &str, sql: &str| {
                db::rows(c, sql, []).map_err(|e| format!("{what} ({e})"))
            };
            let asked = format!(
                "SELECT turn_id, input FROM permissions WHERE state = 'pending' AND tool = '{}' ORDER BY id",
                rules::QUESTION_TOOL
            );
            Ok(LeftByStop {
                checks: read("the checks that ran", "SELECT DISTINCT task_id, by, person_id FROM checks WHERE state = 'running' ORDER BY task_id")?,
                turns: read("the turns that ran", "SELECT t.id AS turn, t.unit, t.session_id, t.read_only, t.tries, t.ended_why, t.ended_kind, s.task_id, s.role FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running' ORDER BY t.id")?,
                questions: read("what the turns had asked", &asked)?,
                resting: read(
                    "the tasks whose turn was over",
                    "SELECT id, COALESCE((SELECT t.outcome FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = tasks.id AND s.role = 'author' ORDER BY t.id DESC LIMIT 1), '') AS outcome \
                     FROM tasks WHERE state = 'working' AND id NOT IN (SELECT s.task_id FROM turns t \
                     JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running')",
                )?,
                finishes: read("the finishes under way", "SELECT * FROM finish_line WHERE state = 'going'")?,
                flows: read("what the workflows were doing", actions::status::AT_WORK)?,
                rooms: read("the team chats that waited for an answer", rooms::ANSWERING)?,
                last_check: read("the newest check", "SELECT MAX(id) AS id FROM checks")?[0]["id"].as_i64().unwrap_or(0),
            })
        })
    }

    /// A task that says its agent works, and has no turn that runs: Workroom ended right after the turn did, before the
    /// task was told. It rests, with what the turn came to, as it would have a moment later.
    fn tasks_at_rest(&self, ended: &[Value]) {
        for task in ended {
            let outcome = task["outcome"].as_str().unwrap_or("");
            self.set_task(
                task["id"].as_i64().unwrap_or(0),
                TaskState::Idle,
                &clip_ends(outcome, 300),
            );
        }
    }

    /// At a start, before any copy runs: what copies that the last stop cut had staged beside the worktrees
    /// (`fence::copy`, "a copy that is killed cannot remove it"). It is in nobody's way and nothing reads it, but it
    /// can be as large as the work itself. It is looked for now and removed beside the open page. So is what cut-off
    /// runs of tests and commands left.
    pub(super) fn drop_cut_copies(self: &Arc<Self>) {
        self.clear_cut_runs();
        let Ok(entries) = std::fs::read_dir(self.home.join("worktrees")) else {
            return;
        };
        let left: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".workroom-incoming-")
            })
            .map(|e| e.path())
            .collect();
        if left.is_empty() {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("cut-copies".into())
            .spawn(move || {
                for dir in left {
                    if let Err(e) = std::fs::remove_dir_all(&dir) {
                        eprintln!("workroom: {} could not be removed: {e}", dir.display());
                    }
                }
            });
    }

    /// Is this task's cut work still being brought back?
    pub(super) fn bringing_back(&self, task_id: i64) -> bool {
        lock(&self.bringing).contains_key(&task_id)
    }

    /// How many tasks' cut work is still being brought back.
    pub(super) fn bringing_back_count(&self) -> usize {
        lock(&self.bringing).len()
    }

    /// The person stops a task whose cut work is still being brought back: the work still comes back, and the turn
    /// does not start again by itself. False when there is no such task.
    pub(super) fn stop_bringing_back(&self, task_id: i64) -> R<bool> {
        {
            let mut bringing = lock(&self.bringing);
            let Some(b) = bringing.get_mut(&task_id) else {
                return Ok(false);
            };
            if b.settled {
                return Err(no(
                    409,
                    "the agent is about to go on after a restart of Workroom: stop it in a moment",
                ));
            }
            if std::mem::replace(&mut b.stopped, true) {
                return Ok(true);
            }
        }
        self.note(
            task_id,
            "person",
            "session.stop",
            json!({"bringing_back": true}),
        );
        self.tell(
            task_id,
            0,
            "Stop asked by a person. Workroom is still bringing back what the agent had written before the restart; the agent does not go on after it.",
        );
        Ok(true)
    }

    /// Bring back the work of every cut turn, beside the open page: some tasks at once, each on its own. What follows
    /// a task's cut turn (its workflow, its team chat, its waiting messages, the check cut with it) follows as soon
    /// as its own work is back.
    pub(super) fn bring_back(
        self: &Arc<Self>,
        cut: Vec<(i64, Vec<CutTurn>)>,
        mut checks: Vec<(i64, check::AskedBy)>,
        last_check: i64,
    ) {
        self.own_words_after_restart(|task_id| self.bringing_back(task_id));
        let jobs: Vec<Job> = cut
            .into_iter()
            .map(|(task_id, turns)| {
                let check_by = checks
                    .iter()
                    .position(|(t, _)| *t == task_id)
                    .map(|at| checks.swap_remove(at).1);
                Job {
                    task_id,
                    turns,
                    check_by,
                }
            })
            .collect();
        let threads = jobs.len().min(AT_ONCE);
        let jobs = Arc::new(Mutex::new(jobs.into_iter()));
        for _ in 0..threads {
            let (me, line) = (self.clone(), jobs.clone());
            let work = move || loop {
                // Its own statement: the line is let go before the work, for the other threads.
                let next = lock(&line).next();
                let Some(job) = next else { return };
                me.bring_back_task(job, last_check);
            };
            let spawned = std::thread::Builder::new()
                .name("bring-back".into())
                .spawn(work.clone());
            // No thread to be had: here and now, as slow as it is, rather than never.
            if spawned.is_err() {
                work();
            }
        }
    }

    fn bring_back_task(self: &Arc<Self>, job: Job, last_check: i64) {
        let task_id = job.task_id;
        for t in &job.turns {
            self.bring_back_turn(task_id, t);
        }
        // What follows a turn that was over follows it now, as if its end had been saved in time.
        let side = self.is_side(task_id);
        let over = |t: &&CutTurn| t.author && !side && !t.ended_why.is_empty() && !t.paused;
        for t in job.turns.iter().filter(over) {
            self.flow_turn_end(task_id, t.turn, "", crate::workflows::Silence::default());
        }
        // Before the task is free: a workflow's own note of what it was doing is about the cut turn, not about one
        // that starts from here on.
        let what = "what the workflows were doing";
        let flows = self.waiting(true, what, actions::status::AT_WORK);
        self.flow_recover(&flows.unwrap_or_default(), Some(task_id));
        for t in &job.turns {
            self.save(
                &format!(
                    "that session {} of task {task_id} is done after a stop",
                    t.sid
                ),
                |c| {
                    cut_before::drop_in(c, task_id)?;
                    db::exec(
                        c,
                        "UPDATE sessions SET state = ?1 WHERE id = ?2",
                        params![if t.author { "idle" } else { "ended" }, t.sid],
                    )
                    .map(|_| ())
                },
            );
        }
        let stopped = lock(&self.bringing)
            .remove(&task_id)
            .is_some_and(|b| b.stopped);
        if !stopped {
            for t in &job.turns {
                if t.paused {
                    self.room_answer_paused(task_id, t.turn);
                } else if t.ended_why.is_empty() {
                    self.room_asks_again(t.turn);
                }
            }
        }
        // The pages read the task again now that it takes messages, a stop and a finish.
        self.emit(task_id, 0, "state", json!({"brought_back": true}));
        // The task takes turns again, so its room may have asked it anew by the time the rooms can be read.
        let newest = job.turns.iter().map(|t| t.turn).max();
        let what = "the team chats that wait for an answer";
        let rooms = self.waiting(true, what, rooms::ANSWERING);
        let mut rooms = rooms.unwrap_or_default();
        rooms.retain(|r| r["turn"].as_i64() <= newest);
        self.rooms_after_restart(&rooms, Some(task_id));
        self.flow_recover_waiting(Some(task_id));
        self.checks_after_restart(job.check_by.into_iter().map(|by| (task_id, by)).collect());
        self.quick_checks_after_restart(Some(task_id));
        self.finish_failures_again(Some(task_id), last_check);
        self.own_words_after_cut(task_id);
        for t in job.turns.iter().filter(over) {
            self.notice_after_turn(task_id, t.turn, "");
        }
    }

    /// One turn that was running when the last Workroom ended: end what is left of it, bring back what the agent had
    /// written (not for a turn that only read the work or tried things), and mark it. The session stays; the next prompt resumes the
    /// agent's conversation.
    fn bring_back_turn(&self, task_id: i64, cut: &CutTurn) {
        let CutTurn {
            turn,
            sid,
            ref unit,
            access,
            author,
            ref asked,
            ref ended_why,
            paused,
        } = *cut;
        let mut unit_stopped = false;
        if !unit.is_empty() {
            kill_unit(unit);
            unit_stopped = Command::new(fence::session::SYSTEMCTL)
                .args(["--user", "stop", unit])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            forget_unit(unit);
        }
        test_slow(task_id);
        // A turn that only read the work (`access: read`), or tried things in its copy (`access: try`), promised that
        // nothing of it reaches the worktree or the branch: its work copy is emptied, and nothing is copied out or
        // committed, as at its end.
        let mut commit = String::new();
        if author && access.keeps_nothing() {
            let dir = self.home.join("sessions").join(format!("s{sid}"));
            if let Ok(top) = fence::sys::open_dir_readable(&dir) {
                let _ = fence::remove::empty_dir(&top);
            }
            if access.tries() {
                self.keep_tried_in(task_id, sid);
            }
        } else if author {
            // Cut as it ended, after its files were taken back: what that left out is not copied now either.
            let mut outside = self.left_out_before(sid);
            commit = self
                .recover_work(sid, task_id, &mut outside)
                .unwrap_or_default();
            self.recover_parts(sid, task_id, &mut outside);
            // Before the turn counts as over, and so before anything makes a new sandbox in that folder: a stop until
            // then has all of this done again.
            self.work_is_outside(sid, &outside);
            if let Some(named) = self.name_recovered(task_id) {
                commit = named;
            }
        }
        let left = || {
            self.task(task_id)
                .is_ok_and(|t| !t.worktree.is_empty() && holds_work(Path::new(&t.worktree)))
        };
        let wrote = !commit.is_empty() || author && !access.keeps_nothing() && left();
        self.keep_who_wrote(task_id, turn, wrote);
        // One that is kept for after a pause says that it ended in the step that keeps it (`bring_back_paused`).
        if !paused {
            self.save_turn_interrupted(task_id, turn, &commit);
        }
        if author && !access.keeps_nothing() {
            self.keep_writer(task_id, turn, !commit.is_empty());
        }
        let stopped = {
            let mut bringing = lock(&self.bringing);
            let b = bringing.entry(task_id).or_default();
            b.settled = true;
            b.stopped
        };
        if paused {
            return self.bring_back_paused(task_id, cut, &commit, stopped);
        }
        if !ended_why.is_empty() {
            return self.bring_back_ended(task_id, cut, &commit);
        }
        // The cut turn starts again by itself, unless the person stopped it meanwhile, ends nobody asked for cut this
        // conversation too often in a row, or it is a team chat's (its room says what follows, `rooms.rs`).
        let on_purpose = !self.cut_why(turn).is_empty();
        let cuts = self.cuts_with(sid, turn);
        // A side question is never asked again by itself: the page says that it was cut, and offers it.
        let side = self.is_side(task_id);
        let given_up = !side && !on_purpose && cuts.unasked >= MOST_CUTS_IN_A_ROW;
        let whole = self.whole_of(task_id, turn);
        let again = author
            && !side
            && !stopped
            && !given_up
            && self.again_after_restart(cut, task_id, on_purpose, !commit.is_empty(), &whole);
        let asks_again = author && !stopped && !again && on_purpose && self.room_waits_for(turn);
        // How the turn ended, as the page and `workroom task show` say it: how often it was cut, and what follows.
        let outcome = if stopped {
            "Workroom was restarted while this turn ran, and you stopped it before it went on"
                .to_string()
        } else if again {
            format!(
                "A restart of Workroom cut this turn{}{}",
                if cuts.all > 1 {
                    format!(", {} in a row now", times(cuts.all))
                } else {
                    String::new()
                },
                rest::GOES_ON
            )
        } else if given_up {
            format!(
                "Workroom stopped {} while this work ran, and nobody had asked it to. The work may be the cause, so it does not go on by itself",
                times(cuts.unasked)
            )
        } else {
            "Workroom was stopped while this turn ran".to_string()
        };
        self.save_turn_outcome(task_id, turn, &outcome);
        let written;
        let text = if side {
            "Workroom was restarted before this was answered. Nothing goes on by itself: ask again if you still want to know."
        } else if asks_again {
            "Workroom was restarted while this turn ran. Its team chat asks the agent again by itself."
        } else if again && whole.is_some() {
            "Workroom was restarted as this turn started, and its agent had not begun. The turn starts again by itself, with everything it was asked."
        } else if author && access.tries() {
            said_of_tried(again, !asked.is_empty(), stopped, given_up)
        } else if author && again && asked.is_empty() && access.read_only() {
            "Workroom was restarted while this turn ran. The turn only read the work, so nothing of it was brought back; the agent goes on with it by itself."
        } else if author && stopped {
            "Workroom was restarted while this turn ran, and a person stopped it before the agent went on. Send a follow-up to go on."
        } else if author && given_up && access.read_only() {
            "This needs you: Workroom stopped at least three times while this work ran, and nobody had asked it to. The work may be the cause, so Workroom does not start it again by itself. The turn only read the work, so nothing of it was brought back. Send a follow-up to go on."
        } else if author && !again && !given_up && access.read_only() {
            "Workroom was stopped while this turn ran. The agent's processes are gone; the turn only read the work, so nothing of it was brought back or committed. Send a follow-up to resume the conversation."
        } else if author {
            let outside = self.and_not_brought_back(task_id);
            written = said_of_written(again, !asked.is_empty(), given_up, &outside);
            &written
        } else {
            "Workroom was stopped while a review of an earlier version ran. This version runs no review of its own: a second agent that reads a change is a step of a workflow you write."
        };
        let task = self.row("tasks", task_id).unwrap_or_default();
        let by = self.turn(turn).map(|t| t.by).unwrap_or_default();
        let unread = || self.unread_for_turn(&task, writer::Ask::Nothing, &by);
        if again && unread().is_some() {
            let later = " by itself once git can read the task's folder";
            self.tell(task_id, sid, &text.replace(" by itself", later));
        } else {
            self.tell(task_id, sid, text);
        }
        // What the cut turn used until then, as the meter keeps it.
        let usage = self
            .db(|c| crate::budgets::meter_of(c, turn))
            .unwrap_or_default();
        self.note(
            task_id,
            "workroom",
            "workroom.recover",
            json!({"session": sid, "turn": turn, "unit": unit, "unit_was_running": unit_stopped, "recovered_commit": commit,
                "read_only": access.read_only(), "tries": access.tries(), "starts_again": again, "on_purpose": on_purpose, "cuts": cuts.all,
                "cuts_unasked": cuts.unasked, "usage": usage.json()}),
        );
        self.set_task(task_id, TaskState::Idle, &outcome);
        // The bell tells of a turn that waits for a follow-up: nobody stopped it, and the item does not wait as
        // one whose turn ended. One that goes on by itself, or that the person stopped, needs nobody told. A team
        // chat's agent tells nothing of its own (its room does).
        if author && !again && !stopped && !side {
            self.notice_interrupted(task_id, turn, given_up, access);
        }
    }

    /// A cut turn that Workroom had ended itself, its work being back: it ends as it was about to, and nothing starts
    /// it again.
    fn bring_back_ended(&self, task_id: i64, cut: &CutTurn, commit: &str) {
        let (turn, sid, why) = (cut.turn, cut.sid, cut.ended_why.as_str());
        let state = if cut.was_stopped() {
            "stopped"
        } else {
            "failed"
        };
        self.save("the end of a turn that Workroom had ended", |c| {
            db::exec(
                c,
                "UPDATE turns SET state = ?1, outcome = ?2 WHERE id = ?3",
                params![state, why, turn],
            )
            .map(|_| ())
        });
        if cut.was_stopped() {
            self.tell(
                task_id,
                sid,
                "Workroom was restarted just after a person stopped this turn. Send a follow-up to go on.",
            );
        } else {
            self.tell_failed(task_id, sid, &format!("The turn failed: {why}"));
        }
        self.note(
            task_id,
            "workroom",
            "workroom.recover",
            json!({"session": sid, "turn": turn, "recovered_commit": commit, "read_only": cut.access.read_only(),
                "tries": cut.access.tries(), "starts_again": false, "ended_why": why}),
        );
        self.set_task(task_id, TaskState::Idle, &clip_ends_clean(why, 300));
    }

    /// A cut turn that Workroom was ending as its agent was paused, its work being back: it is kept to go on once that agent
    /// is started again, as it was about to be. Not where the person `stopped` it meanwhile.
    fn bring_back_paused(&self, task_id: i64, cut: &CutTurn, commit: &str, stopped: bool) {
        let (turn, sid) = (cut.turn, cut.sid);
        let by = self.turn(turn).map(|t| t.by).unwrap_or_default();
        let kept = if stopped || self.is_side(task_id) || self.answers_its_room(task_id, &by) {
            None
        } else {
            // With no conversation yet the agent was never given what the turn asked.
            let begun = self
                .row("sessions", sid)
                .is_ok_and(|s| !s["agent_session"].as_str().unwrap_or("").is_empty());
            let prompt = self.turn(turn).map(|t| t.prompt).unwrap_or_default();
            let bare = self.ask_and_heard(task_id, turn);
            self.kept_turn(task_id, turn, (!begun).then_some((prompt.as_str(), &bare)))
                .ok()
        };
        let outcome = if stopped {
            turn::STOPPED_BY_PERSON.to_string()
        } else if self.is_side(task_id) {
            agent_stop::side_words(&cut.ended_why)
        } else {
            agent_stop::stopped_words(&cut.ended_why)
        };
        self.save("the end of a turn whose agent was paused", |c| {
            db::exec(
                c,
                "UPDATE turns SET state = 'stopped', outcome = ?1, commit_sha = ?2, ended_ts = ?3 WHERE id = ?4",
                params![outcome, commit, now(), turn],
            )?;
            match &kept {
                Some(kept) => agent_stop::keep_in(c, kept),
                None => Ok(()),
            }
        });
        if stopped {
            self.tell(
                task_id,
                sid,
                "Workroom was restarted just after a person stopped this turn. Send a follow-up to go on.",
            );
        } else {
            self.tell(task_id, sid, &format!("{outcome}."));
        }
        self.note(
            task_id,
            "workroom",
            "workroom.recover",
            json!({"session": sid, "turn": turn, "recovered_commit": commit, "read_only": cut.access.read_only(),
                "tries": cut.access.tries(), "starts_again": false, "ended_why": cut.ended_why}),
        );
        self.set_task(task_id, TaskState::Idle, &clip_ends_clean(&outcome, 300));
    }

    /// Write the start again of a turn a restart cut, at once, with what it asked first, for whoever started it and
    /// along its chain of messages. Not for a team chat's agent (its room decides who speaks), unless it was cut on
    /// purpose in a turn of its own chat, which no room asks again. `whole`: it starts as it did, since its agent had not
    /// begun. Says whether it was written.
    fn again_after_restart(
        &self,
        cut: &CutTurn,
        task_id: i64,
        on_purpose: bool,
        committed: bool,
        whole: &Option<cut_before::Whole>,
    ) -> bool {
        let (turn_id, sid) = (cut.turn, cut.sid);
        let in_room = self.task(task_id).map_or(true, |t| !t.room.is_empty());
        if in_room && !(on_purpose && !self.room_waits_for(turn_id)) {
            return false;
        }
        let Ok(Some(t)) = self.db(|c| {
            db::one(
                c,
                "SELECT prompt, request, by, principal, person_id FROM turns WHERE id = ?1",
                params![turn_id],
            )
        }) else {
            return false;
        };
        let text = |k: &str| t[k].as_str().unwrap_or("").to_string();
        // A turn from before these were kept: its prompt is the request, and Workroom starts it again.
        let request = Some(text("request"))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| text("prompt"));
        let by = Some(text("by"))
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| "workroom".to_string());
        let (chain, hop) = self.chain_of(turn_id);
        let at = now();
        let (prompt, extra) = match whole {
            Some(whole) => (text("prompt"), whole.extra.to_string()),
            // Read before the database is taken for the row: the checks of the agent's that ended with the stop.
            None => (
                prompt_again(
                    &self.without_shown_change((task_id, sid), cut.access, &by, &request),
                    cut.access,
                    not_kept::written_so_far(self.not_brought_back(task_id).is_some(), committed),
                    &cut.asked,
                    &self.runs_cut(task_id),
                ),
                self.ask_and_heard(task_id, turn_id).stored_ask(),
            ),
        };
        let extra = self.with_the_steps_behind(task_id, extra);
        self.db(|c| {
            let tx = db::write_tx(c)?;
            if let Some(whole) = whole {
                whole.messages_wait_in(&tx)?;
            }
            db::exec(
                &tx,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, why, extra, person_id) \
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, 'restart', ?11, ?12)",
                params![sid, task_id, at, prompt, request, by, text("principal"),
                    chain, hop, turn_id, extra, people::of(&t)],
            )?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })
        .is_ok()
    }

    /// Copy what a session wrote in its work copy `work` to `worktree`, with the fence's own command, by the `list` written
    /// at hand-in.
    pub(super) fn copy_out(&self, work: &Path, list: &Path, worktree: &Path) -> Result<(), String> {
        let mut copy = Command::new(&self.cfg.fence_bin);
        copy.arg("copy-out")
            .arg("--from")
            .arg(work)
            .arg("--to")
            .arg(worktree)
            .arg("--list")
            .arg(list)
            .stdin(Stdio::null());
        // SAFETY: the closure runs in the child between fork and exec and makes one system call (prctl), which is
        // async-signal-safe; it touches no memory of the parent's. The copy ends when Workroom does, a restart from
        // the page included (it ends the thread that waits here): the next start copies again, into the same folder.
        #[allow(unsafe_code)]
        unsafe {
            copy.pre_exec(|| {
                rustix::process::set_parent_process_death_signal(Some(
                    rustix::process::Signal::KILL,
                ))?;
                Ok(())
            });
        }
        let done = copy.output().map_err(|e| e.to_string())?;
        if done.status.success() {
            return Ok(());
        }
        Err(clip(String::from_utf8_lossy(&done.stderr).trim(), 600))
    }

    /// What an interrupted author turn left in its work copy comes back through the fence's own copy-out command,
    /// by the list written at hand-in, and is committed. Returns the commit, if there was anything. Why it could not
    /// come back goes to `outside`.
    fn recover_work(&self, sid: i64, task_id: i64, outside: &mut Vec<String>) -> Option<String> {
        let task = self.task(task_id).ok()?;
        let worktree = PathBuf::from(Some(task.worktree).filter(|w| !w.is_empty())?);
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let (work, list) = (dir.join("work"), dir.join("hand-in.list"));
        if !work.is_dir() || !list.is_file() {
            return None;
        }
        let gone = wall::drop_placeholders(&work, &worktree);
        self.say_placeholders(task_id, sid, gone);
        if let Err(why) = self.copy_out(&work, &list, &worktree) {
            self.tell_failed(
                task_id,
                sid,
                &format!("What the interrupted turn wrote could not be brought back: {why}"),
            );
            outside.push(why);
            return None;
        }
        let merging = worktree::merge_head(&worktree);
        let commit = match self.commit_rest(
            task_id,
            sid,
            &worktree,
            "recovered after a stop mid-turn",
        ) {
            Ok(commit) => commit,
            Err(e) => {
                let (why, mut note) = self.not_saved_why(task_id, &e);
                note["text"] = json!(format!("What the interrupted turn wrote is in the worktree and was not committed: {why}"));
                self.emit(task_id, sid, "note", note);
                None
            }
        };
        if let (Some(base_tip), Some(_)) = (merging, &commit) {
            self.save(
                &format!("the base commit of task {task_id} after a stop"),
                |c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                        params![base_tip, task_id],
                    )
                    .map(|_| ())
                },
            );
        }
        if let Ok(head) = worktree::head(&worktree) {
            self.save(
                &format!("the newest commit of task {task_id} after a stop"),
                |c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                        params![head, task_id],
                    )
                    .map(|_| ())
                },
            );
        }
        commit
    }

    fn save_turn_interrupted(&self, task_id: i64, turn: i64, commit: &str) {
        let ended_ts = now();
        self.save(
            &format!("the end of interrupted turn {turn} of task {task_id}"),
            |c| {
                db::exec(
                    c,
                    "UPDATE turns SET state = 'interrupted', outcome = 'Workroom was stopped while this turn ran', commit_sha = ?1, ended_ts = ?2 WHERE id = ?3",
                    params![commit, ended_ts, turn],
                )
                .map(|_| ())
            },
        );
    }

    fn save_turn_outcome(&self, task_id: i64, turn: i64, outcome: &str) {
        self.save(
            &format!("the outcome of interrupted turn {turn} of task {task_id}"),
            |c| {
                db::exec(
                    c,
                    "UPDATE turns SET outcome = ?1 WHERE id = ?2",
                    params![outcome, turn],
                )
                .map(|_| ())
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{engine_in, hide_flows, sql, wait};

    /// What a stop leaves of a task whose turn had asked something, with a check beside it, of one that is told to
    /// work and has no turn, and of a finish under way.
    const LEFT: &str = "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES
           (7, 1, 't', 'p', 'working', 1), (8, 1, 'u', 'p', 'working', 1), (9, 1, 'v', 'p', 'idle', 1);
         INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, 7, 'author', 'claude', 'running', 1);
         INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (7, 7, 'p', 'running', 1);
         INSERT INTO permissions (id, session_id, task_id, turn_id, request_id, tool, input, state, asked_ts)
           VALUES (7, 7, 7, 7, 'r', 'AskUserQuestion', '{\"questions\":[{\"question\":\"Which?\"}]}', 'pending', 1);
         INSERT INTO checks (id, task_id, head, command, state, started_ts) VALUES (7, 7, 'abc', 'true', 'running', 1);
         INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES (9, 1, 1, 1, 1, 'going', '');";

    /// How each of that stands, `finishes` being the table that holds the finish.
    fn stands(c: &Connection, finishes: &str) -> Vec<String> {
        let sql = format!(
            "SELECT state AS s FROM checks UNION ALL SELECT state FROM permissions UNION ALL SELECT state FROM turns \
             UNION ALL SELECT state FROM sessions UNION ALL SELECT state FROM tasks UNION ALL SELECT state FROM {finishes}"
        );
        let rows = db::rows(c, &sql, []).unwrap();
        rows.iter()
            .map(|r| r["s"].as_str().unwrap().to_string())
            .collect()
    }

    /// The finishes can't be read: a start makes a table that is not there anew, so they are behind a view that fails.
    #[test]
    fn a_start_that_cannot_read_what_the_last_stop_left_changes_nothing_of_it() {
        let dir = testdir::TestDir::new("wr", "start-unread");
        let e = engine_in(&dir, "");
        e.db(|c| c.execute_batch(LEFT).map_err(|e| e.to_string()))
            .unwrap();
        drop(e);
        let c = Connection::open(crate::paths::db_file(&dir.join("home"))).unwrap();
        let was = stands(&c, "finish_line");
        c.execute_batch(
            "ALTER TABLE finish_line RENAME TO away;
             CREATE VIEW finish_line AS SELECT * FROM away WHERE json('not json') != '';",
        )
        .unwrap();
        let started = std::panic::catch_unwind(|| drop(engine_in(&dir, "")));
        assert_eq!(stands(&c, "away"), was);
        let why = started.expect_err("it started");
        let why = why.downcast_ref::<String>().unwrap();
        assert!(why.contains("the finishes under way"), "{why}");
        c.execute_batch("DROP VIEW finish_line; ALTER TABLE away RENAME TO finish_line;")
            .unwrap();
        let e = engine_in(&dir, "");
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while e.bringing_back_count() > 0 {
            assert!(std::time::Instant::now() < until, "never brought back");
            std::thread::sleep(Duration::from_millis(5));
        }
        let now = stands(&c, "finish_line");
        assert_eq!(now[..3], ["error", "cancelled", "interrupted"], "{now:?}");
        assert!(!now.contains(&"working".into()) && !now.contains(&"going".into()));
    }

    #[test]
    fn each_read_of_what_the_last_stop_left_says_that_it_failed() {
        let dir = testdir::TestDir::new("wr", "left-unread");
        let e = engine_in(&dir, "");
        let sql = |sql: &str| {
            e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap();
        };
        sql(LEFT);
        for (table, what) in [
            ("checks", "the checks that ran"),
            ("turns", "the turns that ran"),
            ("permissions", "what the turns had asked"),
            ("tasks", "the tasks whose turn was over"),
            ("finish_line", "the finishes under way"),
            ("rooms", "the team chats that waited"),
        ] {
            sql(&format!("ALTER TABLE {table} RENAME TO away"));
            let why = e.read_left().err().map(|e| e.text).unwrap_or_default();
            sql(&format!("ALTER TABLE away RENAME TO {table}"));
            assert!(why.starts_with(what), "{table}: {why}");
        }
        let left = e.left_by_stop().unwrap();
        assert_eq!((left.questions.len(), left.resting.len()), (1, 1));
        sql("DROP VIEW seen_tasks");
        let why = e.read_left().err().map(|e| e.text).unwrap_or_default();
        assert!(why.starts_with("what the workflows were doing"), "{why}");
    }

    /// Tasks 1 and 2 were cut. So were 3 and 4, which say something newer by the time a start comes to them. Where
    /// they are `unread` by then, they are seen to once they can be read.
    fn four_left(unread: bool) {
        let dir = testdir::TestDir::new("wr", "four-left");
        let e = engine_in(&dir, "");
        sql(
            &e,
            r#"INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, flow) VALUES
                 (1, 1, 't', 'p', 'idle', 1, '{"running":{"action":"move","since":1}}'), (2, 1, 't', 'p', 'idle', 1, '{"ended":4}'),
                 (3, 1, 't', 'p', 'idle', 1, '{"running":{"action":"move","since":1}}'), (4, 1, 't', 'p', 'idle', 1, '{"ended":4}');
               INSERT INTO rooms (id, name, org, created_ts, current, turn) VALUES (1, 'r', '', 1, 1, 5), (2, 's', '', 1, 3, 6);"#,
        );
        let left = e.left_by_stop().unwrap();
        let (began, ended) = (r#"{"running":{"since":9}}"#, r#"{"ended":5}"#);
        sql(&e, &format!("UPDATE tasks SET flow = '{began}' WHERE id = 3; UPDATE tasks SET flow = '{ended}' WHERE id = 4; UPDATE rooms SET turn = 16 WHERE id = 2"));
        if unread {
            sql(&e, "ALTER TABLE tasks RENAME TO away");
        }
        e.flow_recover(&left.flows, None);
        if unread {
            let health = || e.health()["checks"]["work:saved"].to_string();
            wait("it is said", &|| health().contains("how things stand"));
            let held = |id| e.not_while_flowing(id).is_err();
            assert!(held(1) && held(2), "something else may begin on it");
            sql(&e, "ALTER TABLE away RENAME TO tasks");
            wait("all are let go", &|| !(1..5).any(held));
        }
        e.rooms_after_restart(&left.rooms, None);
        let flow = |id| e.row("tasks", id).unwrap()["flow"].clone();
        let flagged = |id| flow(id).to_string().contains("flagged");
        assert!(flagged(1) && flagged(2), "{} {}", flow(1), flow(2));
        assert_eq!([flow(3), flow(4)], [began, ended]);
        let waits = |id| e.row("rooms", id).unwrap()["current"].as_i64();
        assert_eq!([waits(1), waits(2)], [Some(0), Some(3)]);
    }

    #[test]
    fn what_says_something_else_by_the_time_a_start_comes_to_it_is_left_alone() {
        four_left(false);
    }

    #[test]
    fn what_can_not_be_read_again_at_a_start_is_seen_to_once_it_can() {
        four_left(true);
    }

    /// Task 1, whose turn 5 was cut with a step of its workflow, and a team chat that waits for the turn `waits_for` of it.
    fn one_cut(name: &str, waits_for: i64) -> (testdir::TestDir, Arc<Engine>, Job) {
        let dir = testdir::TestDir::new("wr", name);
        let e = engine_in(&dir, "");
        let left = format!(
            r#"INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, flow)
                 VALUES (1, 1, 't', 'p', 'idle', 1, '{{"running":{{"action":"move","since":1}}}}');
               INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (5, 1, 'author', 'claude', 'running', 1);
               INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (5, 5, 'p', 'running', 1);
               INSERT INTO rooms (id, name, org, created_ts, current, turn) VALUES (1, 'r', '', 1, 1, {waits_for});"#
        );
        sql(&e, &left);
        lock(&e.bringing).insert(1, Bringing::default());
        let (task_id, turns) = e.cut_turns(&e.left_by_stop().unwrap()).remove(0);
        let job = Job {
            task_id,
            turns,
            check_by: None,
        };
        (dir, e, job)
    }

    /// The room asked the task anew once it was free, and that answer is there, and not followed yet.
    #[test]
    fn a_team_chats_newer_answer_is_not_called_lost() {
        let (_dir, e, job) = one_cut("room-newer", 6);
        e.bring_back_task(job, 0);
        assert_eq!(e.row("rooms", 1).unwrap()["current"], 1);
    }

    #[test]
    fn what_follows_cut_work_waits_on_its_thread_until_it_can_be_read() {
        let (_dir, e, job) = one_cut("back-unread", 5);
        let view = hide_flows(&e);
        sql(&e, "ALTER TABLE rooms RENAME TO away");
        let health = || e.health()["checks"]["work:saved"].to_string();
        let says = |what: &str| health().contains(what);
        let me = e.clone();
        let back = std::thread::spawn(move || me.bring_back_task(job, 0));
        wait("the workflow", &|| says("what the workflows were doing"));
        assert!(e.bringing_back(1), "it is free before that is read");
        sql(&e, &view);
        wait("the chat", &|| says("the team chats that wait"));
        let flow = e.row("tasks", 1).unwrap()["flow"].to_string();
        assert!(flow.contains("flagged") && !e.bringing_back(1), "{flow}");
        sql(&e, "ALTER TABLE away RENAME TO rooms");
        back.join().unwrap();
        assert_eq!(e.row("rooms", 1).unwrap()["current"], 0);
    }

    #[test]
    fn a_read_that_fails_for_a_moment_is_tried_again() {
        let mut tries = 0;
        let read = tried_for(Duration::from_secs(60), || {
            tries += 1;
            if tries < 3 {
                return Err(no(500, "database is locked"));
            }
            Ok(tries)
        });
        assert_eq!(read.map_err(|e| e.text), Ok(3));
    }

    #[test]
    fn whatever_follows_a_cut_turn_its_work_is_said_to_be_back_only_when_it_is() {
        for n in 0..8 {
            let is = |bit: i32| n & bit != 0;
            let said = |outside| said_of_written(is(1), is(2), is(4), outside);
            let (back, not) = (said(""), said(" Those files are in /x."));
            assert!(
                back.contains("was brought back") || back.contains("was kept"),
                "{back}"
            );
            assert!(
                !not.contains("was brought back") && !not.contains("was kept"),
                "{not}"
            );
            assert!(not.contains("Those files are in /x."), "{not}");
        }
        let told = prompt_again(
            "mend it",
            Access::Writes,
            not_kept::written_so_far(true, true),
            &[],
            &[],
        );
        assert!(
            told.contains("could not bring back all") && !told.contains("kept"),
            "{told}"
        );
    }

    #[test]
    fn whatever_follows_a_cut_turn_that_tried_things_the_person_hears_that_it_is_gone() {
        for n in 0..16 {
            let is = |bit: i32| n & bit != 0;
            let (again, asked, stopped, given_up) = (is(1), is(2), is(4), is(8));
            // One that starts again was neither stopped nor given up.
            if again && (stopped || given_up) {
                continue;
            }
            let said = said_of_tried(again, asked, stopped, given_up);
            assert!(
                (said.contains("copy") && said.contains("gone"))
                    || said.contains("nothing of that is kept"),
                "{said}"
            );
            assert_eq!(said.contains("a person stopped it"), stopped, "{said}");
        }
    }
}
