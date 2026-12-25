//! Whether the remote branch a base follows holds anything the base lacks. Told by the files, not by the commits: work
//! finished here often comes back from the remote as other commits (a pull request that was squashed, or redone).
//!
//! What a merge would do is worked out file by file, from what git has of them: no file, branch or index of the project
//! is touched, and nothing is written into its repository. Not with `git merge-tree`, which merges only since git 2.38
//! (Ubuntu 22.04 has 2.34).

use super::*;
use std::cell::Cell;
use std::collections::HashMap;

/// The most commits of the remote branch that are looked at one by one, and the most looks back at how the project stood
/// before, for all of them together. Past these it cannot be told.
const MOST_COMMITS: u64 = 50;
const MOST_LOOKS: u32 = 100;
/// The most files that are merged line by line for one answer: each costs git a few starts. What is not merged any more
/// counts as one that cannot be.
pub(crate) const MOST_MERGED: u32 = 100;

/// What the remote branch would bring into the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Online {
    /// Nothing: every change of it is in the base already.
    Nothing,
    /// This many changes the base does not have.
    Changes(u64),
    /// Something, and how much of it is new cannot be told truly.
    Something,
}

/// The largest file that is compared line by line.
pub(crate) const LARGEST_FILE: usize = 8 << 20;

/// What taking a change over would do to the files that are here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    /// Not one would change.
    Same,
    /// Some would.
    Differs,
    /// None would, but both sides changed the same lines, each in its own way.
    Clash,
}

/// A file as a commit has it: its mode and its blob, all zeros where there is none.
pub(crate) type Entry = (String, String);

/// The files in which two commits differ, each as it is in the one and in the other.
pub(crate) fn between(
    repo: &Path,
    one: &str,
    other: &str,
) -> Result<HashMap<String, (Entry, Entry)>, String> {
    let raw = git(
        repo,
        &[
            "diff-tree",
            "-r",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "-z",
            one,
            other,
        ],
    )?;
    let mut parts = raw.split('\0');
    let mut files = HashMap::new();
    // ":MODE MODE BLOB BLOB STATUS", then the path.
    while let (Some(head), Some(path)) = (parts.next(), parts.next()) {
        let words: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
        let [mode, new_mode, blob, new_blob, _] = words[..] else {
            return Err("git diff-tree said something else than files".into());
        };
        let entry = |mode: &str, blob: &str| (mode.to_string(), blob.to_string());
        files.insert(
            path.to_string(),
            (entry(mode, blob), entry(new_mode, new_blob)),
        );
    }
    Ok(files)
}

/// A folder only this user can read, for the versions of one file, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, String> {
        use std::os::unix::fs::DirBuilderExt;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("workroom-compare-{}-{n}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The bytes of a blob; None where it is larger than [`LARGEST_FILE`].
pub(crate) fn blob(repo: &Path, id: &str) -> Result<Option<Vec<u8>>, String> {
    let size = one_line(repo, &["cat-file", "-s", id])?;
    if size.parse::<usize>().map_or(true, |n| n > LARGEST_FILE) {
        return Ok(None);
    }
    let out = command(repo, &["cat-file", "blob", id])
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!("the blob {id} could not be read"));
    }
    Ok(Some(out.stdout))
}

/// One text that both sides changed, merged line by line.
pub(crate) struct Merged {
    ours: Vec<u8>,
    /// What it becomes. Where both sides changed the same lines, ours stand.
    text: Vec<u8>,
    pub(crate) clash: bool,
}

/// Merge what both sides made of `was`. None where that cannot be done by lines: one side has no such file, it is a
/// link, no text or too large, or its mode changed; or as many as may be were merged (`left`).
fn merged(
    repo: &Path,
    was: &Entry,
    ours: &Entry,
    theirs: &Entry,
    left: &Cell<u32>,
) -> Result<Option<Merged>, String> {
    if left.get() == 0 {
        return Ok(None);
    }
    if !was.0.starts_with("100") || was.0 != ours.0 || was.0 != theirs.0 {
        return Ok(None);
    }
    left.set(left.get() - 1);
    let (Some(was), Some(ours), Some(theirs)) = (
        blob(repo, &was.1)?,
        blob(repo, &ours.1)?,
        blob(repo, &theirs.1)?,
    ) else {
        return Ok(None);
    };
    by_lines(&was, ours, &theirs)
}

