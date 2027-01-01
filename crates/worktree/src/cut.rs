//! What a finish that was cut half way (Workroom ended in the middle of it) left in the project: whether the task's
//! commit is there, and, when it is not, whether what is staged there is that finish's own and nothing else.
//!
//! [`merge`] stages the task's change and then commits it; [`keep_work`] merges and then commits. A program that ends
//! between the two leaves the change in the folder and in no commit. It may be taken back only where it is exactly
//! what that finish would have put there: anything else may be an edit of the person's.

use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// What a cut finish left of itself in the project's folder.
#[derive(Debug, PartialEq, Eq)]
pub enum HalfDone {
    /// Nothing of it is staged there.
    Nothing,
    /// All that is staged there is the finish's own, untouched since: it can be taken back.
    Ours,
    /// Something is staged there that is not, or not only, what the finish would have put there: these files, where
    /// they are known. It is not for this program to take back.
    Unsure(Vec<String>),
}

/// The commits `branch` got after `since`, newest first, each with its whole message; those a merge brought with it are
/// not among them.
pub fn commits_after(
    repo: &Path,
    since: &str,
    branch: &str,
) -> Result<Vec<(String, String)>, String> {
    let out = git(
        repo,
        &[
            "log",
            "--first-parent",
            "-z",
            "--format=%H%n%B",
            &format!("{since}..refs/heads/{branch}"),
        ],
    )?;
    Ok(out
        .split('\0')
        .filter_map(|c| c.split_once('\n'))
        .map(|(sha, message)| (sha.trim().to_string(), message.trim().to_string()))
        .collect())
}

/// Whether the work that went into `branch` as `commit` is there still: in its history, or in one of `after` with the
/// same files, as when only its message was written anew. Not when that cannot be read.
pub fn still_holds(repo: &Path, branch: &str, commit: &str, after: &[(String, String)]) -> bool {
    let tip = format!("refs/heads/{branch}");
    if is_ancestor(repo, commit, &tip).unwrap_or(false) {
        return true;
    }
    let files = |of: &str| git(repo, &["rev-parse", "--verify", &format!("{of}^{{tree}}")]).ok();
    files(commit).is_some_and(|its| {
        after
            .iter()
            .any(|(sha, _)| files(sha).as_ref() == Some(&its))
    })
}

/// Every entry of the index: mode, content, stage and path.
fn index_of(dir: &Path) -> Result<BTreeSet<String>, String> {
    Ok(split_names(&git(dir, &["ls-files", "--stage", "-z"])?)
        .into_iter()
        .collect())
}

/// The path of an entry of [`index_of`].
fn path_of(entry: &str) -> &str {
    entry.split_once('\t').map_or(entry, |(_, path)| path)
}

/// How the folder looks to [`half_done`], cheaply: the same words again mean that it would find the same. They hold the
/// commit it is on, a merge in progress, what is staged, and the time and size of each file that is changed there.
pub fn look_of(repo: &Path) -> Result<String, String> {
    let mut look = format!("{} {}\n", head(repo)?, merge_head(repo).unwrap_or_default());
    look.push_str(&git(
        repo,
        &["status", "--porcelain=v2", "-z", "--untracked-files=no"],
    )?);
    for f in changed_since(repo, "HEAD")? {
        let about = std::fs::symlink_metadata(repo.join(&f))
            .ok()
            .map(|m| (m.len(), m.modified().ok()));
        look.push_str(&format!("\n{f} {about:?}"));
    }
    Ok(look)
}

/// What a finish of `s.work` that was cut left staged in `s.repo`. The same two sides are joined again in a new
/// worktree at `beside` (removed again), and the two are held against each other, file by file.
pub fn half_done(s: &Sides, how: Join, beside: &Path) -> Result<HalfDone, String> {
    let theirs = merge_head(s.repo);
    let staged = staged(s.repo)?;
    if theirs.is_none() && staged.is_empty() {
        return Ok(HalfDone::Nothing);
    }
    // A merge of something else, or one that a finish into a repository never leaves in progress, is the person's. Such
    // a finish leaves only that of the newest version online, which its work joined.
    let its_own_merge = match &theirs {
        Some(commit) if how == Join::Finish => {
            online_in(s.repo, s.base, s.work).as_ref() == Some(commit)
        }
        Some(commit) => how == Join::Keep && commit == s.work,
        None => how == Join::Finish,
    };
    if !its_own_merge || head(s.repo)? != s.tip {
        return Ok(HalfDone::Unsure(staged));
    }
    let joined =
        join(s, how, beside, &[], &BTreeMap::new()).and_then(|_| compare(s.repo, beside, &staged));
    drop_join(s.repo, beside);
    let differ = joined?;
    Ok(if differ.is_empty() {
        HalfDone::Ours
    } else {
        HalfDone::Unsure(differ)
    })
}

