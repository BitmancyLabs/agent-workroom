//! What changed in a worktree, read from git: names, files at a commit, the diff, and a path put back.

use super::commit::build_folder;
use super::*;
use std::collections::HashSet;
use std::ffi::OsString;

/// Whether two commits hold exactly the same files. False when either cannot be read.
pub fn same_files(dir: &Path, a: &str, b: &str) -> bool {
    same_files_known(dir, a, b).unwrap_or(false)
}

/// The same, with `None` when either cannot be read: that says nothing of the commits, and may be over later.
pub fn same_files_known(dir: &Path, a: &str, b: &str) -> Option<bool> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    if a == b {
        return Some(true);
    }
    let tree = |c: &str| one_line(dir, &["rev-parse", "--verify", &format!("{c}^{{tree}}")]).ok();
    Some(tree(a)? == tree(b)?)
}

/// The paths a git command run with `-z` writes, by their real names (without -z git would quote some of them).
pub(super) fn names(dir: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    Ok(split_names(&git(dir, args)?))
}

pub(super) fn split_names(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Files that still have both sides of a merge in the index.
pub fn unmerged(dir: &Path) -> Result<Vec<String>, String> {
    names(dir, &["diff", "--name-only", "--diff-filter=U", "-z"])
}

/// Files changed in the folder since `commit`, renames as a removal and an addition. Ignored files are left out.
pub(super) fn changed_since(dir: &Path, commit: &str) -> Result<Vec<String>, String> {
    names(
        dir,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "-z",
            commit,
        ],
    )
}

/// A file that two commits do not have alike.
pub struct Between {
    pub path: String,
    /// Only the first has it. One that was renamed is gone, and there under its new name.
    pub gone: bool,
    /// It is a link in either.
    pub link: bool,
}

/// The files that differ between two commits. A name that is no text has the sign for that in it.
pub fn files_between(repo: &Path, from: &str, to: &str) -> Result<Vec<Between>, String> {
    // Each `:MODE MODE ID ID LETTER`, then its path.
    let said = names(
        repo,
        &[
            "diff-tree",
            "-r",
            "--raw",
            "--no-renames",
            "-z",
            from,
            to,
            "--",
        ],
    )?;
    let (each, _) = said.as_chunks::<2>();
    Ok(each
        .iter()
        .map(|[of, path]| Between {
            path: path.clone(),
            gone: of.ends_with('D'),
            link: of.split(' ').take(2).any(|m| m.ends_with("120000")),
        })
        .collect())
}

/// New files git does not track and its ignore rules let in.
pub(super) fn untracked_files(dir: &Path) -> Result<Vec<String>, String> {
    names(dir, &["ls-files", "--others", "--exclude-standard", "-z"])
}

/// Files whose content is new here: changed since the last commit or in no commit yet, and, while a merge is in progress,
/// not just taken over from the other side. Ignored files are left out.
pub fn changed(worktree: &Path) -> Result<Vec<String>, String> {
    let mut files = changed_since(worktree, "HEAD")?;
    if let Some(other) = merge_head(worktree) {
        let other = changed_since(worktree, &other)?;
        files.retain(|f| other.contains(f));
    }
    files.extend(untracked_files(worktree)?);
    files.sort();
    files.dedup();
    Ok(files)
}

/// What a task changed since its base, as [`changed_in_view`] finds it. Names are the files' own bytes, from the top
/// of the work copy, sorted: a name need not be text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ChangedFiles {
    /// Files that are there now: new ones and changed ones. A renamed file is here by its new name.
    pub there: Vec<OsString>,
    /// Files the base has and the work copy no longer does. A renamed file is here by its old name.
    pub gone: Vec<OsString>,
}

