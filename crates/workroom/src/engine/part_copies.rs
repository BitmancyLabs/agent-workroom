//! The work copies that a task has of the other projects it changes (`task_parts.rs`): which there are, and where each is
//! in the sandbox, at `../more/NAME`.
//!
//! Area: Project setup.

use super::*;

/// The folder of the further copies beside the work copy (`fence::session`).
pub(super) const MORE: &str = "more";

/// A copy of another project that a turn can change.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct PartCopy {
    /// The part's row in `tasks`.
    pub id: i64,
    /// What its folder is called in the sandbox: plain letters, from the project's name, no two the same.
    pub name: String,
    /// The project's own name.
    pub project: String,
    /// The command that checks the project; empty for none.
    pub check: String,
    pub worktree: PathBuf,
    pub branch: String,
    pub base: String,
    /// The commit the copy holds; empty when it is not known to hold one, and before it is handed in.
    pub held: String,
}

impl PartCopy {
    /// Where the agent finds it, from its working folder.
    pub fn here(&self) -> String {
        format!("../{MORE}/{}", self.name)
    }
}

/// Names for the folders of these projects, `(name, number)`, in their order.
fn plain_names(projects: &[(&str, i64)]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, id) in projects {
        let plain = match slug(name) {
            none if none.is_empty() => format!("project-{id}"),
            plain => plain,
        };
        let taken = names.contains(&plain);
        names.push(if taken {
            format!("{plain}-{id}")
        } else {
            plain
        });
    }
    names
}

/// Does the task, or the part, have its worktree?
pub(super) fn has_worktree(task: &Value) -> bool {
    task["worktree"]
        .as_str()
        .is_some_and(|w| !w.is_empty() && Path::new(w).is_dir())
}

impl Engine {
    /// The copies a turn of the task gets now, before they are handed in. A side question gets its task's.
    pub(super) fn copies_of_parts(&self, task_id: i64) -> R<Vec<PartCopy>> {
        let parts = self.parts_of(together::whose_parts(&self.task(task_id)?))?;
        let mut copies = Vec::new();
        // Work that is in its project has no copy, until a turn begins (`parts_again`).
        for part in parts.iter().filter(|p| p["state"] != TaskState::Merged) {
            let project = self.project(part["project_id"].as_i64().unwrap_or(0))?;
            let text = |key: &str| part[key].as_str().unwrap_or("").to_string();
            if !has_worktree(part) {
                return Err(no(
                    409,
                    format!(
                        "the task's copy of {} is not there: {}",
                        project.name,
                        text("worktree")
                    ),
                ));
            }
            let row = self.row("projects", project.id)?;
            copies.push((
                project.id,
                PartCopy {
                    id: part["id"].as_i64().unwrap_or(0),
                    name: String::new(),
                    project: project.name.to_string(),
                    check: row["check_command"]
                        .as_str()
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                    worktree: PathBuf::from(text("worktree")),
                    branch: text("branch"),
                    base: text("base_sha"),
                    held: String::new(),
                },
            ));
        }
        let named: Vec<(&str, i64)> = copies
            .iter()
            .map(|(id, c)| (c.project.as_str(), *id))
            .collect();
        let names = plain_names(&named);
        Ok(copies
            .into_iter()
            .zip(names)
            .map(|((_, copy), name)| PartCopy { name, ..copy })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::plain_names;

    #[test]
    fn each_folder_has_a_plain_name_of_its_own() {
        let names = plain_names(&[("Sign-in & keys", 2), ("Büro", 3), ("日本", 4), ("büro", 5)]);
        assert_eq!(names, ["sign-in-keys", "b-ro", "project-4", "b-ro-5"]);
    }
}
