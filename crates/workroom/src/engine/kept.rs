//! Projects whose folder is a plain folder: Workroom keeps its history itself, in a repository in its own data folder
//! (`history/`), and writes nothing into the folder (`worktree::history`). The person need not know git is there.
//!
//! The person edits their files when they like and never commits, so the folder is saved as it is, with their name,
//! before each thing that reads its history: a task's start (a task starts from their newest files), a task's
//! update from the base, a reopen, and Finish (the merge then never walks over an edit of theirs). Each save that
//! found a change goes into the record as `folder.save`.

use super::*;
use std::collections::BTreeMap;

impl Engine {
    /// Whether a task's project is a plain folder Workroom keeps the history of: what the task says is then said
    /// without git words.
    pub(super) fn task_is_kept(&self, task_id: i64) -> bool {
        self.row("tasks", task_id)
            .ok()
            .and_then(|t| t["project_id"].as_i64())
            .and_then(|p| self.row("projects", p).ok())
            .is_some_and(|p| is_kept(&p))
    }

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

impl Engine {
    /// Undo the keep of a task's work in a plain folder: what it brought into the folder goes, what the person changed
    /// since stays, and the task is back as it was before the keep, with its work, to keep again or to discard.
    /// Refused, with nothing changed, where the person changed since a file the agent's work brought.
    pub fn unkeep(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "undo the keep of")?;
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let keep = task["merge_sha"].as_str().unwrap_or("").to_string();
        if !is_kept(&project) {
            return Err(no(
                409,
                "only work kept in a plain folder can be taken back out here",
            ));
        }
        if task["state"] != TaskState::Merged || keep.is_empty() {
            return Err(no(
                409,
                "this task's work is not kept in your folder, so there is nothing to undo",
            ));
        }
        let folder = PathBuf::from(project["path"].as_str().unwrap_or(""));
        self.save_kept(
            &project,
            &format!("the keep of task {task_id}'s work was undone"),
        )?;
        let undone = worktree::undo_keep(&folder, &keep, &format!("Undo keeping task {task_id}'s work (Workroom)"))
            .map_err(|e| {
                no(
                    409,
                    format!("Not undone: {e}. Nothing in your folder changed. Put those files back as they were, or keep them as they are."),
                )
            })?;
        // The task gets its own copy back, with its work, as it was before the keep.
        let (branch, base) = (
            task["branch"].as_str().unwrap_or(""),
            project["base_branch"].as_str().unwrap_or(""),
        );
        let head = task["head_sha"].as_str().unwrap_or("");
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        let copy = if branch.is_empty() || head.is_empty() || wt.as_os_str().is_empty() {
            Err("the task had no copy of its own".to_string())
        } else if wt.is_dir() {
            Ok(())
        } else {
            worktree::branch_back(&folder, branch, head)
                .and_then(|()| worktree::worktree_readd(&folder, &wt, branch, base).map(|_| ()))
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET merge_sha = '' WHERE id = ?1",
                params![task_id],
            )
        })?;
        let recorded = self.rec(
            "person",
            "task.unkeep",
            &subject(task_id),
            json!({"path": folder.to_string_lossy(), "kept": keep, "undone_by": undone,
                "copy_back": copy.is_ok()}),
        );
        let text = match &copy {
            Ok(()) => "Your folder is back as it was before you kept this task's work; what you changed since stays. \
                       The task has its work again: keep it again when you like, or discard the task."
                .to_string(),
            Err(e) => format!(
                "Your folder is back as it was before you kept this task's work; what you changed since stays. \
                 The task's own copy could not be made again ({e}), so make a new task to do the work again."
            ),
        };
        self.emit(task_id, 0, "note", json!({"text": text, "unkept": true}));
        let (state, note) = if copy.is_ok() {
            (TaskState::Idle, "the keep was undone")
        } else {
            (
                TaskState::Discarded,
                "the keep was undone; its copy could not be made again",
            )
        };
        self.set_task(task_id, state, note);
        recorded.map_err(|e| {
            no(
                500,
                format!("undone, but the record could not be written: {e}"),
            )
        })?;
        Ok(json!({"ok": true, "commit": undone, "copy_back": copy.is_ok()}))
    }
}

/// The person's choices for files both they and the agent changed, from a request's `choices`: an object of file
/// names, each `mine`, `agent` or `both`.
pub(super) fn choices(given: Option<&Value>) -> R<BTreeMap<String, worktree::Choice>> {
    let Some(given) = given.filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let Some(map) = given.as_object() else {
        return Err(no(
            400,
            "`choices` must name each file with mine, agent or both",
        ));
    };
    map.iter()
        .map(|(file, word)| {
            word.as_str()
                .and_then(worktree::Choice::parse)
                .map(|c| (file.clone(), c))
                .ok_or_else(|| {
                    no(
                        400,
                        format!("the choice for {file} must be mine, agent or both"),
                    )
                })
        })
        .collect()
}

/// Why a task's work did not come into a plain folder, in words without git. Both changed: the files are in
/// `api.both_changed`, for the page to ask which version to keep of each.
pub(super) fn refused(why: worktree::KeepRefused) -> Refusal {
    match why {
        worktree::KeepRefused::BothChanged(files) => Refusal {
            status: 409,
            text: format!(
                "Not kept yet: you and the agent both changed {} since the task began. Choose for each which version \
                 to keep: yours, the agent's, or both (the agent's is saved beside yours). Nothing in your folder changed.",
                files.join(", ")
            ),
            api: Some(json!({"both_changed": files})),
        },
        worktree::KeepRefused::Other(e) => no(409, format!("Not kept: {e}. Nothing in your folder changed.")),
    }
}

/// Whether a project row is a plain folder whose history Workroom keeps.
pub(super) fn is_kept(project: &Value) -> bool {
    project["history"].as_str().is_some_and(|h| !h.is_empty())
}

impl Engine {
    /// Whether a task's project is a plain folder whose history Workroom keeps ([`is_kept`]).
    pub(in crate::engine) fn task_is_kept(&self, task_id: i64) -> bool {
        self.task(task_id)
            .ok()
            .and_then(|t| self.row("projects", t.project_id).ok())
            .is_some_and(|p| is_kept(&p))
    }
}
