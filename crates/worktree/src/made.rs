//! Files a command writes (a built page, a lock file, generated code) when two lines of work come together. No merge
//! of their lines is right: the command has to write them again from the combined sources.
//!
//! The two are joined in a worktree of its own, beside the task's and the project's ([`join`]), where the command's
//! result is put too ([`take_made`]) and committed ([`conclude`]). Only then does the task's branch, or the project's
//! base, move to that commit, in one step ([`forward`], [`finish_forward`]). Until that step nothing of either
//! changed, so a command that fails, or a restart in the middle, leaves both as they were.
//!
//! git's own way for this is a merge driver, but a driver sees one file at a time, before the others are merged, and
//! runs only on a clash. What npm, Yarn, pnpm and Renovate do is followed instead: merge the sources first, start from
//! the base's version of the made file, run the command, and take the named files.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// Whether `path` is one of `made`: named itself, or in a folder that is named.
pub fn is_made(made: &[String], path: &str) -> bool {
    made.iter().any(|m| {
        path == m
            || path
                .strip_prefix(m.as_str())
                .is_some_and(|r| r.starts_with('/'))
    })
}

/// Two lines of work to bring together.
pub struct Sides<'a> {
    /// The project's repository, or a worktree of it.
    pub repo: &'a Path,
    /// The commit the task's change is counted from.
    pub was: &'a str,
    pub base: &'a str,
    /// The commit the base branch is at.
    pub tip: &'a str,
    /// The task's commit.
    pub work: &'a str,
    /// The files and folders the command writes.
    pub made: &'a [String],
}

fn changed_between(repo: &Path, a: &str, b: &str) -> Result<BTreeSet<String>, String> {
    Ok(split_names(&git(
        repo,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "-z",
            a,
            b,
        ],
    )?)
    .into_iter()
    .collect())
}

impl Sides<'_> {
    /// The commit the two parted at, as an update counts it; None where they have none in common.
    pub(crate) fn fork(&self) -> Result<Option<String>, String> {
        if base_let_go_of(self.repo, self.was, self.base, self.tip, self.work)? {
            return Ok(Some(self.was.to_string()));
        }
        let (code, out, err) = run(self.repo, &["merge-base", self.tip, self.work])?;
        match code {
            0 => Ok(Some(out.lines().next().unwrap_or("").to_string())),
            1 => Ok(None),
            _ => Err(format!("git merge-base failed: {}", err.trim())),
        }
    }

    /// When both sides changed any made file since they parted: the made files both changed and do not agree on (none
    /// where each changed others: what each wrote still knows nothing of the other's sources). `None` when at most one
    /// side changed any.
    pub fn both_made(&self) -> Result<Option<Vec<String>>, String> {
        let Some(fork) = self.fork()? else {
            return Ok(None);
        };
        let made = |to: &str| -> Result<BTreeSet<String>, String> {
            let mut names = changed_between(self.repo, &fork, to)?;
            names.retain(|n| is_made(self.made, n));
            Ok(names)
        };
        let (theirs, ours) = (made(self.tip)?, made(self.work)?);
        if theirs.is_empty() || ours.is_empty() {
            return Ok(None);
        }
        let differ = changed_between(self.repo, self.tip, self.work)?;
        Ok(Some(
            theirs
                .intersection(&ours)
                .filter(|n| differ.contains(*n))
                .cloned()
                .collect(),
        ))
    }
}

/// How the two sides are joined, and so what the commit made of it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// The base into the task's branch: a merge commit on the task's.
    Update,
    /// The task's change onto the base, as one commit ([`merge`]).
    Finish,
    /// The task's work into a plain folder's history: a merge commit, which a keep can be undone by ([`keep_work`]).
    Keep,
}

/// What [`join`] came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// All of it is combined and staged, but for the made files, which are the base's: these have to be written.
    Ready(Vec<String>),
    /// These files, none of them made, clash too: a person or an agent has to combine them. `here` is the version of
    /// the side the other is joined to: the task's in an update, else the project's.
    Clash(Vec<Clash>),
}

