//! Area: Sandboxes.
//! Whether a turn's work copy could stand in for a git repository (`HEAD` or `.git` below its top, or past the entry
//! limit), cached per turn on [`Engine`].

use super::*;

const MAX_ENTRIES: usize = 100_000;
pub(super) const NO_GIT_REPO: &str = "This step only reads the work: `git` is refused here because the work holds a `HEAD` entry or a `.git` entry below the top (or too many files to check) that git could run settings from.";
pub(super) const NO_GIT_SHARED: &str = "This step only reads the work: `git` is refused here because this turn shows a folder you shared or another part of the project.";

/// True when `root` holds `HEAD` anywhere, `.git` below its top (or a non-file `.git` at its top),
/// exceeds `MAX_ENTRIES`, or cannot be read. Follows no link.
pub(super) fn work_may_hold_repo(root: &Path) -> bool {
    let (mut stack, mut seen) = (vec![(root.to_path_buf(), true)], 0usize);
    while let Some((dir, top)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return true;
        };
        for entry in entries {
            let Ok(entry) = entry else { return true };
            seen += 1;
            let name = entry.file_name();
            if seen > MAX_ENTRIES || name == "HEAD" {
                return true;
            }
            let Ok(ft) = entry.file_type() else {
                return true;
            };
            if name == ".git" {
                if !top || !ft.is_file() {
                    return true;
                }
                continue;
            }
            if ft.is_dir() {
                stack.push((entry.path(), false));
            }
        }
    }
    false
}

impl Engine {
    /// Why `git` may not run unasked under rule `ask`, or `None` when allowed.
    pub(super) fn git_look_refusal(
        &self,
        turn_id: Option<i64>,
        work: Option<&Path>,
        other: bool,
    ) -> Option<&'static str> {
        if other {
            return Some(NO_GIT_SHARED);
        }
        let Some(work) = work else {
            return Some(NO_GIT_REPO);
        };
        let found = match turn_id {
            Some(id) => {
                let cached = lock(&self.git_repos).get(&id).copied();
                cached.unwrap_or_else(|| {
                    let ans = work_may_hold_repo(work);
                    let mut map = lock(&self.git_repos);
                    if map.len() > 256 {
                        map.clear();
                    }
                    map.insert(id, ans);
                    ans
                })
            }
            None => work_may_hold_repo(work),
        };
        found.then_some(NO_GIT_REPO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_head_or_dot_git_without_following_links() {
        let dir = testdir::TestDir::new("workroom", "git-look");
        let (work, away) = (dir.path().join("work"), dir.path().join("outside"));
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        std::fs::write(away.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::os::unix::fs::symlink(&away, work.join("link")).unwrap();
        assert!(!work_may_hold_repo(&work));
        std::fs::create_dir_all(work.join("ev")).unwrap();
        std::fs::write(work.join("ev/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert!(work_may_hold_repo(&work));
        std::fs::remove_file(work.join("ev/HEAD")).unwrap();
        std::fs::create_dir_all(work.join("sub/.git")).unwrap();
        assert!(work_may_hold_repo(&work));
    }

    #[test]
    fn ignores_top_dot_git_file_only() {
        let dir = testdir::TestDir::new("workroom", "git-look-top");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        // Workroom itself writes a `.git` file at the top of every work copy (`name_git_dir`).
        std::fs::write(work.join(".git"), "gitdir: /nowhere\n").unwrap();
        assert!(!work_may_hold_repo(&work));
        std::fs::remove_file(work.join(".git")).unwrap();
        std::fs::create_dir_all(work.join(".git")).unwrap();
        assert!(work_may_hold_repo(&work));
        std::fs::remove_dir(work.join(".git")).unwrap();
        std::fs::write(work.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert!(work_may_hold_repo(&work));
    }
}
