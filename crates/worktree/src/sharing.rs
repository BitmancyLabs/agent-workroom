//! Files that go from one place to another without a task of their own: between the folders of the agents of a team
//! chat, which are branches of one repository, and from a chat into a plain folder whose history Workroom keeps.

use super::*;
use std::collections::BTreeMap;

/// A file of a commit: its path from the top, and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub path: String,
    pub bytes: u64,
}

/// The plain files a commit holds, by path: at most `max`, and how many more there are. A link and a repository of its
/// own are no plain files.
pub fn held_at(dir: &Path, commit: &str, max: usize) -> Result<(Vec<Held>, usize), String> {
    if commit.starts_with('-') {
        return Err(format!("{commit:?} is not a commit"));
    }
    let listed = git(dir, &["ls-tree", "-r", "-l", "-z", "--full-tree", commit])?;
    let mut files: Vec<Held> = listed
        .split('\0')
        .filter_map(|entry| {
            let (head, path) = entry.split_once('\t')?;
            let mut words = head.split_whitespace();
            let (mode, kind) = (words.next()?, words.next()?);
            let bytes = words.nth(1)?.parse().ok()?;
            (kind == "blob" && mode.starts_with("100")).then(|| Held {
                path: path.to_string(),
                bytes,
            })
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let more = files.len().saturating_sub(max);
    files.truncate(max);
    Ok((files, more))
}

/// The files that are new or changed in `to` against `from`. A file under another name is a new one.
pub fn brought_between(dir: &Path, from: &str, to: &str) -> Result<Vec<String>, String> {
    if from.starts_with('-') || to.starts_with('-') {
        return Err("not a commit".into());
    }
    let listed = git(
        dir,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "--diff-filter=d",
            "-z",
            from,
            to,
        ],
    )?;
    Ok(split_names(&listed))
}

/// Bring what a teammate left at `theirs`, a commit of the same repository, into this worktree, whose files are all
/// committed. Gives the commit the worktree is at then. Where both changed a file, theirs has its name, since the others
/// go on from it, and this worktree's is put beside it with `label` in its name ([`labelled`]). An error leaves the
/// worktree as it was.
pub fn take_theirs(
    worktree: &Path,
    theirs: &str,
    label: &str,
    message: &str,
) -> Result<String, String> {
    let here = head(worktree)?;
    if here == theirs || is_ancestor(worktree, theirs, &here)? {
        return Ok(here);
    }
    if is_ancestor(worktree, &here, theirs)? {
        forward(worktree, &here, theirs)?;
        return head(worktree);
    }
    let files = match merge_commit_in(worktree, theirs, message)? {
        Updated::UpToDate => return Ok(here),
        Updated::Merged(to) => return Ok(to),
        Updated::Conflicts(files) => files,
    };
    let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
    let joined = files
        .iter()
        .try_for_each(|f| settle_update(worktree, f, &Choice::Both(label.into())).map(|_| ()))
        .and_then(|()| {
            git(
                worktree,
                &[
                    "-c",
                    &name,
                    "-c",
                    &mail,
                    "commit",
                    "-q",
                    "--no-verify",
                    "--no-edit",
                ],
            )
        })
        .and_then(|_| head(worktree));
    if joined.is_err() && merge_head(worktree).is_some() {
        let _ = run(worktree, &["merge", "--abort"]);
    }
    joined
}

/// What to do about a file that goes to a name the folder has already, with other content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The new one takes the place of the one there.
    Replace,
    /// The one there stays, and the new one goes beside it, with these words in its name ([`labelled`]).
    Beside(String),
}

/// What [`put_files`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Put {
    /// The commit of the folder's history that brought them; none when the folder had every one of them already.
    pub commit: Option<String>,
    /// Where each new or changed file is in the folder now.
    pub at: Vec<String>,
}

/// Why no file was put in the folder. Nothing in it changed.
#[derive(Debug, PartialEq, Eq)]
pub enum NotPut {
    /// The folder has other files of these names, and the person has not said what to do about them.
    Taken(Vec<String>),
    /// In words.
    Other(String),
}

/// How the message of a commit that [`put_files`] made begins.
const PUT: &str = "Files put in from ";