/// Join the two sides in a new worktree at `dir`, with no branch. Of each made file that is in `take` or clashes, the
/// base's version is put there. `choices`: a plain folder's person's, for files both changed.
pub fn join(
    s: &Sides,
    how: Join,
    dir: &Path,
    take: &[String],
    choices: &BTreeMap<String, Choice>,
) -> Result<Joined, String> {
    let at = if how == Join::Update { s.work } else { s.tip };
    git(
        s.repo,
        &["worktree", "add", "--detach", &dir.to_string_lossy(), at],
    )?;
    let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
    let mut args = vec!["-c", &name, "-c", &mail];
    let own;
    match how {
        Join::Update => {
            own = coming_in(s.repo, s.was, s.base, s.tip, s.work)?;
            args.extend(["merge", "--no-ff", "--no-commit", &own]);
        }
        Join::Keep => args.extend(["merge", "--no-ff", "--no-commit", s.work]),
        Join::Finish => match own_change(s.repo, s.was, s.base, s.work)? {
            Some(change) => {
                own = change;
                args.extend(["cherry-pick", "--no-commit", &own]);
            }
            None => args.extend(["merge", "--squash", "--no-commit", s.work]),
        },
    }
    let (code, out, err) = run(dir, &args)?;
    let settled = settle_alone(dir, how == Join::Keep)?;
    let clashing = clashes(dir)?;
    if code != 0 && clashing.is_empty() && !settled {
        let said = if err.trim().is_empty() { out } else { err };
        return Err(format!("the two could not be combined: {}", said.trim()));
    }
    let mut made: BTreeSet<String> = take.iter().cloned().collect();
    let mut others = Vec::new();
    for c in clashing {
        if is_made(s.made, &c.file) {
            made.insert(c.file);
        } else if let (Join::Keep, Some(choice)) = (how, choices.get(&c.file)) {
            settle_as(dir, &c.file, choice, Side::Here)?;
        } else {
            others.push(c);
        }
    }
    if !others.is_empty() {
        return Ok(Joined::Clash(others));
    }
    for f in &made {
        take_from(dir, s.tip, f)?;
    }
    Ok(Joined::Ready(made.into_iter().collect()))
}

/// In a merge that is in progress in `dir`, settle the made files that clash with the base's version, so that only the
/// files that need a mind are left marked. Gives the made ones, and the ones left.
pub fn settle_made(dir: &Path, made: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let theirs = merge_head(dir).ok_or("no merge is in progress")?;
    let (ours, others): (Vec<String>, Vec<String>) =
        unmerged(dir)?.into_iter().partition(|f| is_made(made, f));
    for f in &ours {
        take_from(dir, &theirs, f)?;
    }
    Ok((ours, others))
}

/// `file` as `commit` has it, in the folder and staged; removed where the commit has none.
fn take_from(dir: &Path, commit: &str, file: &str) -> Result<(), String> {
    if git(dir, &["ls-tree", "--name-only", "-z", commit, "--", file])?.is_empty() {
        git(
            dir,
            &["rm", "-q", "-f", "--cached", "--ignore-unmatch", "--", file],
        )?;
        return match std::fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{file} could not be removed: {e}"))
            }
            _ => Ok(()),
        };
    }
    git(dir, &["checkout", "-q", commit, "--", file]).map(|_| ())
}

/// What a command left in the folder [`join`] made, next to what was staged there.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Wrote {
    /// The made files it changed, staged now.
    pub made: Vec<String>,
    /// Other files it changed (none the project ignores): put back, or removed where they were new.
    pub left_out: Vec<String>,
}

/// Stage what the command wrote of the made files, and take back whatever else it changed.
pub fn take_made(dir: &Path, made: &[String]) -> Result<Wrote, String> {
    let changed = split_names(&git(
        dir,
        &["diff", "--name-only", "--no-renames", "--no-ext-diff", "-z"],
    )?);
    let new = untracked_files(dir)?;
    let mut wrote = Wrote::default();
    let mut add = Vec::new();
    for (f, is_new) in changed
        .into_iter()
        .map(|f| (f, false))
        .chain(new.into_iter().map(|f| (f, true)))
    {
        if is_made(made, &f) {
            add.push(f);
            continue;
        }
        // Before anything is staged: a `.gitattributes` the command changed must not say how the made files are read.
        if is_new {
            std::fs::remove_file(dir.join(&f))
                .map_err(|e| format!("{f} could not be removed: {e}"))?;
        } else {
            git(dir, &["checkout-index", "-f", "--", &f])?;
        }
        wrote.left_out.push(f);
    }
    for some in add.chunks(200) {
        let mut args = vec!["add", "-A", "--"];
        args.extend(some.iter().map(String::as_str));
        git(dir, &args)?;
    }
    wrote.made = add;
    Ok(wrote)
}

