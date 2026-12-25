//! Finished work and a newer version online that changed the same things, each in its own way: git does not put the two
//! together, and neither goes on without the other. The newest version does not come in here (`base_remote.rs`), and what
//! was finished does not go in there. An agent combines them, when the person asks for it.
//!
//! - **Offered where it shows**: in the answer to "Get the newest version" (`api.clash.combine`), and in the task whose
//!   command after Finish ended while its work clashes with what is online by then ([`Engine::look_online_after`]).
//! - **By the finished task that changed one of these files last** ([`Engine::combiner`]): its agent knows that work best.
//!   It is taken up again, as by a message of the person's (`tasks::reopen`), from the project as it is, so all that was
//!   finished here is in its copy; the version online is merged into that, and its agent is asked about the files that
//!   clash, as at an update. Work that no task of this project's finished has no such agent, and nothing is offered.
//! - **Nothing of the project's changes meanwhile.** The person looks at the result and presses Finish, as with any
//!   work; discarded, all is as it was. Then the project has the newest version too (`worktree::merge`), and its command
//!   after Finish runs for it.
//! - A project that follows nothing online has none of this, and nothing is fetched where `base.check_remote` is off.
//!
//! Area: Finish.

use super::*;

/// A task whose work is in the project, and whose agent can combine the two versions.
pub(super) struct Combiner {
    pub task: i64,
    pub title: String,
    /// It is at it already, or has done it and waits to be finished.
    pub under_way: bool,
}

/// A project that follows a branch online, as it was found just now.
pub(super) struct Follows<'a> {
    pub project: i64,
    pub repo: &'a Path,
    pub base: &'a str,
    pub up: &'a worktree::Upstream,
}

/// Whether the task's copy at `wt`, or the merge in progress there, holds something of what is online that `base` lacks.
fn holds_online(repo: &Path, base: &str, wt: &Path) -> bool {
    [worktree::merge_head(wt), worktree::head(wt).ok()]
        .into_iter()
        .flatten()
        .any(|commit| worktree::online_in(repo, base, &commit).is_some())
}

