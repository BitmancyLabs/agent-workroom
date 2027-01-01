//! A base branch whose own commits stand between it and its remote branch, moved to the remote branch with those
//! commits set aside on a branch of their own, and the tasks that started from the base as it was.
//!
//! Work is finished into the base here, goes to the remote some other way (a pull request that is squashed, changed on
//! the way or closed for another fix of the same thing), and the base keeps commits the remote never gets. From then
//! on it cannot move forward, and once both sides changed the same lines it cannot be merged either. Two ways out:
//!
//! - what the base's own commits change is in the remote branch already ([`landed`]): nothing of them is missing there;
//! - it is not, and the person chose the remote's version ([`set_aside`], the one move of a base that is no
//!   fast-forward or merge). Their commits stay whole on [`aside_branch`], for an agent or a person to take from.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The branch that keeps `base`'s own commits, up to `tip`, once the base moved to its remote branch without them.
pub fn aside_branch(base: &str, tip: &str) -> String {
    format!("kept/{base}-{}", &tip[..tip.len().min(7)])
}

/// The work of a copy that is on no branch of its task, saved by [`save_beside`].
#[derive(Debug)]
pub struct SavedBeside {
    pub branch: String,
    /// The files whose two versions were not combined.
    pub open: Vec<String>,
    /// The files that are the copy's own work, not only the other side's, and whether each is there: else it was removed.
    pub files: Vec<(bool, String)>,
}

/// Save what lies in a copy whose two sides are not combined yet as one commit on its branch's last, on a branch
/// `kept/NAME-...` of its own. The copy, its index, the merge in it and its branch stay as they are. The end of the name
/// comes from that commit and the files, so the same saved again is there once. None where the branch has it all already.
pub fn save_beside(wt: &Path, name: &str, what: &str) -> Result<Option<SavedBeside>, String> {
    let (at, open) = (head(wt)?, unmerged(wt)?);
    let git_dir = PathBuf::from(one_line(wt, &["rev-parse", "--absolute-git-dir"])?);
    let index = git_dir.join(format!("workroom-beside-{}", std::process::id()));
    let with_index = |args: &[&str]| {
        let mut c = command(wt, args);
        c.env("GIT_INDEX_FILE", &index);
        git_fed(c, args, "")
    };
    let copied = std::fs::copy(git_dir.join("index"), &index).and_then(|_| {
        // With its time: git tells by it which files it has to read again.
        let time = std::fs::metadata(git_dir.join("index"))?.modified()?;
        let copy = std::fs::File::options().write(true).open(&index)?;
        copy.set_modified(time)
    });
    let staged = copied
        .map_err(|e| format!("git's list of the files could not be copied: {e}"))
        .and_then(|()| stage_work(wt, &with_index))
        .and_then(|_| with_index(&["write-tree"]));
    let _ = std::fs::remove_file(&index);
    let tree = staged?.trim().to_string();
    let differ = files_between(wt, &at, &tree)?;
    let differ: BTreeMap<_, _> = differ.into_iter().map(|f| (f.path, !f.gone)).collect();
    let own: BTreeSet<_> = changed(wt)?.into_iter().chain(open.clone()).collect();
    // One that is as the branch has it is told only where it waits for its other version.
    let there = |f: &String| (open.contains(f) && wt.join(f).exists()).then_some(true);
    let its = |f: String| Some((differ.get(&f).copied().or_else(|| there(&f))?, f));
    let files: Vec<_> = own.into_iter().filter_map(its).collect();
    if differ.is_empty() || files.is_empty() {
        return Ok(None);
    }
    let branch = format!("kept/{name}-{}{}", &at[..4], &tree[..7]);
    let place = format!("refs/heads/{branch}");
    if one_line(wt, &["rev-parse", &format!("{place}^{{tree}}")]) != Ok(tree.clone()) {
        let left = Some(open.join(", ")).filter(|names| !names.is_empty());
        let left = left.as_deref().unwrap_or("no file");
        let message = format!("{what}\n\nNot combined yet: {left}");
        let commit = loose_commit(wt, &tree, &[&at], &message)?;
        // Refused where there is a branch of this name with something else.
        git(wt, &["update-ref", &place, &commit, ""])?;
    }
    Ok(Some(SavedBeside {
        branch,
        open,
        files,
    }))
}

/// Whether `a` is `b` or one of the commits `b` came from.
pub fn is_ancestor(repo: &Path, a: &str, b: &str) -> Result<bool, String> {
    match run(repo, &["merge-base", "--is-ancestor", a, b])? {
        (0, _, _) => Ok(true),
        (1, _, _) => Ok(false),
        (_, _, err) => Err(format!("git merge-base failed: {}", err.trim())),
    }
}

