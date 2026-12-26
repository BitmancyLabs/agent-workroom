//! Commits of what came back from the sandbox, with build output and clutter left out.

use super::*;

/// Commit everything that changed in the worktree. Returns the new commit, or nothing when nothing changed.
/// When a merge is in progress there, the commit concludes it.
pub fn commit_all(worktree: &Path, message: &str, author: &str) -> Result<Option<String>, String> {
    commit_work(worktree, message, author).map(|c| c.commit)
}

/// The names of folders that build tools write and nobody means to commit. A task leaves such a folder out of its
/// commits even where the project's ignore rules do not, unless the project already tracks something in it, and only
/// when what is in it shows that a tool made it ([`made_by_a_tool`]): a person may give a folder of their own any of
/// these names.
pub const BUILD_OUTPUT: [&str; 5] = [
    "__pycache__",
    "node_modules",
    ".pytest_cache",
    ".mypy_cache",
    "target",
];

/// What the system, sync programs and office programs leave beside a person's own files, as ignore-file lines: macOS
/// (`.DS_Store`, `._` files, its volume folders), Windows (`Thumbs.db`, `desktop.ini`, the recycle bin), Office's and
/// LibreOffice's lock files of an open document (`~$`, `.~lock.`), iCloud's stand-ins for files not downloaded, and
/// Dropbox's own files. [`start_tracking`] leaves them out of the first commit and every later one.
pub const CLUTTER: [&str; 15] = [
    ".DS_Store",
    "._*",
    ".Spotlight-V100/",
    ".Trashes/",
    ".fseventsd/",
    "Thumbs.db",
    "ehthumbs.db",
    "desktop.ini",
    "$RECYCLE.BIN/",
    "~$*",
    ".~lock.*#",
    ".*.icloud",
    ".dropbox",
    ".dropbox.attr",
    ".dropbox.cache/",
];

/// Whether an entry named `name` (a folder when `dir`) is one of [`CLUTTER`].
pub fn is_clutter(name: &str, dir: bool) -> bool {
    CLUTTER.iter().any(|line| match line.strip_suffix('/') {
        Some(folder) => dir && name == folder,
        None if dir => false,
        None => match line.split_once('*') {
            Some((start, end)) => {
                name.len() >= start.len() + end.len()
                    && name.starts_with(start)
                    && name.ends_with(end)
            }
            None => name == *line,
        },
    })
}

/// The folders above a file at `path` that a tool may have made ([`may_be_built`]), from the top down. A path that ends
/// in `/` is itself a folder.
fn named_folders(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .map(|(i, _)| &path[..i])
        .filter(|f| may_be_built(f))
}

/// What is known by name alone, with nothing on the disk to look at: `target` is the build folder at the top of a Rust
/// project only.
fn named_for_a_tool(top: &Path, folder: &str) -> bool {
    match folder.rsplit('/').next() {
        Some("target") => folder == "target" && top.join("Cargo.toml").is_file(),
        name => name.is_some_and(|n| BUILD_OUTPUT.contains(&n)),
    }
}

/// Is `path` below a folder that the project, whose ignore rules leave it out, would be taken to build in, going by
/// names?
pub(super) fn in_named_folder(top: &Path, path: &str) -> bool {
    named_folders(path).any(|f| named_for_a_tool(top, f))
}

/// The build-output folder a path is in, as the path of that folder below `top`, or None: a folder of a build tool's
/// name, or one in a `target`, that holds what the tool made ([`made_by_a_tool`]). One that is not there any more is judged by its name.
/// `made` keeps the answers.
pub(super) fn build_folder(
    top: &Path,
    path: &str,
    made: &mut std::collections::BTreeMap<String, bool>,
) -> Option<String> {
    for folder in named_folders(path) {
        let is = match made.get(folder) {
            Some(is) => *is,
            None => {
                let at = top.join(folder);
                let is = if std::fs::symlink_metadata(&at).is_ok() {
                    made_by_a_tool(&at)
                } else {
                    named_for_a_tool(top, folder)
                };
                made.insert(folder.to_string(), is);
                is
            }
        };
        if is {
            return Some(folder.to_string());
        }
    }
    None
}

/// The build-output folders (see [`BUILD_OUTPUT`]) the last commit of `dir` already holds files in, each with how
/// many. A task does not leave such a folder out of its commits: it is the project's own, and a change there is
/// committed like any other.
pub fn tracked_build_output(dir: &Path) -> Result<Vec<(String, usize)>, String> {
    let listed = git(dir, &["ls-tree", "-r", "--name-only", "-z", "HEAD"])?;
    let mut found: std::collections::BTreeMap<String, usize> = Default::default();
    let mut made = Default::default();
    for path in listed.split('\0').filter(|p| !p.is_empty()) {
        if let Some(folder) = build_folder(dir, path, &mut made) {
            *found.entry(folder).or_default() += 1;
        }
    }
    Ok(found.into_iter().collect())
}

