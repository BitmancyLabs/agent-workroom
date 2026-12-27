//! Update of a task that changes several projects (`tasks.rs`, `update_now`): the newest files of each other project come
//! into the task's copy of it, as its own project's do into its own.
//!
//! What both sides changed in lines is the agent's to combine, in all the projects at once, in one turn; its end concludes
//! each merge (`turn/keep_parts.rs`). A file that can't be combined in lines (a picture, one that a side removed) is not
//! left half done in another project: that update is taken back, and the person is told which file it is.
//!
//! Area: Finish.

use super::part_copies::PartCopy;
use super::*;

/// What another project and the task have both changed, for its agent to combine.
pub(super) struct PartClash {
    /// The project's name, and the branch that came in.
    project: String,
    base: String,
    /// The files, as the agent finds them from its working folder.
    pub files: Vec<String>,
    /// Who changed them too, for the conversation.
    pub who: String,
    /// It stood like this before: the last turn did not combine them.
    again: bool,
}

/// What became of the other projects at an update.
#[derive(Default)]
pub(super) struct PartsUpdated {
    /// Some copy holds newer files now.
    pub moved: bool,
    pub clashes: Vec<PartClash>,
}

impl PartsUpdated {
    pub fn files(&self) -> Vec<String> {
        self.clashes.iter().flat_map(|c| c.files.clone()).collect()
    }

    /// What the agent is asked to do about them; empty for none.
    pub fn told(&self) -> String {
        let each = |c: &PartClash| {
            let not_yet = if c.again {
                "it is not concluded yet: "
            } else {
                ""
            };
            format!(
                "Workroom merged the branch {} of the project {:?} into your task's copy of it, and {not_yet}these files \
                 have conflicts: {}.",
                c.base,
                c.project,
                c.files.join(", ")
            )
        };
        if self.clashes.is_empty() {
            return String::new();
        }
        let all: Vec<String> = self.clashes.iter().map(each).collect();
        format!(
            "{}\nIn each of them both sides are marked with lines that start with <<<<<<<, ======= and >>>>>>>. Resolve every \
             conflict so that the result keeps what both sides meant, remove every marker line, and change nothing else. \
             One that has no marker line left was not finished by the turn before: read it whole, and put right what does \
             not keep both. Do not run git: Workroom concludes the merge when your turn ends.",
            all.join("\n")
        )
    }
}

impl Engine {
    fn clash_in(&self, copy: &PartCopy, files: &[String], again: bool) -> R<PartClash> {
        let part = self.row("tasks", copy.id)?;
        let other = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
        let who = self.who_changed_words(&part, &other, files);
        Ok(PartClash {
            project: copy.project.clone(),
            base: other.base_branch().to_string(),
            who: format!("In {}: {who}", copy.project),
            files: files
                .iter()
                .map(|f| format!("{}/{f}", copy.here()))
                .collect(),
            again,
        })
    }

    /// The other projects of which the task's copy has files with two versions, as an update left them.
    pub(super) fn parts_under_way(&self, task_id: i64) -> R<PartsUpdated> {
        let mut under_way = PartsUpdated::default();
        for copy in self.copies_of_parts(task_id)? {
            if worktree::merging(&copy.worktree) {
                let files = worktree::unmerged(&copy.worktree).map_err(|e| no(500, e))?;
                if !files.is_empty() {
                    under_way.clashes.push(self.clash_in(&copy, &files, true)?);
                }
            }
        }
        Ok(under_way)
    }

