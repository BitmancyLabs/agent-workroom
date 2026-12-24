//! The files in which two lines of work clash, told before anyone brings them together: those that both changed since
//! they parted, each in its own way, so that git does not put the two together by itself.
//!
//! It is worked out file by file, as [`online_brings`] is: no file, branch or index is touched, and nothing is written
//! into the repository. A file one side renamed is looked for under its new name, as a merge does, and what
//! `.gitattributes` says of merging is honoured.
//!
//! It is as near as can be told without merging: a folder in place of a file, or both sides renaming one file, is not
//! told apart from other clashes.

use super::online::{between, blob, by_lines, Entry, LARGEST_FILE};
use super::*;
use std::collections::HashMap;

/// The most files that are merged line by line for one answer: each costs git a few starts.
const MOST_MERGED: usize = 100;
/// How many names go to git in one call.
const NAMES_AT_ONCE: usize = 500;

/// Where two lines of work clash, each list by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clashes {
    pub files: Vec<String>,
    /// Files both changed that were not looked at, once as many as may be were.
    pub not_looked: Vec<String>,
}

/// A task's work beside the newest version of its project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beside {
    /// Whether the project has anything the task's work does not have yet. Of a plain folder's files that were not saved
    /// yet, those the task changed too are looked at.
    pub newer: bool,
    pub clashes: Clashes,
}

/// Files of a plain folder as they are on the disk, where the last commit has them otherwise: what each is, and the
/// bytes of each by the name git would give them.
#[derive(Default)]
struct OnDisk {
    files: HashMap<String, Entry>,
    bytes: HashMap<String, Vec<u8>>,
}

impl OnDisk {
    /// Look at `names` in `folder`.
    fn look<'a>(folder: &Path, names: impl Iterator<Item = &'a String>) -> Result<OnDisk, String> {
        let names: Vec<&str> = names.map(String::as_str).collect();
        let mut found = OnDisk::default();
        for some in names.chunks(NAMES_AT_ONCE) {
            let how = [
                "status",
                "--porcelain=v1",
                "-z",
                "--no-renames",
                "--untracked-files=all",
                "--",
            ];
            let out = git(folder, &[&how, some].concat())?;
            for name in out.split('\0').filter_map(|e| e.get(3..)) {
                let entry = found.read(folder, name)?;
                found.files.insert(name.to_string(), entry);
            }
        }
        Ok(found)
    }

    fn read(&mut self, folder: &Path, name: &str) -> Result<Entry, String> {
        use std::os::unix::fs::PermissionsExt;
        let entry = |mode: &str, id: String| (mode.to_string(), id);
        let path = folder.join(name);
        let Ok(is) = std::fs::symlink_metadata(&path) else {
            return Ok(entry(NO_MODE, String::new()));
        };
        // Neither a link nor a file that is too large is read: it counts as one that nothing fits.
        if !is.is_file() || is.len() > LARGEST_FILE as u64 {
            return Ok(entry("not read", String::new()));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
        let id = git_with_input(folder, &["hash-object", "--stdin"], &bytes)?;
        let id = id.trim().to_string();
        self.bytes.insert(id.clone(), bytes);
        let runs = is.permissions().mode() & 0o100 != 0;
        Ok(entry(if runs { "100755" } else { "100644" }, id))
    }
}

/// The mode git gives for a file that is not there.
const NO_MODE: &str = "000000";

/// Whether both are the same file, or neither is there.
fn same(a: &Entry, b: &Entry) -> bool {
    a == b || (a.0 == NO_MODE && b.0 == NO_MODE)
}

fn plain_file(e: &Entry) -> bool {
    e.0.starts_with("100")
}

/// The files that were renamed between two commits: by its old name, how each is now.
fn renamed(repo: &Path, from: &str, to: &str) -> Result<HashMap<String, Entry>, String> {
    let raw = git(
        repo,
        &[
            "diff-tree",
            "-r",
            "--raw",
            "--no-abbrev",
            "-M",
            "--diff-filter=R",
            "-z",
            from,
            to,
        ],
    )?;
    let mut parts = raw.split('\0');
    let mut now = HashMap::new();
    // ":MODE MODE BLOB BLOB R100", then the old name and the new one.
    while let (Some(head), Some(old), Some(_)) = (parts.next(), parts.next(), parts.next()) {
        let words: Vec<&str> = head.split(' ').collect();
        let [_, mode, _, blob, _] = words[..] else {
            return Err("git diff-tree said something else than renamed files".into());
        };
        now.insert(old.to_string(), (mode.to_string(), blob.to_string()));
    }
    Ok(now)
}

