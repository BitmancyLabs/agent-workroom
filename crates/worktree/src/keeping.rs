//! Bringing a task's work into a plain folder whose history Workroom keeps ([`history`](super::history)), and taking
//! it back out. The person never sees git here: where the folder and the task both changed a file, they choose for each
//! one whether the folder's version stays, the task's comes in, or both stay (the task's beside the other, as a file
//! sync service keeps a conflicted copy); and a keep can be undone, without losing what they changed after it.

use super::*;
use std::collections::BTreeMap;

/// What the person chose for a file the project and a task both changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The project's version stays as it is; the task's change to the file does not come in.
    Mine,
    /// The task's version takes the place of the project's.
    Agents,
    /// The project's stays where it is, and the task's is put beside it, with these words in its name ([`labelled`]).
    /// Where one side removed the file there is one version, and it stays.
    Both(String),
}

impl Choice {
    /// The choice by the word the page sends: `mine`, `agent` or `both`. `label` names the task's version where both
    /// are kept.
    pub fn parse(word: &str, label: &str) -> Option<Choice> {
        match word {
            "mine" => Some(Choice::Mine),
            "agent" => Some(Choice::Agents),
            "both" => Some(Choice::Both(label.into())),
            _ => None,
        }
    }
}

/// Why a task's work did not come into the folder.
#[derive(Debug, PartialEq, Eq)]
pub enum KeepRefused {
    /// The folder and the task both changed these files since they parted, and the person has not chosen for every one
    /// of them. In each, `here` is the folder's version and `incoming` the task's. Nothing in the folder changed.
    BothChanged(Vec<Clash>),
    /// Anything else, in words. Nothing in the folder changed, unless a merge is in progress there still: it could not be
    /// taken back then, and the words say so.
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
    // Again, as the disk may have gone since the save.
    is_in_place(folder).map_err(other)?;
    let unsaved = never_saved(folder, &format!("HEAD...{commit}")).map_err(other)?;
    if !unsaved.is_empty() {
        return Err(other(never_saved_words(
            folder,
            &unsaved,
            "keep the work again",
        )));
    }
    let mine = edited(folder).map_err(other)?;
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
    let take_back = || match merge_head(folder) {
        Some(_) => take_back_but(folder, &mine).map_err(|e| other(not_taken_back(&e))),
        None => Ok(()),
    };
    let settled = settle_alone(folder, true).unwrap_or(false);
    let files = clashes(folder).unwrap_or_default();
    if files.is_empty() && !settled {
        take_back()?;
        return Err(other(format!("the work could not be kept: {why}")));
    }
    if files.iter().any(|c| !choices.contains_key(&c.file)) {
        take_back()?;
        return Err(KeepRefused::BothChanged(files));
    }
    let settled = files
        .iter()
        .try_for_each(|c| settle_as(folder, &c.file, &choices[&c.file], Side::Here).map(|_| ()))
        .and_then(|()| {
            let mut conclude = id.to_vec();
            conclude.extend(["commit", "-q", "--no-verify", "--no-edit"]);
            git(folder, &conclude).map(|_| ())
        });
    match settled {
        Ok(()) => one_line(folder, &["rev-parse", "HEAD"]).map_err(other),
        Err(e) => {
            take_back()?;
            Err(other(format!("the work could not be kept: {e}")))
        }
    }
}

/// What is said where [`take_back`] could not put a plain folder back. Whoever asks after it ([`in_progress`]) finds it
/// there still.
fn not_taken_back(why: &str) -> String {
    format!("what had begun could not be taken back out of your folder, and some of it is still there: {why}")
}

/// `file` with `label` in its name, before its ending: `NAME (LABEL).EXT`, in the same folder.
pub fn labelled(file: &str, label: &str) -> String {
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
    // A file's name is at most 255 bytes: a long one gives way to whose it is. Room is left for a number.
    let mut room = 245usize
        .saturating_sub(label.len() + ext.len())
        .min(stem.len());
    while !stem.is_char_boundary(room) {
        room -= 1;
    }
    let leaf = format!("{} ({label}){ext}", &stem[..room]);
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(dir) => format!("{}/{leaf}", dir.to_string_lossy()),
        None => leaf,
    }
}

/// Where the second version of `file` goes when both are kept: beside it, with whose it is in the name
/// ([`labelled`]), and a number when that name is taken.
pub(crate) fn beside(folder: &Path, file: &str, label: &str) -> String {
    // A link that leads nowhere has the name too.
    free_name(file, label, |name| {
        std::fs::symlink_metadata(folder.join(name)).is_err()
    })
}

/// The first name for `file` with `label` in it ([`labelled`]), then with a number too, that `is_free` says yes to.
pub(crate) fn free_name(file: &str, label: &str, is_free: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => labelled(file, label),
            n => labelled(file, &format!("{label} {n}")),
        })
        .find(|name| is_free(name))
        .unwrap_or_default()
}