/// The commit from which the change of work that begins at `commit` is counted, `commit` being one of an earlier task's:
/// itself where the base has it already: then all of that task's work up to there is no change any more. So it is where
/// that work is in the base under another commit, up to `was`, which has `commit` in it then. Else where the earlier
/// task's own change is counted from (`was`), or, where that task was brought up to date after `commit`, the newest
/// commit that the base and `commit` both have.
pub fn counted_from(repo: &Path, commit: &str, was: &str, base: &str) -> Result<String, String> {
    let tip = base_tip(repo, base)?;
    if is_ancestor(repo, commit, &tip)?
        || !was.is_empty() && is_ancestor(repo, commit, was).unwrap_or(false)
    {
        return Ok(commit.to_string());
    }
    if !was.is_empty() && is_ancestor(repo, was, commit).unwrap_or(false) {
        return Ok(was.to_string());
    }
    one_line(repo, &["merge-base", commit, &tip])
        .map_err(|_| format!("{base} has nothing in common with that version of the files"))
}

/// The newest commit of the base that `commit`, one of a task's, stands on. In a plain folder the base has the task's
/// commits too once its work was kept: there it is looked for among the folder's own, each the first parent of the next.
pub fn stands_on_base(repo: &Path, commit: &str, base: &str) -> Result<String, String> {
    let tip = base_tip(repo, base)?;
    if !is_ancestor(repo, commit, &tip)? {
        return one_line(repo, &["merge-base", commit, &tip])
            .map_err(|_| format!("{base} has nothing in common with that version of the files"));
    }
    let its = git(repo, &["rev-list", commit])?;
    let its: std::collections::HashSet<&str> = its.lines().collect();
    git(repo, &["rev-list", "--first-parent", &tip])?
        .lines()
        .find(|c| its.contains(c))
        .map(str::to_string)
        .ok_or_else(|| format!("{base} has nothing in common with that version of the files"))
}

/// The files of `commit` as one commit on `on`: for a plain folder whose history has `commit` itself, though its work was
/// taken back out of the folder. Git would take that for the person's wish about whatever stands on `commit`.
pub fn made_anew(repo: &Path, commit: &str, on: &str) -> Result<String, String> {
    if one_line(repo, &["rev-parse", &format!("{commit}^{{tree}}")])?
        == one_line(repo, &["rev-parse", &format!("{on}^{{tree}}")])?
    {
        return Ok(on.to_string());
    }
    loose_commit(repo, commit, &[on], "The files as they were then")
}

/// The files that both commits changed since their histories parted.
pub fn changed_on_both(repo: &Path, a: &str, b: &str) -> Result<Vec<String>, String> {
    let parted = one_line(repo, &["merge-base", a, b])?;
    let (theirs, _) = files_to(repo, &parted, b)?;
    let (files, _) = files_to(repo, &parted, a)?;
    let both = files.into_iter().map(|(_, f)| f);
    Ok(both
        .filter(|f| theirs.iter().any(|(_, t)| t == f))
        .collect())
}

/// A commit of Workroom's own, on no branch, with the files of `tree_of` and these parents.
pub(crate) fn loose_commit(
    repo: &Path,
    tree_of: &str,
    parents: &[&str],
    message: &str,
) -> Result<String, String> {
    let tree = format!("{tree_of}^{{tree}}");
    let (name, email) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
    let mut args = vec!["-c", &name, "-c", &email, "commit-tree", &tree];
    for p in parents {
        args.extend(["-p", p]);
    }
    // Read from the standard input: a message that names many files is longer than an argument may be.
    args.extend(["-F", "-"]);
    git_with_input(repo, &args, format!("{message}\n")).map(|c| c.trim().to_string())
}