/// What [`build_output_of`] found of each folder it was asked about: whether a tool made it, and whether a commit
/// leaves it out.
#[derive(Debug, Default)]
pub struct Seen {
    made: std::collections::BTreeMap<String, bool>,
    left_out: std::collections::BTreeMap<String, bool>,
    /// Whether it is the copy of a plain folder whose history Workroom keeps.
    kept: Option<bool>,
    /// There, the files git holds in each folder; nothing where it did not say.
    held: std::collections::BTreeMap<String, Option<std::collections::BTreeSet<String>>>,
}

impl Seen {
    /// Does git hold a file in this folder that a tool made, in a plain folder's history?
    pub(super) fn holds_some_of(&self, folder: &str) -> bool {
        let held = self.held.get(folder);
        held.is_some_and(|h| h.as_ref().is_none_or(|h| !h.is_empty()))
    }
}

/// The build-output folder that [`commit_work`] leaves `path` out of a commit as, or None when the path would be
/// committed with the rest. Looks into a folder and asks git once each; `seen` keeps the answers. In a plain folder's
/// history that is every path in such a folder that git does not hold; in a git project of the person's own, a folder
/// git holds something in is the project's own.
pub fn build_output_of(worktree: &Path, path: &str, seen: &mut Seen) -> Option<String> {
    build_output_at(worktree, worktree, path, seen)
}

/// [`build_output_of`], for files that are in `top`: the worktree, or a copy of it.
pub(super) fn build_output_at(
    top: &Path,
    worktree: &Path,
    path: &str,
    seen: &mut Seen,
) -> Option<String> {
    let folder = build_folder(top, path, &mut seen.made)?;
    if *seen.kept.get_or_insert_with(|| of_a_kept_history(worktree)) {
        let held = seen.held.entry(folder.clone()).or_insert_with(|| {
            git(worktree, &["ls-files", "-z", "--", &folder])
                .ok()
                .map(|l| split_names(&l).into_iter().collect())
        });
        let path = path.trim_end_matches('/');
        let below = format!("{path}/");
        // Git that did not answer counts as holding it, as below.
        let left_out = held.as_ref().is_some_and(|held| {
            !held.contains(path)
                && !held
                    .range(below.clone()..)
                    .next()
                    .is_some_and(|h| h.starts_with(&below))
        });
        return left_out.then_some(folder);
    }
    if let Some(&left_out) = seen.left_out.get(&folder) {
        return left_out.then_some(folder);
    }
    // A folder the project tracks something in is the project's own, as in `commit_work`. A failed question counts
    // as tracked, so the file is looked at as one that would be committed.
    let left_out = tracks_any(worktree, &folder).is_ok_and(|t| !t);
    seen.left_out.insert(folder.clone(), left_out);
    left_out.then_some(folder)
}

/// Whether the last commit holds any file in `folder`.
fn tracks_any(dir: &Path, folder: &str) -> Result<bool, String> {
    git(
        dir,
        &["ls-tree", "-r", "--name-only", "-z", "HEAD", "--", folder],
    )
    .map(|t| !t.is_empty())
}

/// What [`commit_work`] did: the commit, when there was anything to commit, and the build-output folders it left
/// out of it, or left out all but the files the history holds already.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Committed {
    pub commit: Option<String>,
    pub left_out: Vec<String>,
}

/// Commit everything in the worktree but build output (see [`BUILD_OUTPUT`]). What is left out stays in the
/// worktree, not committed, so it is in no diff and no merge. Refused while a merge has a file that is not settled and
/// has no marks to show it ([`unsettled`]): staging everything would settle it with whatever lies in the folder.
pub fn commit_work(worktree: &Path, message: &str, author: &str) -> Result<Committed, String> {
    if merge_head(worktree).is_some() {
        let left: Vec<String> = unsettled(worktree)?.into_iter().map(|c| c.file).collect();
        if !left.is_empty() {
            return Err(format!(
                "there are two versions of {}, and which one to keep is not settled yet",
                left.join(", ")
            ));
        }
    }
    let left_out = stage_work(worktree, &|args| git(worktree, args))?;
    let (code, _, err) = run(worktree, &["diff", "--cached", "--quiet"])?;
    match code {
        0 if merge_head(worktree).is_none() => {
            return Ok(Committed {
                commit: None,
                left_out,
            })
        }
        0 | 1 => {}
        _ => return Err(format!("git diff failed: {}", err.trim())),
    }
    // The message is read from the standard input: one as long as a task's title may make it is never an argument.
    git_with_input(
        worktree,
        &[
            "-c",
            &format!("user.name={NAME}"),
            "-c",
            &format!("user.email={EMAIL}"),
            "commit",
            "-q",
            "--no-verify",
            &format!("--author={author} <{AGENT_EMAIL}>"),
            "-F",
            "-",
        ],
        message,
    )?;
    let commit = one_line(worktree, &["rev-parse", "HEAD"])?;
    Ok(Committed {
        commit: Some(commit),
        left_out,
    })
}