/// Put `files` (each a path from the top and its content) into the kept `folder`, whose newest files are saved and
/// whose history has `base` checked out. They go through its history as a task's work does ([`keep_work`]), so
/// nothing outside the folder is written, a file that no save holds is never written over, and [`take_out`] takes them
/// out again. `from` says where they come from.
pub fn put_files(
    folder: &Path,
    base: &str,
    files: &[(String, Vec<u8>)],
    taken: Option<&Taken>,
    from: &str,
) -> Result<Put, NotPut> {
    let other = NotPut::Other;
    let message = &format!("{PUT}{}", from.replace(char::is_control, " "));
    if !is_kept(folder) {
        return Err(other(format!(
            "{} is not a folder whose history Workroom keeps",
            folder.display()
        )));
    }
    let tip = head(folder).map_err(other)?;
    // Written into the history first: a content has one name there, so the same file is seen as the same.
    let mut blobs = Vec::new();
    for (path, content) in files {
        let blob = git_with_input(folder, &["hash-object", "-w", "--stdin"], content)
            .map_err(NotPut::Other)?;
        let there = version_at(folder, &tip, path);
        // A file is never put where a folder is, nor a folder where a file or a link is.
        let in_the_way = Path::new(path)
            .ancestors()
            .skip(1)
            .filter_map(|up| up.to_str())
            .find(|up| version_at(folder, &tip, up).is_some_and(|v| !v.is_folder()));
        if in_the_way.is_some() || there.as_ref().is_some_and(Version::is_folder) {
            return Err(other(format!(
                "{path} does not fit in the folder: it has {} already",
                in_the_way.map_or_else(
                    || "a folder of that name".to_string(),
                    |up| format!("a file named {up}")
                )
            )));
        }
        if there.as_ref().is_some_and(|v| v.object == blob.trim()) {
            continue;
        }
        blobs.push((path.clone(), blob.trim().to_string(), there.is_some()));
    }
    if blobs.is_empty() {
        return Ok(Put::default());
    }
    let clash: Vec<String> = blobs.iter().filter(|b| b.2).map(|b| b.0.clone()).collect();
    let mut at = Vec::new();
    let mut entries = String::new();
    let mut names = BTreeMap::new();
    for (path, blob, there) in &blobs {
        let path = match taken {
            _ if !there => path.clone(),
            None => return Err(NotPut::Taken(clash)),
            Some(Taken::Replace) => path.clone(),
            Some(Taken::Beside(label)) => beside(folder, path, label),
        };
        if names.insert(path.clone(), blob.as_str()).is_some() {
            return Err(other(format!("two files would have the name {path}")));
        }
        entries.push_str(&format!("100644 {blob}\t{path}\0"));
        at.push(path);
    }
    let commit = commit_of(folder, &tip, &entries, message).map_err(other)?;
    // Git leaves out, and only says so, a name that leads out of the folder or into a repository's own files.
    if let Some((name, _)) = names
        .iter()
        .find(|(name, blob)| version_at(folder, &commit, name).is_none_or(|v| v.object != **blob))
    {
        return Err(other(format!("{name:?} is no name for a file in a folder")));
    }
    match keep_work(folder, base, &commit, message, &BTreeMap::new()) {
        Ok(commit) => Ok(Put {
            commit: Some(commit),
            at,
        }),
        Err(KeepRefused::Other(why)) => Err(other(why)),
        Err(KeepRefused::BothChanged(files)) => Err(other(format!(
            "the folder changed meanwhile: {}",
            files
                .iter()
                .map(|c| c.file.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Take out again what [`put_files`] brought in with `commit`: as [`undo_keep`], and of nothing else.
pub fn take_out(folder: &Path, commit: &str) -> Result<String, String> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{commit:?} is not the full hash of a commit"));
    }
    let said = one_line(folder, &["show", "-s", "--format=%s", commit])?;
    if !said.starts_with(PUT) {
        return Err("no files were put into the folder with that".into());
    }
    undo_keep(folder, commit, &format!("Taken out again: {said}"))
}

/// A commit on no branch: the files of `tip` with `entries` (as `git update-index --index-info` takes them) over them.
/// Made in an index of its own, so nothing in the folder changes.
fn commit_of(folder: &Path, tip: &str, entries: &str, message: &str) -> Result<String, String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let index = std::path::absolute(one_line(folder, &["rev-parse", "--absolute-git-dir"])?)
        .map_err(|e| e.to_string())?
        .join(format!(
            "workroom-put-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
    let with_index = |args: &[&str], input: &str| {
        let mut c = command(folder, args);
        c.env("GIT_INDEX_FILE", &index);
        git_fed(c, args, input)
    };
    let tree = with_index(&["read-tree", tip], "")
        .and_then(|_| with_index(&["update-index", "-z", "--index-info"], entries))
        .and_then(|_| with_index(&["write-tree"], ""));
    let _ = std::fs::remove_file(&index);
    let tree = tree?;
    let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
    git_with_input(
        folder,
        &[
            "-c",
            &name,
            "-c",
            &mail,
            "commit-tree",
            tree.trim(),
            "-p",
            tip,
            "-F",
            "-",
        ],
        message,
    )
    .map(|c| c.trim().to_string())
}
