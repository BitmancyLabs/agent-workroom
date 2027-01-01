//! A task's worktree and branch: added, checked, set aside, removed and pruned.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::*;

/// Do `work` while nothing else here adds, removes or lists worktrees of the same repository. git keeps an entry for
/// each worktree of a repository and reads all of them to add one or to say where a branch is checked out, and it gives
/// up on an entry that another command has half written or half removed. So two tasks of one project that started in
/// the same moment could fail each other. Other repositories go on meanwhile.
pub(crate) fn alone<T>(repo: &Path, work: impl FnOnce() -> T) -> T {
    static HELD: Mutex<Option<HashMap<PathBuf, Arc<Mutex<()>>>>> = Mutex::new(None);
    // The project may be given by another path, or be a worktree itself: the entries are in the one shared folder.
    let entries = one_line(repo, &["rev-parse", "--git-common-dir"])
        .ok()
        .and_then(|common| repo.join(common).canonicalize().ok())
        .unwrap_or_else(|| repo.to_path_buf());
    let its = HELD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .entry(entries)
        .or_default()
        .clone();
    let _held = its.lock().unwrap_or_else(|e| e.into_inner());
    work()
}

/// A new worktree on a new branch, from the base branch's commit. Returns the commit it starts from.
pub fn worktree_add(
    repo: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
) -> Result<String, String> {
    let base_sha = base_tip(repo, base)?;
    add_new(repo, worktree, branch, &base_sha)?;
    Ok(base_sha)
}

/// The commit the base branch is at.
pub fn base_tip(repo: &Path, base: &str) -> Result<String, String> {
    one_line(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{base}")],
    )
    .map_err(|_| format!("the base branch {base} is not in the repository"))
}

/// A new worktree on a new branch, from `commit`, given as its full name, for work that begins. Other work may have had
/// the branch's name and been sent as it: a push of this one doesn't follow that.
pub fn worktree_add_at(
    repo: &Path,
    worktree: &Path,
    branch: &str,
    commit: &str,
) -> Result<(), String> {
    add_new(repo, worktree, branch, commit)?;
    forget_sent(repo, None, branch)
}

fn add_new(repo: &Path, worktree: &Path, branch: &str, commit: &str) -> Result<(), String> {
    let wt = worktree.to_string_lossy();
    alone(repo, || {
        git(repo, &["worktree", "add", "-b", branch, &wt, commit])
    })
    .map(|_| ())
}