/// The files in which `repo`, with `staged` in it, is not what the same join made in `beside`.
fn compare(repo: &Path, beside: &Path, staged: &[String]) -> Result<Vec<String>, String> {
    let (here, there) = (index_of(repo)?, index_of(beside)?);
    let mut differ: BTreeSet<String> = here
        .symmetric_difference(&there)
        .map(|e| path_of(e).to_string())
        .collect();
    let clashing: BTreeSet<String> = unmerged(repo)?.into_iter().collect();
    // A file with both sides marked in it is in the folder only: its bytes are held against each other.
    for f in &clashing {
        if std::fs::read(repo.join(f)).ok() != std::fs::read(beside.join(f)).ok() {
            differ.insert(f.clone());
        }
    }
    // Edited since it was staged.
    let edited = names(repo, &["diff", "--name-only", "--no-renames", "-z"])?;
    differ.extend(
        edited
            .into_iter()
            .filter(|f| staged.contains(f) && !clashing.contains(f)),
    );
    Ok(differ.into_iter().collect())
}

/// Take back what a merge, a pick or an undo of Workroom's own left in `repo` in no commit: one that met a clash, or a cut
/// finish that [`half_done`] said [`HalfDone::Ours`] of. Edits to other files stay as they are. An error: it is there
/// still, all of it or some.
pub fn take_back(repo: &Path) -> Result<(), String> {
    take_back_but(repo, &[])
}

/// The files with an edit of the person's that is in no commit, for [`take_back_but`]: to be asked before a merge begins.
pub(crate) fn edited(repo: &Path) -> Result<Vec<String>, String> {
    let mut files = changed_since(repo, "HEAD")?;
    files.retain(|f| std::fs::symlink_metadata(repo.join(f)).is_ok());
    Ok(files)
}

/// [`take_back`], but for the files of `mine`, which were [`edited`] before the merge began. Git can name one of them as
/// clashing and not touch it (it has another name on the other side, where it was removed), and would put the last commit's
/// version over the edit.
pub(crate) fn take_back_but(repo: &Path, mine: &[String]) -> Result<(), String> {
    // Into the empty place of a disk that is away the files would go where nobody finds them.
    if is_kept(repo) {
        is_in_place(repo)?;
    }
    let untracked = in_the_way_back(repo)?;
    if !untracked.is_empty() {
        let named: Vec<String> = untracked
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        return Err(format!(
            "{} would be lost, as no commit has it and the project's own files go there",
            some_paths(&named)
        ));
    }
    // A file with another time and the same content is no edit.
    let _ = run(repo, &["update-index", "-q", "--refresh"]);
    for file in unmerged(repo)? {
        match version_at(repo, "HEAD", &file) {
            Some(v) if mine.contains(&file) => {
                let entry = format!("{},{},{file}", v.mode(), v.object);
                let put = ["update-index", "--add", "--replace", "--cacheinfo", &entry];
                git(repo, &put)?;
            }
            // Git does not take a folder away to put a file back. What clashes in it only the merge wrote.
            None if file_above(repo, &file).is_some() => put(repo, &file, None)?,
            _ => {}
        }
    }
    let how = if merge_head(repo).is_some() {
        ["merge", "--abort"]
    } else {
        ["reset", "--merge"]
    };
    git(repo, &how).map(|_| ())
}

/// The file that the last commit has where `file` needs a folder.
fn file_above(repo: &Path, file: &str) -> Option<String> {
    let mut above = Path::new(file).ancestors().skip(1).filter_map(Path::to_str);
    above
        .find(|a| version_at(repo, "HEAD", a).is_some_and(|v| v.is_plain() || v.mode() == "120000"))
        .map(str::to_string)
}

