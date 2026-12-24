//! Where the work of a task that changes several projects is, in one commit.
//!
//! A turn, a check, a workflow's step, what a person looked at and finished: each is of one commit of the task's own
//! branch. So that such a commit stands for the work in the other projects too, it names theirs, in lines at the end of
//! its message ([`LINE`]). Where only another project's work moved, a commit that changes no file says so
//! ([`Engine::name_parts`]). A task that has no part, or none with work in it, has no such line.
//!
//! Area: Project setup.

use super::part_copies::has_worktree;
use super::*;

/// How a line that names another project's commit begins: then the part's number, a space, and the commit.
const LINE: &str = "Workroom-Part: ";
/// The first line of a commit that only does that.
const ONLY: &str = "Work in the other projects of this task (Workroom)";

/// The parts a commit names, each with its commit there.
fn named(message: &str) -> Vec<(i64, String)> {
    message
        .lines()
        .filter_map(|line| line.strip_prefix(LINE)?.split_once(' '))
        .filter_map(|(id, commit)| Some((id.parse().ok()?, commit.trim().to_string())))
        .collect()
}

/// The parts that the commit `commit` of a task's own names.
pub(super) fn named_at(wt: &Path, commit: &str) -> Vec<(i64, String)> {
    worktree::message_of(wt, commit)
        .map(|message| named(&message))
        .unwrap_or_default()
}

/// Whether a part has commits of its own that are not in its project yet: where its branch is, then. One that has no copy
/// before the task's first turn has none. A copy that is gone is refused: its work would stay out without a word.
fn work_of(part: &Value) -> R<Option<String>> {
    let at = part["worktree"].as_str().unwrap_or("");
    if part["state"] == TaskState::Merged || at.is_empty() {
        return Ok(None);
    }
    if !has_worktree(part) {
        return Err(no(
            409,
            format!("the task's copy of another project is not there: {at}"),
        ));
    }
    let head = worktree::head(Path::new(at)).map_err(|e| no(500, e))?;
    Ok((part["base_sha"] != head).then_some(head))
}

impl Engine {
    /// The task's parts with work that is not in their projects yet, in the order of the projects' numbers: each row, and
    /// the commit its work is at.
    pub(super) fn parts_with_work(&self, task_id: i64) -> R<Vec<(Value, String)>> {
        let mut with_work = Vec::new();
        for part in self.parts_of(task_id)? {
            if let Some(head) = work_of(&part)? {
                with_work.push((part, head));
            }
        }
        Ok(with_work)
    }

    /// The lines that name them, to end the message of a commit of the task's own.
    fn part_lines(&self, task_id: i64) -> R<String> {
        let parts = self.parts_with_work(task_id)?;
        let line = |(part, head): &(Value, String)| format!("{LINE}{} {head}", part["id"]);
        Ok(parts.iter().map(line).collect::<Vec<_>>().join("\n"))
    }

    /// `message`, for a commit of the task's own, with those lines.
    pub(super) fn with_part_lines(&self, task_id: i64, message: String) -> R<String> {
        let lines = self.part_lines(task_id)?;
        Ok(match lines.is_empty() {
            true => message,
            false => format!("{}\n\n{lines}", message.trim_end()),
        })
    }

    /// Whether the commit `head` of the task's own names the work in the other projects as it is now.
    pub(super) fn names_parts(&self, task_id: i64, wt: &Path, head: &str) -> R<bool> {
        let parts = self.parts_with_work(task_id)?;
        // One that is in its project since is not to be put in again: that it is named is no fault.
        let there = self.parts_of(task_id)?;
        let open = |id: i64| {
            there
                .iter()
                .any(|p| p["id"] == id && p["state"] != TaskState::Merged)
        };
        if there.is_empty() {
            return Ok(true);
        }
        let mut said = named(&worktree::message_of(wt, head).map_err(|e| no(500, e))?);
        said.retain(|(id, _)| open(*id));
        said.sort();
        let mut now: Vec<(i64, String)> = parts
            .iter()
            .map(|(part, head)| (part["id"].as_i64().unwrap_or(0), head.clone()))
            .collect();
        now.sort();
        Ok(said == now)
    }

    /// Have the last commit of the task's own name the work in the other projects as it is now: a commit that changes no
    /// file, where it does not. Gives that one.
    pub(super) fn name_parts(&self, task_id: i64, wt: &Path) -> R<Option<String>> {
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        if self.names_parts(task_id, wt, &head)? {
            return Ok(None);
        }
        let message = self.with_part_lines(task_id, ONLY.to_string())?;
        let commit = worktree::commit_nothing(wt, &message).map_err(|e| no(500, e))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                params![commit, task_id],
            )
        })?;
        Ok(Some(commit))
    }

    /// Whether anything of a task's work in the other projects differs from what it started from there.
    pub(super) fn parts_differ(&self, task_id: i64) -> bool {
        self.parts_with_work(task_id).is_ok_and(|parts| {
            parts.iter().any(|(part, head)| {
                let text = |key: &str| part[key].as_str().unwrap_or("");
                !worktree::same_files(Path::new(text("worktree")), text("base_sha"), head)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_commit_names_the_other_projects_commits_in_lines_of_their_own() {
        let said =
            "T7: Sign in\n\nWorkroom-Part: 8 abc\nWorkroom-Part: x abc\nWorkroom-Part: 12 def\n";
        assert_eq!(named(said), [(8, "abc".to_string()), (12, "def".into())]);
        assert_eq!(named("T7: Workroom-Part: 8 abc"), []);
    }
}