pub fn branch_exists(repo: &Path, branch: &str) -> bool {
    run(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok_and(|(code, _, _)| code == 0)
}

/// Make `copy` hold exactly the files of `commit`, for a check: what the commit tracks, as it is in the commit, and
/// beside it only what the project's ignore rules ignore and an earlier check left there (its build output, so a
/// check need not start every build again). Nothing comes from the worktree itself: no file an agent or a tool left
/// there and did not commit, no empty folder, no build output the agent made. `index` is the copy's own git index
/// (a file Workroom keeps beside it), so a file that did not change is not written again and keeps its time.
///
/// What this does not promise: that the ignored files an earlier check left are sound. A check runs the project's
/// own commands on the agent's code, and that code can write there; the copy is the task's alone, so what one check
/// leaves reaches only later checks of the same task, and, once the person has merged the task's work, the first
/// check of a later task of the project (Workroom seeds a new copy with the build output of a merged task's that was
/// made for the merged commit alone: the code that made it went into the project).
pub fn check_copy(worktree: &Path, commit: &str, copy: &Path, index: &Path) -> Result<(), String> {
    if !copy.is_absolute() || !index.is_absolute() {
        return Err("the check's copy and its index need absolute paths".into());
    }
    let git_dir = one_line(worktree, &["rev-parse", "--absolute-git-dir"])?;
    let commit = one_line(
        worktree,
        &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
    )?;
    let copy_s = copy.to_string_lossy();
    let in_copy = |args: &[&str]| -> Result<(), String> {
        let mut all = vec!["--git-dir", &git_dir, "--work-tree", &copy_s];
        all.extend_from_slice(args);
        let out = command(worktree, &all)
            .env("GIT_INDEX_FILE", index)
            .output()
            .map_err(|e| format!("git could not be started: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "git {} failed: {}",
                verb(args),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    };
    // The commit's files, written where they differ from the copy (a check may have changed one): `--reset`
    // overwrites what is in the way.
    in_copy(&["read-tree", "--reset", "-u", &commit])?;
    // Everything else that is not ignored goes, empty folders and other repositories inside included.
    in_copy(&["clean", "-ffdq"])
}

/// The ignored entries of a check's copy (as [`check_copy`] made it, with its `index`): what the ignore rules of its
/// files leave out, each a path below the copy, a folder that is ignored whole given once with a `/` at its end.
/// These are what an earlier check left there, its build output.
pub fn ignored_in_copy(worktree: &Path, copy: &Path, index: &Path) -> Result<Vec<String>, String> {
    let git_dir = one_line(worktree, &["rev-parse", "--absolute-git-dir"])?;
    let copy_s = copy.to_string_lossy();
    // Run in the copy, so the paths are said from its top.
    let out = command(
        copy,
        &[
            "--git-dir",
            &git_dir,
            "--work-tree",
            &copy_s,
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ],
    )
    .env("GIT_INDEX_FILE", index)
    .output()
    .map_err(|e| format!("git could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

/// The same of a copy of the worktree as it is now, committed or not.
pub fn ignored_in(worktree: &Path, copy: &Path) -> Result<Vec<String>, String> {
    let index = one_line(worktree, &["rev-parse", "--absolute-git-dir"])?;
    ignored_in_copy(worktree, copy, &Path::new(&index).join("index"))
}

/// Take a task's worktree out of the repository again. The branch stays.
pub fn worktree_remove(repo: &Path, worktree: &Path) -> Result<(), String> {
    let wt = worktree.to_string_lossy();
    alone(repo, || {
        git(repo, &["worktree", "remove", "--force", &wt]).map(|_| ())
    })
}

/// Forget the worktrees of `repo` whose folder lies in `under` and is gone (removed by hand, or half removed: its
/// `.git` file is gone), so their branches are free again. Only those: `git worktree prune` would forget every
/// worktree of the repository whose folder cannot be found, a person's own on a disk that is not plugged in
/// included. A locked worktree is kept, as git keeps it, but for one that git was ended in making. Says how many were
/// forgotten.
pub fn prune_under(repo: &Path, under: &Path) -> usize {
    alone(repo, || {
        forget_missing(repo, |folder| folder.starts_with(under) && folder != under)
    })
}

/// Forget the worktree that was at `folder`, where that is gone, so that one can be made there.
pub fn forget_gone(repo: &Path, folder: &Path) {
    alone(repo, || forget_missing(repo, |at| at == folder));
}

/// Forget the worktrees whose folder (as git has it) `which` says, when their `.git` file is not there: what
/// `git worktree prune` does for each, through the same files. Called with the repository [`alone`].
fn forget_missing(repo: &Path, which: impl Fn(&Path) -> bool) -> usize {
    let Ok(common) = one_line(repo, &["rev-parse", "--git-common-dir"]) else {
        return 0;
    };
    let Ok(entries) = std::fs::read_dir(repo.join(common).join("worktrees")) else {
        return 0;
    };
    let mut gone = 0;
    for entry in entries.flatten() {
        let admin = entry.path();
        if std::fs::symlink_metadata(admin.join("locked")).is_ok() && !half_made(&admin) {
            continue;
        }
        // "gitdir" holds the path of the worktree's `.git` file.
        let Ok(gitdir) = std::fs::read_to_string(admin.join("gitdir")) else {
            continue;
        };
        let gitfile = PathBuf::from(gitdir.trim_end_matches(['\n', '\r']));
        let Some(folder) = gitfile.parent() else {
            continue;
        };
        if !which(folder) || std::fs::symlink_metadata(&gitfile).is_ok() {
            continue;
        }
        if std::fs::remove_dir_all(&admin).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// Whether git was ended while it made the worktree with this entry: it locks one meanwhile, and leaves that lock, which
/// is nobody's wish.
fn half_made(entry: &Path) -> bool {
    std::fs::read_to_string(entry.join("locked")).is_ok_and(|why| why.trim() == "initializing")
}

/// git was ended while it wrote the files of this worktree: take those that are not there as they are in its commit, so
/// that only what somebody put there or changed counts as work. Without this each file counts, as git writes its list of
/// them last. Nothing for any other worktree.
pub fn take_as_made(dir: &Path) -> Result<(), String> {
    let entry = PathBuf::from(one_line(dir, &["rev-parse", "--absolute-git-dir"])?);
    if !half_made(&entry) {
        return Ok(());
    }
    // Whoever wrote that list was ended too.
    let _ = std::fs::remove_file(entry.join("index.lock"));
    git(dir, &["read-tree", "HEAD"])?;
    let missing = command(dir, &["ls-files", "-z", "--deleted"]).output();
    let missing = missing.map_err(|e| format!("git could not be started: {e}"))?;
    let skip = ["update-index", "-z", "--skip-worktree", "--stdin"];
    git_with_input(dir, &skip, missing.stdout).map(|_| ())
}

/// Take a task's worktree out of the repository at once, leaving its files to be deleted later: the folder is
/// renamed to `aside` (a name beside it, on the same file system), and git forgets the worktree, as `git worktree
/// remove` would. Deleting a worktree of many files (a `target` or `node_modules` folder of gigabytes) takes long;
/// this takes no longer than a rename. The branch stays.
pub fn worktree_set_aside(repo: &Path, worktree: &Path, aside: &Path) -> Result<(), String> {
    std::fs::rename(worktree, aside).map_err(|e| {
        format!(
            "{} could not be moved aside: {e}",
            worktree.to_string_lossy()
        )
    })?;
    alone(repo, || forget_missing(repo, |folder| folder == worktree));
    Ok(())
}

/// Whether `dir` is a working git worktree, at its top: not a folder whose `.git` is gone or points nowhere (one a
/// removal left half done, say), nor a folder inside another repository.
pub fn is_worktree(dir: &Path) -> bool {
    if !dir.join(".git").exists() {
        return false;
    }
    match (
        one_line(dir, &["rev-parse", "--show-toplevel"]),
        dir.canonicalize(),
    ) {
        (Ok(top), Ok(here)) => Path::new(&top).canonicalize().is_ok_and(|t| t == here),
        _ => false,
    }
}

/// The worktree that has `branch` checked out, if one has: the project folder itself or a worktree added to it. Asked
/// of `for-each-ref`'s `worktreepath` (git 2.23), not of `worktree list -z`, which git before 2.36 does not know: Ubuntu
/// 22.04 has git 2.34.
pub fn checked_out_at(repo: &Path, branch: &str) -> Result<Option<PathBuf>, String> {
    let path = alone(repo, || {
        one_line(
            repo,
            &[
                "for-each-ref",
                "--count=1",
                "--format=%(worktreepath)",
                &format!("refs/heads/{branch}"),
            ],
        )
    })?;
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

/// Where a finished task's own commits are kept ([`keep_finished`]): never a branch, so no push of a branch or of
/// the base takes them along.
pub const FINISHED: &str = "refs/workroom/finished";

/// Keep a finished task's last commit, and with it each commit of its turns, under [`FINISHED`]`/NAME`: the base
/// holds the task's work as one commit ([`crate::merge`]), and the task's change, turn by turn, still reads from
/// here once its branch is gone.
pub fn keep_finished(repo: &Path, name: &str, commit: &str) -> Result<(), String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(format!("{name:?} is not a name for a finished task"));
    }
    git(repo, &["update-ref", &format!("{FINISHED}/{name}"), commit]).map(|_| ())
}

/// Delete a task's branch, but only where nothing is lost by it: the base branch holds its last commit, or it is kept
/// as a finished task's ([`keep_finished`]), and no worktree has it checked out. Says whether it was deleted. A
/// branch that is not there is not deleted again.
pub fn remove_branch_if_held(repo: &Path, branch: &str, base: &str) -> Result<bool, String> {
    let name = format!("refs/heads/{branch}");
    let Ok(tip) = one_line(repo, &["rev-parse", "--verify", "--quiet", &name]) else {
        return Ok(false);
    };
    if tip.is_empty() {
        return Ok(false);
    }
    let held = run(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            &tip,
            &format!("refs/heads/{base}"),
        ],
    )?
    .0 == 0
        || !git(
            repo,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "--contains",
                &tip,
                FINISHED,
            ],
        )?
        .trim()
        .is_empty();
    if !held {
        return Ok(false);
    }
    if checked_out_at(repo, branch)?.is_some() {
        return Ok(false);
    }
    // Deleted only if it is still at the commit just looked at.
    git(repo, &["update-ref", "-d", &name, &tip])?;
    Ok(true)
}

/// Whether a merge is in progress in this folder, by git's own files alone: no git program is started, so it may be asked
/// at every turn.
pub fn merging(dir: &Path) -> bool {
    merge_began(dir).is_some()
}

/// When the merge in progress in this folder began, asked the same way; none when there is none.
pub fn merge_began(dir: &Path) -> Option<std::time::SystemTime> {
    let dot = dir.join(".git");
    let git_dir = match std::fs::read_to_string(&dot) {
        // A worktree's is a file that says where its folder is.
        Ok(text) => dir.join(text.trim().strip_prefix("gitdir:")?.trim()),
        Err(_) => dot,
    };
    let file = git_dir.join("MERGE_HEAD").metadata().ok()?;
    (dir.is_absolute() && file.is_file()).then(|| file.modified().ok())?
}

/// The commit a merge in progress in this folder is bringing in, if there is one.
pub fn merge_head(dir: &Path) -> Option<String> {
    one_line(dir, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
        .ok()
        .filter(|s| !s.is_empty())
}