    /// Bring each other project's newest files into the task's copy of it. The caller holds the task, which is at rest.
    pub(super) fn update_parts(&self, task_id: i64, by: &str) -> R<PartsUpdated> {
        let mut updated = PartsUpdated::default();
        let copies = self.copies_of_parts(task_id)?;
        let others = copies.iter().map(|c| {
            let part = self.row("tasks", c.id)?;
            self.row("projects", part["project_id"].as_i64().unwrap_or(0))
        });
        let others = others.collect::<R<Vec<Value>>>()?;
        let project_id = self.task(task_id)?.project_id;
        self.still_allowed(project_id, others.iter(), "Not updated")?;
        for copy in copies {
            let (part, wt) = (self.row("tasks", copy.id)?, copy.worktree.as_path());
            let other = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
            let base = other.base_branch();
            let failed = |e: String| no(409, format!("in the project {:?}: {e}", copy.project));
            if let Some(tip) = worktree::merge_head(wt) {
                let files = worktree::unmerged(wt).map_err(failed)?;
                if files.is_empty() {
                    self.end_part_update(task_id, &copy, &tip, by)
                        .map_err(failed)?;
                    updated.moved = true;
                } else {
                    updated.clashes.push(self.clash_in(&copy, &files, true)?);
                }
                continue;
            }
            self.commit_rest(task_id, 0, wt, "work not yet committed, before an update")
                .map_err(failed)?;
            if let Some(note) = self
                .base_up_first(copy.id, &other, base_remote::Look::Update)
                .filter(|n| !n.is_null())
            {
                self.emit(task_id, 0, "note", note);
            }
            self.save_kept(&other, &format!("task {task_id} was brought up to date"))?;
            let tip = worktree::head_of(Path::new(other.folder()), base).map_err(failed)?;
            let message = format!("Merge {base} into {} (Workroom)", copy.branch);
            let outcome = worktree::merge_base_in(
                wt,
                part["base_sha"].as_str().unwrap_or(""),
                base,
                &message,
            )
            .map_err(failed)?;
            match outcome {
                worktree::Updated::UpToDate => {}
                worktree::Updated::Merged(_) => {
                    self.part_is_at(copy.id, &tip, wt).map_err(failed)?;
                    self.part_updated(task_id, copy.id, by, (base, &tip), &[]);
                    self.tell(
                        task_id,
                        0,
                        &format!(
                            "The newest files of {} are in this task's copy of it now.",
                            copy.project
                        ),
                    );
                    updated.moved = true;
                }
                worktree::Updated::Conflicts(files) => {
                    let open = worktree::unsettled(wt).map_err(failed)?;
                    if !open.is_empty() {
                        worktree::leave_update(wt).map_err(failed)?;
                        let open: Vec<String> = open.into_iter().map(|c| c.file).collect();
                        return Err(no(
                            409,
                            format!(
                                "Not brought up to date: in the project {:?}, this task and newer work there both changed \
                                 {}, and that can't be combined line by line. Ask the agent to put it back as the project \
                                 has it, or to make its change in another file, then press Update again.",
                                copy.project,
                                open.join(", ")
                            ),
                        ));
                    }
                    self.part_updated(task_id, copy.id, by, (base, &tip), &files);
                    updated.clashes.push(self.clash_in(&copy, &files, false)?);
                }
            }
        }
        if updated.moved || !updated.clashes.is_empty() {
            // The copies in the sandboxes are of the files before the update.
            self.drop_task_lives(task_id);
        }
        Ok(updated)
    }

    /// Commit an update of a part in which every file is settled. `tip`: the commit of its project that came in.
    pub(super) fn end_part_update(
        &self,
        task_id: i64,
        copy: &PartCopy,
        tip: &str,
        by: &str,
    ) -> Result<(), String> {
        let wt = copy.worktree.as_path();
        self.commit_rest(task_id, 0, wt, "brought up to date with the project")?;
        self.part_is_at(copy.id, tip, wt)?;
        self.part_updated(task_id, copy.id, by, ("", tip), &[]);
        Ok(())
    }

    /// The part's work is counted from `tip` of its project from now on.
    pub(super) fn part_is_at(&self, part: i64, tip: &str, wt: &Path) -> Result<(), String> {
        let head = worktree::head(wt)?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![tip, head, part],
            )
        })
        .map(|_| ())
        .map_err(|e| e.text)
    }

    fn part_updated(
        &self,
        task_id: i64,
        part: i64,
        by: &str,
        (base, tip): (&str, &str),
        clash: &[String],
    ) {
        self.happened(
            by,
            "task.update",
            &subject(part),
            json!({"part_of": task_id, "base": base, "base_sha": tip, "conflicts": clash}),
        );
    }
}
