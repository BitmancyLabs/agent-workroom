//! Files that go from one place to another without a task of their own: between the folders of the agents of a team
//! chat, which are branches of one repository, and from a chat into a plain folder whose history Workroom keeps.

use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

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

/// The files that are new or changed in `to` against `from`, of those that are passed on. One under another name is new.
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
    let mut files = split_names(&listed);
    files.retain(|f| is_passed_on(f));
    Ok(files)
}

/// Names of files that agent programs, or what runs them (Node, Bun, Deno, Python), take as instructions or settings by
/// themselves, wherever they lie. In lower case.
const TAKEN_BY_PROGRAMS: &[&str] = &[
    "agents.md",
    "agents.override.md",
    "agent.md",
    "claude.md",
    "claude.local.md",
    "gemini.md",
    "hermes.md",
    "qwen.md",
    "crush.md",
    "soul.md",
    "warp.md",
    "copilot-instructions.md",
    "opencode.json",
    "opencode.jsonc",
    "crush.json",
    "package.json",
    "tsconfig.json",
    "jsconfig.json",
    "deno.json",
    "deno.jsonc",
    "sitecustomize.py",
    "usercustomize.py",
];

/// Endings of files that say how a program works, and are nobody's document (`bunfig.toml`, `pyvenv.cfg`).
const SETTINGS_ENDINGS: &[&str] = &["toml", "ini", "cfg", "conf", "lock"];

/// Whether a file of this name goes from one agent of a team to the next. A hidden one (it, or a folder it is in, begins
/// with a dot) and one that holds instructions or settings for a program do not: with them one agent could change what
/// another's program does, under that one's sign-in.
pub fn is_passed_on(path: &str) -> bool {
    !path.split('/').any(|part| {
        let part = part.to_lowercase();
        part.starts_with('.')
            // Antigravity's, where it is not hidden.
            || part == "_agents"
            || part == "_agent"
            || TAKEN_BY_PROGRAMS.contains(&part.as_str())
            // `vite.config.ts`, `mcp.config.json`.
            || part.contains(".config.")
            || part
                .rsplit_once('.')
                .is_some_and(|(_, end)| SETTINGS_ENDINGS.contains(&end))
    })
}

/// What `commit` holds that is not passed on: every link and repository of its own, and each file [`is_passed_on`] says
/// no to. By path: its mode and its object.
fn held_back(dir: &Path, commit: &str) -> Result<BTreeMap<String, (String, String)>, String> {
    let listed = git(dir, &["ls-tree", "-r", "-z", "--full-tree", commit])?;
    Ok(listed
        .split('\0')
        .filter_map(|entry| {
            let (head, path) = entry.split_once('\t')?;
            let mut words = head.split(' ');
            let (mode, object) = (words.next()?, words.nth(1)?);
            (!mode.starts_with("100") || !is_passed_on(path))
                .then(|| (path.to_string(), (mode.to_string(), object.to_string())))
        })
        .collect())
}

