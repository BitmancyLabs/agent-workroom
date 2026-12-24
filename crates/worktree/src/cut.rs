//! What a finish that was cut half way (Workroom ended in the middle of it) left in the project: whether the task's
//! commit is there, and, when it is not, whether what is staged there is that finish's own and nothing else.
//!
//! [`merge`] stages the task's change and then commits it; [`keep_work`] merges and then commits. A program that ends
//! between the two leaves the change in the folder and in no commit. It may be taken back only where it is exactly
//! what that finish would have put there: anything else may be an edit of the person's.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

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
    let joined = join(s, how, beside, &[], &BTreeMap::new())
        .and_then(|_| compare(s.repo, beside, &staged, how == Join::Keep));
    drop_join(s.repo, beside);
    let differ = joined?;
    Ok(if differ.is_empty() {
        HalfDone::Ours
    } else {
        HalfDone::Unsure(differ)
    })
}

/// The files in which `repo`, with `staged` in it, is not what the same join made in `beside`.
fn compare(
    repo: &Path,
    beside: &Path,
    staged: &[String],
    merging: bool,
) -> Result<Vec<String>, String> {
    let (here, there) = (index_of(repo)?, index_of(beside)?);
    let mut differ: BTreeSet<String> = here
        .symmetric_difference(&there)
        .map(|e| path_of(e).to_string())
        .collect();
    let clashing: BTreeSet<String> = if merging {
        unmerged(repo)?.into_iter().collect()
    } else {
        BTreeSet::new()
    };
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

/// Take back what a cut finish left staged, for a folder [`half_done`] said [`HalfDone::Ours`] of. Edits to other
/// files stay as they are.
pub fn take_back(repo: &Path) -> Result<(), String> {
    let how = if merge_head(repo).is_some() {
        ["merge", "--abort"]
    } else {
        ["reset", "--merge"]
    };
    git(repo, &how).map(|_| ())
}

/// The same where the person said to, though it may hold an edit of theirs: each of `files` is first copied beside
/// itself, with `label` in the copy's name, so nothing they wrote is lost. Gives the copies.
pub fn take_back_beside(repo: &Path, files: &[String], label: &str) -> Result<Vec<String>, String> {
    let clashing = unmerged(repo)?;
    let mut copies = Vec::new();
    for f in files {
        let at = repo.join(f);
        if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let copy = beside(repo, f, label);
        std::fs::copy(&at, repo.join(&copy))
            .map_err(|e| format!("{f} could not be copied to {copy}: {e}"))?;
        copies.push(copy);
        // git takes nothing back over a file that is not as it was staged; `-u` tells it that this one is again.
        if !clashing.contains(f) && !git(repo, &["ls-files", "-z", "--", f])?.is_empty() {
            git(repo, &["checkout-index", "-f", "-u", "--", f])?;
        }
    }
    take_back(repo)?;
    Ok(copies)
}