/// The files of the work copy `work` that differ from the commit `base`, committed or not, read through the view of
/// its repository at `view` ([`view`](super::view)). Left out, as a commit of the work leaves them out: what the
/// project ignores, and new files in a folder of build output ([`BUILD_OUTPUT`]) that the project tracks nothing in
/// (for a plain folder whose history Workroom keeps, in any such folder).
/// Also left out: an empty file that cannot be written under one of [`PLACEHOLDER_NAMES`], which is the agent
/// program's own. A repository inside the work copy is not looked into.
pub fn changed_in_view(view: &Path, work: &Path, base: &str) -> Result<ChangedFiles, String> {
    use std::collections::BTreeSet;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::PermissionsExt;
    if base.is_empty() || base.starts_with('-') {
        return Err("the task's base is not known".into());
    }
    let ask = |args: &[&str]| -> Result<Vec<OsString>, String> {
        let out = command(work, args)
            .env("GIT_DIR", view)
            .env("GIT_WORK_TREE", work)
            .output()
            .map_err(|e| format!("git could not be started: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git {} failed: {}",
                verb(args),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|n| !n.is_empty())
            .map(|n| OsString::from_vec(n.to_vec()))
            .collect())
    };
    // A letter for what happened to a file, then its name, one pair after another. Git's word is taken for it, and no
    // name is looked up on the disk: below a folder that became a link it would lead out of the work copy.
    let status = ask(&[
        "diff",
        "--name-status",
        "--no-renames",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=all",
        "-z",
        base,
        "--",
    ])?;
    let (mut there, mut gone) = (BTreeSet::new(), BTreeSet::new());
    for pair in status.chunks_exact(2) {
        if pair[0] == "D" {
            gone.insert(pair[1].clone());
        } else {
            there.insert(pair[1].clone());
        }
    }
    let mut made = std::collections::BTreeMap::new();
    let mut tracked: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
    // The view names the repository's objects, which are in its git folder.
    let kept = std::fs::read_to_string(view.join("objects/info/alternates")).is_ok_and(|objects| {
        Path::new(objects.trim_end_matches('\n'))
            .parent()
            .is_some_and(keeps_a_history)
    });
    // Whether a new file is in a folder of build output that the project tracks nothing in, or in any such folder of a
    // plain folder whose history Workroom keeps.
    let mut built = |name: &OsString| -> Result<bool, String> {
        let Some(folder) = build_folder(work, &name.to_string_lossy(), &mut made) else {
            return Ok(false);
        };
        if kept {
            return Ok(true);
        }
        if let Some(own) = tracked.get(&folder) {
            return Ok(!*own);
        }
        let own = !ask(&["ls-files", "-z", "--", &folder])?.is_empty();
        tracked.insert(folder, own);
        Ok(!own)
    };
    for name in ask(&["ls-files", "--others", "--exclude-standard", "-z"])? {
        if !built(&name)? {
            there.insert(name);
        }
    }
    // The view leaves some names out of `git status`, for what the agent program puts there while a command runs
    // (`PLACEHOLDER_NAMES`). A file the agent wrote under one of them is the task's work all the same.
    let own = view.join(OWN_EXCLUDE);
    let mut covered: Vec<String> = [
        "ls-files",
        "--others",
        "--exclude-per-directory=.gitignore",
        "-z",
    ]
    .map(String::from)
    .to_vec();
    if own.is_file() {
        covered.push(format!("--exclude-from={}", own.display()));
    }
    covered.push("--".into());
    covered.extend(PLACEHOLDER_NAMES.map(|n| n.trim_matches('/').to_string()));
    let covered: Vec<&str> = covered.iter().map(String::as_str).collect();
    for name in ask(&covered)? {
        // Git walked to it and enters no link, so its folders are the work copy's own.
        let placeholder = std::fs::symlink_metadata(work.join(&name))
            .is_ok_and(|m| m.is_file() && m.len() == 0 && m.permissions().mode() & 0o222 == 0);
        if !placeholder && !built(&name)? {
            there.insert(name);
        }
    }
    // A repository inside the work copy is one name that ends in a slash.
    there.retain(|n| !n.as_bytes().ends_with(b"/"));
    // Taken out of git's hands but still in its place, and not ignored: it is there.
    gone.retain(|n| !there.contains(n));
    Ok(ChangedFiles {
        there: there.into_iter().collect(),
        gone: gone.into_iter().collect(),
    })
}

