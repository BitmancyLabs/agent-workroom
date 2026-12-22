//! Bringing a task's work into a plain folder whose history Workroom keeps ([`history`](super::history)), and taking
//! it back out. The person never sees git here: where they and the agent both changed a file, they choose for each one
//! whether their version stays, the agent's comes in, or both stay (the agent's beside theirs, as a file sync
//! service keeps a conflicted copy); and a keep can be undone, without losing what they changed after it.

use super::*;
use std::collections::BTreeMap;

/// What the person chose for a file both they and the agent changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Their version stays as it is; the agent's change to the file does not come in.
    Mine,
    /// The agent's version takes the place of theirs.
    Agents,
    /// Theirs stays where it is, and the agent's is put beside it as `NAME (agent's version).EXT`.
    Both,
}

impl Choice {
    /// The choice by the word the page sends: `mine`, `agent` or `both`.
    pub fn parse(word: &str) -> Option<Choice> {
        match word {
            "mine" => Some(Choice::Mine),
            "agent" => Some(Choice::Agents),
            "both" => Some(Choice::Both),
            _ => None,
        }
    }
}

/// Why a task's work did not come into the folder.
#[derive(Debug, PartialEq, Eq)]
pub enum KeepRefused {
    /// The person and the agent both changed these files, and the person has not chosen for every one of them.
    /// Nothing in the folder changed.
    BothChanged(Vec<String>),
    /// Anything else, in words. Nothing in the folder changed.
    Other(String),
}

/// Bring the task's work at `commit` into the kept `folder` (whose history has `base` checked out), with `message`.
/// Files both sides changed are settled by `choices`; when one of them has no choice, the keep is taken back and
/// they are named. Returns the commit the folder's history is at now.
pub fn keep_work(
    folder: &Path,
    base: &str,
    commit: &str,
    message: &str,
    choices: &BTreeMap<String, Choice>,
) -> Result<String, KeepRefused> {
    let other = KeepRefused::Other;
    if !is_kept(folder) {
        return Err(other(format!(
            "{} is not a folder whose history Workroom keeps",
            folder.display()
        )));
    }
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(other(format!(
            "{commit:?} is not the full hash of a commit"
        )));
    }
    let current = one_line(folder, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    if current != base {
        return Err(other(format!(
            "the folder's history is not on {base} but on {current:?}"
        )));
    }
    if let Some(what) = in_progress(folder) {
        return Err(other(format!(
            "the folder's history has {what} in progress"
        )));
    }
    let (name, email) = person_identity(folder);
    let (user, mail) = (format!("user.name={name}"), format!("user.email={email}"));
    let id = ["-c", user.as_str(), "-c", mail.as_str()];
    let mut merge = id.to_vec();
    merge.extend(["merge", "--no-ff", "--no-edit", "-m", message, commit]);
    let why = match git(folder, &merge) {
        Ok(_) => return one_line(folder, &["rev-parse", "HEAD"]).map_err(other),
        Err(why) => why,
    };
    // No merge was in progress before this call, so one that is in progress now is this call's own.
    let take_back = || {
        if merge_head(folder).is_some() {
            let _ = run(folder, &["merge", "--abort"]);
        }
    };
    let files = unmerged(folder).unwrap_or_default();
    if files.is_empty() {
        take_back();
        return Err(other(format!("the work could not be kept: {why}")));
    }
    if files.iter().any(|f| !choices.contains_key(f)) {
        take_back();
        return Err(KeepRefused::BothChanged(files));
    }
    let settled = files
        .iter()
        .try_for_each(|f| settle(folder, f, choices[f]))
        .and_then(|()| {
            let mut conclude = id.to_vec();
            conclude.extend(["commit", "-q", "--no-verify", "--no-edit"]);
            git(folder, &conclude).map(|_| ())
        });
    match settled {
        Ok(()) => one_line(folder, &["rev-parse", "HEAD"]).map_err(other),
        Err(e) => {
            take_back();
            Err(other(format!("the work could not be kept: {e}")))
        }
    }
}

