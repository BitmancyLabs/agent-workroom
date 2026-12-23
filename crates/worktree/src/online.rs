//! Whether the remote branch a base follows holds anything the base lacks. Told by the files, not by the commits: work
//! finished here often comes back from the remote as other commits (a pull request that was squashed, or redone).
//!
//! The merges are only tried out, among git's objects (`git merge-tree`): no file, branch or index is touched. Git
//! before 2.38 (Ubuntu 22.04 has 2.34) cannot do that, which is an error here.

use super::*;

/// The most commits that are looked at one by one, to say how many hold something new.
const MOST_LOOKED_AT: u64 = 50;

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

/// What a merge that was tried out would do to the files of its first side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tried {
    /// Not one would change.
    Same,
    /// Some would.
    Differs,
    /// None would but those that both sides changed on the same lines.
    Clash,
}

fn try_merge(repo: &Path, ours: &str, theirs: &str) -> Result<Tried, String> {
    let (code, out, err) = run(
        repo,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            ours,
            theirs,
        ],
    )?;
    if code != 0 && code != 1 {
        return Err(format!("git merge-tree failed: {}", err.trim()));
    }
    let mut said = out.split('\0').filter(|s| !s.is_empty());
    let tree = said.next().ok_or("git merge-tree named no files")?;
    let clash: Vec<&str> = said.collect();
    let changed = git(
        repo,
        &[
            "diff-tree",
            "-r",
            "--no-renames",
            "--name-only",
            "-z",
            ours,
            tree,
        ],
    )?;
    let clean = changed
        .split('\0')
        .filter(|f| !f.is_empty())
        .all(|f| clash.contains(&f));
    Ok(match (clean, code) {
        (false, _) => Tried::Differs,
        (true, 0) => Tried::Same,
        (true, _) => Tried::Clash,
    })
}

/// Whether the merge commit `merge` is what git makes of its two sides by itself, so that it holds no change of its own.
fn by_itself(repo: &Path, merge: &str, sides: &[&str]) -> Result<bool, String> {
    let [ours, theirs] = sides else {
        return Ok(false);
    };
    let (code, out, _) = run(repo, &["merge-tree", "--write-tree", ours, theirs])?;
    let tree = one_line(repo, &["rev-parse", &format!("{merge}^{{tree}}")])?;
    Ok(code == 0 && out.trim() == tree)
}

/// What the remote-tracking ref of `up` holds that `base` does not. Fetch first ([`fetch_upstream`]).
///
/// - Where merging it in would change no file, nothing: whatever its commits are called.
/// - Where both changed the same lines, each of its commits is asked for alone. When the base has the same change among
///   its own commits, what stands there now is later work of the base's, and the remote's is not missed.
/// - A change that was here and was taken back is not here: it counts as new.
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
    let whole = try_merge(repo, &ours, theirs)?;
    if whole == Tried::Same {
        return Ok(Online::Nothing);
    }
    if count > MOST_LOOKED_AT {
        return Ok(Online::Something);
    }
    // The commits whose very change is one of the base's own.
    let cherry = git(repo, &["cherry", &ours, theirs])?;
    let taken: Vec<&str> = cherry
        .lines()
        .filter_map(|l| l.strip_prefix("- "))
        .collect();
    let commits = git(
        repo,
        &["rev-list", "--parents", &format!("{ours}..{theirs}")],
    )?;
    let mut new = 0;
    for line in commits.lines() {
        let mut line = line.split(' ');
        let commit = line.next().unwrap_or("");
        let parents: Vec<&str> = line.collect();
        let [parent] = parents[..] else {
            if by_itself(repo, commit, &parents)? {
                continue;
            }
            return Ok(Online::Something);
        };
        // The one commit put on the base: the base's files as if they too came from the commit before it.
        let here = loose_commit(repo, &ours, &[parent], "the base, to compare with")?;
        match try_merge(repo, &here, commit)? {
            Tried::Same => {}
            Tried::Differs => new += 1,
            Tried::Clash if taken.contains(&commit) => {}
            Tried::Clash => return Ok(Online::Something),
        }
    }
    Ok(match (whole, new) {
        (Tried::Clash, 0) => Online::Nothing,
        (_, 0) => Online::Something,
        (_, new) => Online::Changes(new),
    })
}