/// The files of a work copy a person can point an agent at: those git tracks and new ones it does not ignore, at most
/// `max` of them, sorted.
pub fn files(worktree: &Path, max: usize) -> Result<Vec<String>, String> {
    let (listed, _) = git_capped(
        worktree,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        64 << 20,
    )?;
    let mut files = split_names(&listed);
    files.sort();
    files.dedup();
    files.truncate(max);
    Ok(files)
}

/// The text of a plain file at the top of a commit, up to `max` bytes; nothing when it is not there or is a link.
pub fn file_at(worktree: &Path, commit: &str, name: &str, max: usize) -> Option<String> {
    let listed = git(worktree, &["ls-tree", "-z", commit, name]).ok()?;
    let mut words = listed.split([' ', '\t']);
    let (mode, kind, blob) = (words.next()?, words.next()?, words.next()?);
    if kind != "blob" || !mode.starts_with("100") {
        return None;
    }
    git_capped(worktree, &["cat-file", "blob", blob], max)
        .ok()
        .map(|(text, _)| text)
}

/// What lies right in `folder` (from the top, ending in a slash; empty: the top itself) in a commit, as paths from the
/// top; nothing where there is no such folder.
pub fn names_in(dir: &Path, commit: &str, folder: &str) -> Vec<String> {
    if folder.starts_with('/') || commit.starts_with('-') {
        return Vec::new();
    }
    let mut args = vec!["ls-tree", "-z", "--name-only", "--full-tree", commit];
    if !folder.is_empty() {
        args.extend(["--", folder]);
    }
    let listed = git(dir, &args).unwrap_or_default();
    let names = listed.split('\0').filter(|n| !n.is_empty());
    names.map(str::to_string).collect()
}

/// The bytes of a plain file at `path` (from the top) in a commit, the first `max` of them, and whether there were
/// more; None when the commit has no plain file there (none at all, a folder, a link, a submodule). For showing a
/// file as it was and as it is (a picture, a table), never for writing it anywhere.
pub fn blob_at(dir: &Path, commit: &str, path: &str, max: usize) -> Option<(Vec<u8>, bool)> {
    use std::io::Read;
    if path.is_empty() || path.starts_with('/') || commit.starts_with('-') {
        return None;
    }
    let listed = git(dir, &["ls-tree", "-z", "--full-tree", commit, "--", path]).ok()?;
    let entry = listed.split('\0').next()?;
    let (head, named) = entry.split_once('\t')?;
    let mut words = head.split(' ');
    let (mode, kind, blob) = (words.next()?, words.next()?, words.next()?);
    if named != path || kind != "blob" || !mode.starts_with("100") {
        return None;
    }
    let mut child = command(dir, &["cat-file", "blob", blob])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(max as u64 + 1).read_to_end(&mut out);
    }
    let cut = out.len() > max;
    if cut {
        let _ = child.kill();
    }
    let _ = child.wait();
    out.truncate(max);
    Some((out, cut))
}

/// How a folder on the disk compares with a git tree ([`folder_against`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Against {
    Same,
    /// The tree's files, all as they are there, and this one more (its path in the folder).
    More(String),
    Other,
}

