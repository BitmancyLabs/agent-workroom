//! The person's files in a project folder that no commit holds, where a merge would write. Git asks before it writes
//! over a new file it would take in, but takes a file that an ignore rule leaves out for something of no value, and
//! writes over it without a word. It may be the only one there is: a `.env`, private notes, what a program saved. So
//! before anything is merged into a project's own folder, or taken back out of it, this is looked at, and the person is
//! told which files they are. The same holds for a task's own copy, where the project's newer files come in.

use super::*;
use std::collections::{BTreeSet, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

/// What stands in `dir`, in no commit and not staged, in a place that the files of `writes` (two commits as `git diff`
/// takes them) would take, and git would write over: an ignored file or link of that name, one where a folder has to
/// be, or a folder with such files in it where a file has to be. A new file that no rule leaves out is not named: git
/// refuses to write over that one itself. A file with the very bytes that would be written is named too: it would be the
/// merge's then, and go with it when that is taken back or undone. Sorted.
pub(crate) fn never_saved(dir: &Path, writes: &str) -> Result<Vec<String>, String> {
    let seen_by_git: HashSet<OsString> =
        raw_names(dir, &["ls-files", "--others", "--exclude-standard", "-z"])?
            .into_iter()
            .collect();
    let mut there = untracked_where(dir, &[writes])?;
    there.retain(|p| !seen_by_git.contains(p.as_os_str()));
    Ok(there
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// What no commit holds and git does not track, each file by itself, where the last commit's files come back when what is
/// staged is taken back. Git does not do that over a new file, and deletes an ignored one without a word. The folder of a
/// repository that is linked there (a submodule) is in nobody's way: git leaves it as it is.
pub(crate) fn in_the_way_back(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for at in untracked_where(dir, &["-R", "--cached", "HEAD"])? {
        let was = at.to_str().and_then(|f| version_at(dir, "HEAD", f));
        if was.is_some_and(|v| v.mode() == "160000") && dir.join(&at).is_dir() {
            continue;
        }
        let mut list = command(dir, &["ls-files", "--others", "-z", "--"]);
        list.arg(&at);
        files.extend(names_of(list, "ls-files")?.into_iter().map(PathBuf::from));
    }
    Ok(files)
}

/// What stands in the places that the files of a `git diff` of `writes` would take and git does not track, or a folder
/// with such a thing in it. Sorted.
fn untracked_where(dir: &Path, writes: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut diff = vec![
        "diff",
        "--name-only",
        "--no-renames",
        "--no-ext-diff",
        "--diff-filter=d",
        "-z",
    ];
    diff.extend(writes);
    let incoming = raw_names(dir, &diff)?;
    let there: BTreeSet<PathBuf> = incoming.iter().filter_map(|f| stands_at(dir, f)).collect();
    if there.is_empty() {
        return Ok(Vec::new());
    }
    let tracked: HashSet<OsString> = raw_names(dir, &["ls-files", "-z"])?.into_iter().collect();
    Ok(there
        .into_iter()
        .filter(|p| holds_untracked(dir, p, &tracked))
        .collect())
}

/// Whether the file at `path` is, byte for byte, what `commit` has there.
fn is_as_in(dir: &Path, path: &Path, commit: &str) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    std::fs::symlink_metadata(dir.join(path)).is_ok_and(|m| m.is_file())
        && version_at(dir, commit, name).is_some_and(|v| {
            v.is_plain()
                && one_line(dir, &["hash-object", "--no-filters", "--", name]) == Ok(v.object)
        })
}

/// Before a merge of `what` into a task's copy at `worktree`: an error in words where it would write over a file there
/// that no commit holds. Nothing is changed.
pub(crate) fn merge_keeps_the_copys(worktree: &Path, what: &str) -> Result<(), String> {
    copys_words(worktree, &never_saved(worktree, &format!("HEAD...{what}"))?)
}

/// The same before the copy moves to the commit `to` in one step, which nothing takes back: a file that is there as `to`
/// has it stays as it is.
pub(crate) fn move_keeps_the_copys(worktree: &Path, to: &str) -> Result<(), String> {
    let mut files = never_saved(worktree, &format!("HEAD..{to}"))?;
    files.retain(|f| !is_as_in(worktree, Path::new(f), to));
    copys_words(worktree, &files)
}

fn copys_words(worktree: &Path, files: &[String]) -> Result<(), String> {
    let (is, it, one) = match files {
        [] => return Ok(()),
        [_] => ("is", "it", "a file"),
        _ => ("are", "them", "files"),
    };
    Err(format!(
        "{} in the task's own copy {is} in no commit, because an ignore rule leaves {it} out, and {one} of the same name \
         from the project would replace {it} for good. Move or rename {it} first, in {}, then try again",
        some_paths(files),
        worktree.display()
    ))
}

/// Why nothing was written, naming what [`never_saved`] found, and what to do before `again` ("finish again").
pub(crate) fn never_saved_words(dir: &Path, files: &[String], again: &str) -> String {
    let (is, it, one) = match files {
        [_] => ("is", "it", "a file"),
        _ => ("are", "them", "files"),
    };
    let why = if is_kept(dir) {
        format!("in your folder {is} left out of its saved versions")
    } else {
        format!("in the project folder {is} in no commit, because an ignore rule leaves {it} out")
    };
    format!(
        "{} {why}, and {one} of the same name would replace {it} for good. Move or rename {it} first, then {again}",
        some_paths(files)
    )
}

/// Run git and give the names it lists, as they are on the disk.
fn raw_names(dir: &Path, args: &[&str]) -> Result<Vec<OsString>, String> {
    names_of(command(dir, args), verb(args))
}

fn names_of(mut list: std::process::Command, verb: &str) -> Result<Vec<OsString>, String> {
    let out = list
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {verb} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| OsString::from_vec(n.to_vec()))
        .collect())
}

/// What is in the way of writing a file at `file` below `dir`: the first thing on the way there that is no folder, or
/// what is at the place itself. No link is followed.
fn stands_at(dir: &Path, file: &OsStr) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    for part in file.as_bytes().split(|b| *b == b'/') {
        at.push(OsStr::from_bytes(part));
        match std::fs::symlink_metadata(dir.join(&at)) {
            Ok(m) if m.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            // One that cannot be looked at may be the person's too.
            _ => return Some(at),
        }
    }
    Some(at)
}

/// Is `path` something git does not track, or a folder with such a thing in it? A folder that cannot be read counts.
fn holds_untracked(dir: &Path, path: &Path, tracked: &HashSet<OsString>) -> bool {
    if tracked.contains(path.as_os_str()) {
        return false;
    }
    let at = dir.join(path);
    if !std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir()) {
        return true;
    }
    let Ok(read) = std::fs::read_dir(&at) else {
        return true;
    };
    read.into_iter().any(|e| match e {
        Ok(e) => holds_untracked(dir, &path.join(e.file_name()), tracked),
        Err(_) => true,
    })
}