/// Where the copy of `file` goes: beside it, or beside the file that the folder it is in becomes again.
fn copy_of(repo: &Path, file: &str, label: &str) -> String {
    let leaf = Path::new(file).file_name().unwrap_or_default();
    let by = match file_above(repo, file) {
        Some(above) => Path::new(&above).with_file_name(leaf),
        None => Path::new(file).to_path_buf(),
    };
    beside(repo, &by.to_string_lossy(), label)
}

/// Take back what an undo of a keep ([`undo_keep`]) left in the kept `folder` when it was cut before its commit. The
/// history is Workroom's own, so the undo is too; a file that was edited since is kept beside ([`take_back_beside`]).
/// Cheap where there is none.
pub fn take_back_undo(folder: &Path, label: &str) -> Result<Vec<String>, String> {
    let cut = || one_line(folder, &["rev-parse", "--verify", "-q", "REVERT_HEAD"]).is_ok();
    if !is_kept(folder) || !cut() {
        return Ok(Vec::new());
    }
    let _alone = one_undo();
    if !cut() {
        return Ok(Vec::new());
    }
    let staged = staged(folder)?;
    let mut files = names(folder, &["diff", "--name-only", "--no-renames", "-z"])?;
    files.retain(|f| staged.contains(f));
    take_back_beside(folder, &files, label)
}

/// [`take_back`] where the person said to, though it may hold an edit of theirs: each of `files` is first copied beside
/// itself, with `label` in the copy's name, so nothing they wrote is lost. What git does not track and is in the way goes
/// there itself. Gives the copies.
pub fn take_back_beside(repo: &Path, files: &[String], label: &str) -> Result<Vec<String>, String> {
    if is_kept(repo) {
        is_in_place(repo)?;
    }
    let mut copies = Vec::new();
    let done = put_beside(repo, files, label, &mut copies).and_then(|()| take_back(repo));
    if let Err(e) = done {
        // It is tried again, and would leave one more copy each time.
        copies.iter().for_each(|c| c.back(repo));
        return Err(e);
    }
    Ok(copies.into_iter().map(|c| c.copy).collect())
}

/// A file of the person's that [`put_beside`] copied or moved to `copy`.
struct Beside {
    of: PathBuf,
    copy: String,
    /// Something else, or nothing, is in its own place since.
    gone: bool,
}

impl Beside {
    /// Back to its own place. The copy stays where that cannot be, or where the file changed meanwhile.
    fn back(&self, repo: &Path) {
        let (at, copy) = (repo.join(&self.of), repo.join(&self.copy));
        if self.gone || std::fs::symlink_metadata(&at).is_err() {
            if let Some(dir) = at.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::rename(&copy, &at);
        } else if matches!((std::fs::read(&at), std::fs::read(&copy)), (Ok(a), Ok(b)) if a == b) {
            let _ = std::fs::remove_file(&copy);
        }
    }
}

/// The copies [`take_back_beside`] makes before it takes anything back, each told to `copies` as soon as it is there.
fn put_beside(
    repo: &Path,
    files: &[String],
    label: &str,
    copies: &mut Vec<Beside>,
) -> Result<(), String> {
    let clashing = unmerged(repo)?;
    for f in files {
        let at = repo.join(f);
        if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let copy = copy_of(repo, f, label);
        if let Err(e) = std::fs::copy(&at, repo.join(&copy)) {
            // A part of it, on a full disk. The name was free before.
            let _ = std::fs::remove_file(repo.join(&copy));
            return Err(format!("{f} could not be copied to {copy}: {e}"));
        }
        copies.push(Beside {
            of: f.into(),
            copy,
            gone: false,
        });
        // git takes nothing back over a file that is not as it was staged; `-u` tells it that this one is again.
        if !clashing.contains(f) && !git(repo, &["ls-files", "-z", "--", f])?.is_empty() {
            git(repo, &["checkout-index", "-f", "-u", "--", f])?;
            copies
                .iter_mut()
                .last()
                .into_iter()
                .for_each(|c| c.gone = true);
        }
    }
    for of in in_the_way_back(repo)? {
        let name = of.to_string_lossy().trim_end_matches('/').to_string();
        let copy = copy_of(repo, &name, label);
        std::fs::rename(repo.join(&of), repo.join(&copy))
            .map_err(|e| format!("{name} could not be moved to {copy}: {e}"))?;
        copies.push(Beside {
            of,
            copy,
            gone: true,
        });
    }
    Ok(())
}