/// Merge what both sides made of the text `was`. None where one of them is no text.
pub(crate) fn by_lines(was: &[u8], ours: Vec<u8>, theirs: &[u8]) -> Result<Option<Merged>, String> {
    let dir = Scratch::new()?;
    for (name, bytes) in [("was", was), ("theirs", theirs), ("ours", &ours)] {
        std::fs::write(dir.0.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    let merge = |how: &[&str]| {
        let args = [&["merge-file", "-p", "-q"], how, &["ours", "was", "theirs"]].concat();
        command(&dir.0, &args)
            .output()
            .map_err(|e| format!("git could not be started: {e}"))
    };
    // It ends with the number of places both changed, and past 127 where it could not merge: no text.
    let out = merge(&[])?;
    match out.status.code() {
        Some(0) => Ok(Some(Merged {
            ours,
            text: out.stdout,
            clash: false,
        })),
        Some(1..=127) => {
            let out = merge(&["--ours"])?;
            Ok((out.status.code() == Some(0)).then_some(Merged {
                ours,
                text: out.stdout,
                clash: true,
            }))
        }
        _ => Ok(None),
    }
}

/// What the change from `was` to `theirs` would do to the files of `ours`.
fn take_over(
    repo: &Path,
    was: &str,
    ours: &str,
    theirs: &str,
    left: &Cell<u32>,
) -> Result<Taken, String> {
    let change = between(repo, was, theirs)?;
    let mut apart = between(repo, ours, theirs)?;
    let mut said = Taken::Same;
    for (path, (was, theirs)) in change {
        // Not among those that differ: it is here as it is there.
        let Some((ours, _)) = apart.remove(&path) else {
            continue;
        };
        if ours == was {
            return Ok(Taken::Differs);
        }
        match merged(repo, &was, &ours, &theirs, left)? {
            Some(m) if m.text != m.ours => return Ok(Taken::Differs),
            Some(m) if !m.clash => {}
            _ => said = Taken::Clash,
        }
    }
    Ok(said)
}

/// Whether the files of `ours` have all of the change from `was` to `theirs`: taking it over would change nothing.
pub(crate) fn has_change(
    repo: &Path,
    was: &str,
    ours: &str,
    theirs: &str,
    left: &Cell<u32>,
) -> Result<bool, String> {
    Ok(take_over(repo, was, ours, theirs, left)? == Taken::Same)
}

/// Whether the merge commit `merge` holds no change of its own: every file is as one of its sides has it, or as git puts
/// the two together by itself.
pub(crate) fn by_itself(
    repo: &Path,
    merge: &str,
    sides: &[&str],
    left: &Cell<u32>,
) -> Result<bool, String> {
    let [ours, theirs] = sides else {
        return Ok(false);
    };
    let forks = git(repo, &["merge-base", "--all", ours, theirs])?;
    let [fork] = forks.lines().collect::<Vec<_>>()[..] else {
        return Ok(false);
    };
    let (change, mut other) = (between(repo, ours, merge)?, between(repo, theirs, merge)?);
    let (since, mut there) = (between(repo, fork, ours)?, between(repo, fork, theirs)?);
    for (path, (_, made)) in change {
        if other.remove(&path).is_none() {
            continue;
        }
        // Neither side has it so: both changed it.
        let (Some((was, ours)), Some((_, theirs))) = (since.get(&path), there.remove(&path)) else {
            return Ok(false);
        };
        match merged(repo, was, ours, &theirs, left)? {
            Some(m) if !m.clash && blob(repo, &made.1)?.as_ref() == Some(&m.text) => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Whether a change that clashes with what is here now was here before, as it is there, and gave way only to later work
/// on the same lines. The project is looked at as it stood after each of its `own` commits, newest first: a time at
/// which the change was simply missing means that it was taken back. `looks`: how many more may be made.
fn was_here(
    repo: &Path,
    own: &[&str],
    parent: &str,
    commit: &str,
    looks: &mut u32,
    left: &Cell<u32>,
) -> Result<bool, String> {
    for then in own {
        if *looks == 0 {
            return Ok(false);
        }
        *looks -= 1;
        match take_over(repo, parent, then, commit, left)? {
            Taken::Same => return Ok(true),
            Taken::Differs => return Ok(false),
            Taken::Clash => {}
        }
    }
    Ok(false)
}

/// What the remote-tracking ref of `up` holds that `base` does not. Fetch first ([`fetch_upstream`]).
///
/// - Where taking it over would change no file, nothing: whatever its commits are called.
/// - Where both changed the same lines, each of its commits is asked for alone: one that was here just so, before later
///   work here on those lines ([`was_here`]), is not missed.
/// - A change that was here and was taken back is not here: it counts as new. One that was here and was later changed, or
///   partly removed, on the same lines counts as here: nothing in the history tells the two apart.
/// - What cannot be told is [`Online::Something`].
pub fn online_brings(repo: &Path, base: &str, up: &Upstream) -> Result<Online, String> {
    let ours = head_of(repo, base)?;
    let theirs = up.tracking.as_str();
    let count = commits_between(repo, &ours, theirs)?;
    if count == 0 {
        return Ok(Online::Nothing);
    }
    if commits_between(repo, theirs, &ours)? == 0 {
        return Ok(Online::Changes(count));
    }
    let forks = git(repo, &["merge-base", "--all", &ours, theirs])?;
    let [fork] = forks.lines().collect::<Vec<_>>()[..] else {
        return Ok(Online::Something);
    };
    let left = Cell::new(MOST_MERGED);
    let whole = take_over(repo, fork, &ours, theirs, &left)?;
    if whole == Taken::Same {
        return Ok(Online::Nothing);
    }
    if count > MOST_COMMITS {
        return Ok(Online::Something);
    }
    let own = git(
        repo,
        &["rev-list", "--first-parent", &format!("{theirs}..{ours}")],
    )?;
    let own: Vec<&str> = own.lines().collect();
    let commits = git(
        repo,
        &["rev-list", "--parents", &format!("{ours}..{theirs}")],
    )?;
    let (mut new, mut looks) = (0, MOST_LOOKS);
    for line in commits.lines() {
        let mut line = line.split(' ');
        let commit = line.next().unwrap_or("");
        let parents: Vec<&str> = line.collect();
        let [parent] = parents[..] else {
            if by_itself(repo, commit, &parents, &left)? {
                continue;
            }
            return Ok(Online::Something);
        };
        match take_over(repo, parent, &ours, commit, &left)? {
            Taken::Same => {}
            Taken::Differs => new += 1,
            Taken::Clash if was_here(repo, &own, parent, commit, &mut looks, &left)? => {}
            Taken::Clash => return Ok(Online::Something),
        }
    }
    // Not every file could be merged: which changes are here was told by the others alone.
    if left.get() == 0 {
        return Ok(Online::Something);
    }
    Ok(match (whole, new) {
        (Taken::Clash, 0) => Online::Nothing,
        (_, 0) => Online::Something,
        (_, new) => Online::Changes(new),
    })
}

/// The files that `base` and the remote-tracking ref of `up` both changed since they parted, each in its own way, so
/// that git does not put the two together ([`clashing`]). One that was not looked at any more counts as well. Fetch
/// first.
pub fn clashes_online(repo: &Path, base: &str, up: &Upstream) -> Result<Vec<String>, String> {
    let ours = head_of(repo, base)?;
    let Some(fork) = parted_at(repo, &ours, &up.tracking) else {
        return Ok(Vec::new());
    };
    let found = clashing(repo, &fork, &ours, &up.tracking, None, &[])?.clashes;
    let mut files = [found.files, found.not_looked].concat();
    files.sort();
    Ok(files)
}

/// The base's own commits that the remote-tracking ref of `up` lacks and that changed one of `files` (any, where none
/// is named), newest first: each with the first line of its message.
pub fn own_work_on(
    repo: &Path,
    base: &str,
    up: &Upstream,
    files: &[String],
) -> Result<Vec<(String, String)>, String> {
    let range = format!("{}..refs/heads/{base}", up.tracking);
    let mut args = vec!["log", "--first-parent", "--format=%H %s", &range, "--"];
    args.extend(files.iter().map(String::as_str));
    Ok(git(repo, &args)?
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(commit, message)| (commit.to_string(), message.to_string()))
        .collect())
}

/// The first line of a commit's message.
pub fn subject_of(repo: &Path, commit: &str) -> Option<String> {
    if commit.is_empty() || commit.starts_with('-') {
        return None;
    }
    one_line(repo, &["show", "-s", "--format=%s", commit]).ok()
}

/// The commit the remote-tracking ref of `up` holds.
pub fn online_tip(repo: &Path, up: &Upstream) -> Result<String, String> {
    let tip = format!("{}^{{commit}}", up.tracking);
    one_line(repo, &["rev-parse", "--verify", &tip])
}