/// Commit what is staged in the folder [`join`] made. An update is Workroom's own commit; a finish and a keep carry the
/// person's name, as [`merge`] and [`keep_work`] do. Gives the commit it was at when nothing is new.
pub fn conclude<'a>(
    s: &Sides,
    how: Join,
    dir: &Path,
    message: impl Into<Message<'a>>,
) -> Result<String, String> {
    let message = message.into();
    if how == Join::Update && merge_head(dir).is_none() {
        let (code, _, err) = run(dir, &["diff", "--cached", "--quiet"])?;
        match code {
            0 => return head(dir),
            1 => {}
            _ => return Err(format!("git diff failed: {}", err.trim())),
        }
    }
    let (name, email) = match how {
        Join::Update => (NAME.to_string(), EMAIL.to_string()),
        Join::Finish | Join::Keep => person_identity(s.repo),
    };
    let message = match how {
        Join::Finish => finish_message(s.repo, s.base, s.was, s.work, message)?,
        _ => message.text.to_string(),
    };
    if how == Join::Finish && !base_let_go_of(s.repo, s.was, s.base, s.tip, s.work)? {
        if let Some(online) = online_in(s.repo, s.base, s.work) {
            joins_too(dir, &online)?;
        }
    }
    git_with_input(
        dir,
        &[
            "-c",
            &format!("user.name={name}"),
            "-c",
            &format!("user.email={email}"),
            "commit",
            "-q",
            "--no-verify",
            "--allow-empty",
            "-F",
            "-",
        ],
        &message,
    )?;
    head(dir)
}

/// Put what is staged in the folder [`join`] made into the commit it is at, a turn's own, in place of a commit of its
/// own: a turn leaves one commit on the branch and no more. Its author and message stay. Gives the commit it was at
/// when nothing is new.
pub fn amend(dir: &Path) -> Result<String, String> {
    if run(dir, &["diff", "--cached", "--quiet"])?.0 == 0 {
        return head(dir);
    }
    let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
    git(
        dir,
        &[
            "-c",
            &name,
            "-c",
            &mail,
            "commit",
            "-q",
            "--amend",
            "--no-edit",
            "--no-verify",
        ],
    )?;
    head(dir)
}

/// Move the task's worktree, and its branch, from `from` to `to`, a commit made from it. What is not committed there
/// stays, and the move is refused where it would write over that, also over a file that an ignore rule leaves out.
pub fn forward(worktree: &Path, from: &str, to: &str) -> Result<(), String> {
    if let Some(what) = in_progress(worktree) {
        return Err(format!("the task's worktree has {what} in progress"));
    }
    if head(worktree)? != from {
        return Err("the task's branch moved meanwhile".into());
    }
    if from == to {
        return Ok(());
    }
    keeps_the_copys(worktree, &format!("{from}..{to}"))?;
    git(worktree, &["reset", "--keep", "--quiet", to]).map(|_| ())
}

/// Move the project's base from `tip` to `to`, a commit made on top of it, in the project's own folder, held to what
/// [`merge`] is: refused over a merge or an edit of the person's own there.
pub fn finish_forward(
    repo: &Path,
    base: &str,
    tip: &str,
    to: &str,
    again: &str,
) -> Result<(), NotMerged> {
    takes_a_merge(repo, base, to, again)?;
    if head(repo)? != tip {
        return Err(format!("{base} moved meanwhile; {again}").into());
    }
    git(repo, &["merge", "--ff-only", "--no-edit", "-q", to])?;
    Ok(())
}

/// Remove a folder [`join`] made, and what git keeps of it. Nothing of value is ever only there.
pub fn drop_join(repo: &Path, dir: &Path) {
    // Forced twice: git holds one locked whose making was cut short.
    let wt = dir.to_string_lossy();
    let remove = || {
        alone(repo, || {
            git(repo, &["worktree", "remove", "-f", "-f", &wt]).is_ok()
        })
    };
    if !remove() {
        let _ = match std::fs::symlink_metadata(dir) {
            Ok(m) if !m.is_dir() => std::fs::remove_file(dir),
            _ => std::fs::remove_dir_all(dir),
        };
        // What git still has of it, now that its folder is gone.
        remove();
    }
}