/// Bring what a teammate left at `theirs`, a commit of [`pass_on`] in the same repository, into this worktree. Gives the
/// commit the worktree is at then. Where both changed the same lines, theirs has the file's name, since the others go on
/// from it, and this worktree's is put beside it with `label` in its name ([`labelled`]). What is not passed on stays as
/// this worktree has it. The two are joined in a folder of their own ([`joining`]), and the worktree moves once, at the
/// end: an error, or an end of the program before that, leaves it as it was.
pub fn take_theirs(
    worktree: &Path,
    theirs: &str,
    label: &str,
    message: &str,
) -> Result<String, String> {
    drop_joining(worktree, worktree);
    let here = head(worktree)?;
    if here == theirs || is_ancestor(worktree, theirs, &here)? {
        return Ok(here);
    }
    // What is not passed on is no side of the merge: it can neither take the name of a file of the team's nor find its
    // way into one.
    let own = held_back(worktree, &here)?;
    let joined = if is_ancestor(worktree, &here, theirs)? {
        theirs.to_string()
    } else {
        let without: String = own.iter().map(|(p, (_, object))| gone(p, object)).collect();
        let plain = commit_of(
            worktree,
            &here,
            &without,
            "Without the agent's own settings",
        )?;
        let side = joining(worktree);
        // Forced twice: git may still list one that was cut short, and hold it locked, when its folder is gone.
        let add = ["worktree", "add", "-q", "-f", "-f", "--detach"];
        let joined = alone(worktree, || {
            git(
                worktree,
                &[&add[..], &[&side.to_string_lossy(), &plain]].concat(),
            )
        })
        .and_then(|_| join_theirs(&side, theirs, label, message));
        drop_join(worktree, &side);
        joined?
    };
    let taken = |path: &str| version_at(worktree, &joined, path);
    // The names given so far: by what had another one here, so that what was in one folder stays together.
    let mut given: BTreeMap<String, String> = BTreeMap::new();
    let mut entries = String::new();
    for (path, (mode, object)) in &own {
        // The team may have a file by now where this one's folder is, or something of the same name: then this one's goes
        // beside it, its folder or itself.
        let mut place = String::new();
        let ends = path.match_indices('/').map(|(end, _)| end);
        for end in ends.chain([path.len()]) {
            let was = &path[..end];
            let part = was.rsplit('/').next().unwrap_or(was);
            let at = if place.is_empty() {
                part.to_string()
            } else {
                format!("{place}/{part}")
            };
            let is_last = end == path.len();
            place = match given.get(was) {
                Some(name) => name.clone(),
                None if taken(&at).is_some_and(|v| is_last || !v.is_folder()) => {
                    let name = free_name(&at, label, |name| {
                        taken(name).is_none()
                            && !given.values().any(|other| other == name)
                            && !own.keys().any(|other| Path::new(other).starts_with(name))
                    });
                    given.insert(was.to_string(), name.clone());
                    name
                }
                None => at,
            };
        }
        entries.push_str(&format!("{mode} {object}\t{place}\0"));
    }
    let to = if entries.is_empty() {
        joined
    } else {
        commit_of(worktree, &joined, &entries, "The agent's own settings stay")?
    };
    // Git writes over a file that a rule of the agent's own leaves out, and it may be the only one there is.
    let unsaved = never_saved(worktree, &format!("{here}..{to}"))?;
    if !unsaved.is_empty() {
        return Err(format!(
            "its folder has files of the same names that a rule there leaves out of what is saved: {}",
            unsaved.join(", ")
        ));
    }
    forward(worktree, &here, &to)?;
    Ok(to)
}

/// Where [`take_theirs`] joins what this worktree has with the team's: beside the worktree.
fn joining(worktree: &Path) -> PathBuf {
    let mut side = worktree.as_os_str().to_owned();
    side.push(".joining");
    PathBuf::from(side)
}

/// Take away the folder of a [`take_theirs`] of this worktree of `repo` that was cut short. Nothing is only there.
pub fn drop_joining(repo: &Path, worktree: &Path) {
    let side = joining(worktree);
    if std::fs::symlink_metadata(&side).is_ok() {
        drop_join(repo, &side);
    }
}

/// The merge of [`take_theirs`], in the folder `side` made for it. Gives the commit it came to.
fn join_theirs(side: &Path, theirs: &str, label: &str, message: &str) -> Result<String, String> {
    match merge_commit_in(side, theirs, message)? {
        Updated::UpToDate | Updated::Merged(_) => {}
        Updated::Conflicts(files) => {
            for file in &files {
                settle_update(side, file, &Choice::Both(label.into()))?;
            }
            let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
            let commit = ["commit", "-q", "--no-verify", "--no-edit"];
            git(side, &[&["-c", &name, "-c", &mail][..], &commit].concat())?;
        }
    }
    in_plain_names(side, &head(side)?, theirs, label)
}

/// Where one side has a file and the other a folder of the same name, git calls the file `NAME~HEAD` or `NAME~COMMIT`.
/// Here it gets a name a person can read. Gives the commit with those names.
fn in_plain_names(side: &Path, joined: &str, theirs: &str, label: &str) -> Result<String, String> {
    let mut entries = String::new();
    let all = ["ls-tree", "-r", "-z", "--name-only", "--full-tree", joined];
    for path in git(side, &all)?.split('\0') {
        let renamed = [("HEAD", label), (theirs, "the team's")]
            .iter()
            .find_map(|(whose, words)| Some((path.strip_suffix(&format!("~{whose}"))?, *words)));
        let Some((was, words)) = renamed else {
            continue;
        };
        if [theirs, &format!("{joined}^1")]
            .iter()
            .any(|c| version_at(side, c, path).is_some())
        {
            continue;
        }
        if let Some(v) = version_at(side, joined, path) {
            let to = beside(side, was, words);
            entries.push_str(&gone(path, &v.object));
            entries.push_str(&format!("{} {}\t{to}\0", v.mode(), v.object));
        }
    }
    if entries.is_empty() {
        return Ok(joined.to_string());
    }
    commit_of(side, joined, &entries, "Names a person can read")
}

