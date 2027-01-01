//! Finish of a task that changes several projects: all of it goes in, or nothing does.
//!
//! - **Tried first.** Before anything goes in, the work in each project is put together with that project as it is now, in
//!   a folder aside (`worktree::join`). Where one of them does not fit, none goes in: what clashes goes to the task's agent
//!   to combine, as with one project.
//! - **Then one after the other**, the other projects first, by their numbers, and the task's own last. So a task whose work
//!   is only half in is not finished yet: it says what is in, and a Finish puts in the rest. That is only so when somebody
//!   changed a project in between, or Workroom was stopped there. Nothing is ever taken back out of a project.
//! - **In each other project** the work has a row of its own in that project's line (`finish_line.rs`) while it goes in, and
//!   until its command after Finish has ended. What a restart, a fault and a cut finish need is what any task's need. It
//!   never waits there for a turn: the task waits in its own project's line, for all of them.
//! - **The lines of the other projects are held** meanwhile. A line waits only for one of a higher number, and lets go
//!   where a lower one is busy, so two tasks that each change the other's project never wait for each other.
//!
//! What the person looked at is one commit, which names those of the other projects (`parts_heads.rs`).
//!
//! Area: Finish.

use super::finish_line::{Landed, Moving};
use super::made::MadeFiles;
use super::*;

/// A project beside the task's own that its work goes into.
struct Along {
    part: Value,
    other: Value,
    /// The commit of the work there.
    head: String,
}

impl Along {
    fn id(&self) -> i64 {
        self.part["id"].as_i64().unwrap_or(0)
    }

    fn name(&self) -> &str {
        self.other["name"].as_str().unwrap_or("")
    }

    /// What was refused there, by the project's name.
    fn says(&self, e: Refusal) -> Refusal {
        Refusal {
            text: format!("In the project {:?}: {}", self.name(), e.text),
            ..e
        }
    }
}

impl Engine {
    /// The other projects the task's work goes into, in the order of their numbers.
    fn along(&self, task_id: i64) -> R<Vec<Along>> {
        self.parts_with_work(task_id)?
            .into_iter()
            .map(|(part, head)| {
                let other = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
                Ok(Along { part, other, head })
            })
            .collect()
    }

    /// Refuse a Finish whose work goes into a project that this one's tasks may not change any more: what a person
    /// allowed when the task was made is asked again at the last moment. What is in already stays. And one that would go
    /// into a project past what was chosen for it ([`Engine::parts_not_online`]).
    pub(super) fn parts_still_allowed(&self, task_id: i64, project_id: i64) -> R<()> {
        let along = self.along(task_id)?;
        self.still_allowed(project_id, along.iter().map(|a| &a.other), "Not finished")?;
        let project = self.row("projects", project_id)?;
        match self.parts_not_online(task_id, &project)? {
            Some(why) => Err(no(409, format!("Not finished: {why}"))),
            None => Ok(()),
        }
    }

    /// Why the work of a task that changed several projects cannot go in: the finished work of one of them goes online,
    /// as a pull request (`finish_pull.rs`). Several cannot be merged as one there, so it goes in nowhere until the
    /// person says how. `project` is the task's own.
    pub(super) fn parts_not_online(&self, task_id: i64, project: &Value) -> R<Option<String>> {
        let along = self.along(task_id)?;
        let Some(first) = along.first() else {
            return Ok(None);
        };
        let all = || std::iter::once(project).chain(along.iter().map(|a| &a.other));
        let to_do = match all().find(|p| finish_pull::goes_online(p)) {
            Some(p) => format!(
                "In the settings of {:?}, under \"How finished work goes in\", choose \"It goes into the project\"",
                p["name"].as_str().unwrap_or("")
            ),
            // Its own pull request is still open, from before it changed another project.
            None if self.pull_goes(task_id, project) => "Take its pull request back".to_string(),
            None => return Ok(None),
        };
        Ok(Some(format!(
            "this task also changed the project {:?}, and work in several projects can't go in through a pull request \
             yet. {to_do}, then finish it again.",
            first.name()
        )))
    }

