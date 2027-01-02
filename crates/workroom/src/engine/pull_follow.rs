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
//! - **Merged without all of what was sent**, as when somebody pressed Merge just before more of it came, or set its branch
//!   back: the task stays open with the rest, and the person is told. A task is finished only when what was merged has
//!   all of what they sent (`worktree::last_merged`).
//! - **More in it than was sent**: others added commits online. They are in, as whoever merged it wanted. But nobody read
//!   them here, so the project's command after Finish does not run by itself then.
//! - **Closed there, or in need of the person** (a clash, a failed check, a change somebody asked for): the task says so,
//!   and the person is told once. A failed check on the very commit that was sent goes to the task's agent first, where
//!   the project lets one that fails at Finish go back (`pull_failed.rs`).
//! - **Only a person's merge is missing**, for a file that the project keeps for one (`pull_files.rs`): once its checks
//!   there are over it is the person's, and they are told once, where to merge it.
//!
//! What GitHub says of names and reasons is shown as text, and Workroom sends it to no agent, the task's coordinator
//! neither. It stands in the task's conversation, which other agents of the project can read (`session_reading.rs`). What
//! an agent is sent is the failed jobs' own lines, marked as text and no instructions, and nothing else from there: no
//! comment, review, title or name. That is what it gets of a check in the project's CI (`check_ci.rs`), and for the same
//! reason: the jobs ran on the commit that Workroom sent, which is this agent's own work.
//!
//! Area: Finish.

use super::finish_pull::{earlier, repo_of, words, FETCH};
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::{over, stands, unknown, Stands, ELSEWHERE};
use super::*;
use std::time::Instant;

/// Where a reason from GitHub stood, for an agent.
pub(super) const TASK_SAYS: &str = "the task says why";

/// A pull request's row as a coordinator may hear of it ([`words`]): without the names and reasons from there, of who
/// ended it, of the checks that failed, and of why something did not go.
pub(super) fn without_names(mut row: Value) -> Value {
    let failed = super::pull_stands::kept(&row);
    row["failed"] = json!("");
    if failed.is_object() {
        let mut bare =
            json!({"of": failed["of"], "given": failed["given"], "names": "the task says which"});
        if failed["cancelled"].is_string() && failed["joins"] != true {
            bare["cancelled"] = json!("the task says which");
        }
        if !text(&failed, "left").is_empty() {
            bare["left"] = json!(TASK_SAYS);
        }
        // That it runs once more there, and whether that has ended: how many failed, not which.
        if let Some(names) = failed["again"]["failed"].as_array() {
            bare["again"] = json!({"runs": [], "old": [], "failed": vec![""; names.len()]});
        }
        for ended in ["output", "passed"] {
            if !failed[ended].is_null() {
                bare[ended] = json!(true);
            }
        }
        row["failed"] = json!(bare.to_string());
    }
    row["ended_by"] = json!("");
    if text(&row, "state") == "open" || text(&row, "way") == "folder" {
        for key in ["why", "rules_why"] {
            row[key] = json!(TASK_SAYS);
        }
    }
    row
}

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

/// Why the work of a merged pull request is not in the project here.
enum NotHere {
    /// It is not in the branch online that it was sent for.
    Elsewhere,
    Because(String),
}

/// What of a task's work came in when its pull request was merged.
struct CameIn {
    /// The commit of the task it was made from; empty where nothing of it is known to have come in.
    seen: String,
    /// All that was sent came in.
    all: bool,
}

/// How long until these are asked about again.
fn every(rows: &[Value]) -> Duration {
    if let Some(ms) = crate::test_hooks::number(test_hook!("WORKROOM_TEST_PULL_LOOK_MS")) {
        return Duration::from_millis(ms);
    }
    if rows
        .iter()
        .any(|r| text(r, "state") == "merged" && !over(r))
    {
        return NOT_IN_YET;
    }
    // Told lately, or to be told: whether GitHub took it, and it may be merged at once.
    let told = |r: &Value| {
        let since = now() - int(r, "rules_at");
        let wanted = text(r, "rules") == pull_rules::ON;
        let open = text(r, "state") == "open" && !text(r, "rules").is_empty();
        open && (since < 60 || since < LATELY && wanted != (text(r, "armed") == text(r, "sent")))
    };
    if rows.iter().any(told) {
        return NOT_IN_YET;
    }
    // What others add to one that GitHub merges by itself has to be seen soon.
    let lately = rows.iter().any(|r| {
        now() - int(r, "since") < LATELY
            || text(r, "state") == "open" && text(r, "rules") == pull_rules::ON
    });
    Duration::from_secs(if lately { 60 } else { 300 })
}