/// The commit the team goes on from after this worktree's agent, whose folder is at `here`: its files without what is
/// not passed on. `before` is what the team had, which `here` has taken in ([`take_theirs`]); it stays where the files
/// are the same. None when nobody has left a file. `name` keeps the commit from being cleared away as nobody's.
pub fn pass_on(
    worktree: &Path,
    here: &str,
    before: Option<&str>,
    name: &str,
) -> Result<Option<String>, String> {
    let back = held_back(worktree, here)?;
    let entries: String = back
        .iter()
        .map(|(path, (_, object))| gone(path, object))
        .collect();
    let commit = if entries.is_empty() {
        here.to_string()
    } else {
        commit_of(worktree, here, &entries, "What the team goes on from")?
    };
    let tree = |c: &str| one_line(worktree, &["rev-parse", &format!("{c}^{{tree}}")]);
    let now = tree(&commit)?;
    match before {
        Some(before) if tree(before)? == now => return Ok(Some(before.to_string())),
        None if git(worktree, &["ls-tree", &now])?.is_empty() => return Ok(None),
        _ => {}
    }
    git(
        worktree,
        &["update-ref", &format!("refs/workroom/team/{name}"), &commit],
    )?;
    Ok(Some(commit))
}

/// Whether `commit` holds `older`: it is that commit, or was made from it.
pub fn holds(dir: &Path, commit: &str, older: &str) -> bool {
    is_a_hash(older) && (commit == older || is_ancestor(dir, older, commit).unwrap_or(false))
}

fn is_a_hash(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A line of [`commit_of`]'s `entries` that takes a file out. `object` is any of the repository's, for the length.
fn gone(path: &str, object: &str) -> String {
    format!("0 {}\t{path}\0", "0".repeat(object.len()))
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

/// What the person said about files that are in the folder already: what to do, and the names they were asked about.
pub type Said<'a> = (&'a Taken, &'a [String]);

/// Put `files` (each a path from the top and its content) into the kept `folder`, whose newest files are saved and
/// whose history has `base` checked out. They go through its history as a task's work does ([`keep_work`]), so
/// nothing outside the folder is written, a file that no save holds is never written over, and [`take_out`] takes them
/// out again. `from` says where they come from. Where the folder has another file of a name the person was not asked
/// about, nothing is put.
pub fn put_files(
    folder: &Path,
    base: &str,
    files: &[(String, Vec<u8>)],
    taken: Option<Said>,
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
        blobs.push((path.clone(), blob.trim().to_string(), there));
    }
    if blobs.is_empty() {
        return Ok(Put::default());
    }
    let clash: Vec<String> = blobs
        .iter()
        .filter(|b| b.2.is_some())
        .map(|b| b.0.clone())
        .collect();
    let taken = match taken {
        Some((what, asked)) if clash.iter().all(|c| asked.contains(c)) => Some(what),
        _ => None,
    };
    let mut at = Vec::new();
    let mut entries = String::new();
    let mut names = BTreeMap::new();
    for (path, blob, there) in &blobs {
        let (path, mode) = match (there, taken) {
            (None, _) => (path.clone(), "100644"),
            (_, None) => return Err(NotPut::Taken(clash)),
            // A program stays one that can be started.
            (Some(v), Some(Taken::Replace)) if v.is_plain() => (path.clone(), v.mode()),
            (_, Some(Taken::Replace)) => (path.clone(), "100644"),
            (_, Some(Taken::Beside(label))) => (beside(folder, path, label), "100644"),
        };
        if names.insert(path.clone(), blob.as_str()).is_some() {
            return Err(other(format!("two files would have the name {path}")));
        }
        entries.push_str(&format!("{mode} {blob}\t{path}\0"));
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
    if !is_a_hash(commit) {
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
