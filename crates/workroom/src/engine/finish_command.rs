//! What a project's commands after Finish hold up, and the command that runs once for what was finished together.
//!
//! A command after Finish (`after_finish.rs`) takes what is in the project folder and sends it on: to a shared drive, a
//! website, a colleague. When the next task's work goes in while it runs, or after it failed, that goes out under the
//! wrong name. So the line of finished work (`finish_line.rs`) waits for it:
//!
//! - **One at a time.** The next task goes in only when the command of the one before it ended well. The person can
//!   turn that off for a command whose end nothing should wait for (`projects.after_finish_waits`).
//! - **It did not end well**, or it is not known: the line stands still and says so once, with "Run it again" and "Go on
//!   anyway". The person can go on anyway while it runs, too.
//! - **Once for all of them** (`projects.after_group`): a second command that runs when nobody waits in the line any
//!   more, or when the first of them has waited long enough (`projects.after_group_wait`). It is told which tasks it is
//!   for. While it runs, nothing goes into the project, and those finished meanwhile are the next ones.
//!
//! Both are the person's alone, as is what is done about them: no agent's tool and no workflow action comes here.
//!
//! What a project waits for is one row of `finish_command`, so it holds over a restart; how it ended is read from the run's
//! own folder (`result`), so an end that could not be written down is seen with the next look.

use super::*;

/// How long the first of those finished together waits for the others, in minutes, where the person set nothing, and
/// the longest they may set.
pub(super) const GROUP_WAITS: i64 = 20;
const GROUP_WAITS_MOST: i64 = 24 * 60;

/// What a project waits for before more goes in.
pub(super) struct Out {
    pub project_id: i64,
    /// Its folder.
    pub run: String,
    /// The command for what was finished together, not that of one task.
    pub group: bool,
    pub tasks: Vec<i64>,
    /// How it ended, where that was not well (`failed`), or where it is not known to have been (`unsure`, `unknown`).
    /// None: it runs.
    pub ended: Option<String>,
}

impl Out {
    /// Its folder's own name: all of it that a page is told.
    pub fn name(&self) -> &str {
        Path::new(&self.run)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
    }
}

/// Task numbers as they are kept in a row or a run's folder.
fn numbers(list: &Value) -> Vec<i64> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .collect()
}

/// How a run ended, as its folder says; None while it runs.
fn ended(run: &Path) -> Option<String> {
    if !run.is_dir() {
        return Some("unknown".into());
    }
    std::fs::read_to_string(run.join("result"))
        .ok()
        .map(|r| r.trim().to_string())
}

fn minutes_of(set: &str) -> i64 {
    set.trim().parse().unwrap_or(GROUP_WAITS)
}

impl Engine {
    // ------------------------------------------------------------------ what the project waits for