/// Whether the folder `at` on the disk holds exactly the files of the git tree `tree`, byte for byte: none changed, none
/// missing and none more, a link or anything else that is no plain file counted as another. Two things are no change:
/// line ends, which git itself writes as `.gitattributes` says (a CR LF for a LF, and nothing else), and Python's own
/// compiled copies (`__pycache__`), which who runs the files must not read. `repo` is where the tree is looked up.
pub fn folder_against(repo: &Path, tree: &str, at: &Path) -> Result<Against, String> {
    use std::collections::BTreeMap;
    if !matches!(tree.len(), 40 | 64) || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(Against::Other);
    }
    let mut want = BTreeMap::new();
    for entry in git(repo, &["ls-tree", "-r", "-z", "--full-tree", tree])?.split('\0') {
        let Some((meta, name)) = entry.split_once('\t') else {
            continue;
        };
        let words: Vec<&str> = meta.split(' ').collect();
        match words[..] {
            [mode, "blob", object] if mode.starts_with("100") => {
                want.insert(name.to_string(), object.to_string())
            }
            _ => return Ok(Against::Other),
        };
    }
    let (mut files, mut more) = (Vec::new(), Vec::new());
    let mut folders = vec![(at.to_path_buf(), String::new())];
    while let Some((dir, before)) = folders.pop() {
        if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Ok(Against::Other);
        }
        for e in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
            let kind = e
                .file_type()
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let Some(name) = e.file_name().to_str().map(|n| format!("{before}{n}")) else {
                return Ok(Against::Other);
            };
            if kind.is_dir() {
                if e.file_name() != "__pycache__" {
                    folders.push((e.path(), format!("{name}/")));
                }
            } else if !want.contains_key(&name) {
                more.push(name);
            } else if kind.is_file() {
                files.push(name);
            } else {
                return Ok(Against::Other);
            }
        }
    }
    if files.len() != want.len() {
        return Ok(Against::Other);
    }
    for name in files {
        let path = at.join(&name);
        let path = path
            .to_str()
            .ok_or("a folder's name could not be read as text")?;
        // Without the project's filters: what runs is what lies there.
        let now = one_line(repo, &["hash-object", "--no-filters", "--", path])?;
        if want[&name] != now && !only_line_ends_differ(repo, &want[&name], Path::new(path))? {
            return Ok(Against::Other);
        }
    }
    Ok(more.into_iter().min().map_or(Against::Same, Against::More))
}

/// Whether a file is a blob with CR LF where that has LF, and nothing else changed.
fn only_line_ends_differ(repo: &Path, blob: &str, file: &Path) -> Result<bool, String> {
    let was = command(repo, &["cat-file", "blob", blob])
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // Every byte of it a line end, it is twice as long: no larger file is read.
    let long = std::fs::metadata(file).map_or(u64::MAX, |m| m.len());
    if !was.status.success() || long > 2 * was.stdout.len() as u64 {
        return Ok(false);
    }
    let mut now = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let next: Vec<u8> = now.iter().skip(1).copied().chain([0]).collect();
    let mut after = next.iter();
    now.retain(|b| !(after.next() == Some(&b'\n') && *b == b'\r'));
    Ok(now == was.stdout)
}

/// What the person has under way in this folder that a merge must not walk into, in words.
pub fn in_progress(dir: &Path) -> Option<&'static str> {
    if merge_head(dir).is_some() {
        return Some("a merge");
    }
    for (file, what) in [
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
        ("BISECT_LOG", "a bisect"),
    ] {
        if let Ok(path) = one_line(dir, &["rev-parse", "--git-path", file]) {
            let path = Path::new(&path);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                dir.join(path)
            };
            if full.exists() {
                return Some(what);
            }
        }
    }
    match unmerged(dir) {
        Ok(files) if files.is_empty() => None,
        Ok(_) => Some("unmerged files"),
        Err(_) => Some("something git cannot read"),
    }
}

/// Put one path of a worktree back as it is in the last commit, or, while a merge is in progress, as the merge has it;
/// a path that is in neither is removed. An error means the file may still be there, so a caller that must not keep it must not commit.
pub fn restore_path(worktree: &Path, path: &str) -> Result<(), String> {
    let plain = Path::new(path)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if path.is_empty() || !plain {
        return Err(format!("{path:?} is not a path inside the worktree"));
    }
    if merge_head(worktree).is_some() {
        if as_merged(worktree, path)? {
            return Ok(());
        }
    } else if !git(worktree, &["ls-tree", "--name-only", "-z", "HEAD", path])?.is_empty() {
        return git(worktree, &["checkout", "-q", "HEAD", "--", path]).map(|_| ());
    }
    // Removed on disk, so no folder on the way may be a link that leads out of the worktree.
    let mut at = worktree.to_path_buf();
    for part in Path::new(path)
        .parent()
        .into_iter()
        .flat_map(Path::components)
    {
        at.push(part);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
            return Err(format!("{path:?} leads through a link"));
        }
    }
    match std::fs::remove_file(worktree.join(path)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{path:?} could not be removed: {e}"))
        }
        _ => Ok(()),
    }
}