impl Engine {
    /// The task whose Finish made this commit of the project's, where there is one. Of a task that was finished more than
    /// once its row has the last commit only: the others are known by their message.
    fn finished_by(&self, project_id: i64, commit: &str, message: &str) -> Option<rows::Task> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM seen_tasks WHERE project_id = ?1 AND (merge_sha = ?2 OR id = ?3) ORDER BY merge_sha = ?2 DESC LIMIT 1",
                params![project_id, commit, versions::finished_task(message).unwrap_or(0)],
            )
        });
        self.task(row.ok()??["id"].as_i64()?).ok()
    }

    /// Who can combine the work finished here with the version online, which both changed `files`: a task that is at it
    /// already, or else the one of `first`, or of all, that changed one of them last.
    pub(super) fn combiner(
        &self,
        at: &Follows,
        files: &[String],
        first: &[i64],
    ) -> Option<Combiner> {
        let made = |files: &[String]| -> Vec<rows::Task> {
            worktree::own_work_on(at.repo, at.base, at.up, files)
                .unwrap_or_default()
                .iter()
                .filter_map(|(commit, message)| self.finished_by(at.project, commit, message))
                .collect()
        };
        let closed = |t: &rows::Task| TaskState::parse(&t.state).is_some_and(TaskState::closed);
        let combiner = |t: &rows::Task, under_way| Combiner {
            task: t.id,
            title: subject_line(&t.title, 80),
            under_way,
        };
        let at_it = made(&[]).into_iter().find(|t| {
            !closed(t)
                && !t.worktree.is_empty()
                && holds_online(at.repo, at.base, Path::new(&t.worktree))
        });
        if let Some(t) = at_it {
            return Some(combiner(&t, true));
        }
        // One that was taken up again and has nothing of its own yet can as well: Workroom may have been stopped between
        // that and the merge, or the person wrote to it before they asked.
        let nothing_yet = |t: &rows::Task| {
            let wt = Path::new(&t.worktree);
            t.state == TaskState::Idle
                && !t.worktree.is_empty()
                && worktree::uncommitted(wt).is_ok_and(|n| n == 0)
                && worktree::head(wt)
                    .and_then(|head| worktree::commits_between(at.repo, at.base, &head))
                    .is_ok_and(|n| n == 0)
        };
        let mut can = made(files);
        can.retain(|t| (t.state == TaskState::Merged && !t.branch.is_empty()) || nothing_yet(t));
        can.iter()
            .find(|t| first.contains(&t.id))
            .or(can.first())
            .map(|t| combiner(t, false))
    }

    /// The person's yes to have the task `wanted` combine the two versions, which both changed `files`. What they are
    /// told of it.
    pub(super) fn combine_online(
        self: &Arc<Self>,
        at: &Follows,
        files: &[String],
        wanted: i64,
    ) -> R<String> {
        self.require_consent()?;
        let who = self.combiner(at, files, &[wanted]).ok_or_else(|| {
            no(
                409,
                "No finished task is there any more that could combine the two",
            )
        })?;
        if who.under_way {
            return Err(no(
                409,
                format!(
                    "The task \u{201c}{}\u{201d} combines the two already: look at it there",
                    who.title
                ),
            ));
        }
        if who.task != wanted {
            return Err(no(409, "This project changed meanwhile: look again"));
        }
        let online = worktree::online_tip(at.repo, at.up).map_err(|e| no(409, e))?;
        self.reopen(
            wanted,
            "Combine the work finished here with the newest version online",
        )?;
        self.join_online(at, wanted, &online)?;
        self.emit(
            wanted,
            0,
            "note",
            // `base_combines`: what the page offers for it is over.
            json!({"text": "This task is taken up again, to combine the work finished here with the newest version online. \
                    The project stays as it is until you press Finish.", "base_combines": true}),
        );
        // Its agent is asked about what clashes, as when an update waits for it.
        self.update(wanted, false)?;
        Ok(format!(
            "\u{201c}{}\u{201d} is taken up again: its agent combines the work finished here with the newest version. Look at \
             the result there, and press Finish when it is right. Until then nothing changes in the project.",
            who.title
        ))
    }

    /// Merge the version online into the copy of a task that was just taken up again. What clashes is left there.
    fn join_online(&self, at: &Follows, task_id: i64, online: &str) -> R<()> {
        let _one_at_a_time = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        if task["state"] != TaskState::Idle || self.running_session(task_id)?.is_some() {
            return Err(no(409, "this task is at work: wait for it, then ask again"));
        }
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let message = format!(
            "Merge {} into {} (Workroom)",
            at.up.short(),
            task["branch"].as_str().unwrap_or("")
        );
        let joined = worktree::merge_online_in(wt, online, &message).map_err(|e| no(409, e))?;
        self.drop_task_lives(task_id);
        let conflicts = match &joined {
            worktree::Updated::Conflicts(files) => files.clone(),
            _ => Vec::new(),
        };
        if let worktree::Updated::Merged(sha) = &joined {
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                    params![online, sha, task_id],
                )
            })?;
        }
        self.happened(
            "person",
            "task.update",
            &subject(task_id),
            json!({"base": at.base, "online": at.up.short(), "base_sha": online, "conflicts": conflicts}),
        );
        Ok(())
    }

    /// Whether the merge in progress in a task's copy is that of the version online, not of the project's own.
    pub(super) fn joins_online(&self, project: &Value, wt: &Path) -> bool {
        worktree::merge_head(wt).is_some_and(|theirs| {
            let repo = Path::new(project.folder());
            worktree::online_in(repo, project.base_branch(), &theirs).is_some()
        })
    }

    /// Whether the task's work has all of the version online: what is said of a newer one is not for it.
    pub(super) fn has_online(&self, task_id: i64, at: &Follows) -> bool {
        let work = self.task(task_id).map(|t| t.head_sha).unwrap_or_default();
        let has = worktree::online_in(at.repo, at.base, &work);
        has.is_some() && has == worktree::online_tip(at.repo, at.up).ok()
    }

    /// The command after Finish of `tasks` ended: where their work clashes with what is online by now, it says so on
    /// the page of the one whose agent can combine the two. On a thread of its own, as every look online.
    pub(super) fn look_online_after(&self, tasks: Vec<i64>) {
        let me = self.me.get().and_then(std::sync::Weak::upgrade);
        // A task's work in another project is not taken up again by itself.
        let tasks: Vec<i64> = tasks.into_iter().filter(|t| !self.is_part(*t)).collect();
        let (Some(me), Some(first)) = (me, tasks.first()) else {
            return;
        };
        let project = self.task(*first).and_then(|t| self.project(t.project_id));
        let Ok(project) = project else {
            return;
        };
        if !Self::looks_online(&project) {
            return;
        }
        std::thread::spawn(move || me.look_online_after_now(&project, &tasks));
    }

    fn look_online_after_now(&self, project: &rows::Project, tasks: &[i64]) {
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        let Some(up) = worktree::upstream_of(repo, base) else {
            return;
        };
        let at = Follows {
            project: project.id,
            repo,
            base,
            up: &up,
        };
        // Quiet where it cannot be told: the next look at the newest version says why.
        if base_remote::fetch(repo, &up).is_err() {
            return;
        }
        let behind = worktree::behind_upstream(repo, base, &up).unwrap_or(0);
        if behind == 0 || base_remote::new_online(repo, base, &up, behind).is_none() {
            return;
        }
        let files = worktree::clashes_online(repo, base, &up).unwrap_or_default();
        if files.is_empty() {
            return;
        }
        let Some(who) = self.combiner(&at, &files, tasks) else {
            return;
        };
        if who.under_way || !tasks.contains(&who.task) {
            return;
        }
        let upstream = up.short();
        self.emit(
            who.task,
            0,
            "note",
            json!({"text": format!(
                    "A newer version of this project is online, and it changed the same {} as the work finished here, in \
                     its own way: {}. The two have to be combined before they fit together.",
                    if files.len() == 1 { "file" } else { "files" },
                    base_remote::some_of(&files)),
                "output": base_remote::behind_git_words(base, &upstream, behind, None), "warn": true,
                "base_behind": {"project": project.id, "task": who.task, "base": base, "upstream": upstream, "behind": behind,
                    "clash": files}}),
        );
    }
}
