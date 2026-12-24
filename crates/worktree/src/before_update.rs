//! The files in which two lines of work clash, told before anyone brings them together: those that both changed since
//! they parted, each in its own way, so that git does not put the two together by itself.
//!
//! It is worked out file by file, as [`online_brings`] is: no file, branch or index is touched, and nothing is written
//! into the repository. A file one side renamed is looked for under its new name, as a merge does, and what
//! `.gitattributes` says of merging is honoured.
//!
//! It is as near as can be told without merging: a folder in place of a file, or both sides renaming one file, is not
//! told apart from other clashes.
//! In a plain folder a file that the person renamed and changed counts too, until it is saved: one they only renamed is
//! found again.

use super::online::{between, blob, by_lines, Entry, LARGEST_FILE};
use super::*;
use std::collections::{HashMap, HashSet};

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

/// Files of a plain folder as they are on the disk, where the last commit has them otherwise: what each is, and where
/// the bytes of each are by the name git would give them. They are read one by one, once two versions are merged.
#[derive(Default)]
struct OnDisk {
    files: HashMap<String, Entry>,
    paths: HashMap<String, PathBuf>,
}

impl OnDisk {
    /// Look at `names` in `folder`, whose last commit is `tip`.
    fn look<'a>(
        folder: &Path,
        tip: &str,
        names: impl Iterator<Item = &'a String>,
    ) -> Result<OnDisk, String> {
        let names: Vec<&str> = names.map(String::as_str).collect();
        let mut found = OnDisk::default();
        let (mut there, mut gone) = (Vec::new(), Vec::new());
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
            for entry in out.split('\0') {
                let (Some(state), Some(name)) = (entry.get(..2), entry.get(3..)) else {
                    continue;
                };
                // What git calls gone is not looked for: where its folder is a link now, a file of that name may be
                // elsewhere on this machine.
                if state.contains('D') {
                    gone.push(name.to_string());
                } else {
                    there.push(name.to_string());
                }
            }
        }
        for (name, entry) in read_all(folder, &there)? {
            if plain_file(&entry) {
                found.paths.insert(entry.1.clone(), folder.join(&name));
            }
            found.files.insert(name, entry);
        }
        let moved = moved_to(folder, tip, &gone)?;
        for name in gone {
            let now = moved.get(&name).cloned();
            found
                .files
                .insert(name, now.unwrap_or((NO_MODE.into(), String::new())));
        }
        Ok(found)
    }

    /// The bytes of a file that was looked at; none where it is another one by now.
    fn bytes(&self, id: &str) -> Option<Result<Option<Vec<u8>>, String>> {
        let path = self.paths.get(id)?;
        let is = std::fs::symlink_metadata(path);
        if !is.is_ok_and(|is| is.is_file() && is.len() <= LARGEST_FILE as u64) {
            return Some(Ok(None));
        }
        let read = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
        Some(read.map(Some))
    }
}

/// What each of `names` in `folder` is now, by the name git would give its bytes.
fn read_all(folder: &Path, names: &[String]) -> Result<Vec<(String, Entry)>, String> {
    use std::os::unix::fs::PermissionsExt;
    let mut found = Vec::new();
    let mut asked = String::new();
    for name in names {
        let mode = match std::fs::symlink_metadata(folder.join(name)) {
            Err(_) => NO_MODE,
            // Neither a link nor a file that is too large is read: it counts as one that nothing fits.
            Ok(is) if !is.is_file() || is.len() > LARGEST_FILE as u64 => "not read",
            Ok(is) if is.permissions().mode() & 0o100 != 0 => "100755",
            Ok(_) => "100644",
        };
        if mode.starts_with("100") {
            // One to a line, quoted as git reads it.
            let quoted = name.replace('\\', "\\\\").replace('"', "\\\"");
            asked.push_str(&format!("\"{}\"\n", quoted.replace('\n', "\\n")));
        }
        found.push((name.clone(), (mode.to_string(), String::new())));
    }
    if asked.is_empty() {
        return Ok(found);
    }
    let said = git_with_input(folder, &["hash-object", "--stdin-paths"], &asked)?;
    let read = found.iter_mut().filter(|(_, entry)| plain_file(entry));
    for ((_, entry), id) in read.zip(said.lines()) {
        entry.1 = id.to_string();
    }
    Ok(found)
}

/// Which of the files `gone` from `folder` are in it under another name, just as `tip` has them: an update saves the
/// folder first, and its merge follows them there.
fn moved_to(folder: &Path, tip: &str, gone: &[String]) -> Result<HashMap<String, Entry>, String> {
    let mut were = Vec::new();
    for some in gone.chunks(NAMES_AT_ONCE) {
        let some: Vec<&str> = some.iter().map(String::as_str).collect();
        let out = git(
            folder,
            &[&["ls-tree", "-l", "-z", tip, "--"], &some[..]].concat(),
        )?;
        for entry in out.split('\0') {
            let Some((what, name)) = entry.split_once('\t') else {
                continue;
            };
            let words: Vec<&str> = what.split_whitespace().collect();
            if let [mode, "blob", id, size] = words[..] {
                let size = size.parse::<u64>().unwrap_or(0);
                // An empty file is like any other empty one.
                if size > 0 {
                    were.push((name.to_string(), (mode.to_string(), id.to_string()), size));
                }
            }
        }
    }
    if were.is_empty() {
        return Ok(HashMap::new());
    }
    let new = git(
        folder,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?;
    let alike: Vec<String> = new
        .split('\0')
        .filter(|name| {
            let is = std::fs::symlink_metadata(folder.join(name));
            is.is_ok_and(|is| is.is_file() && were.iter().any(|(.., size)| *size == is.len()))
        })
        .map(str::to_string)
        .collect();
    let there: HashSet<String> = read_all(folder, &alike)?
        .into_iter()
        .map(|(_, (_, id))| id)
        .collect();
    were.retain(|(_, (_, id), _)| there.contains(id));
    Ok(were.into_iter().map(|(name, was, _)| (name, was)).collect())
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
        Some(folder) => OnDisk::look(folder, theirs, here.keys())?,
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

    let read = |e: &Entry| match disk.bytes(&e.1) {
        Some(bytes) => bytes,
        // A file both sides added was nothing before.
        None if e.0 == NO_MODE => Ok(Some(Vec::new())),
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
        let files = plain_file(&ours) && plain_file(&theirs);
        // Both sides' lines are kept then; of a file that is no text there are none.
        let union = files && said == Some("union") && (plain_file(was) || was.0 == NO_MODE);
        let fits = if !union && !(files && plain_file(was)) {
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
                    by_lines(&was, ours, &theirs)?.is_some_and(|m| union || !m.clash)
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
