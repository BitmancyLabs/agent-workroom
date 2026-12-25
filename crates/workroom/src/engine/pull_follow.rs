//! What becomes of the pull requests that finished work went online in (`finish_pull.rs`): asked of GitHub now and then,
//! and once one is merged, its work is brought into the project here and the task is finished.
//!
//! - **Asked, not told**: Workroom is on the person's own computer, which nothing online can reach. All of a project's are
//!   asked about in one question, each minute at first and every five minutes later ([`every`]).
//! - **Merged**: the project's base moves forward to its branch online, never in another way, and then the task is finished
//!   as after any Finish (`Engine::went_in`): its command after Finish starts, once, and tasks that wait for it start.
//!   Where the base cannot move (an edit of the person's is in the way), the task says so, and it is tried again.
//! - **Merged while the task went on**: what was sent is in the project, so what came since is a change of its own on top
//!   of that (`worktree::bring_landed_in`), and the task stays open with it.
//! - **More in it than was sent**: others added commits online. They are in, as whoever merged it wanted. But nobody read
//!   them here, so the project's command after Finish does not run by itself then.
//! - **Closed there, or in need of the person** (a clash, a failed check, a change somebody asked for): the task says so,
//!   and the person is told once.
//!
//! What GitHub says of names and reasons is shown as text and given to no agent.
//!
//! Area: Finish.

use super::finish_pull::{repo_of, words, FETCH};
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::{stands, Stands};
use super::*;
use std::time::Instant;

/// How long one that was sent lately is asked about each minute.
const LATELY: i64 = 3600;
/// How soon it is tried again where a merged one is not in the project here yet.
const NOT_IN_YET: Duration = Duration::from_secs(20);

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// How long until these are asked about again.
fn every(rows: &[Value]) -> Duration {
    if let Some(ms) = crate::test_hooks::number(test_hook!("WORKROOM_TEST_PULL_LOOK_MS")) {
        return Duration::from_millis(ms);
    }
    if rows.iter().any(|r| text(r, "state") == "merged") {
        return NOT_IN_YET;
    }
    let lately = rows.iter().any(|r| now() - int(r, "since") < LATELY);
    Duration::from_secs(if lately { 60 } else { 300 })
}

/// A project whose pull requests are looked at: by one at a time.
struct Looking {
    engine: Arc<Engine>,
    project_id: i64,
}

impl Drop for Looking {
    fn drop(&mut self) {
        lock(&self.engine.pulls.looking).remove(&self.project_id);
    }
}

impl Engine {
    /// Look at every project's pull requests whose time it is, each project in a thread of its own. Called with the
    /// clock's look every few seconds.
    pub(super) fn pulls_soon(&self) {
        if self.starts_no_turns() {
            return;
        }
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let projects = self.db(|c| {
            db::rows(
                c,
                "SELECT DISTINCT project_id FROM pull_requests WHERE state != 'sending'",
                [],
            )
        });
        for p in projects.unwrap_or_default() {
            let project_id = int(&p, "project_id");
            let waits = lock(&self.pulls.next)
                .get(&project_id)
                .is_some_and(|at| *at > Instant::now());
            if waits || !lock(&self.pulls.looking).insert(project_id) {
                continue;
            }
            let looking = Looking {
                engine: me.clone(),
                project_id,
            };
            let _ = std::thread::Builder::new()
                .name("pull-requests".into())
                .spawn(move || {
                    let engine = looking.engine.clone();
                    engine.pulls_walk(project_id);
                    let wait = every(&engine.pull_rows(project_id));
                    lock(&engine.pulls.next).insert(project_id, Instant::now() + wait);
                });
        }
    }

    /// The project's are looked at with the clock's next look.
    pub(super) fn pull_look_now(&self, project_id: i64) {
        lock(&self.pulls.next).remove(&project_id);
    }

    fn pull_rows(&self, project_id: i64) -> Vec<Value> {
        let of = "p.project_id = ?1 AND p.state != 'sending' ORDER BY p.since, p.task_id";
        self.db(|c| db::rows(c, &pull_stands::rows_sql(of), params![project_id]))
            .unwrap_or_default()
    }

