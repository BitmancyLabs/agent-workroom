//! A finished task's work as the commit that goes online for a pull request, where a project's work goes in by one.
//!
//! It is what [`merge`] would make of it on the project's base, made on the base's branch online instead: one commit in
//! the person's name, never the commits of the task's turns, whose files the person did not read. It is put together
//! beside the project ([`join`]), so neither the project nor the task's branch changes. Work sent again for the same pull
//! request follows what is there, so nothing online is ever written over.

use super::*;
use std::cell::Cell;
use std::collections::BTreeMap;

/// What [`for_online`] came to.
#[derive(Debug, PartialEq, Eq)]
pub enum ForOnline {
    /// The commit to send; the one that is there already where nothing is new.
    Commit(String),
    /// These files were changed online too, in another way.
    Clash(Vec<String>),
}

/// The commit to send of the work `s` tells of, whose `tip` is the commit the base's branch online is at. `there`: the
/// commit the pull request's branch is at, which the task's work has to hold. `dir`: a folder that does not exist yet.
pub fn for_online<'a>(
    s: &Sides,
    there: Option<&str>,
    dir: &Path,
    message: impl Into<Message<'a>>,
) -> Result<ForOnline, String> {
    let made = join(s, Join::Finish, dir, &[], &BTreeMap::new());
    let tree = match made {
        Ok(Joined::Ready(_)) => one_line(dir, &["write-tree"]),
        Ok(Joined::Clash(files)) => {
            drop_join(s.repo, dir);
            return Ok(ForOnline::Clash(
                files.into_iter().map(|c| c.file).collect(),
            ));
        }
        Err(e) => Err(e),
    };
    drop_join(s.repo, dir);
    let tree = tree?;
    let mut parents: Vec<&str> = there.into_iter().collect();
    if let Some(there) = there {
        let has = is_ancestor(s.repo, s.tip, there)?;
        let same = one_line(s.repo, &["rev-parse", &format!("{there}^{{tree}}")])? == tree;
        if has && same {
            return Ok(ForOnline::Commit(there.to_string()));
        }
        if !has {
            parents.push(s.tip);
        }
    } else {
        parents.push(s.tip);
    }
    let message = finish_message(s.repo, s.base, s.was, s.work, message.into())?;
    let (name, mail) = person_identity(s.repo);
    let (name, mail) = (format!("user.name={name}"), format!("user.email={mail}"));
    let mut args = vec!["-c", &name, "-c", &mail, "commit-tree", tree.as_str()];
    for p in parents {
        args.extend(["-p", p]);
    }
    args.extend(["-F", "-"]);
    let commit = git_with_input(s.repo, &args, format!("{}\n", message.trim_end()))?;
    Ok(ForOnline::Commit(commit.trim().to_string()))
}

/// The base's own commits, by their first lines, that the task's work at `work` stands on and that the base's branch
/// online lacks: they would go along with it, though they are no part of it. None where what they changed is online under
/// other commits, or where the base let go of what the work was started from ([`merge`] leaves that out).
pub fn stands_on_unsent(
    repo: &Path,
    base: &str,
    was: &str,
    work: &str,
    up: &Upstream,
) -> Result<Vec<String>, String> {
    let tip = head_of(repo, base)?;
    if base_let_go_of(repo, was, base, &tip, work)? {
        return Ok(Vec::new());
    }
    let Some(on) = parted_at(repo, &tip, work) else {
        return Err("its work shares no commit with the project".into());
    };
    if is_ancestor(repo, &on, &up.tracking)? || landed(repo, &on, &up.tracking)? {
        return Ok(Vec::new());
    }
    let range = format!("{}..{on}", up.tracking);
    Ok(
        git(repo, &["log", "--first-parent", "--format=%s", &range])?
            .lines()
            .map(str::to_string)
            .collect(),
    )
}

/// The base's own commits, by their first lines, whose change the base's branch online does not have.
pub fn unsent(repo: &Path, base: &str, up: &Upstream) -> Result<Vec<String>, String> {
    let tip = head_of(repo, base)?;
    if commits_between(repo, &up.tracking, &tip)? == 0 || landed(repo, &tip, &up.tracking)? {
        return Ok(Vec::new());
    }
    let range = format!("{}..{tip}", up.tracking);
    Ok(
        git(repo, &["log", "--first-parent", "--format=%s", &range])?
            .lines()
            .map(str::to_string)
            .collect(),
    )
}

/// The other addresses that a push to `remote` goes to, where the person set any: not where it is fetched from.
pub fn pushes_to(repo: &Path, remote: &str) -> Vec<String> {
    let key = format!("remote.{remote}.pushurl");
    let said = git(repo, &["config", "--get-all", &key]).unwrap_or_default();
    said.lines().map(str::to_string).collect()
}