    /// What the project waits for now: one that runs, before one that did not end well. An error: that cannot be read,
    /// so nothing goes in.
    pub(super) fn finish_command(&self, project_id: i64) -> R<Option<Out>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM finish_command WHERE project_id = ?1 ORDER BY rowid",
                params![project_id],
            )
        })?;
        let mut badly = None;
        for row in rows {
            let run = row["run"].as_str().unwrap_or("").to_string();
            let how = match row["state"].as_str() {
                Some("runs") | None => ended(Path::new(&run)),
                Some(how) => Some(how.to_string()),
            };
            if how.as_deref() == Some("done") {
                self.finish_command_gone(&run)?;
                continue;
            }
            let tasks =
                serde_json::from_str(row["tasks"].as_str().unwrap_or("")).unwrap_or_default();
            let out = Out {
                project_id,
                run,
                group: row["kind"] == "group",
                tasks: numbers(&tasks),
                ended: how,
            };
            if out.ended.is_none() {
                return Ok(Some(out));
            }
            badly.get_or_insert(out);
        }
        Ok(badly)
    }

    /// The page's own reads come here too, where one falls in the moment between the end of a run and this.
    fn finish_command_gone(&self, run: &str) -> R<()> {
        let sql = "DELETE FROM finish_command WHERE run = ?1";
        crate::page_reads::writing(|| self.db(|c| db::exec(c, sql, params![run])))?;
        Ok(())
    }

    /// From now on the project waits for this run. Those a group's command is for are no longer among the ones it is
    /// still to run for, in the same step: it never runs twice for them, and never not at all.
    pub(super) fn finish_waits_for(
        &self,
        project_id: i64,
        group: bool,
        tasks: &[i64],
        run: &Path,
    ) -> Result<(), String> {
        let kind = if group { "group" } else { "task" };
        let list = json!(tasks).to_string();
        self.db(|c| {
            let tx = db::write_tx(c)?;
            // It stands for the last one of the same tasks. One of other tasks that did not end well stays beside it.
            db::exec(
                &tx,
                "DELETE FROM finish_command WHERE project_id = ?1 AND kind = ?2 AND tasks = ?3",
                params![project_id, kind, list],
            )?;
            db::exec(
                &tx,
                "INSERT INTO finish_command (run, project_id, kind, tasks, state) VALUES (?1, ?2, ?3, ?4, 'runs')",
                params![run.to_string_lossy(), project_id, kind, list],
            )?;
            // What the line said of the run before this one holds no longer.
            db::exec(
                &tx,
                "UPDATE finish_line SET still = '' WHERE project_id = ?1 AND state = 'waits' AND unread = 0",
                params![project_id],
            )?;
            if group {
                db::exec(
                    &tx,
                    "DELETE FROM finish_line WHERE project_id = ?1 AND state = 'in' \
                     AND task_id IN (SELECT value FROM json_each(?2))",
                    params![project_id, list],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })
        .map_err(|e| format!("it could not be kept that the project waits for it: {}", e.text))
    }

    /// After a start of Workroom: a run that nobody watches any more, whose end was said or that never began, and that a
    /// project still waits for, ended while Workroom did. How is not known. One that never began is said in the
    /// conversation of each task it was for: nothing else would tell of it.
    pub(super) fn finish_commands_resume(&self) {
        let rows = self
            .db(|c| db::rows(c, "SELECT * FROM finish_command WHERE state = 'runs'", []))
            .unwrap_or_default();
        for row in rows {
            let run = Path::new(row["run"].as_str().unwrap_or(""));
            let watched = run.join("about.json").is_file() && !run.join("told").exists();
            if run.is_dir() && !watched && ended(run).is_none() {
                if !run.join("about.json").is_file() {
                    let tasks = serde_json::from_str(row["tasks"].as_str().unwrap_or(""));
                    let group = row["kind"] == "group";
                    self.after_finish_never_began(&numbers(&tasks.unwrap_or_default()), group);
                }
                self.finish_command_ended(run, "unknown");
            }
        }
    }

    /// A run ended, `how`: the line goes on, or stands still for the person.
    pub(super) fn finish_command_ended(&self, run: &Path, how: &str) {
        let at = run.to_string_lossy();
        // Whole at once: read half written, the run would have ended in no known way.
        let _ = crate::fsutil::write_atomic(
            &run.join("result"),
            how.as_bytes(),
            crate::fsutil::WriteOpts::default(),
        );
        if how == "done" {
            let _ = self.finish_command_gone(&at);
        } else {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE finish_command SET state = ?1 WHERE run = ?2",
                    params![how, at],
                )
            });
        }
        self.line_changed();
        self.finish_soon();
    }

    /// Those tasks by name, for a sentence.
    fn finish_named(&self, tasks: &[i64]) -> String {
        let title = |id: &i64| {
            let task = self.row("tasks", *id).unwrap_or(Value::Null);
            let title = subject_line(task["title"].as_str().unwrap_or(""), 60);
            if title.is_empty() {
                format!("task {id}")
            } else {
                format!("\u{201c}{title}\u{201d}")
            }
        };
        match tasks {
            [] => "what was finished before".into(),
            [one] => title(one),
            [one, two] => format!("{} and {}", title(one), title(two)),
            [one, rest @ ..] => format!("{} and {} more", title(one), rest.len()),
        }
    }

    /// Why nothing goes into the project while it waits for `out`.
    pub(super) fn finish_command_words(&self, out: &Out) -> String {
        let named = self.finish_named(&out.tasks);
        let step = if out.group {
            "the step for all that was finished together"
        } else {
            "the project's step after Finish"
        };
        let ended = match out.ended.as_deref() {
            None => return format!("It goes in when {step} has ended for {named}"),
            Some("failed") => "did not go well",
            Some(_) => "is not known to have gone well",
        };
        format!(
            "The line stands still: {step} {ended} for {named}. Run it again, or let the line go on anyway"
        )
    }

    /// The same as the place of the one that is next.
    pub(super) fn finish_command_place(&self, out: &Out) -> String {
        if out.group {
            "waits for the step for all that was finished together".into()
        } else {
            let named = self.finish_named(&out.tasks);
            format!("waits for the step after Finish of {named}")
        }
    }

    /// The line stands still for a command that did not end well: said once, on whoever is next.
    pub(super) fn finish_command_says(&self, row: &Value) {
        let project_id = row["project_id"].as_i64().unwrap_or(0);
        if let Ok(Some(out)) = self.finish_command(project_id) {
            if out.ended.is_some() {
                let words = self.finish_command_words(&out);
                let why = words.trim_start_matches("The line stands still: ");
                self.finish_stands_still(row, why);
            }
        }
    }

    // ------------------------------------------------------------------ once for all that was finished together

    /// Set or clear the project's command for all that was finished together, and how many minutes the first of them
    /// waits for the others at most. An empty command means none.
    pub(super) fn set_after_group(
        &self,
        project: &rows::Project,
        command: &Value,
        minutes: &Value,
    ) -> R<()> {
        let project_id = project.id;
        let command = after_finish::command_in(command)?;
        let minutes = match minutes {
            Value::Null => minutes_of(&project.after_group_wait),
            given => given
                .as_i64()
                .filter(|m| (1..=GROUP_WAITS_MOST).contains(m))
                .ok_or_else(|| {
                    no(
                        400,
                        format!("group_minutes: a whole number from 1 to {GROUP_WAITS_MOST}"),
                    )
                })?,
        };
        if project.after_group == command && minutes_of(&project.after_group_wait) == minutes {
            return Ok(());
        }
        // It is for what goes in from now on: nobody finished the others with it set. Before it is saved, as a look along
        // the line may come between, and after, for what went in meanwhile.
        let turned = command.is_empty() || project.after_group.is_empty();
        let forget = || {
            self.db(|c| {
                db::exec(
                    c,
                    "DELETE FROM finish_line WHERE project_id = ?1 AND state = 'in'",
                    params![project_id],
                )
            })
        };
        if turned {
            forget()?;
        }
        self.save_project_setting(
            project_id,
            &project_folder::set("after_group = ?1, after_group_wait = ?2", 3),
            params![command, minutes.to_string(), project_id],
            "project.after_group",
            json!({"project": project_id, "command": command, "minutes": minutes}),
        )?;
        if !command.is_empty() {
            self.combined_is_shown(project)?;
        }
        if turned {
            forget()?;
            self.finish_waits_no_more(project_id, true)?;
        }
        Ok(())
    }

    /// The person took the command away, or said that nothing waits for it.
    pub(super) fn finish_waits_no_more(&self, project_id: i64, group: bool) -> R<()> {
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM finish_command WHERE project_id = ?1 AND kind = ?2",
                params![project_id, if group { "group" } else { "task" }],
            )
        })?;
        self.finish_unsaid(project_id)?;
        self.line_changed();
        self.finish_soon();
        Ok(())
    }

    fn finish_unsaid(&self, project_id: i64) -> R<()> {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET still = '' WHERE project_id = ?1 AND state = 'waits' AND unread = 0",
                params![project_id],
            )
        })?;
        Ok(())
    }

    /// Whether the task's work is in, and the command for all that was finished together is still to run for it, or
    /// runs. That it runs is said in the conversation only a moment after it started.
    pub(super) fn finish_group_owed(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                &format!(
                    "SELECT '' AS run FROM finish_line f JOIN {} p ON p.id = f.project_id \
                     WHERE f.task_id = ?1 AND f.state = 'in' AND p.after_group != '' \
                     UNION ALL SELECT f.run FROM finish_command f, \
                     json_each(CASE WHEN json_valid(f.tasks) THEN f.tasks ELSE '[]' END) t \
                     WHERE f.kind = 'group' AND f.state = 'runs' AND t.value = ?1",
                    project_folder::ROWS
                ),
                params![task_id],
            )
        })
        .is_ok_and(|rows| {
            rows.iter()
                .filter_map(|r| r["run"].as_str())
                .any(|run| run.is_empty() || ended(Path::new(run)).is_none())
        })
    }

    /// Run the command for all that was finished together, when it is time: nobody waits any more, or the first of them
    /// waited long enough. The caller holds the project, so nothing goes in meanwhile.
    pub(super) fn finish_group(&self, project_id: i64, rows: &[Value]) {
        let Ok(project) = self.project(project_id) else {
            return;
        };
        let in_state = |s: &str| rows.iter().filter(|r| r["state"] == s).collect::<Vec<_>>();
        let done = in_state("in");
        let waited = done.iter().filter_map(|r| r["went"].as_i64()).min();
        let long = waited.is_some_and(|w| now() - w >= minutes_of(&project.after_group_wait) * 60);
        if project.after_group.is_empty()
            || done.is_empty()
            || !in_state("going").is_empty()
            || (!in_state("waits").is_empty() && !long)
            || self.finish_stands(project_id).is_some()
        {
            return;
        }
        let tasks: Vec<i64> = done.iter().filter_map(|r| r["task_id"].as_i64()).collect();
        // Their own commands come first, also where the line does not wait for those.
        if tasks
            .iter()
            .any(|t| self.after_finish_running(*t).is_some())
        {
            return;
        }
        if let Ok(row) = self.row("projects", project_id) {
            // Whoever finished the last of them set it off.
            let last = done.iter().max_by_key(|r| r["went"].as_i64());
            people::by(last.map_or("", |r| people::of(r)), || {
                let _ = self.after_group_launch(&row, &tasks, false);
            });
        }
    }

    // ------------------------------------------------------------------ what the person does

    /// What the project of a task that waits in the line waits for. `body` names the run the person was shown
    /// (`{"run": ...}`, the view's `waits_run`): where that is over by now, another is not meant.
    fn finish_waited_for(&self, task_id: i64, body: &Value) -> R<Out> {
        let row = self.finish_waits_or_not(task_id)?;
        let out = self
            .finish_command(row["project_id"].as_i64().unwrap_or(0))?
            .ok_or_else(|| conflict("the line does not wait for a step after Finish any more"))?;
        match body["run"].as_str() {
            Some(shown) if shown != out.name() => Err(conflict(
                "the line waits for another step after Finish by now: look at it again",
            )),
            _ => Ok(out),
        }
    }

    /// The person lets the line go on without the end of the command it waits for, or though that did not end well.
    /// Asked for on any task that waits.
    pub fn finish_go_on(&self, task_id: i64, body: &Value) -> R<Value> {
        let out = self.finish_waited_for(task_id, body)?;
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM finish_command WHERE run = ?1",
                params![out.run],
            )
        })?;
        self.finish_unsaid(out.project_id)?;
        self.happened(
            "person",
            "finish.line.go_on",
            &subject(task_id),
            json!({"of": out.tasks, "group": out.group, "ended": out.ended}),
        );
        self.line_changed();
        self.finish_soon();
        self.task_view(task_id)
    }

    /// The person has the command the line stands still for run again.
    pub fn finish_run_again(&self, task_id: i64, body: &Value) -> R<Value> {
        let out = self.finish_waited_for(task_id, body)?;
        if out.ended.is_none() {
            return Err(conflict("it still runs; look again when it has ended"));
        }
        if out.group {
            let project = self.row("projects", out.project_id)?;
            self.after_group_again(&project, &out.tasks)?;
        } else {
            self.after_finish_again(out.tasks.first().copied().unwrap_or(0), &Value::Null)?;
        }
        self.task_view(task_id)
    }
}

#[cfg(test)]
#[path = "finish_command_tests.rs"]
mod tests;