/// Whether every change of the commits `base` has and `theirs` lacks is in `theirs` already, under other commits: each
/// of them was taken over as it is (a rebase, a cherry-pick), or all of them together as one (a squash merge). Told by
/// the changes themselves, as `git cherry` compares them, so a change that was altered on the way does not count.
pub(crate) fn landed(repo: &Path, base: &str, theirs: &str) -> Result<bool, String> {
    let not_there = |tip: &str| -> Result<bool, String> {
        Ok(git(repo, &["cherry", theirs, tip])?
            .lines()
            .any(|l| l.starts_with('+')))
    };
    let tree = |c: &str| one_line(repo, &["rev-parse", &format!("{c}^{{tree}}")]);
    // As one: the whole change since the two parted, as a single commit.
    let forks = git(repo, &["merge-base", "--all", base, theirs])?;
    let forks: Vec<&str> = forks.lines().collect();
    if let [fork] = forks[..] {
        let whole = loose_commit(repo, base, &[fork], "the base's own change")?;
        // Changed and changed back: there is nothing the remote could lack.
        if tree(base)? == tree(fork)? || !not_there(&whole)? {
            return Ok(true);
        }
    }
    // One by one. A merge is not compared by `git cherry`: one whose files are not those of a parent holds a change of
    // its own, which nothing here vouches for.
    let merges = git(
        repo,
        &[
            "rev-list",
            "--merges",
            "--parents",
            &format!("{theirs}..{base}"),
        ],
    )?;
    for line in merges.lines() {
        let mut commits = line.split_whitespace();
        let own = tree(commits.next().unwrap_or(""))?;
        let mut same = false;
        for p in commits {
            same |= tree(p)? == own;
        }
        if !same {
            return Ok(false);
        }
    }
    Ok(!not_there(base)?)
}

/// What `base` has that the remote-tracking ref of `up` lacks, as its history reads: the first line of each commit on
/// the base itself, newest first, at most `max` of them.
pub fn own_work(repo: &Path, base: &str, up: &Upstream, max: usize) -> Result<Vec<String>, String> {
    Ok(git(
        repo,
        &[
            "log",
            "--first-parent",
            "--format=%s",
            &format!("--max-count={max}"),
            &format!("{}..refs/heads/{base}", up.tracking),
        ],
    )?
    .lines()
    .map(str::to_string)
    .collect())
}

/// Move `base` to the commit the remote-tracking ref of `up` holds, and keep its own commits on [`aside_branch`]. Only
/// from `seen`, the commit the base was at when this was decided. The branch that keeps them is made first, so there is
/// no moment at which nothing holds them. Where a worktree has the base checked out it is moved there with `git reset
/// --keep`, which keeps every change not committed and refuses to write over one. No hook runs. Fetch first.
pub fn set_aside(
    repo: &Path,
    base: &str,
    up: &Upstream,
    seen: &str,
) -> Result<FastForward, String> {
    if !up.tracking.starts_with("refs/remotes/") {
        return Err(format!("{} is not a remote-tracking ref", up.tracking));
    }
    let name = format!("refs/heads/{base}");
    let from = head_of(repo, base)?;
    if from != seen {
        return Err(format!("{base} changed meanwhile; look again"));
    }
    let to = one_line(
        repo,
        &[
            "rev-parse",
            "--verify",
            &format!("{}^{{commit}}", up.tracking),
        ],
    )?;
    let own = commits_between(repo, &to, &from)?;
    if own == 0 {
        return fast_forward(repo, base, up);
    }
    let count = commits_between(repo, &from, &to)?;
    if let Some(what) = busy_on(repo, &name)? {
        return Err(format!(
            "a {what} on {base} is not finished in one of the project's worktrees; finish or abort it first"
        ));
    }
    let checked_out = checked_out_at(repo, base)?;
    if let Some(wt) = &checked_out {
        if let Some(what) = in_progress(wt) {
            return Err(format!(
                "the project folder has {what} of its own in progress; finish or abort it there, then try again"
            ));
        }
        if let Some(why) = in_the_way(wt, &format!("HEAD..{to}"), "try again")? {
            return Err(why);
        }
    }
    let kept = aside_branch(base, &from);
    if branch_exists(repo, &kept) {
        if head_of(repo, &kept)? != from {
            return Err(format!("there is a branch {kept} already, with other work"));
        }
    } else {
        git(repo, &["branch", "--no-track", &kept, &from])?;
    }
    match checked_out {
        None => {
            git(
                repo,
                &[
                    "update-ref",
                    "-m",
                    &format!("moved to {}; its own work is on {kept}", up.short()),
                    &name,
                    &to,
                    &from,
                ],
            )?;
        }
        Some(wt) => {
            git(&wt, &["reset", "--keep", "--quiet", &to])?;
        }
    }
    Ok(FastForward::Replaced {
        from,
        to,
        count,
        own,
        kept,
    })
}

