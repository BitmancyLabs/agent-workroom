//! Discard keeps a task's branch and says how to delete it. Where somebody did and the task is written to again, its
//! branch is made anew from the project's base branch: what the task had changed is not in it, unless the base branch has
//! it by then. The person and the agent are told which, for each project, and the change is counted from there.
//!
//! Area: Finish.

use super::*;

/// The branch of a copy that was made again, where it had been deleted.
pub(super) struct BranchGone {
    branch: String,
    base: String,
    /// The commit of the base branch that it begins at now.
    pub(super) tip: String,
    /// That has the last commit of the task: somebody merged the branch before it was deleted.
    held: bool,
}

impl BranchGone {
    fn at(&self) -> String {
        format!("{} at {}", self.base, &self.tip[..self.tip.len().min(10)])
    }
}

/// What a discarded task is told when it is taken up again.
pub(super) struct Returned {
    pub(super) person: String,
    pub(super) agent: String,
    /// The commit its change is counted from.
    pub(super) base_sha: String,
}

impl Engine {
    /// Make the copy of a closed task, or of a part, again where it is gone. Whether it was, and its branch where that was
    /// gone too. The row is left as it is: should what follows fail, the next message finds the same.
    pub(super) fn copy_again(
        &self,
        copy: &Value,
        project: &Value,
    ) -> Result<(bool, Option<BranchGone>), String> {
        let text = |key: &str| copy[key].as_str().unwrap_or("");
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        let (wt, branch) = (Path::new(text("worktree")), text("branch"));
        let made = !wt.is_dir();
        let gone = if made {
            let gone = !worktree::branch_exists(repo, branch);
            worktree::worktree_readd(repo, wt, branch, base)?;
            gone
        } else {
            begun_anew(repo, wt, base, text("head_sha"))
        };
        let gone = gone.then(|| worktree::head(wt)).transpose()?;
        let gone = gone.map(|tip| BranchGone {
            branch: branch.to_string(),
            base: base.to_string(),
            held: holds(repo, &tip, text("head_sha")),
            tip,
        });
        Ok((made, gone))
    }

