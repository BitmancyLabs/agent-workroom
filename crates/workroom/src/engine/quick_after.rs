//! The quick check after each turn, with the project's check at Finish: the third way a project's checks run
//! (`check::AT_FINISH`). Workroom runs the project's quick check (`quick_check.rs`) by itself on what a task has changed
//! once a turn of its agent changed something, and the project's whole check once, when the work is finished
//! (`finish_line.rs`) or when the person asks for it.
//!
//! **It is never the project's check.** What it said is kept in a table of its own (`quick_checks`), and that it runs in a
//! list of its own (`Engine::quick_after`). Whatever asks whether the check passed reads `checks` and `checking`, and so
//! finds no check here: Finish, a step of a workflow that waits for one, what an agent or a program is told. Where it is
//! shown it has words of its own ([`words`]), which also say when the check of all the work comes.
//!
//! It runs in the task's line of runs (`check_line.rs`), as the agent's own quick checks do, on the work as it came back
//! from the turn. It is of use only for the newest work: the end of another turn, or a check of all the work, ends it. What
//! it found goes to the agent as a failed check does (`check_fix.rs`), within the same number of tries.
//!
//! Area: Checks.

use super::*;
use check::CheckEnd;

/// Whose command it is, where the machine's heavy commands are shown.
pub(super) const WHAT: &str = "The project's quick check";

/// The one that runs for a task now: its number in the task's line, and its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Runs {
    pub n: i64,
    pub row: i64,
}

/// When the check of all the work comes, as the person knows the button of their project.
pub(super) fn full_comes(project: &Value) -> &'static str {
    if kept::is_kept(project) {
        "the full check runs when you press Keep the work"
    } else {
        "the full check runs when you press Finish"
    }
}

/// The state of one that has not begun, where it is shown: its row says `running` from the moment it is asked for.
const WAITING: &str = "waiting";

/// What a task's quick check said, and when the full one comes. `quick`: [`Engine::last_quick`].
pub(super) fn words(quick: &Value, project: &Value) -> String {
    let waits = format!("quick check {}", quick["waits"].as_str().unwrap_or("waits"));
    let said = match quick["state"].as_str().unwrap_or("") {
        "running" => "quick check runs now",
        WAITING => &waits,
        "nothing" => "quick check found nothing",
        "found" => "quick check found something",
        "unsure" => "quick check is not known to have looked at everything",
        _ => "quick check could not run",
    };
    let of = if quick["current"] == json!(true) {
        ""
    } else {
        " in earlier work, not looked at what is there now"
    };
    format!("{said}{of}; {}", full_comes(project))
}

fn keep_quick_in(
    c: &Connection,
    row: i64,
    end: &CheckEnd,
    output: &str,
    ms: i64,
    ended_ts: i64,
) -> Result<(), String> {
    db::exec(
        c,
        "UPDATE quick_checks SET state = ?1, exit_code = ?2, output = ?3, why = ?4, ended_ts = ?5, duration_ms = ?6 \
         WHERE id = ?7 AND state = 'running'",
        params![end.state, end.exit_code, output, end.why, ended_ts, ms, row],
    )
    .map(|_| ())
}