/// Settle one file both sides changed, in the merge in progress, as the person chose.
pub(crate) fn settle(folder: &Path, file: &str, choice: Choice) -> Result<(), String> {
    let (mine, agents) = (side(folder, file, 2)?, side(folder, file, 3)?);
    let at = folder.join(file);
    let mut staged = vec![file.to_string()];
    let kept = match choice {
        Choice::Mine => mine,
        Choice::Agents => agents,
        Choice::Both => {
            if let (Some(_), Some(theirs)) = (&mine, &agents) {
                let copy = beside(folder, file);
                std::fs::write(folder.join(&copy), theirs)
                    .map_err(|e| format!("{copy} could not be written: {e}"))?;
                staged.push(copy);
            }
            mine.or(agents)
        }
    };
    match kept {
        Some(bytes) => {
            std::fs::write(&at, bytes).map_err(|e| format!("{file} could not be written: {e}"))?
        }
        None if at.exists() => {
            std::fs::remove_file(&at).map_err(|e| format!("{file} could not be removed: {e}"))?
        }
        None => {}
    }
    let mut add = vec!["add", "-A", "--"];
    add.extend(staged.iter().map(String::as_str));
    git(folder, &add).map(|_| ())
}

/// One side of a file in the merge in progress: 2 for the folder's, 3 for the task's. Nothing when that side removed
/// it. Only plain files: a link or a folder of another repository is not settled this way.
fn side(folder: &Path, file: &str, stage: u8) -> Result<Option<Vec<u8>>, String> {
    let listed = git(folder, &["ls-files", "-u", "-z", "--", file])?;
    let entry = listed.split('\0').find_map(|e| {
        let (meta, path) = e.split_once('\t')?;
        let mut m = meta.split(' ');
        let (mode, object, n) = (m.next()?, m.next()?, m.next()?);
        (path == file && n == stage.to_string()).then(|| (mode.to_string(), object.to_string()))
    });
    let Some((mode, object)) = entry else {
        return Ok(None);
    };
    if !matches!(mode.as_str(), "100644" | "100755") {
        return Err(format!(
            "{file} is not a plain file, so it cannot be chosen for here"
        ));
    }
    let out = command(folder, &["cat-file", "blob", &object])
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!("{file} could not be read from the history"));
    }
    Ok(Some(out.stdout))
}

/// Where the agent's version of `file` goes when both are kept: beside it, as `NAME (agent's version).EXT`, with a
/// number when that name is taken.
pub(crate) fn beside(folder: &Path, file: &str) -> String {
    let path = Path::new(file);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // ".env" has no extension: the dot that starts a name is not one.
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name.as_str(), ""),
    };
    let dir = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    (1..)
        .map(|n| {
            let mark = if n == 1 {
                "agent's version".to_string()
            } else {
                format!("agent's version {n}")
            };
            let leaf = format!("{stem} ({mark}){ext}");
            if dir.is_empty() {
                leaf
            } else {
                format!("{dir}/{leaf}")
            }
        })
        .find(|candidate| !folder.join(candidate).exists())
        .unwrap_or_default()
}

/// Take a keep back out of the kept `folder`: what the keep at `keep_commit` brought in goes, and what the person
/// changed after it stays. Where they changed since a file the keep brought, nothing is done and the files are
/// named. Returns the commit the folder's history is at now.
pub fn undo_keep(folder: &Path, keep_commit: &str, message: &str) -> Result<String, String> {
    if !is_kept(folder) {
        return Err(format!(
            "{} is not a folder whose history Workroom keeps",
            folder.display()
        ));
    }
    if let Some(what) = in_progress(folder) {
        return Err(format!("the folder's history has {what} in progress"));
    }
    if run(
        folder,
        &["merge-base", "--is-ancestor", keep_commit, "HEAD"],
    )?
    .0 != 0
    {
        return Err("that keep is not in the folder's history".into());
    }
    if let Err(why) = git(folder, &["revert", "--no-commit", "-m", "1", keep_commit]) {
        let files = unmerged(folder).unwrap_or_default();
        let _ = run(folder, &["revert", "--abort"]);
        return Err(if files.is_empty() {
            format!("the keep could not be undone: {why}")
        } else {
            format!(
                "you changed {} since, where the agent's work is",
                files.join(", ")
            )
        });
    }
    commit_as_person(folder, message, true)?;
    one_line(folder, &["rev-parse", "HEAD"])
}

/// Make `branch` again at `commit` where it is gone (a kept task's branch is removed once its work is kept, and comes
/// back when the keep is undone). A branch that is there is left as it is.
pub fn branch_back(repo: &Path, branch: &str, commit: &str) -> Result<(), String> {
    if branch_exists(repo, branch) {
        return Ok(());
    }
    git(repo, &["branch", "--no-track", branch, commit]).map(|_| ())
}
