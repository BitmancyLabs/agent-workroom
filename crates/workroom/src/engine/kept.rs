//! Projects whose folder is a plain folder: Workroom keeps its history itself, in a repository in its own data folder
//! (`history/`), and writes nothing into the folder (`worktree::history`). The person need not know git is there.
//!
//! The person edits their files when they like and never commits, so the folder is saved as it is, with their name,
//! before each thing that reads its history: a task's start (a task starts from their newest files), a task's
//! update from the base, a reopen, and Finish (the merge then never walks over an edit of theirs). Each save that
//! found a change goes into the record as `folder.save`.

use super::*;

impl Engine {
    /// Whether Workroom would keep `dir`'s history itself: never the whole file system, the home folder, Workroom's
    /// own data or a folder holding an account's sign-in, and never a folder that is in a git repository already (it
    /// is added as that repository).
    pub(crate) fn may_keep(&self, dir: &Path) -> Result<(), String> {
        self.may_take(dir)?;
        if worktree::in_a_repository(dir) {
            return Err("it is in a git repository already".into());
        }
        Ok(())
    }

    /// Start keeping a plain folder's history: a new repository in the data folder, with a first save of the folder as
    /// it is. Returns the repository and where it is.
    pub(super) fn start_keeping(&self, dir: &Path) -> R<(worktree::Repo, PathBuf)> {
        self.may_keep(dir)
            .map_err(|not| no(400, format!("Workroom does not take this folder on: {not}")))?;
        let name = dir
            .file_name()
            .map(|n| slug(&n.to_string_lossy()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "folder".into());
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let git_dir = self
            .home
            .join("history")
            .join(format!("{name}-{stamp}.git"));
        let repo = worktree::start_history(dir, &git_dir, "Workroom starts keeping this folder")
            .map_err(|e| no(500, e))?;
        Ok((repo, git_dir))
    }

    /// Save a kept project's folder as it is now, before `why` ("task 4 started"). Nothing for a git project of the
    /// person's own, and nothing when no file changed since the last save.
    pub(super) fn save_kept(&self, project: &Value, why: &str) -> R<()> {
        if !is_kept(project) {
            return Ok(());
        }
        let dir = Path::new(project["path"].as_str().unwrap_or(""));
        let saved = worktree::save_folder(dir, &format!("Your own changes, saved before {why}"))
            .map_err(|e| {
                no(
                    409,
                    format!("Workroom could not save your folder's newest files first, so nothing was done: {e}"),
                )
            })?;
        if let Some(commit) = saved {
            self.rec(
                "workroom",
                "folder.save",
                &format!("project/{}", project["id"].as_i64().unwrap_or(0)),
                json!({"path": dir.to_string_lossy(), "commit": commit, "before": why}),
            )
            .map_err(|e| no(500, e))?;
        }
        Ok(())
    }
}

/// Whether a project row is a plain folder whose history Workroom keeps.
pub(super) fn is_kept(project: &Value) -> bool {
    project["history"].as_str().is_some_and(|h| !h.is_empty())
}