    /// Whose conversation something about this row of `tasks` is said in: a part's is its task's.
    pub(super) fn told_in(&self, task_id: i64) -> i64 {
        match self.task(task_id) {
            Ok(t) if t.part_of != 0 => t.part_of,
            _ => task_id,
        }
    }

    /// Why the task can't go in now for the sake of another project that it changes, to follow "In line to finish: ".
    pub(super) fn parts_wait(&self, task_id: i64) -> Option<String> {
        let along = match self.along(task_id) {
            Ok(along) => along,
            Err(e) => return Some(format!("waits: {}", e.text)),
        };
        along.iter().find_map(|a| {
            let waits = self
                .finish_row(a.id())
                .is_some_and(|r| r["state"] != "in")
                .then(|| "what went in there before is not done yet".to_string());
            let why = waits.or_else(|| self.finish_stands(a.other["id"].as_i64().unwrap_or(0)))?;
            Some(format!("waits for the project {}: {why}", a.name()))
        })
    }

    /// Hold the lines of the other projects the task's work goes into. None: one is busy, and is asked for again with the
    /// next look. `project_id` is the task's own, whose line the caller holds.
    pub(super) fn finish_beside(&self, task_id: i64, project_id: i64) -> Option<Vec<Moving>> {
        let mut held = Vec::new();
        for a in self.along(task_id).ok()? {
            let other = a.other["id"].as_i64().unwrap_or(0);
            let one = if other > project_id {
                self.finish_alone(other).ok()
            } else if self.finish_is_free(other) {
                self.finish_begin(other)
            } else {
                None
            };
            held.push(one?);
        }
        Some(held)
    }

    /// What of the person's is in the way of the work in another project, if anything.
    pub(super) fn finish_way_beside(&self, task_id: i64, again: &str) -> R<Option<String>> {
        for a in self.along(task_id)? {
            let (folder, base) = (Path::new(a.other.folder()), a.other.base_branch());
            let half = self.finish_half_left(&a.other);
            let why = if let Some(what) = finish_line::folder_away(&a.other) {
                Some(what)
            } else if let Some(half) = half {
                Some(self.finish_half_words(&half, &a.part, &a.other))
            } else if kept::is_kept(&a.other) {
                worktree::takes_a_keep(folder, base, &a.head, again).err()
            } else {
                let was = a.part["base_sha"].as_str().unwrap_or("");
                match worktree::takes_a_finish(folder, base, was, &a.head, again) {
                    Err(worktree::NotMerged::Other(why)) => Some(why),
                    Err(worktree::NotMerged::Clash(_)) | Ok(()) => None,
                }
            };
            if let Some(why) = why {
                return Ok(Some(format!("in the project {}, {why}", a.name())));
            }
        }
        Ok(None)
    }

    /// Put the work in the other projects into them, once it is known that all of it fits, that in the task's own project
    /// too. `seen` and `choices` are the person's Finish of the task. The caller holds every line.
    pub(super) fn parts_go_in(
        &self,
        task_id: i64,
        project: &Value,
        seen: &str,
        choices: Option<&Value>,
    ) -> R<()> {
        let along = self.along(task_id)?;
        if along.is_empty() {
            return Ok(());
        }
        let task = {
            let _gate = self.starting.of(task_id);
            self.ready_to_finish(task_id, seen)?.0
        };
        let given = choices.is_some_and(|c| !c.is_null());
        if given && !kept::is_kept(project) {
            return Err(no(
                400,
                "`choices` is only for a plain folder whose history Workroom keeps",
            ));
        }
        for a in &along {
            let newest = self.base_up_first(a.id(), &a.other, base_remote::Look::Finish);
            if let Some(note) = newest.filter(|n| !n.is_null()) {
                self.emit(task_id, 0, "note", note);
            }
        }
        if let Some(why) = self.finish_way_beside(task_id, "finish again")? {
            return Err(no(409, format!("Not finished: {why}")));
        }
        self.own_fits(&task, project, seen, choices)?;
        for a in &along {
            self.save_kept(&a.other, &format!("task {task_id}'s work was kept"))?;
            let clash = self.clash_of(&a.part, &a.other, &a.head, &BTreeMap::new(), &[])?;
            if !clash.is_empty() {
                return Err(self.part_clashes(a, clash));
            }
        }
        // The sandboxes hold copies of worktrees that go now.
        self.drop_task_lives(task_id);
        for a in &along {
            self.part_goes_in(&task, a).map_err(|e| a.says(e))?;
        }
        Ok(())
    }