    /// A discarded task has its copies again: what is true of them. `parts`: its copies of other projects, by the name of
    /// the project, whose branches were gone.
    pub(super) fn returned(
        &self,
        task: &Value,
        gone: Option<&BranchGone>,
        parts: &[(String, BranchGone)],
    ) -> R<Returned> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let branch = task["branch"].as_str().unwrap_or("");
        let beside = self.lies_beside(task_id)?;
        let aside = self.lies_aside(task_id, None);
        let (mut person, mut agent) = match gone {
            Some(gone) if gone.held => (
                format!(
                    "Reopened. The branch {branch} was deleted after the task was discarded, and {} has all that was saved on \
                     it: the task starts again from {}",
                    gone.base,
                    gone.at()
                ),
                format!(
                    "This task was discarded and is now taken up again. Its branch was deleted meanwhile, and {} has all that \
                     was saved on it: your working folder starts again from {}, which may have newer work of others too",
                    gone.base,
                    gone.at()
                ),
            ),
            Some(gone) => (
                format!(
                    "Reopened. The branch {branch} was deleted after the task was discarded, so what the task had changed is \
                     not here: it starts again from {}",
                    gone.at()
                ),
                format!(
                    "This task was discarded and is now taken up again. Its branch was deleted meanwhile, so what you had \
                     changed is not in your working folder: it starts again from {}, and files you read before may have \
                     changed",
                    gone.at()
                ),
            ),
            None => (
                format!("Reopened. The worktree is back on {branch}"),
                "This task was discarded and is now taken up again: its working folder is back on its branch".to_string(),
            ),
        };
        let with = ", with the work it had";
        let (p, a) = match (beside, aside, gone) {
            (Some(beside), ..) => beside,
            (None, Some(at), Some(_)) => (
                format!(". Its folder from before is at {at}."),
                ".".to_string(),
            ),
            (None, None, Some(_)) => (".".to_string(), ".".to_string()),
            // Not all of it was saved on the branch.
            (None, Some(at), None) => (
                format!("{with} saved there. Its folder from before is at {at}."),
                format!("{with} saved there; files that were not saved are not in it."),
            ),
            (None, None, None) => (
                format!("{with} when the task was discarded."),
                format!("{with} then."),
            ),
        };
        person.push_str(&p);
        agent.push_str(&a);
        for (name, gone) in parts {
            let what = match gone.held {
                true => format!("{} has all that was saved on it", gone.base),
                false => "what the task had changed there is gone from its copy".to_string(),
            };
            let more = format!(
                " In the project {name} the branch {} was deleted meanwhile: {what}. The copy starts again from {}.",
                gone.branch,
                gone.at()
            );
            person.push_str(&more);
            agent.push_str(&more);
        }
        let old = task["base_sha"].as_str().unwrap_or("");
        Ok(Returned {
            person,
            agent,
            base_sha: gone.map_or(old, |gone| &gone.tip).to_string(),
        })
    }

    /// The task is discarded: write down the last commit of each of its copies, with what was just saved there. Once a
    /// branch was deleted, nothing else says what it held.
    pub(super) fn keep_heads(&self, task: &Value) -> R<()> {
        for copy in self
            .parts_of(task["id"].as_i64().unwrap_or(0))?
            .iter()
            .chain([task])
        {
            let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
            if !worktree::is_worktree(wt) {
                continue;
            }
            let Ok(head) = worktree::head(wt) else {
                continue;
            };
            let sql = "UPDATE tasks SET head_sha = ?1 WHERE id = ?2";
            self.db(|c| db::exec(c, sql, params![head, copy["id"].as_i64()]))?;
        }
        Ok(())
    }

    /// A discarded task is taken up again: so are its parts, each back on its branch with the work it had. Those of a
    /// task that was not discarded are there already, or are made again with its turn ([`Engine::parts_again`]). Gives
    /// those whose branch was gone, by the name of the project.
    pub(super) fn parts_back(&self, task_id: i64) -> R<Vec<(String, BranchGone)>> {
        let parts = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM tasks WHERE part_of = ?1 AND state = 'discarded' ORDER BY project_id",
                params![task_id],
            )
        })?;
        let mut gone = Vec::new();
        for part in &parts {
            self.make_way(part)?;
            // One of a task that was discarded before it started has no work, and gets its worktree at the start.
            if part["branch"].as_str().unwrap_or("").is_empty() {
                continue;
            }
            let project = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
            let name = project["name"].as_str().unwrap_or("").to_string();
            let (_, was_gone) = self.copy_again(part, &project).map_err(|e| {
                no(
                    409,
                    format!("the task's copy of {name} could not be made again: {e}"),
                )
            })?;
            if let Some(was_gone) = was_gone {
                gone.push((part, name, was_gone));
            }
        }
        // Written once all are there: where one can't be made, the next message finds the others as they were.
        for (part, _, gone) in &gone {
            let wt = Path::new(part["worktree"].as_str().unwrap_or(""));
            self.part_is_at(part["id"].as_i64().unwrap_or(0), &gone.tip, wt)
                .map_err(|e| no(500, e))?;
        }
        for part in &parts {
            let id = part["id"].as_i64().unwrap_or(0);
            self.db(|c| task_state(c, id, TaskState::New, ""))?;
        }
        Ok(gone.into_iter().map(|(_, name, g)| (name, g)).collect())
    }
}

/// A copy that is there though its task is closed: did an attempt before this one, which got no further, begin its branch
/// anew? Then it holds nothing but what the base branch has, and is at another commit than the last of the task.
fn begun_anew(repo: &Path, wt: &Path, base: &str, last: &str) -> bool {
    let Ok(head) = worktree::head(wt) else {
        return false;
    };
    !last.is_empty() && head != last && holds(repo, base, &head)
}

/// Whether `commit` is in what `tip` holds. Not where that can't be told, as git may have deleted it.
fn holds(repo: &Path, tip: &str, commit: &str) -> bool {
    !commit.is_empty() && worktree::is_ancestor(repo, commit, tip).unwrap_or(false)
}

#[cfg(test)]
#[path = "branch_gone_tests.rs"]
mod tests;
