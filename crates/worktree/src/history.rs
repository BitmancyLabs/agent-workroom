//! A plain folder whose history Workroom keeps itself: a repository in Workroom's own data folder whose work tree is
//! the person's folder. Nothing is written into the folder for it: no `.git`, no ignore file. The person never needs
//! to know there is a repository at all, and their folder stays as plain as they made it.
//!
//! - Every git call of this crate on a folder that keeps its history this way runs with `GIT_DIR` set to the kept
//!   repository and `GIT_WORK_TREE` to the folder ([`command`](super::command) asks [`kept_for`]), so a task's
//!   worktree, the diff, the merge and the rest work as they do for a repository of the person's own. A task's
//!   worktree is a linked worktree of the kept repository, and finds it by the `.git` file in it, as any other.
//! - The person edits their files when they like and never commits. [`save_folder`] commits the folder as it is, with
//!   their name, and Workroom calls it before a task starts from the folder and before work comes back into it, so a
//!   task starts from their newest files and a merge never walks over an edit of theirs.
//! - The folders are told to this crate once a process starts ([`keep_history`]): which repository keeps which folder
//!   is the caller's to store.
//! - This is the industry's way of keeping checkpoints of a folder that is not a repository (Cline, Roo Code and
//!   Docker's agent keep a hidden repository in their own storage, pointed at the folder).

use super::*;
use std::os::unix::fs::MetadataExt;
use std::sync::RwLock;

/// The folders whose history is kept, each with its repository: (folder, repository), both as the system names
/// them (no link, no `..`).
static KEPT: RwLock<Vec<(PathBuf, PathBuf)>> = RwLock::new(Vec::new());

/// From now on, git calls on `folder` use the repository `git_dir` that keeps its history.
pub fn keep_history(folder: &Path, git_dir: &Path) {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut kept = KEPT.write().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(f, _)| f != &folder);
    kept.push((folder, git_dir.to_path_buf()));
}

/// Git calls on `folder` no longer use a kept repository (its project was taken away).
pub fn forget_history(folder: &Path) {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    KEPT.write()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(f, _)| f != &folder);
}

/// The repository that keeps `dir`'s history, and the folder as it is named there, when `dir` is such a folder.
pub fn kept_for(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let kept = KEPT.read().unwrap_or_else(|e| e.into_inner());
    if kept.is_empty() {
        return None;
    }
    if let Some((f, g)) = kept.iter().find(|(f, _)| f == dir) {
        return Some((f.clone(), g.clone()));
    }
    let real = std::fs::canonicalize(dir).ok()?;
    kept.iter()
        .find(|(f, _)| f == &real)
        .map(|(f, g)| (f.clone(), g.clone()))
}

/// Whether Workroom keeps `dir`'s history itself.
pub fn is_kept(dir: &Path) -> bool {
    kept_for(dir).is_some()
}

/// Whether the repository at `git_dir` is one that keeps a folder's history.
pub(crate) fn keeps_a_history(git_dir: &Path) -> bool {
    let kept = KEPT.read().unwrap_or_else(|e| e.into_inner());
    if kept.is_empty() {
        return false;
    }
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let asked = real(git_dir);
    asked.is_some() && kept.iter().any(|(_, g)| real(g) == asked)
}

/// Whether `dir` is in a git repository of its own (the person's), when nothing of Workroom's keeps it: then it is
/// added as that repository, never kept a second way.
pub fn in_a_repository(dir: &Path) -> bool {
    !is_kept(dir) && around(dir).is_some()
}

/// Start keeping a plain folder's history in a new repository at `git_dir` (which must not exist yet), with a first
/// commit of the folder as it is: every file but build output and what the system and office programs leave beside
/// it. Nothing is written into the folder. A folder that is in a git repository already is refused: it is added as
/// that repository. On failure nothing is left behind.
pub fn start_history(folder: &Path, git_dir: &Path, message: &str) -> Result<Repo, String> {
    if in_a_repository(folder) {
        return Err(format!(
            "{} is in a git repository already; add it as that repository",
            folder.display()
        ));
    }
    if git_dir.exists() {
        return Err(format!("{} is there already", git_dir.display()));
    }
    if let Some(parent) = git_dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    keep_history(folder, git_dir);
    let made = (|| {
        git(folder, &["init", "-q", "-b", "main"])?;
        // The folder is named by the environment of each call, never by the repository's own settings: a linked
        // worktree must never take the person's folder for its own.
        let _ = git(folder, &["config", "--unset", "core.worktree"]);
        stage_all(folder)?;
        commit_as_person(folder, message, true)?;
        is_in_place(folder)?;
        inspect(folder)
    })();
    if made.is_err() {
        forget_history(folder);
        let _ = std::fs::remove_dir_all(git_dir);
    }
    made
}

/// The file in a kept repository that says which folder held the person's files when they were last looked at.
const SEEN_IN: &str = "workroom-folder";

/// Whether the files of a kept folder are there. Where it is on a disk or a share that is away, an empty folder stands in
/// its place: taken for the folder itself, a save would have the person delete every file, and work would go where nobody
/// finds it. That one is another folder for the system than the one that held the files, so a folder that is still the
/// same was emptied by the person, and is used. Where that is not known, they say so with any file in it.
pub fn is_in_place(folder: &Path) -> Result<(), String> {
    let seen = kept_for(folder).map(|(_, repo)| repo.join(SEEN_IN));
    let known = seen.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let now = std::fs::metadata(folder).map(|m| format!("{}:{}", m.dev(), m.ino()));
    let now = now.ok();
    let same = now.is_some() && now == known;
    if !same
        && holds_no_file(folder)
        && !git(folder, &["ls-tree", "--name-only", "HEAD"])?.is_empty()
    {
        return Err(format!(
            "{} is empty now, and had files in it when it was last saved. Is the disk or network share it is on there? If \
             you emptied it yourself, put any file into it first",
            folder.display()
        ));
    }
    if let (false, Some(file), Some(now)) = (same, seen, now) {
        // Not written down, an emptied folder is asked about, as above.
        let _ = std::fs::write(file, now);
    }
    Ok(())
}

/// Save the folder as it is now into its kept history, with the person's name: what they changed, added or took away
/// since the last save. Files that an earlier save left out for their folder's name alone come in with it
/// ([`stage_all`]). Returns the new commit, or nothing when nothing changed. Only for a folder whose history is kept
/// ([`keep_history`]); a merge in progress there is never concluded by it, and one whose disk may be away is not saved
/// ([`is_in_place`]).
pub fn save_folder(folder: &Path, message: &str) -> Result<Option<String>, String> {
    if !is_kept(folder) {
        return Err(format!(
            "{} is not a folder whose history Workroom keeps",
            folder.display()
        ));
    }
    is_in_place(folder)?;
    if let Some(what) = in_progress(folder) {
        return Err(format!("the folder's history has {what} in progress"));
    }
    stage_all(folder)?;
    let staged = run(folder, &["diff", "--cached", "--quiet"])?.0;
    if staged == 0 {
        return Ok(None);
    }
    commit_as_person(folder, message, false)?;
    one_line(folder, &["rev-parse", "HEAD"]).map(Some)
}