/// The address a push to `remote` goes to, as it is written in git's settings: with the sign-in that stands in it, if any,
/// so it is never shown ([`push_remote`] gives one to show).
pub fn push_address(repo: &Path, remote: &str) -> Option<String> {
    let of = |key: &str| {
        let key = format!("remote.{remote}.{key}");
        let said = git(repo, &["config", "--get-all", &key]).ok()?;
        said.lines().next().map(str::to_string)
    };
    of("pushurl").or_else(|| of("url"))
}

/// Another branch of the remote that `up` is of: where it is there, and where its copy here is kept.
pub fn beside_upstream(up: &Upstream, branch: &str) -> Upstream {
    Upstream {
        remote: up.remote.clone(),
        branch: format!("refs/heads/{branch}"),
        tracking: format!("refs/remotes/{}/{branch}", up.remote),
    }
}

/// Whether the history of `of` has `commit`. False where either is not known here.
pub fn has_commit(repo: &Path, of: &str, commit: &str) -> bool {
    is_ancestor(repo, commit, of).unwrap_or(false)
}

/// Whether a branch that is at `at` can take the commit `sent` with nothing coming back that was taken out of it
/// meanwhile: it has that commit, or is where it was when the commit was made.
pub fn follows(repo: &Path, at: &str, sent: &str) -> bool {
    at == sent || one_line(repo, &["rev-parse", &format!("{sent}^1")]).is_ok_and(|was| was == at)
}

/// Merge `commit` into a task's branch. The files both changed, where git does not put the two together: nothing changed
/// then.
fn bring_in(
    worktree: &Path,
    commit: &str,
    message: &str,
) -> Result<Result<String, Vec<String>>, String> {
    match merge_online_in(worktree, commit, message)? {
        Updated::Merged(sha) => Ok(Ok(sha)),
        Updated::UpToDate => head(worktree).map(Ok),
        Updated::Conflicts(files) => {
            git(worktree, &["merge", "--abort"])?;
            Ok(Err(files))
        }
    }
}

/// Online, the commit `landed` has the task's work as it was at `seen`, and more: what others added to it, or, once it was
/// merged, the rest of the project. Bring that into the task, which may have gone on since. Git would not see that the two
/// hold the same work, and find it changed on both sides; so what comes in is the difference between `seen` and `landed`. Gives the task's new commit, or the files both changed, where
/// nothing changed then.
pub fn bring_landed_in(
    worktree: &Path,
    seen: &str,
    landed: &str,
    message: &str,
) -> Result<Result<String, Vec<String>>, String> {
    let both = loose_commit(worktree, landed, &[seen, landed], message)?;
    bring_in(worktree, &both, message)
}

/// Which of the commits that were `sent` one after the other, the oldest first, came in as `merged_as` when a branch at
/// `there` was merged: the last one that the branch still held. None where it held none of them, as after somebody set it
/// back online, unless all of the last one is in `merged_as` under other commits (a rebase online).
pub fn last_merged(
    repo: &Path,
    sent: &[&str],
    there: &str,
    merged_as: &str,
) -> Result<Option<usize>, String> {
    if let Some(n) = sent.iter().rposition(|s| has_commit(repo, there, s)) {
        return Ok(Some(n));
    }
    let Some((last, before)) = sent.split_last() else {
        return Ok(None);
    };
    let Some(fork) = parted_at(repo, merged_as, last) else {
        return Ok(None);
    };
    // What the last one took back of an earlier one counts too, so it is held against each of them.
    let left = Cell::new(MOST_MERGED);
    for was in before.iter().copied().chain([fork.as_str()]) {
        if !has_change(repo, was, merged_as, last, &left)? {
            return Ok(None);
        }
    }
    Ok(Some(sent.len() - 1))
}

/// Whether the branch at `there` has something that neither `sent` nor the base at `before` had: a commit, or a
/// change made in a merge. The base brought into it, as git puts the two together by itself, is none.
pub fn has_more_than(repo: &Path, there: &str, sent: &str, before: &str) -> Result<bool, String> {
    let new = |which: &str| {
        let args = ["rev-list", "--parents", which, there, "--not", sent, before];
        git(repo, &args)
    };
    if !new("--no-merges")?.trim().is_empty() {
        return Ok(true);
    }
    let left = Cell::new(MOST_MERGED);
    for merge in new("--merges")?.lines() {
        let all: Vec<&str> = merge.split(' ').collect();
        if !by_itself(repo, all[0], &all[1..], &left)? {
            return Ok(true);
        }
    }
    Ok(false)
}
