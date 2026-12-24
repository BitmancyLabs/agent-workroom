//! The read-only view of a task's repository that its sandboxes are shown (`worktree::view`): where it is kept, and
//! bringing it to the commit a work copy holds. Both the agent's sandbox (here, before each turn) and a check's
//! (`check.rs`) get a `.git` file at the top of the work copy that names it, and nothing in the environment: git in
//! the work copy reads the view, and a project's own tests that make a repository elsewhere (`git init` in /tmp) get
//! theirs, as on any computer. A `GIT_DIR` for the whole sandbox sent those tests' git to the view.

use super::*;

impl Engine {
    /// Where a session's view is kept, and the repository's object folder it reads from; None for a quick chat (its
    /// repository holds every other chat) and for a worktree whose objects cannot be found.
    pub(super) fn git_view_place(&self, task_id: i64, sid: i64) -> Option<(PathBuf, PathBuf)> {
        if self.is_chat(task_id) {
            return None;
        }
        let task = self.row("tasks", task_id).ok()?;
        let wt = Path::new(task["worktree"].as_str().filter(|w| !w.is_empty())?);
        let objects = worktree::objects_of(wt).ok()?;
        Some((self.home.join("git-views").join(format!("s{sid}")), objects))
    }

    /// Bring the session's view to `head`, the commit its work copy holds, before a turn. A view that cannot be made
    /// leaves git in the sandbox without a repository, which the turn's agent is told by git itself; the record says
    /// why. So it is where the open attempts' branches, which no other task's view shows, cannot be read
    /// (`branches_apart`): no view rather than one that shows too much.
    ///
    /// The work copy's `.git` file then names the view, or, with no view (a quick chat, a worktree whose objects
    /// cannot be found, a view that could not be made), a place that is not there: git in the work copy finds no
    /// repository rather than one an agent made, and a repository made anywhere else is its maker's own.
    pub(super) fn git_view_to(&self, sid: i64, task: &Value, live: &Live, head: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let work = lock(&live.fence).work_copy().to_path_buf();
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let branch = task["branch"].as_str().unwrap_or("");
        let dir = self.git_view_place(task_id, sid).map(|(dir, _)| dir);
        self.view_of_copy(sid, task_id, dir, (wt, branch, head), &work);
    }

    /// The view at `dir` of one work copy, `work`, of the worktree, branch and commit of `from`; no view where `dir` is
    /// none. Said in the record as about `task_id`.
    pub(super) fn view_of_copy(
        &self,
        sid: i64,
        task_id: i64,
        dir: Option<PathBuf>,
        from: (&Path, &str, &str),
        work: &Path,
    ) {
        let (wt, branch, head) = from;
        let mut named = None;
        if let (Some(dir), false) = (dir, head.is_empty()) {
            let made = self
                .branches_apart(branch)
                .and_then(|apart| worktree::view(&dir, wt, work, branch, head, &apart));
            match made {
                Ok(_) => named = Some(dir),
                Err(why) => self.note(
                    task_id,
                    "workroom",
                    "session.git_view",
                    json!({"session": sid, "made": false, "why": clip(&why, 600)}),
                ),
            }
        }
        let gitdir = named.unwrap_or_else(|| PathBuf::from(wall::NO_GIT_DIR));
        if let Err(e) = name_git_dir(work, &gitdir) {
            self.note(
                task_id,
                "workroom",
                "session.git_view",
                json!({"session": sid, "made": false, "why": clip(&format!("the work copy's .git file could not be written: {e}"), 600)}),
            );
        }
    }

    /// The record's word on a check that got no view, under the task whose worktree is `repo`. A run in the project's own
    /// folder is about no task, and has none.
    pub(super) fn no_view_for_check(&self, repo: &Path, why: &str) {
        let task = repo
            .strip_prefix(self.home.join("worktrees"))
            .ok()
            .and_then(|name| name.to_str()?.strip_prefix('t')?.parse().ok());
        if let Some(task_id) = task {
            self.note(
                task_id,
                "workroom",
                "session.git_view",
                json!({"check": true, "made": false, "why": clip(why, 600)}),
            );
        }
    }
}

/// The folder, beside a session's own view, that holds those of the other projects its task changes, each by its copy's
/// name (`turn/keep_parts.rs`).
pub(super) fn of_parts(sid: i64) -> String {
    format!("parts-s{sid}")
}

/// Write a `.git` file at the top of `work` that names `gitdir`. The agent has written in the work copy, so nothing on
/// the way is followed ([`fence::sys`]), and whatever it left at that name is replaced: a file or a link by the new
/// file in one step, a folder of its own (a repository it made there) by emptying it first. The name is Workroom's:
/// the copy never takes a `.git` back (`fence`, `copy.rs`).
pub(super) fn name_git_dir(work: &Path, gitdir: &Path) -> std::io::Result<()> {
    use fence::sys;
    use std::ffi::OsStr;
    let top = sys::open_dir_no_links(work)?;
    let new = OsStr::new(".git.workroom-new");
    let name = OsStr::new(".git");
    let _ = sys::unlink_at(&top, new);
    sys::create_at(&top, new, 0o644)?
        .write_all(format!("gitdir: {}\n", gitdir.display()).as_bytes())?;
    match sys::rename_at(&top, new, &top, name) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(rustix::io::Errno::ISDIR.raw_os_error()) => {
            let pin = sys::pin_at(&top, name)?;
            fence::remove::empty_dir(&sys::open_pinned_dir(&pin)?)?;
            sys::rmdir_at(&top, name)?;
            sys::rename_at(&top, new, &top, name)
        }
        Err(e) => {
            let _ = sys::unlink_at(&top, new);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::name_git_dir;
    use std::path::Path;

    fn named(work: &Path) -> String {
        std::fs::read_to_string(work.join(".git")).unwrap()
    }

    #[test]
    fn the_git_file_replaces_what_the_agent_left_and_follows_no_link() {
        let base = std::env::temp_dir().join(format!("wr-git-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let work = base.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let view = Path::new("/views/s1");

        name_git_dir(&work, view).unwrap();
        assert_eq!(named(&work), "gitdir: /views/s1\n");

        // A link the agent put there is replaced, and what it points at is not written.
        let outside = base.join("outside.txt");
        std::fs::write(&outside, "theirs").unwrap();
        std::fs::remove_file(work.join(".git")).unwrap();
        std::os::unix::fs::symlink(&outside, work.join(".git")).unwrap();
        name_git_dir(&work, view).unwrap();
        assert!(!std::fs::symlink_metadata(work.join(".git"))
            .unwrap()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "theirs");
        assert_eq!(named(&work), "gitdir: /views/s1\n");

        // A repository the agent made there is taken away, a link inside it followed nowhere.
        std::fs::remove_file(work.join(".git")).unwrap();
        std::fs::create_dir_all(work.join(".git/objects")).unwrap();
        std::fs::write(work.join(".git/config"), "[core]\n\tfsmonitor = x\n").unwrap();
        std::os::unix::fs::symlink(&base, work.join(".git/up")).unwrap();
        name_git_dir(&work, Path::new(agent::wall::NO_GIT_DIR)).unwrap();
        assert_eq!(
            named(&work),
            format!("gitdir: {}\n", agent::wall::NO_GIT_DIR)
        );
        assert!(outside.exists() && !work.join(".git.workroom-new").exists());

        // A work copy that is itself a link is refused.
        let linked = base.join("linked");
        std::os::unix::fs::symlink(&work, &linked).unwrap();
        assert!(name_git_dir(&linked, view).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