impl Engine {
    /// The work moved on after a turn, to `head`: have the quick check look at it, unless one has looked, or a check of
    /// all the work has or does.
    pub(super) fn quick_after_turn(
        self: &Arc<Self>,
        (task, project): (Value, Value),
        head: &str,
    ) -> Option<i64> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        quick_check::command_of(&project)?;
        // A step of the task's workflow may begin one of this same work at this moment (`actions/quick_step.rs`).
        let _one_at_a_time = lock(&self.quick_begins);
        let full = self.last_check(task_id);
        let checked =
            full["head"] == head && full["state"] != "error" && full["state"] != check::NOT_NEEDED;
        if checked
            || self.last_quick(task_id)["head"] == head
            || !Path::new(task["worktree"].as_str().unwrap_or("")).is_dir()
            // One whose agent the settings do not offer gets no check either.
            || self.agent_of_task(task_id).is_err()
        {
            return None;
        }
        self.begin_quick((task, project), head).ok()
    }

    /// Whether the task's last quick check was ended for `why`, which its note said then.
    pub(super) fn quick_ended_for(&self, task_id: i64, why: &str) -> bool {
        let last = "SELECT why FROM quick_checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1";
        let last = self.db(|c| db::one(c, last, params![task_id]));
        last.is_ok_and(|r| r.is_some_and(|r| r["why"] == why))
    }

    /// Have the quick check look at the task's work, which is at `head`, in the place of one that looks at older work.
    /// The caller holds `quick_begins`. Its row in `quick_checks`.
    pub(super) fn begin_quick(
        self: &Arc<Self>,
        (task, project): (Value, Value),
        head: &str,
    ) -> R<i64> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let command = quick_check::command_of(&project)
            .unwrap_or_default()
            .to_string();
        self.drop_quick_after(task_id);
        let n = self.join_run(task_id, &command, true)?;
        let row = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO quick_checks (task_id, head, command, run, state, started_ts) VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
                params![task_id, head, command, n, now()],
            )
        });
        let row = row.inspect_err(|_| {
            self.check_line.drop_run(task_id, n);
        })?;
        lock(&self.quick_after).insert(task_id, Runs { n, row });
        // The one before it of these, just ended above, is no run of the agent's, and gone in a moment.
        if self.check_line.stands_behind(task_id, n) {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("After the turn Workroom runs the project's quick check, `{command}`. It waits until a run of the agent's is done."),
                    "check_quick": "waiting", "run": n, "command": command, "after_turn": true}),
            );
        }
        let me = Arc::clone(self);
        let made = std::thread::Builder::new()
            .name(format!("quick-check-{task_id}"))
            .spawn(move || {
                me.make_quick_after((task, project), n, row);
                me.quick_after_ended(task_id, Runs { n, row });
            });
        if let Err(e) = made {
            self.drop_quick_after(task_id);
            return Err(no(500, format!("it could not be started: {e}")));
        }
        Ok(row)
    }

    /// The number in the task's line of the quick check that a step of its workflow waits for, alone or beside the
    /// step's agent, while it runs: no end of a turn ends that one.
    pub(super) fn quick_for_a_step(&self, task_id: i64) -> Option<i64> {
        let run = lock(&self.quick_after).get(&task_id).copied()?;
        self.step_waits_for(task_id, true).then_some(run.n)
    }

    /// Whether a step of the task's workflow has followed what the quick check of this row said (what the workflow keeps
    /// of the last check it followed, `actions/project_check.rs`).
    pub(super) fn quick_was_followed(&self, task_id: i64, row: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 AS n FROM workflow_kept WHERE task_id = ?1 AND kind = 'check' AND json_extract(data, '$.quick') = ?2",
                params![task_id, row],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// A person ends the quick check of a step that waits for it: it says nothing of the work then. What follows its end
    /// follows it all the same.
    pub(super) fn stop_quick_by_person(&self, task_id: i64) {
        let Some(run) = lock(&self.quick_after).get(&task_id).copied() else {
            return;
        };
        let end = CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why: check::STOPPED.into(),
        };
        self.quick_after_kept(run.row, &end, "", 0);
        if self.check_line.drop_run(task_id, run.n) {
            self.quick_after_not_made(task_id, run.n, "");
        }
    }

    /// Whether Workroom runs a quick check of the task's work now, after a turn.
    pub(super) fn quick_after_runs(&self, task_id: i64) -> bool {
        lock(&self.quick_after).contains_key(&task_id)
    }

    /// Say of `quick`, a task's last one that has not ended, that it waits and for what, while it does: it stands behind
    /// a run of the agent's, which may go on for long after its turn, or waits for room on the machine.
    pub(super) fn say_quick_waits(&self, task_id: i64, quick: &mut Value) {
        if quick["state"] != "running" {
            return;
        }
        let Some(run) = lock(&self.quick_after).get(&task_id).copied() else {
            return;
        };
        let waits = match self.check_line.seen(task_id, run.n) {
            check_line::Seen::Waiting { .. } if self.check_line.stands_behind(task_id, run.n) => {
                "waits until a run of its agent's is done"
            }
            check_line::Seen::Room if self.waits_for_copy(task_id) => {
                "waits for this task's copy of the ready-made build"
            }
            check_line::Seen::Room => "waits for room on this machine",
            _ => return,
        };
        quick["state"] = json!(WAITING);
        quick["waits"] = json!(waits);
    }

    /// The run is still the task's newest: nothing ended it or took its place.
    pub(super) fn quick_after_is(&self, task_id: i64, run: Runs) -> bool {
        lock(&self.quick_after).get(&task_id) == Some(&run)
    }

    /// What followed the run is done.
    pub(super) fn quick_after_over(&self, task_id: i64, run: Runs) {
        let mut running = lock(&self.quick_after);
        if running.get(&task_id) == Some(&run) {
            running.remove(&task_id);
        }
    }

    /// The quick check that Workroom runs of a task's work now is not needed any more: newer work came, or all of the
    /// work is checked. No other run of the task is touched.
    pub(super) fn drop_quick_after(&self, task_id: i64) {
        self.drop_quick_because(task_id, "");
    }

    /// The same, with why where it is another reason than newer work or a check of all of it.
    pub(super) fn drop_quick_because(&self, task_id: i64, why: &str) {
        let Some(run) = lock(&self.quick_after).remove(&task_id) else {
            return;
        };
        self.save_once(
            &format!("that a quick check of task {task_id} was dropped"),
            |c| {
                db::exec(
                    c,
                    "UPDATE quick_checks SET state = 'dropped', ended_ts = ?1, why = ?3 WHERE id = ?2 AND state = 'running'",
                    params![now(), run.row, why],
                )
                .map(|_| ())
            },
        );
        if self.check_line.drop_run(task_id, run.n) {
            self.quick_after_not_made(task_id, run.n, "");
        }
    }

    /// Say that a run of these came to no end of its own.
    pub(super) fn quick_after_not_made(&self, task_id: i64, n: i64, command: &str) {
        let why = self.db(|c| {
            db::one(
                c,
                "SELECT why FROM quick_checks WHERE task_id = ?1 AND run = ?2 ORDER BY id DESC LIMIT 1",
                params![task_id, n],
            )
        });
        let why = why.ok().flatten().unwrap_or_default();
        let why = why["why"]
            .as_str()
            .filter(|w| !w.is_empty())
            .unwrap_or("there is newer work, or the full check looks at it");
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("The quick check of this work was ended: {why}."),
                "check_quick": "dropped", "run": n, "command": command, "after_turn": true}),
        );
    }

    /// Keep how one ended, for as long as nothing took its place. Where somebody waits (Stop, or the fallback after a
    /// run that could not be made): one try.
    pub(super) fn quick_after_kept(&self, row: i64, end: &CheckEnd, output: &str, ms: i64) {
        let ended_ts = now();
        self.save_once(&format!("the result of quick check {row}"), |c| {
            keep_quick_in(c, row, end, output, ms, ended_ts)
        });
    }

    /// The same for the real end of Workroom's own quick check, on a thread nobody waits for (with its place on the
    /// machine already given back): tried again until it is saved. `on_late` runs once after the first failed try.
    pub(super) fn quick_after_save(
        &self,
        row: i64,
        end: &CheckEnd,
        output: &str,
        ms: i64,
        on_late: impl FnOnce(),
    ) {
        let ended_ts = now();
        self.save_then(&format!("the result of quick check {row}"), on_late, |c| {
            keep_quick_in(c, row, end, output, ms, ended_ts)
        });
    }

    /// The newest of these that a task had, with whether it looked at the work as it is now (`current`). Null when it
    /// had none, or only ones that were ended.
    pub(super) fn last_quick(&self, task_id: i64) -> Value {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM quick_checks WHERE task_id = ?1 AND state NOT IN ('dropped', 'cut') ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        });
        let Some(mut row) = row.ok().flatten() else {
            return Value::Null;
        };
        let head = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| worktree::head(Path::new(t["worktree"].as_str().unwrap_or(""))).ok())
            .unwrap_or_default();
        row["current"] = json!(!head.is_empty() && row["head"].as_str() == Some(head.as_str()));
        row
    }

    /// What a task has had of a project's quick check where its full check waits for Finish, for whoever asks how the
    /// task stands: its row, with `words`. Null for a task with a check of all its work as it is now, or that runs, for a
    /// task that is over, and in every other project.
    pub(super) fn quick_standing(&self, task_id: i64) -> Value {
        let Ok(task) = self.row("tasks", task_id) else {
            return Value::Null;
        };
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return Value::Null;
        };
        let full = self.last_check(task_id);
        if TaskState::is_closed(&task)
            || check::check_when(&project) != check::AT_FINISH
            || lock(&self.checking).contains_key(&task_id)
            || (full["current"] == json!(true) && full["state"] != check::NOT_NEEDED)
        {
            return Value::Null;
        }
        let mut quick = self.last_quick(task_id);
        if !quick.is_null() {
            self.say_quick_waits(task_id, &mut quick);
            quick["words"] = json!(words(&quick, &project));
        }
        quick
    }

    /// At a start: those that ran when this program last ended came to no end.
    pub(super) fn forget_running_quick_checks(&self) {
        self.save_once("quick checks cut by a stop", |c| {
            db::exec(
                c,
                "UPDATE quick_checks SET state = 'cut' WHERE state = 'running'",
                [],
            )
            .map(|_| ())
        });
    }

    /// The tasks whose quick check the last stop of Workroom cut, each told once: with its number in the task's line.
    pub(super) fn cut_quick_checks(&self) -> Vec<(i64, i64)> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT task_id, MAX(run) AS run FROM quick_checks WHERE state = 'cut' GROUP BY task_id ORDER BY task_id",
                [],
            )
        })
        .unwrap_or_default()
        .iter()
        .map(|r| {
            (
                r["task_id"].as_i64().unwrap_or(0),
                r["run"].as_i64().unwrap_or(0),
            )
        })
        .collect()
    }

    pub(super) fn cut_quick_check_told(&self, task_id: i64) {
        self.save_may_lose(
            &format!("that a cut quick check of task {task_id} was told"),
            |c| {
                db::exec(
                    c,
                    "UPDATE quick_checks SET state = 'dropped' WHERE state = 'cut' AND task_id = ?1",
                    params![task_id],
                )
                .map(|_| ())
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_quick_check_said_is_never_said_as_a_check_that_passed() {
        let text = json!({"history": "/h"});
        let repo = json!({"history": ""});
        let at = |state: &str, project: &Value| {
            words(&json!({"state": state, "current": true}), project)
        };
        assert_eq!(
            at("nothing", &repo),
            "quick check found nothing; the full check runs when you press Finish"
        );
        assert!(at("nothing", &text).ends_with("when you press Keep the work"));
        for state in ["running", "nothing", "found", "unsure", "error"] {
            let said = at(state, &repo);
            assert!(said.starts_with("quick check ") && said.contains("the full check runs when"));
            assert!(
                !said.contains("passed") && !said.contains("failed"),
                "{said}"
            );
        }
        let waits =
            json!({"state": "waiting", "waits": "waits for room on this machine", "current": true});
        assert_eq!(
            words(&waits, &repo),
            "quick check waits for room on this machine; the full check runs when you press Finish"
        );
        let old = words(&json!({"state": "nothing", "current": false}), &repo);
        assert!(old.contains("earlier work"), "{old}");
    }
}