/// The change on the task's branch since it left the base: a summary, the changed files and the patch text
/// (cut at `max_bytes`, on a line end). `cut` says that the patch or the list of files is not whole.
pub struct Diff {
    pub stat: String,
    /// What happened to each file (git's letter) and its name. A renamed file is one removed and one added.
    pub files: Vec<(String, String)>,
    pub patch: String,
    pub cut: bool,
}

pub fn diff(worktree: &Path, base_sha: &str, max_bytes: usize) -> Result<Diff, String> {
    diff_to(worktree, base_sha, "HEAD", max_bytes)
}

/// The change from `base_sha` to `head`, read in `dir`: a task's worktree, or the project folder once a merged task's
/// worktree is gone (the commits are the project's own then).
pub fn diff_to(dir: &Path, base_sha: &str, head: &str, max_bytes: usize) -> Result<Diff, String> {
    let (stat, _) = diff_part(dir, base_sha, head, &["--stat"], 64_000, &[])?;
    let (files, names_cut) = files_to(dir, base_sha, head)?;
    let (patch, patch_cut) = diff_part(dir, base_sha, head, &[], max_bytes, &[])?;
    Ok(Diff {
        stat,
        files,
        patch,
        cut: names_cut || patch_cut,
    })
}

/// Whether git, reading the view at `view` ([`view`](super::view)) as a sandbox does, finds both commits and a change
/// between them.
pub fn view_has_change(view: &Path, base_sha: &str, head: &str) -> bool {
    let range = format!("{base_sha}..{head}");
    command(view, &["diff", "--quiet", "--no-ext-diff", &range, "--"])
        .env("GIT_DIR", view)
        .output()
        .is_ok_and(|out| out.status.code() == Some(1))
}

/// Newer work of the project in what [`since`] gives.
#[derive(Debug, PartialEq, Eq)]
pub enum Newer {
    None,
    /// The files that only the project changed are left out. These the task changed too, so its work may be in them.
    LeftOut(Vec<String>),
    /// It could not be told apart: the change has all of it.
    Within,
    /// The two have no commit in common, so whether any came in is not known.
    Unknown,
}

/// The most bytes of file names given to git on one command line; with more of them the patch has every file.
const MAX_NAMED: usize = 100_000;

