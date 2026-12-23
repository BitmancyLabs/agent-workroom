//! Projects whose folder is a plain folder: Workroom keeps its history itself, in a repository in its own data folder
//! (`history/`), and writes nothing into the folder (`worktree::history`). The person need not know git is there.
//!
//! The person edits their files when they like and never commits, so the folder is saved as it is, with their name,
//! before each thing that reads its history: a task's start (a task starts from their newest files), a task's
//! update from the base, a reopen, and Finish (the merge then never walks over an edit of theirs). Each save that
//! found a change goes into the record as `folder.save`.

use super::project_files::{read_inside, Inside, MAX_FILE};
use super::*;
use base64ct::{Base64, Encoding};

/// How the message of a save of the person's own changes starts ([`Engine::save_kept`]).
pub(super) const YOUR_OWN: &str = "Your own changes, saved before ";

/// How many of a folder's files the Files tab names.
const FILES_SHOWN: usize = 200;

/// How long the project's page looks for what is left out. A check can make it shorter, so that it need not fill a disk
/// to run out of time: `WORKROOM_TEST_LOOK_MS` (`test_hooks.rs`).
fn look_time() -> std::time::Duration {
    let ms = crate::test_hooks::number(test_hook!("WORKROOM_TEST_LOOK_MS"));
    std::time::Duration::from_millis(ms.unwrap_or(3000))
}

impl Engine {
    /// Whether a task's project is a plain folder Workroom keeps the history of: what the task says is then said
    /// without git words.
    pub(super) fn task_is_kept(&self, task_id: i64) -> bool {
        self.task(task_id)
            .and_then(|t| self.project(t.project_id))
            .is_ok_and(|p| p.is_kept())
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

    /// What a plain folder's history, and so every task's copy, leaves out, by name and in everyday words
    /// (`first_project::left_out_groups`). `cut` says that it stopped looking after a few seconds, so there may be more.
    /// It only reads, and nothing waits for it. Nothing for a git project of the person's own: its rules are theirs.
    pub fn left_out(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if !is_kept(&project) {
            return Ok(json!({"groups": [], "cut": false}));
        }
        let dir = Path::new(project["path"].as_str().unwrap_or(""));
        let now = worktree::left_out_of(dir, look_time()).map_err(|e| no(409, e))?;
        let groups: Vec<Value> = crate::first_project::left_out_groups(&now.left)
            .into_iter()
            .map(|g| json!({"why": g.why, "own": g.own, "paths": g.paths, "more": g.more}))
            .collect();
        Ok(json!({"groups": groups, "cut": now.cut}))
    }

    /// The files in a plain folder as it is now, newest first, for the project's Files tab: whoever put files there with
    /// their own programs sees that Workroom has them. What the copies leave out is not listed. At most
    /// [`FILES_SHOWN`], with how many more there are; `cut` when it stopped looking after a few seconds. Nothing for a
    /// git project of the person's own.
    pub fn folder_files(&self, project_id: i64) -> R<Value> {
        let project = self.project(project_id)?;
        if !project.is_kept() {
            return Ok(json!({"kept": false, "files": [], "more": 0, "cut": false}));
        }
        let dir = Path::new(&project.path);
        let Some(taken) = worktree::taken_in(dir, look_time()) else {
            return Ok(json!({"kept": true, "files": [], "more": 0, "cut": true}));
        };
        let mut files: Vec<(i64, u64, String)> = taken
            .files
            .into_iter()
            .filter_map(|name| {
                let m = std::fs::symlink_metadata(dir.join(&name)).ok()?;
                let ts = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64);
                m.is_file().then_some((ts, m.len(), name))
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        let more = files.len().saturating_sub(FILES_SHOWN);
        files.truncate(FILES_SHOWN);
        let files: Vec<Value> = files
            .into_iter()
            .map(|(ts, bytes, name)| json!({"name": name, "bytes": bytes, "ts": ts}))
            .collect();
        Ok(json!({"kept": true, "files": files, "more": more, "cut": false}))
    }

    /// One file of a plain folder, its bytes as base64 (`data`), so that the person can open on any of their devices
    /// what a task brought there. Only a plain file inside the folder that a task's copy would have too.
    pub fn folder_file(&self, project_id: i64, name: &str) -> R<Value> {
        let project = self.project(project_id)?;
        let gone = || no(404, format!("the project's folder has no file {name:?}"));
        if !project.is_kept() {
            return Err(gone());
        }
        let dir = Path::new(&project.path);
        let listed = worktree::taken_in(dir, look_time())
            .ok_or_else(|| no(409, "this is a big folder, and Workroom stopped looking after a few seconds: open the file in the folder itself"))?;
        if !listed.files.iter().any(|f| f == name) {
            return Err(gone());
        }
        let root = std::fs::canonicalize(dir).map_err(|_| gone())?;
        let bytes = read_inside(&root, &root.join(name)).map_err(|e| match e {
            Inside::TooLarge => no(
                413,
                format!(
                    "{name} is larger than {} MB: open it in the folder itself",
                    MAX_FILE >> 20
                ),
            ),
            _ => gone(),
        })?;
        Ok(json!({"name": name, "bytes": bytes.len(), "data": Base64::encode_string(&bytes)}))
    }

    /// Save a kept project's folder as it is now, before `why` ("task 4 started"). Nothing for a git project of the
    /// person's own, and nothing when no file changed since the last save.
    pub(super) fn save_kept(&self, project: &Value, why: &str) -> R<()> {
        if !is_kept(project) {
            return Ok(());
        }
        let dir = Path::new(project["path"].as_str().unwrap_or(""));
        let saved = worktree::save_folder(dir, &format!("{YOUR_OWN}{why}"))
            .map_err(|e| {
                no(
                    409,
                    format!("Workroom could not save your folder's newest files first, so nothing was done: {e}"),
                )
            })?;
        if let Some(commit) = saved {
            self.happened(
                "workroom",
                "folder.save",
                &format!("project/{}", project["id"].as_i64().unwrap_or(0)),
                json!({"path": dir.to_string_lossy(), "commit": commit, "before": why}),
            );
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
        let _one_at_a_time = self.starting.of(task_id);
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
        let undone = worktree::undo_keep(
            &folder,
            &keep,
            &format!("Undo keeping task {task_id}'s work (Workroom)"),
        )
        .map_err(|e| {
            no(
                409,
                format!("Not undone: {e}. Nothing in your folder changed."),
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
        self.happened(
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
        Ok(json!({"ok": true, "commit": undone, "copy_back": copy.is_ok()}))
    }
}

/// Whether a project row is a plain folder whose history Workroom keeps.
pub(super) fn is_kept(project: &Value) -> bool {
    project["history"].as_str().is_some_and(|h| !h.is_empty())
}