/// How git is run in a worktree: with its own index, or with one beside it.
pub(crate) type Git<'a> = &'a dyn Fn(&[&str]) -> Result<String, String>;

/// Stage everything in the worktree but build output, and give the folders of it that were left out.
pub(crate) fn stage_work(worktree: &Path, git: Git) -> Result<Vec<String>, String> {
    let kept = stage_all_by(worktree, git)?;
    let added = git(&["diff", "--cached", "--name-only", "--diff-filter=A", "-z"])?;
    let mut made = Default::default();
    let folders: std::collections::BTreeSet<String> = split_names(&added)
        .iter()
        .filter_map(|p| build_folder(worktree, p, &mut made))
        // In a plain folder's history the lines did it already, but for a name that cannot be written as one. What is
        // staged there all the same came with a merge, from the history.
        .filter(|f| kept.is_none() || f.contains('\n'))
        .collect();
    let mut left_out = Vec::new();
    if let Some(made) = &kept {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let whole = wholly_held(worktree, made, until).unwrap_or_default();
        left_out.extend(made.difference(&whole).cloned());
    }
    for folder in folders {
        // A folder the project tracks something in is the project's own, whatever its name.
        if !tracks_any(worktree, &folder)? {
            git(&["reset", "-q", "--", &folder])?;
            left_out.push(folder);
        }
    }
    Ok(left_out)
}

pub fn head(worktree: &Path) -> Result<String, String> {
    one_line(worktree, &["rev-parse", "HEAD"])
}

/// How many commits `head` has that `base` does not: what a merge of `head` brings.
pub fn commits_between(dir: &Path, base: &str, head: &str) -> Result<u64, String> {
    one_line(dir, &["rev-list", "--count", &format!("{base}..{head}")])?
        .parse()
        .map_err(|e| format!("git rev-list gave no count: {e}"))
}

/// The commit a commit was made on: its first parent. `None` for a first commit, and for a name that is no commit.
pub fn parent(worktree: &Path, commit: &str) -> Option<String> {
    one_line(
        worktree,
        &["rev-parse", "--verify", "--quiet", &format!("{commit}^1")],
    )
    .ok()
    .filter(|sha| !sha.is_empty())
}

/// Whether a commit left every file as it was in the one it was made on (its first parent). False where that cannot be told.
pub fn changed_nothing(repo: &Path, commit: &str) -> bool {
    let tree = |of: String| {
        one_line(repo, &["rev-parse", "--verify", "--quiet", &of])
            .ok()
            .filter(|t| !t.is_empty())
    };
    let now = tree(format!("{commit}^{{tree}}"));
    now.is_some() && now == tree(format!("{commit}^1^{{tree}}"))
}

/// The commit a branch is at.
pub fn head_of(repo: &Path, branch: &str) -> Result<String, String> {
    one_line(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
    )
    .map_err(|_| format!("the branch {branch} is not in the repository"))
}

/// Put a commit that changes no file on the worktree's branch, whatever is staged or changed there. Returns it.
pub fn commit_nothing(worktree: &Path, message: &str) -> Result<String, String> {
    let at = head(worktree)?;
    let tree = one_line(worktree, &["rev-parse", &format!("{at}^{{tree}}")])?;
    let commit = git_with_input(
        worktree,
        &[
            "-c",
            &format!("user.name={NAME}"),
            "-c",
            &format!("user.email={EMAIL}"),
            "commit-tree",
            &tree,
            "-p",
            &at,
            "-F",
            "-",
        ],
        message,
    )?;
    let commit = commit.trim().to_string();
    git(
        worktree,
        &["update-ref", "-m", "commit", "HEAD", &commit, &at],
    )?;
    Ok(commit)
}

/// The whole message of a commit.
pub fn message_of(dir: &Path, commit: &str) -> Result<String, String> {
    git(dir, &["show", "-s", "--format=%B", commit, "--"])
}