/// Whether a task whose change is counted from `was` started from a base that no longer holds that commit: the base was
/// moved to its remote branch with its own commits set aside, or rewritten by hand. Git would then count the commits
/// the base let go of as the task's own, and bring them back with it.
///
/// Work that joined the newest version online to the base ([`merge_online_in`]) holds two lines, each of which may be
/// the base later. Where it is counted from what is online, the base never held that, and nothing was let go of. Where
/// it is counted from the base and that took what is online in its own place, it was.
pub(crate) fn base_let_go_of(
    repo: &Path,
    was: &str,
    base: &str,
    tip: &str,
    work: &str,
) -> Result<bool, String> {
    if was.is_empty() || !is_ancestor(repo, was, work)? || is_ancestor(repo, was, tip)? {
        return Ok(false);
    }
    let online = |commit: &str| match upstream_of(repo, base) {
        Some(up) => is_ancestor(repo, commit, &up.tracking),
        None => Ok(false),
    };
    if is_ancestor(repo, tip, work)? {
        return Ok(online(tip)?
            && !online(was)?
            && !is_ancestor(repo, tip, was)?
            && !follows_both(repo, was, tip, work)?);
    }
    match parted_at(repo, tip, work) {
        Some(parted) if online(was)? => is_ancestor(repo, &parted, was),
        _ => Ok(true),
    }
}

/// Whether `work` has the commit that [`coming_in`] makes: what the base let go of is out of it by then.
fn follows_both(repo: &Path, was: &str, tip: &str, work: &str) -> Result<bool, String> {
    let (not_was, not_tip) = (format!("^{was}"), format!("^{tip}"));
    let args = [
        "log",
        "--merges",
        "--format=%T %P",
        work,
        &not_was,
        &not_tip,
    ];
    let tree = one_line(repo, &["rev-parse", &format!("{tip}^{{tree}}")])?;
    let its = format!("{tree} {was} {tip}");
    Ok(git(repo, &args)?.lines().any(|line| line == its))
}

/// The commit to merge into the task's branch at `work` to bring `base`, at `tip`, in: the tip itself, or, where the
/// base let go of what the task started from, a commit with the base's files that follows both.
pub(crate) fn coming_in(
    repo: &Path,
    was: &str,
    base: &str,
    tip: &str,
    work: &str,
) -> Result<String, String> {
    if !base_let_go_of(repo, was, base, tip, work)? {
        return Ok(tip.to_string());
    }
    loose_commit(
        repo,
        tip,
        &[was, tip],
        &format!("{base} as it is now, after the {base} this work started from"),
    )
}

/// Bring the base branch into the task's branch ([`merge_commit_in`]). `was` is the commit the task's change is counted
/// from. Where the base let go of it, what comes in is the difference between the base as it was and as it is, not the
/// two histories: a commit with the base's files that follows both is merged, so the task keeps its own change and
/// nothing else of the old base; a task with no commit of its own yet starts again at the base.
pub fn merge_base_in(
    worktree: &Path,
    was: &str,
    base: &str,
    message: &str,
) -> Result<Updated, String> {
    let tip = head_of(worktree, base)?;
    if base_let_go_of(worktree, was, base, &tip, "HEAD")? {
        // Nothing of its own yet: the branch starts again at the base, and the old base's commits do not go along.
        if head(worktree)? == was && in_progress(worktree).is_none() {
            keeps_the_copys(worktree, &format!("HEAD..{tip}"))?;
            git(worktree, &["reset", "--keep", "--quiet", &tip])?;
            return Ok(Updated::Merged(tip));
        }
        let both = coming_in(worktree, was, base, &tip, "HEAD")?;
        return merge_commit_in(worktree, &both, message);
    }
    merge_commit_in(worktree, &format!("refs/heads/{base}"), message)
}

/// Move a task's branch that holds no work yet (it is still at `was`, the commit it started from) to the base branch as
/// it is now. Gives the commit it is at then; None when there is nothing to do: the base has not moved, or the task has
/// commits of its own.
pub fn start_over_at_base(
    worktree: &Path,
    was: &str,
    base: &str,
) -> Result<Option<String>, String> {
    let tip = head_of(worktree, base)?;
    if tip == was || head(worktree)? != was || in_progress(worktree).is_some() {
        return Ok(None);
    }
    keeps_the_copys(worktree, &format!("HEAD..{tip}"))?;
    git(worktree, &["reset", "--keep", "--quiet", &tip])?;
    Ok(Some(tip))
}

/// The task's own change as one commit on `was`, where the base let go of the commit the task's change is counted from
/// ([`base_let_go_of`]): what goes onto the base then. None when a merge of `work` itself brings the same.
pub(crate) fn own_change(
    repo: &Path,
    was: &str,
    base: &str,
    work: &str,
) -> Result<Option<String>, String> {
    let tip = head_of(repo, base)?;
    if !base_let_go_of(repo, was, base, &tip, work)? {
        return Ok(None);
    }
    loose_commit(repo, work, &[was], "the task's own change").map(Some)
}