    /// Ask how the project's stand, and bring in what was merged.
    pub(super) fn pulls_walk(&self, project_id: i64) {
        let Ok(project) = self.row("projects", project_id) else {
            return;
        };
        let rows = self.pull_rows(project_id);
        let mut of: Vec<(Repo, Vec<&Value>)> = Vec::new();
        for r in rows.iter().filter(|r| text(r, "state") != "merged") {
            let Some(repo) = repo_of(r) else { continue };
            match of.iter_mut().find(|(at, _)| *at == repo) {
                Some((_, its)) => its.push(r),
                None => of.push((repo, vec![r])),
            }
        }
        for (repo, its) in of {
            let numbers: Vec<i64> = its.iter().map(|r| int(r, "number")).collect();
            match self.pulls_look(Path::new(project.folder()), &repo, &numbers) {
                Ok(found) => {
                    for r in its {
                        match found.get(&int(r, "number")) {
                            Some(p) => self.pull_known(r, p),
                            None => self.pull_unknown(r, "GitHub does not find it any more"),
                        }
                    }
                }
                Err(why) => its.iter().for_each(|r| self.pull_unknown(r, &why)),
            }
        }
        self.pulls_land(&project);
    }

    /// GitHub could not be asked about it: since when is kept, and after a day the person is told.
    fn pull_unknown(&self, row: &Value, why: &str) {
        let why = clip(why.lines().last().unwrap_or("").trim(), 200);
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET unread = CASE unread WHEN 0 THEN ?1 ELSE unread END, why = ?2 \
                 WHERE task_id = ?3 AND number = ?4 AND state = ?5",
                params![now(), why, int(row, "task_id"), int(row, "number"), text(row, "state")],
            )
        });
        self.pull_says(int(row, "task_id"));
    }

    /// Keep what GitHub says of it, and say what is news.
    pub(super) fn pull_known(&self, row: &Value, p: &Pull) {
        let state = match p.is {
            Is::Open => "open",
            Is::Merged => "merged",
            Is::Closed => "closed",
        };
        let way = if p.queued { "queued" } else { p.in_the_way };
        let same = text(row, "state") == state
            && text(row, "way") == way
            && text(row, "there") == p.head
            && int(row, "unread") == 0;
        if same {
            return;
        }
        let kept = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET state = ?1, way = ?2, there = ?3, merged_as = ?4, ended_by = ?5, why = '', unread = 0 \
                 WHERE task_id = ?6 AND number = ?7 AND seen = ?8 AND state NOT IN ('sending', 'merged')",
                params![state, way, p.head, p.merged_as, p.by, int(row, "task_id"), p.number, text(row, "seen")],
            )
        });
        if !kept.is_ok_and(|n| n > 0) {
            return;
        }
        if text(row, "state") != state && p.is != Is::Open {
            let mut detail = json!({"number": p.number, "how": state, "url": row["url"]});
            if !p.by.is_empty() {
                detail["by"] = json!(p.by);
            }
            self.happened(
                "workroom",
                "task.pull_request_ended",
                &subject(int(row, "task_id")),
                detail,
            );
        }
        self.pull_says(int(row, "task_id"));
        self.line_changed();
    }

    /// Say in the task, and to the person, that its pull request does not go on without them: once.
    fn pull_says(&self, task_id: i64) {
        let Some(row) = self.pull_row(task_id) else {
            return;
        };
        if stands(&row) != Stands::Yours {
            return;
        }
        let (short, why) = words(&row);
        // Once for each commit that is there: the same thing in the way of newer work is news.
        let key = format!(
            "pull-{task_id}-{}-{}-{}-{}",
            int(&row, "number"),
            text(&row, "state"),
            if int(&row, "unread") > 0 {
                "unknown"
            } else {
                text(&row, "way")
            },
            text(&row, "sent")
        );
        let told = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM notices WHERE key = ?1",
                params![key.as_str()],
            )
        });
        if !matches!(told, Ok(None)) {
            return;
        }
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("{short}: pull request #{}. {why}.", int(&row, "number")), "warn": true}),
        );
        let title = self.row("tasks", task_id).unwrap_or(Value::Null);
        self.notice(notices::Notice {
            key,
            kind: "failed",
            task_id,
            room_id: 0,
            title: format!("{}: {short}", text(&title, "title")),
            body: format!("{why}."),
        });
    }

    // ------------------------------------------------------------------ merged there

    /// Bring what was merged online into the project here, one after the other, as the line of finished work would: not
    /// in a project that is paused, and not before the command after Finish of the one before has ended.
    fn pulls_land(&self, project: &Value) {
        let project_id = int(project, "id");
        for row in self.pull_rows(project_id) {
            if text(&row, "state") != "merged" || int(project, "archived_ts") != 0 {
                continue;
            }
            // Something else goes in now, or what went in last is not over: the next look comes soon.
            let Some(alone) = self.finish_begin(project_id) else {
                return;
            };
            if self.finish_stands(project_id).is_some() {
                return self.pull_held(&row);
            }
            people::by(people::of(&row), || self.pull_lands(&row, project));
            drop(alone);
            self.finish_soon();
        }
    }

    /// It is merged, and nothing goes into the project now. Where that is for a command after Finish that did not end
    /// well, it is the person's to say what comes of that, as for one that is next in the line.
    fn pull_held(&self, row: &Value) {
        let Ok(out) = self.finish_command(int(row, "project_id")) else {
            return;
        };
        let why = out.filter(|out| out.ended.is_some()).map(|out| {
            let words = self.finish_command_words(&out);
            let mut why = words.replacen("The line stands still: ", "", 1);
            why[..1].make_ascii_uppercase();
            why
        });
        let way = if why.is_some() { "line" } else { "" };
        if text(row, "way") == way {
            return;
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET way = ?1, why = ?2 WHERE task_id = ?3 AND state = 'merged'",
                params![way, why.unwrap_or_default(), int(row, "task_id")],
            )
        });
        self.pull_says(int(row, "task_id"));
        self.line_changed();
    }

    fn pull_lands(&self, row: &Value, project: &Value) {
        let (task_id, seen) = (int(row, "task_id"), text(row, "seen"));
        let _one_at_a_time = self.starting.of(task_id);
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let marked = task["state"] == TaskState::Merged;
        if TaskState::is_closed(&task) && !(marked && int(row, "landed") > 0) {
            let _ = self.pull_forget(task_id);
            return;
        }
        // Its agent works: what it does is not known yet, and it is not disturbed. Looked at again when it rests.
        if !marked && (task["state"] != TaskState::Idle || self.finish_busy(task_id).is_some()) {
            return;
        }
        if let Err(why) = self.pull_base_forward(row, project) {
            return self.pull_not_here(row, &why);
        }
        let wt = Path::new(text(&task, "worktree"));
        let merged_as = text(row, "merged_as");
        // Begun before a stop, its copy may be cleared by now.
        let cleared = int(row, "landed") > 0 && !worktree::is_worktree(wt);
        let head = if marked || cleared {
            seen.to_string()
        } else {
            worktree::head(wt).unwrap_or_default()
        };
        if !marked && !cleared && (head.is_empty() || worktree::merge_head(wt).is_some()) {
            return;
        }
        if head != seen {
            return self.pull_first_part(row, &task, merged_as);
        }
        // From here on a stop finds it begun, and nothing of it is done twice.
        let since = match int(row, "landed") {
            0 => now(),
            since => since,
        };
        let begun = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET landed = ?1 WHERE task_id = ?2 AND state = 'merged'",
                params![since, task_id],
            )
        });
        if !begun.is_ok_and(|n| n > 0) {
            return;
        }
        self.finish_cut_here("online-lands");
        let mut project = project.clone();
        let unread =
            !after_finish::commands(&project).is_empty() && self.pull_has_more(row, &project);
        if unread {
            for command in ["after_finish", "after_group"] {
                project[command] = json!("");
            }
        }
        if let Err(e) = self.went_in(
            &task,
            &project,
            seen,
            merged_as,
            &BTreeMap::new(),
            Some(since),
        ) {
            eprintln!(
                "workroom: what follows the finish of task {task_id}: {}",
                e.text
            );
            return self.pull_not_here(row, e.text.trim_end_matches('.'));
        }
        if unread {
            self.after_finish_not_run(
                task_id,
                "Others added to its pull request online, and nobody read that here. So the project's command after \
                 Finish did not run by itself. Look at what came in, then run it again.",
            );
        }
        self.finish_cut_here("online-landed");
        let done = self.db(|c| {
            let tx = db::write_tx(c)?;
            db::exec(
                &tx,
                "DELETE FROM pull_requests WHERE task_id = ?1",
                params![task_id],
            )?;
            // One of those that a command for all that was finished together is for.
            if !text(&project, "after_group").trim().is_empty() {
                db::exec(
                    &tx,
                    "INSERT OR REPLACE INTO finish_line (task_id, project_id, pos, since, run, state, seen, went, person_id) \
                     VALUES (?1, ?2, (SELECT COALESCE(MAX(pos), 0) + 1 FROM finish_line), ?3, ?3, 'in', ?4, ?5, ?6)",
                    params![task_id, int(&project, "id"), since, seen, now(), people::of(row)],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        });
        if done.is_ok() {
            self.finish_group_next_said(task_id);
        }
        self.line_changed();
    }

    /// The project here moves forward to its branch online, which has the merged work.
    fn pull_base_forward(&self, row: &Value, project: &Value) -> Result<(), String> {
        let (dir, base) = (Path::new(project.folder()), project.base_branch());
        let up = worktree::upstream_of(dir, base)
            .ok_or("it does not follow a branch online any more")?;
        let merged_as = text(row, "merged_as");
        let is_in = |of: &str| worktree::has_commit(dir, of, merged_as);
        if is_in(&format!("refs/heads/{base}")) {
            return Ok(());
        }
        worktree::fetch_upstream(dir, &up, FETCH)?;
        if !is_in(&up.tracking) {
            return Err(format!(
                "it was merged there into another branch than {}",
                up.short()
            ));
        }
        let moved = worktree::forward_or_landed(dir, base, &up)?;
        self.base_changed(
            int(row, "task_id"),
            int(project, "id"),
            base,
            &up.short(),
            &moved,
            "workroom",
        );
        Ok(())
    }

    /// Merged there, and not in the project here yet, for this reason: the person is told once, and it is tried again.
    fn pull_not_here(&self, row: &Value, why: &str) {
        let task_id = int(row, "task_id");
        let why = clip(why.trim(), 400).trim_end_matches('.').to_string();
        if text(row, "way") == "folder" && text(row, "why") == why {
            return;
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET way = 'folder', why = ?1 WHERE task_id = ?2 AND state = 'merged'",
                params![why, task_id],
            )
        });
        self.pull_says(task_id);
        self.line_changed();
    }

    /// What was sent is in, and the task went on since: what it has now is a change on top of that.
    fn pull_first_part(&self, row: &Value, task: &Value, merged_as: &str) {
        let (task_id, number) = (int(row, "task_id"), int(row, "number"));
        let wt = Path::new(text(task, "worktree"));
        let message =
            format!("Merge pull request #{number}, the first part of this task (Workroom)");
        let brought = worktree::bring_landed_in(wt, text(row, "seen"), merged_as, &message);
        let is_in = format!(
            "Pull request #{number} was merged online: that part of this task is in the project."
        );
        let text = match brought {
            Ok(Ok(head)) => {
                let kept = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                        params![merged_as, head, task_id],
                    )
                });
                if kept.is_err() {
                    return;
                }
                self.drop_task_lives(task_id);
                format!("{is_in} What came since is a new change on top of it: finish it when it is ready.")
            }
            _ => format!(
                "{is_in} What came since changes the same places: press Update to have the two combined, then finish it."
            ),
        };
        if self.pull_forget(task_id).is_err() {
            return;
        }
        self.emit(task_id, 0, "note", json!({ "text": text }));
        self.line_changed();
        if let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) {
            me.check_after_turn(task_id);
        }
    }

    /// Whether what was merged has commits of others that were not in what the person sent. The newest work of the
    /// project's own, brought in there with GitHub's button, is none.
    fn pull_has_more(&self, row: &Value, project: &Value) -> bool {
        let (there, sent) = (text(row, "there"), text(row, "sent"));
        if there == sent {
            return false;
        }
        let dir = Path::new(project.folder());
        let Some(up) = worktree::upstream_of(dir, project.base_branch()) else {
            return true;
        };
        // Its branch may be gone by now; GitHub keeps the commit under the pull request's own name.
        let name = format!("refs/pull/{}/head", int(row, "number"));
        let fetched = self.ci_run(
            dir,
            "git",
            &["fetch", "--no-tags", "--quiet", &up.remote, &name],
            crate::ask::MAX_ANSWER,
        );
        fetched.is_err()
            || worktree::has_more_than(dir, there, sent, text(row, "merged_as")).unwrap_or(true)
    }
}