/// Held while an undo goes on, so that one under way is never taken for one that was cut ([`take_back_undo`]).
pub(crate) fn one_undo() -> std::sync::MutexGuard<'static, ()> {
    static UNDO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    UNDO.lock().unwrap_or_else(|e| e.into_inner())
}

/// Take a keep back out of the kept `folder`: what the keep at `keep_commit` brought in goes, and what the person
/// changed after it stays. Where they changed since a file the keep brought, nothing is done and the files are
/// named. Returns the commit the folder's history is at now.
pub fn undo_keep(folder: &Path, keep_commit: &str, message: &str) -> Result<String, String> {
    let _alone = one_undo();
    if !is_kept(folder) {
        return Err(format!(
            "{} is not a folder whose history Workroom keeps",
            folder.display()
        ));
    }
    if let Some(what) = in_progress(folder) {
        return Err(format!("the folder's history has {what} in progress"));
    }
    is_in_place(folder)?;
    if run(
        folder,
        &["merge-base", "--is-ancestor", keep_commit, "HEAD"],
    )?
    .0 != 0
    {
        return Err("that keep is not in the folder's history".into());
    }
    // What the keep took away comes back: not over a file of that name the person has made since and no save holds.
    let unsaved = never_saved(folder, &format!("{keep_commit}..{keep_commit}^1"))?;
    if !unsaved.is_empty() {
        return Err(never_saved_words(folder, &unsaved, "undo it again"));
    }
    let mine = edited(folder)?;
    let take_back = || match in_progress(folder) {
        Some(_) => take_back_but(folder, &mine).map_err(|e| not_taken_back(&e)),
        None => Ok(()),
    };
    if let Err(why) = git(folder, &["revert", "--no-commit", "-m", "1", keep_commit]) {
        let files = unmerged(folder).unwrap_or_default();
        take_back()?;
        return Err(if files.is_empty() {
            format!("the keep could not be undone: {why}")
        } else {
            format!(
                "you changed {} since, where the agent's work is. Put back what you changed there, or keep it as it is",
                files.join(", ")
            )
        });
    }
    if let Err(why) = commit_as_person(folder, message, true) {
        take_back()?;
        return Err(format!("the keep could not be undone: {why}"));
    }
    one_line(folder, &["rev-parse", "HEAD"])
}

/// What a keep brought into the folder.
pub struct Kept {
    /// The commit the task's change is counted from: the last one the folder and the task had in common.
    pub was: String,
    /// The task's work.
    pub work: String,
    /// The keep's own message.
    pub message: String,
}

/// What the keep at `keep_commit` brought in. Nothing where it is no keep: where a task's work had nothing new, the
/// folder's history got no commit of its own ([`keep_work`]).
pub fn kept_at(folder: &Path, keep_commit: &str) -> Option<Kept> {
    let commit = |n: u8| {
        one_line(
            folder,
            &["rev-parse", "--verify", &format!("{keep_commit}^{n}")],
        )
        .ok()
    };
    let (before, work) = (commit(1)?, commit(2)?);
    Some(Kept {
        was: one_line(folder, &["merge-base", &before, &work]).ok()?,
        message: git(folder, &["show", "-s", "--format=%B", keep_commit]).ok()?,
        work,
    })
}

/// Give a task whose keep was undone at the commit `undone` ([`undo_keep`]) its work back in its own copy at
/// `worktree`, on `branch`, made again where they are gone. Returns the commit it is at now.
///
/// It comes back as one commit of its own on `kept.was`. The commits it had are in the folder's history, as is that they
/// were taken back out: a merge of them would bring nothing, and one of the folder into them would take the work away.
pub fn work_back(
    folder: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
    kept: &Kept,
    undone: &str,
) -> Result<String, String> {
    let own = if tree_of(folder, &kept.was)? == tree_of(folder, &kept.work)? {
        kept.was.clone()
    } else {
        // Never the same commit twice, also where it is undone again within the same second.
        let message = format!("The task's work, taken back out of the folder at {undone}");
        loose_commit(folder, &kept.work, &[&kept.was], &message)?
    };
    if worktree.is_dir() {
        // What is not committed there stays.
        git(worktree, &["reset", "--keep", "--quiet", &own])?;
    } else {
        // A folder removed by hand still holds its branch, until it is forgotten.
        if let Some(beside) = worktree.parent() {
            prune_under(folder, beside);
        }
        git(folder, &["branch", "--force", "--no-track", branch, &own])?;
        worktree_readd(folder, worktree, branch, base)?;
    }
    Ok(own)
}

fn tree_of(repo: &Path, commit: &str) -> Result<String, String> {
    one_line(
        repo,
        &["rev-parse", "--verify", &format!("{commit}^{{tree}}")],
    )
}