/// What `.gitattributes` says of merging each of `names`: only where it says something.
fn told_to_merge(repo: &Path, names: &[&str]) -> Result<HashMap<String, String>, String> {
    let mut told = HashMap::new();
    for some in names.chunks(NAMES_AT_ONCE) {
        let out = git(repo, &[&["check-attr", "-z", "merge", "--"], some].concat())?;
        let words: Vec<&str> = out.split('\0').collect();
        for said in words.chunks_exact(3) {
            if said[2] != "unspecified" {
                told.insert(said[0].to_string(), said[2].to_string());
            }
        }
    }
    Ok(told)
}

/// Where `ours` and `theirs` clash, two commits that parted at `fork`. With `folder`, `theirs` is what that folder holds
/// now, where it has changed since the commit. Files of `made` are left out.
pub(crate) fn clashing(
    repo: &Path,
    fork: &str,
    ours: &str,
    theirs: &str,
    folder: Option<&Path>,
    made: &[String],
) -> Result<Beside, String> {
    let here = between(repo, fork, ours)?;
    let mut there = between(repo, fork, theirs)?;
    let disk = match folder {
        Some(folder) => OnDisk::look(folder, here.keys())?,
        None => OnDisk::default(),
    };
    let newer = !there.is_empty() || !disk.files.is_empty();
    for (name, now) in &disk.files {
        if let Some((was, _)) = here.get(name) {
            there.insert(name.clone(), (was.clone(), now.clone()));
        }
    }
    let mut both: Vec<(&String, &Entry, &Entry, &Entry)> = here
        .iter()
        .filter(|(name, _)| !is_made(made, name))
        .filter_map(|(name, (was, ours))| {
            let (_, theirs) = there.get(name)?;
            let apart = !same(ours, theirs) && !same(was, theirs);
            apart.then_some((name, was, ours, theirs))
        })
        .collect();
    both.sort();
    let names: Vec<&str> = both.iter().map(|(name, ..)| name.as_str()).collect();
    let told = told_to_merge(repo, &names)?;
    // Read only once a file is gone on one side.
    let gone = |side: fn(&(&String, &Entry, &Entry, &Entry)) -> bool, to: &str| {
        if both.iter().any(side) {
            renamed(repo, fork, to)
        } else {
            Ok(HashMap::new())
        }
    };
    let ours_now = gone(
        |(_, was, ours, _)| plain_file(was) && ours.0 == NO_MODE,
        ours,
    )?;
    let theirs_now = gone(
        |(_, was, _, theirs)| plain_file(was) && theirs.0 == NO_MODE,
        theirs,
    )?;

    let read = |e: &Entry| match disk.bytes.get(&e.1) {
        Some(bytes) => Ok(Some(bytes.clone())),
        None => blob(repo, &e.1),
    };
    let mut clashes = Clashes::default();
    let mut merged = 0;
    for (name, was, ours, theirs) in &both {
        let moved = |e: &'_ Entry, now: &HashMap<String, Entry>| match now.get(*name) {
            Some(to) if e.0 == NO_MODE => to.clone(),
            _ => e.clone(),
        };
        let (ours, theirs) = (moved(ours, &ours_now), moved(theirs, &theirs_now));
        let said = told.get(*name).map(String::as_str);
        let by_text = plain_file(was) && plain_file(&ours) && plain_file(&theirs);
        let fits = if plain_file(&ours) && plain_file(&theirs) && said == Some("union") {
            true
        } else if !by_text {
            false
        } else if was.1 == ours.1 || was.1 == theirs.1 || ours.1 == theirs.1 {
            // One side changed only its name, or whether it can be run.
            true
        } else if said == Some("unset") {
            false
        } else if merged == MOST_MERGED {
            clashes.not_looked.push(name.to_string());
            continue;
        } else {
            merged += 1;
            match (read(was)?, read(&ours)?, read(&theirs)?) {
                (Some(was), Some(ours), Some(theirs)) => {
                    by_lines(&was, ours, &theirs)?.is_some_and(|m| !m.clash)
                }
                _ => false,
            }
        };
        if !fits {
            clashes.files.push(name.to_string());
        }
    }
    Ok(Beside { newer, clashes })
}

impl Sides<'_> {
    /// Where the task's work clashes with the newest version of the project, the files a command writes left out. For a
    /// plain folder, `folder` is where it is: what the person changed there counts before it is saved, as an update
    /// saves it first.
    pub fn beside(&self, folder: Option<&Path>) -> Result<Beside, String> {
        let Some(fork) = self.fork()? else {
            return Ok(Beside::default());
        };
        clashing(self.repo, &fork, self.work, self.tip, folder, self.made)
    }
}