    /// Refuse, as its Finish would, where the task's work does not fit into its own project.
    fn own_fits(&self, task: &Value, project: &Value, seen: &str, given: Option<&Value>) -> R<()> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        self.save_kept(project, &format!("task {task_id}'s work was kept"))?;
        let made = MadeFiles::of(project).map_or(Vec::new(), |m| m.files);
        let base = project.base_branch();
        if kept::is_kept(project) {
            let choices = self.choices_at_finish(task, project, seen, given)?;
            let clash = self.clash_of(task, project, seen, &choices, &made)?;
            if clash.is_empty() {
                return Ok(());
            }
            let why = worktree::KeepRefused::BothChanged(clash);
            return Err(self.keep_refused(why, task, project, seen));
        }
        let was = task["base_sha"].as_str().unwrap_or("");
        worktree::takes_a_finish(Path::new(project.folder()), base, was, seen, "finish again")
            .map_err(|e| no(409, e.words("the task", base)))?;
        let clash = self.clash_of(task, project, seen, &BTreeMap::new(), &made)?;
        if clash.is_empty() {
            return Ok(());
        }
        let files: Vec<String> = clash.into_iter().map(|c| c.file).collect();
        let who = self.who_changed_at_finish(task, project, seen, &files);
        Err(tasks::combine_first(base, &files, false, &who))
    }

    /// The files in which the work `head` of a row of `tasks` clashes with its project as it is now, tried by git itself
    /// in a folder aside.
    fn clash_of(
        &self,
        row: &Value,
        project: &Value,
        head: &str,
        choices: &BTreeMap<String, worktree::Choice>,
        made: &[String],
    ) -> R<Vec<worktree::Clash>> {
        let repo = Path::new(project.folder());
        let base = project.base_branch();
        let tip = worktree::head_of(repo, base).map_err(|e| no(409, e))?;
        let top = self.home.join("made");
        crate::fsutil::private_dir(&top).map_err(|e| no(500, e))?;
        let dir = top.join(format!("fits-t{}", row["id"]));
        worktree::drop_join(repo, &dir);
        let sides = worktree::Sides {
            repo,
            was: row["base_sha"].as_str().unwrap_or(""),
            base,
            tip: &tip,
            work: head,
            made,
        };
        let how = match kept::is_kept(project) {
            true => worktree::Join::Keep,
            false => worktree::Join::Finish,
        };
        let joined = worktree::join(&sides, how, &dir, &[], choices);
        worktree::drop_join(repo, &dir);
        match joined.map_err(|e| no(409, e))? {
            worktree::Joined::Clash(files) => Ok(files),
            worktree::Joined::Ready(_) => Ok(Vec::new()),
        }
    }

    /// Nothing went in, as the work in another project clashes with newer work there.
    fn part_clashes(&self, a: &Along, clash: Vec<worktree::Clash>) -> Refusal {
        let files: Vec<String> = clash.into_iter().map(|c| c.file).collect();
        let who = self.who_changed_at_finish(&a.part, &a.other, &a.head, &files);
        let mut refused = tasks::combine_first(a.other.base_branch(), &files, false, &who);
        if let Some(ask) = refused.api.as_mut().and_then(|api| api.get_mut("combine")) {
            ask["in"] = json!(a.name());
        }
        a.says(refused)
    }

    /// The work in one other project goes into it.
    fn part_goes_in(&self, task: &Value, a: &Along) -> R<()> {
        let (task_id, id) = (task["id"].as_i64().unwrap_or(0), a.id());
        let project_id = a.other["id"].as_i64().unwrap_or(0);
        self.db(|c| {
            // Of the run that is under way there, if one is.
            db::exec(
                c,
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, parts, person_id) \
                 VALUES (?1, ?2, (SELECT COALESCE(MIN(pos), 1) - 1 FROM finish_line), ?3, \
                   COALESCE((SELECT MAX(run) FROM finish_line WHERE project_id = ?2), ?3), 'going', ?4, 1, ?5) \
                 ON CONFLICT (task_id) DO UPDATE SET pos = excluded.pos, since = excluded.since, run = excluded.run, \
                   state = 'going', seen = excluded.seen, tip = '', still = '', unread = 0, parts = parts + 1, \
                   person_id = excluded.person_id",
                params![id, project_id, now(), a.head, people::at_hand()],
            )
        })?;
        let went = self.part_merges(task, a);
        match (went, self.finish_landed(id)) {
            (Ok(()), _) => {}
            (Err(_), Landed::In(_)) => {}
            (Err(why), Landed::No) => {
                self.finish_part_out(id);
                return Err(why);
            }
            (Err(why), Landed::Owed(_) | Landed::Unread) => return Err(no(500, why.text)),
        }
        self.finish_part_is_in(id, project_id);
        self.finish_cut_here(&format!("part {task_id}"));
        Ok(())
    }

    fn part_merges(&self, task: &Value, a: &Along) -> R<()> {
        let (folder, base) = (Path::new(a.other.folder()), a.other.base_branch());
        // Named as the task is: a part has no number that anybody knows.
        let message = tasks::finish_message(task);
        self.finish_from(a.id(), folder, base)?;
        self.finish_cut_here("part before");
        let sha = if kept::is_kept(&a.other) {
            worktree::keep_work(folder, base, &a.head, &message, &BTreeMap::new()).map_err(|e| {
                match e {
                    worktree::KeepRefused::BothChanged(files) => self.part_clashes(a, files),
                    worktree::KeepRefused::Other(why) => no(409, why),
                }
            })?
        } else {
            self.merge_repo(&a.part, &a.other, &a.head, &message)?
        };
        self.finish_cut_here("part committed");
        self.went_in(&a.part, &a.other, &a.head, &sha, &BTreeMap::new(), None)?;
        Ok(())
    }

    /// The task is in its project: the copies it had of projects in which it changed nothing go.
    pub(super) fn quiet_parts_end(&self, task_id: i64) {
        for part in self.parts_of(task_id).unwrap_or_default() {
            if part["state"] == TaskState::Merged {
                continue;
            }
            let id = part["id"].as_i64().unwrap_or(0);
            let Ok(other) = self.row("projects", part["project_id"].as_i64().unwrap_or(0)) else {
                continue;
            };
            let tidied = self.tidy_merged(&part, Path::new(other.folder()), other.base_branch());
            if !tidied.stays.is_empty() {
                let name = other["name"].as_str().unwrap_or("");
                self.tell(
                    task_id,
                    0,
                    &format!("Nothing was changed in {name}.{}", tidied.stays),
                );
            }
            self.drop_task_copies(id);
            self.save_soon(
                &format!("that nothing was changed in a project of task {task_id}"),
                move |c| task_state(c, id, TaskState::Merged, "nothing was changed there"),
                |_| (),
            );
        }
    }

    /// Whether anything of its project was joined to the work in another project since the commit `seen` of the task.
    pub(super) fn parts_were_combined(&self, task_id: i64, wt: &Path, seen: &str) -> bool {
        let Ok(now) = self.parts_with_work(task_id) else {
            return false;
        };
        let then = part_lines::named_at(wt, seen);
        now.iter().any(|(part, head)| {
            let there = Path::new(part["worktree"].as_str().unwrap_or(""));
            let was = then.iter().find(|(id, _)| part["id"] == *id);
            was.and_then(|(_, was)| worktree::line_of_work(there, was, head).ok())
                .is_some_and(|own| own.iter().any(|(_, joined)| *joined))
        })
    }

    /// Whether an update of the task's work in another project is not concluded: files there have two versions.
    pub(super) fn parts_in_two(&self, task_id: i64) -> Option<(String, Vec<String>)> {
        let copies = self.copies_of_parts(task_id).ok()?;
        copies.into_iter().find_map(|copy| {
            worktree::merge_head(&copy.worktree)?;
            let files = worktree::unmerged(&copy.worktree).unwrap_or_default();
            let named = files.iter().map(|f| format!("{}/{f}", copy.here()));
            Some((copy.project.clone(), named.collect()))
        })
    }
}