/// What a task changed from `seen`, an earlier commit of its own work, to `head`. `base` is the commit of the base
/// branch the task holds now. Where it holds more of that than at `seen`, only the files the task itself changed are
/// in `files` and `patch` (before `seen`, or since against `base`). Last, the files the newer work changed in which the
/// task holds what it held at `seen` and not what `base` has: the change does not show them.
pub fn since(
    dir: &Path,
    seen: &str,
    base: &str,
    head: &str,
    max: usize,
) -> Result<(Diff, Newer, Vec<String>), String> {
    git(dir, &["cat-file", "-e", &format!("{seen}^{{commit}}")])
        .map_err(|_| "the commit it ended on is not there any more".to_string())?;
    let mut d = diff_to(dir, seen, head, max)?;
    let parted = match parted_at(dir, seen, base) {
        Some(at) if at == base => return Ok((d, Newer::None, vec![])),
        Some(at) => at,
        None => return Ok((d, Newer::Unknown, vec![])),
    };
    let own = [files_to(dir, &parted, seen)?, files_to(dir, base, head)?];
    let theirs = files_to(dir, &parted, base)?;
    let (mut files, cut) = files_to(dir, seen, head)?;
    let names = |l: &[(String, String)]| l.iter().map(|f| f.1.clone()).collect::<HashSet<_>>();
    let (before, after, project) = (names(&own[0].0), names(&own[1].0), names(&theirs.0));
    let changed = names(&files);
    let mut undone: Vec<String> = after.intersection(&project).cloned().collect();
    // Of a list that was cut it is not known what is missing from it.
    undone.retain(|f| !cut && !changed.contains(f));
    undone.sort();
    files.retain(|(_, f)| before.contains(f) || after.contains(f));
    let paths: Vec<&str> = files.iter().map(|f| f.1.as_str()).collect();
    let long = paths.iter().map(|p| p.len() + 1).sum::<usize>() > MAX_NAMED;
    // A name that is no text cannot be given to git as it is read here.
    let odd = paths.iter().any(|p| p.contains('\u{fffd}'));
    if cut || own[0].1 || own[1].1 || theirs.1 || long || odd {
        return Ok((d, Newer::Within, undone));
    }
    // No name at all would mean every file to git.
    (d.patch, d.cut) = match paths.is_empty() {
        true => Default::default(),
        false => diff_part(dir, seen, head, &[], max, &paths)?,
    };
    let both = paths.iter().filter(|p| project.contains(**p));
    let newer = Newer::LeftOut(both.map(|p| p.to_string()).collect());
    d.files = files;
    Ok((d, newer, undone))
}

/// One reading of the change from `base_sha` to `head`, at most `max` bytes of it, and whether there was more. Only of
/// the files `paths`, each by its very name (`GIT_LITERAL_PATHSPECS` in [`command`]), or of all where there are none.
fn diff_part(
    dir: &Path,
    base_sha: &str,
    head: &str,
    how: &[&str],
    max: usize,
    paths: &[&str],
) -> Result<(String, bool), String> {
    let range = format!("{base_sha}..{head}");
    let mut args = vec!["diff"];
    args.extend(how);
    args.extend([
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        &range,
        "--",
    ]);
    args.extend(paths);
    git_capped(dir, &args, max)
}

/// The lines a change adds to a file and takes out of it; None where it has none to count, such as a picture.
pub type Lines = Option<(u64, u64)>;

/// How much that change does to each file, by the file's name as [`Diff::files`] has it.
pub fn lines_to(dir: &Path, base_sha: &str, head: &str) -> Result<Vec<(String, Lines)>, String> {
    let (said, _) = diff_part(dir, base_sha, head, &["--numstat", "-z"], 1 << 20, &[])?;
    // Each `ADDED<tab>TAKEN OUT<tab>NAME`, ended by a zero byte: `-` for both where there are no lines.
    let ended = said.rfind('\0').map_or("", |i| &said[..i]);
    Ok(ended
        .split('\0')
        .filter_map(|one| {
            let mut parts = one.splitn(3, '\t');
            let (add, del, name) = (parts.next()?, parts.next()?, parts.next()?);
            let lines = add.parse().ok().zip(del.parse().ok());
            Some((name.to_string(), lines))
        })
        .collect())
}

/// Only the files of that change, each as [`Diff::files`] has it, and whether some were left out: one git command
/// where [`diff_to`] needs three.
pub fn files_to(
    dir: &Path,
    base_sha: &str,
    head: &str,
) -> Result<(Vec<(String, String)>, bool), String> {
    let (names, cut) = diff_part(dir, base_sha, head, &["--name-status", "-z"], 1 << 20, &[])?;
    // The letter and the name by turns, each ended by a zero byte. What follows the last one is a name that was cut.
    let ended = names.rfind('\0').map_or("", |i| &names[..i]);
    let parts: Vec<&str> = ended.split('\0').collect();
    let files = parts
        .chunks_exact(2)
        .map(|p| (p[0].to_string(), p[1].to_string()))
        .collect();
    Ok((files, cut))
}