/// How long a merge may take to be in what a fetch gets, once GitHub says it is there.
const A_MOMENT: Duration = Duration::from_secs(2);

/// A look at a project's pull requests: one at a time, or the answer of an earlier one could be kept over a later one's.
pub(super) struct Looking {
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
            if waits {
                continue;
            }
            let Some(looking) = me.pulls_looking(project_id) else {
                continue;
            };
            let _ = std::thread::Builder::new()
                .name("pull-requests".into())
                .spawn(move || {
                    let engine = looking.engine.clone();
                    let began = Instant::now();
                    engine.pulls_walk(project_id);
                    let wait = every(&engine.pull_rows(project_id));
                    let mut next = lock(&engine.pulls.next);
                    // Asked for meanwhile, it is looked at again: this look may have heard from GitHub before that.
                    if next.get(&project_id).is_none_or(|at| *at < began) {
                        next.insert(project_id, Instant::now() + wait);
                    }
                });
        }
    }

    /// The project's are looked at from now until this is dropped; None while somebody else does.
    pub(super) fn pulls_looking(self: &Arc<Self>, project_id: i64) -> Option<Looking> {
        lock(&self.pulls.looking)
            .insert(project_id)
            .then(|| Looking {
                engine: Arc::clone(self),
                project_id,
            })
    }

    /// The project's are looked at with the clock's next look.
    pub(super) fn pull_look_now(&self, project_id: i64) {
        lock(&self.pulls.next).insert(project_id, Instant::now());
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
        let mut rows = self.pull_rows(project_id);
        // Sent by an earlier Workroom, which did not keep who merges it: looked up once.
        for r in rows.iter_mut().filter(|r| {
            let open = text(r, "state") == "open" && r["at"] == r["seen"];
            open && r["person_merges"].is_null() && !pull_rules::is_told(r)
        }) {
            let (id, held) = (
                int(r, "task_id"),
                json!(self.held_files(int(r, "task_id"), &project)),
            );
            let sql =
                "UPDATE pull_requests SET person_merges = ?1 WHERE task_id = ?2 AND sent = ?3";
            self.save_may_lose(
                &format!("which files of task {id}'s pull request wait for a person"),
                |c| db::exec(c, sql, params![held.as_str(), id, text(r, "sent")]).map(|_| ()),
            );
            r["person_merges"] = held;
        }
        self.pulls_renamed(&mut rows, &project);
        let mut of: Vec<(Repo, Vec<&Value>)> = Vec::new();
        for r in rows.iter().filter(|r| text(r, "state") != "merged") {
            let Some(repo) = repo_of(r, &project) else {
                continue;
            };
            match of.iter_mut().find(|(at, _)| *at == repo) {
                Some((_, its)) => its.push(r),
                None => of.push((repo, vec![r])),
            }
        }
        for (repo, its) in of {
            let numbers: Vec<i64> = its.iter().map(|r| int(r, "number")).collect();
            // Of one that a person merges too: they may have GitHub do it there.
            let rules = its
                .iter()
                .any(|r| pull_rules::is_told(r) || !text(r, "person_merges").is_empty());
            match self.pulls_look(Path::new(project.folder()), &repo, &numbers, rules) {
                Ok(found) => {
                    let mut stood = Vec::new();
                    for r in its {
                        match found.get(&int(r, "number")) {
                            Some(p) => {
                                let (now, p) = match pull_rules::is_told(r) {
                                    true => self.pull_rule(&project, &repo, r, p),
                                    false => (r.clone(), p.clone()),
                                };
                                self.pull_known(&now, &self.pull_failed(&project, &repo, &now, &p));
                                if !pull_rules::is_told(r) {
                                    continue;
                                }
                                stood.extend(self.pull_row(int(r, "task_id")));
                            }
                            None => self.pull_unknown(r, "GitHub does not find it any more"),
                        }
                    }
                    self.pulls_bring_up(&project, &repo, &stood, &found);
                }
                Err(why) => its.iter().for_each(|r| self.pull_unknown(r, &why)),
            }
        }
        self.pulls_land(&project);
    }

    /// GitHub could not be asked about it: since when is kept, and after a day the person is told.
    fn pull_unknown(&self, row: &Value, why: &str) {
        let why = clip(why.lines().last().unwrap_or("").trim(), 200);
        self.save_once(
            &format!(
                "that task {}'s pull request could not be read",
                int(row, "task_id")
            ),
            |c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET unread = CASE unread WHEN 0 THEN ?1 ELSE unread END, why = ?2 \
                     WHERE task_id = ?3 AND number = ?4 AND state = ?5",
                    params![now(), why, int(row, "task_id"), int(row, "number"), text(row, "state")],
                )
                .map(|_| ())
            },
        );
        self.pull_says(int(row, "task_id"));
    }

    /// Keep what GitHub says of it, and say what is news.
    pub(super) fn pull_known(&self, row: &Value, p: &Pull) {
        // Without the commit nothing can be brought in: it is asked for again.
        if p.is == Is::Merged && p.merged_as.is_empty() {
            return self.pull_unknown(
                row,
                "it was merged, and GitHub does not say as which commit",
            );
        }
        let state = match p.is {
            Is::Open => "open",
            Is::Merged => "merged",
            Is::Closed => "closed",
        };
        let way = pull_rules::way_of(row, p);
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
    pub(super) fn pull_says(&self, task_id: i64) {
        let Some(row) = self.pull_row(task_id) else {
            return;
        };
        if stands(&row) != Stands::Yours {
            return;
        }
        // They wrote to its agent themselves: its place says what that did.
        if text(&row, "way") == pull_rules::OFF_WAY && text(&row, "rules") == pull_rules::HELD {
            return;
        }
        // Its agent was given the check that failed: the end of that turn tells them.
        let still =
            text(&row, "way") == pull_rules::OFF_WAY && text(&row, "rules") == pull_rules::STILL;
        if (text(&row, "way") == "check" || still) && pull_stands::kept(&row)["given"] == true {
            return;
        }
        let (short, why) = words(&row);
        // One look that failed is no news: what was known before it holds for a day.
        let way = if unknown(&row) {
            "unknown"
        } else {
            text(&row, "way")
        };
        // Once for each commit that is there: the same thing in the way of newer work is news.
        let key = format!(
            "pull-{task_id}-{}-{}-{way}-{}",
            int(&row, "number"),
            text(&row, "state"),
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
        // Nothing went wrong with one that waits for a person to merge it: they are told where.
        let theirs = way == pull_rules::PERSON;
        let (said, body) = if theirs {
            let body = format!("{why}: {}", text(&row, "url"));
            (format!("{short}. {body}"), body)
        } else {
            let number = int(&row, "number");
            let said = format!("{short}: pull request #{number}. {why}.");
            (said, format!("{why}."))
        };
        self.emit(task_id, 0, "note", json!({"text": said, "warn": !theirs}));
        let title = self.row("tasks", task_id).unwrap_or(Value::Null);
        let notice = notices::Notice {
            key,
            kind: if theirs { "ready" } else { "failed" },
            task_id,
            room_id: 0,
            title: format!("{}: {short}", text(&title, "title")),
            body,
        };
        // The task's coordinator is an agent: it hears the same without the names and reasons from there.
        let (short, why) = words(&without_names(row));
        self.notice_told(notice, &format!("{short} ({why}.)"));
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
            // One whose command after Finish has begun is in: only its row is left from a stop, and that waits for nothing,
            // least of all for its own command.
            let landed = int(&row, "landed");
            let is_in = landed > 0 && self.after_finish_began(int(&row, "task_id"), landed);
            if !is_in && self.finish_stands(project_id).is_some() {
                // One that is not to come in now anyway keeps what it says.
                if over(&row) {
                    continue;
                }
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
        self.save_once(
            &format!(
                "why task {}'s merged pull request waits",
                int(row, "task_id")
            ),
            |c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET way = ?1, why = ?2 WHERE task_id = ?3 AND state = 'merged'",
                    params![way, why.as_deref().unwrap_or(""), int(row, "task_id")],
                )
                .map(|_| ())
            },
        );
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
        match self.pull_base_forward(row, project) {
            Ok(()) => {}
            Err(NotHere::Because(why)) => return self.pull_not_here(row, "folder", &why),
            Err(NotHere::Elsewhere) => return self.pull_not_here(row, ELSEWHERE, ""),
        }
        let wt = Path::new(text(&task, "worktree"));
        let merged_as = text(row, "merged_as");
        // Begun before a stop, its copy may be cleared by now.
        let cleared = int(row, "landed") > 0 && !worktree::is_worktree(wt);
        let mut head = if marked || cleared {
            seen.to_string()
        } else {
            worktree::head(wt).unwrap_or_default()
        };
        if !marked && !cleared {
            if head.is_empty() || worktree::merge_head(wt).is_some() {
                return;
            }
            // Its work in other projects came after what was sent: named, it is seen that the task moved on.
            match self.name_parts(task_id, wt) {
                Ok(None) => {}
                Ok(Some(now)) => head = now,
                Err(e) => return self.pull_not_here(row, "folder", &e.text),
            }
        }
        // Once it began to go in, that was found out.
        if int(row, "landed") == 0 {
            let came = match self.pull_came_in(row, project) {
                Ok(came) => came,
                Err(why) => return self.pull_not_here(row, "folder", &why),
            };
            if !came.all || head != seen {
                return self.pull_first_part(row, &task, merged_as, &came);
            }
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
            return self.pull_not_here(row, "folder", e.text.trim_end_matches('.'));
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
    fn pull_base_forward(&self, row: &Value, project: &Value) -> Result<(), NotHere> {
        let (dir, base) = (Path::new(project.folder()), project.base_branch());
        let up = worktree::upstream_of(dir, base).ok_or_else(|| {
            NotHere::Because("it does not follow a branch online any more".into())
        })?;
        let merged_as = text(row, "merged_as");
        let is_in = |of: &str| worktree::has_commit(dir, of, merged_as);
        if is_in(&format!("refs/heads/{base}")) {
            return Ok(());
        }
        let fetched = || worktree::fetch_upstream(dir, &up, FETCH).map_err(NotHere::Because);
        fetched()?;
        if !is_in(&up.tracking) && text(row, "way") != ELSEWHERE {
            // GitHub may say that it is merged a moment before a fetch has it.
            std::thread::sleep(A_MOMENT);
            fetched()?;
        }
        if !is_in(&up.tracking) {
            return Err(NotHere::Elsewhere);
        }
        let moved = worktree::forward_or_landed(dir, base, &up).map_err(NotHere::Because)?;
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
    fn pull_not_here(&self, row: &Value, way: &str, why: &str) {
        let task_id = int(row, "task_id");
        let why = clip(why.trim(), 400).trim_end_matches('.').to_string();
        if text(row, "way") == way && text(row, "why") == why {
            return;
        }
        self.save_once(
            &format!("why task {task_id}'s merged pull request is not in the project"),
            |c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET way = ?1, why = ?2 WHERE task_id = ?3 AND state = 'merged'",
                    params![way, why, task_id],
                )
                .map(|_| ())
            },
        );
        self.pull_says(task_id);
        self.line_changed();
    }

    /// What was sent, or an earlier part of it, is in, and the task has more: what it has now is a change on top of that.
    fn pull_first_part(&self, row: &Value, task: &Value, merged_as: &str, came: &CameIn) {
        let (task_id, number) = (int(row, "task_id"), int(row, "number"));
        let wt = Path::new(text(task, "worktree"));
        // Somebody may write into its copy by hand now.
        let kept = self.save_rest(
            task_id,
            wt,
            "work not yet committed, as an earlier part was merged",
        );
        match kept {
            Ok(None) => {}
            Ok(Some(head)) => {
                self.save_once(
                    &format!("the newest commit of task {task_id} after a partial merge"),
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
            Err(why) => return self.pull_not_here(row, "folder", &why),
        }
        let message =
            format!("Merge pull request #{number}, the first part of this task (Workroom)");
        let brought = if came.seen.is_empty() {
            None
        } else {
            match worktree::bring_landed_in(wt, &came.seen, merged_as, &message) {
                Ok(Ok(head)) => Some(head),
                Ok(Err(_)) => None,
                Err(why) => return self.pull_not_here(row, "folder", &why),
            }
        };
        if let Some(head) = &brought {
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
            // Its new commit names the work in other projects again. Where that fails, its Finish does it, or says why.
            let _ = self.name_parts(task_id, wt);
            self.drop_task_lives(task_id);
        }
        let is_in = match (came.all, came.seen.is_empty()) {
            (true, _) => format!("Pull request #{number} was merged online: that part of this task is in the project."),
            (false, false) => format!(
                "Pull request #{number} was merged online without the last of what you sent: only an earlier part of this \
                 task is in the project."
            ),
            (false, true) => format!(
                "Pull request #{number} was merged online, but its branch had been changed there and did not have what you \
                 sent."
            ),
        };
        let rest = match (&brought, came.all) {
            (Some(_), true) => "What came since is a new change on top of it: finish it when it is ready.",
            (Some(_), false) => "The rest is a new change on top of it: look at it, and finish it again if it is still wanted.",
            (None, _) if came.seen.is_empty() => {
                "This task still has all of its work: press Update to have it combined with what is in the project now, look \
                 at the result, then finish it again or discard it."
            }
            (None, true) => {
                "What came since changes the same places: press Update to have the two combined, then finish it."
            }
            (None, false) => {
                "The rest changes the same places: press Update to have the two combined, then finish it again if it is \
                 still wanted."
            }
        };
        // What a check there kept out is in now; a later Finish that did not go in is still owed.
        let _ = match came.all {
            false => self.db(|c| {
                let why = "it was merged online without all of what was sent";
                finish_line::kept_out(c, task_id, why, "")
            }),
            true => self.db(|c| {
                let sql = "UPDATE tasks SET kept_out = '' WHERE id = ?1 AND kept_out != '' \
                           AND json_extract(kept_out, '$.head') = ?2";
                db::exec(c, sql, params![task_id, text(row, "seen")]).map(|_| ())
            }),
        };
        if self.pull_forget(task_id).is_err() {
            return;
        }
        let words = format!("{is_in} {rest}");
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": words, "warn": !came.all}),
        );
        // They sent it, and count it as done.
        if !came.all {
            self.notice(notices::Notice {
                key: format!("pull-part-{task_id}-{number}"),
                kind: "failed",
                task_id,
                room_id: 0,
                title: format!("{}: not all of it was merged", text(task, "title")),
                body: words,
            });
        }
        self.line_changed();
        if let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) {
            me.check_after_turn(task_id);
        }
    }

    /// What of the task's work was merged. Its branch may have been behind what the person sent: merged a moment before
    /// more came, or set back.
    fn pull_came_in(&self, row: &Value, project: &Value) -> Result<CameIn, String> {
        let (there, seen) = (text(row, "there"), text(row, "seen"));
        if there != text(row, "sent") {
            self.pull_fetch(row, project).map_err(|e| {
                format!(
                    "what was merged could not be fetched ({})",
                    e.lines().last().unwrap_or("").trim()
                )
            })?;
        }
        let mut parts = earlier(row);
        parts.push((seen.into(), text(row, "sent").into()));
        let sent: Vec<&str> = parts.iter().map(|(_, sent)| sent.as_str()).collect();
        let last = worktree::last_merged(
            Path::new(project.folder()),
            &sent,
            there,
            text(row, "merged_as"),
        )?;
        Ok(CameIn {
            seen: last.map_or(String::new(), |n| parts[n].0.clone()),
            all: last == Some(parts.len() - 1),
        })
    }

    /// Get the commit the pull request's branch was at. The branch may be gone by now; GitHub keeps the commit under the
    /// pull request's own name.
    fn pull_fetch(&self, row: &Value, project: &Value) -> Result<(), String> {
        let dir = Path::new(project.folder());
        let up = worktree::upstream_of(dir, project.base_branch())
            .ok_or("the project does not follow a branch online any more")?;
        let name = format!("refs/pull/{}/head", int(row, "number"));
        let args = ["fetch", "--no-tags", "--quiet", &up.remote, &name];
        self.ci_run(dir, "git", &args, crate::ask::MAX_ANSWER)
            .map(|_| ())
    }

    /// Whether what was merged has something of others that was not in what the person sent. The newest work of the
    /// project's own, brought in there with GitHub's button, is nothing.
    fn pull_has_more(&self, row: &Value, project: &Value) -> bool {
        let (there, sent) = (text(row, "there"), text(row, "sent"));
        if there == sent {
            return false;
        }
        let dir = Path::new(project.folder());
        self.pull_fetch(row, project).is_err()
            || worktree::has_more_than(dir, there, sent, &format!("{}^1", text(row, "merged_as")))
                .unwrap_or(true)
    }

    /// The same of one that is open, against its base online. Nothing where that cannot be read now.
    pub(super) fn pull_added(&self, row: &Value, project: &Value) -> Option<bool> {
        let dir = Path::new(project.folder());
        let up = worktree::upstream_of(dir, project.base_branch())?;
        worktree::fetch_upstream(dir, &up, FETCH).ok()?;
        self.pull_fetch(row, project).ok()?;
        worktree::has_more_than(dir, text(row, "there"), text(row, "sent"), &up.tracking).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_was_merged_elsewhere_is_asked_about_as_seldom_as_one_that_is_open() {
        let of = |state: &str, way: &str, since: i64| {
            every(&[json!({"state": state, "way": way, "since": since})]).as_secs()
        };
        assert_eq!(of("merged", "", 0), NOT_IN_YET.as_secs());
        assert_eq!((of("merged", ELSEWHERE, 0), of("open", "", 0)), (300, 300));
        assert_eq!(of("open", "", now()), 60);
    }
}
