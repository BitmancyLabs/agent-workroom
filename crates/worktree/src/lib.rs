//! The git a task needs: a worktree on a branch of its own, commits of what came back from the sandbox, the diff, and
//! the merge into the project.
//!
//! - Every call runs the same careful way: no global or system settings, no hooks, no file-system monitor, no prompt,
//!   and a merge as none of the repository's own settings for merges says.
//!   The three exceptions read the person's settings on purpose: their name for a merge, their sign-in for a clone
//!   they ask for, and the same sign-in for the fetch of the one remote branch a project's base follows, which writes
//!   only that branch's remote-tracking ref (both still run no hook and ask nothing). The repository's own `.git/config` is read. It belongs to the person, and an agent cannot write it, because git
//!   metadata never goes into a work copy and never comes back from one (`fence`, `copy.rs`).
//! - File names are the agent's choice, so a path is always taken as it is written and never as a pattern.
//! - A merge takes the commit it is given, not whatever the branch is at by then.
//! - The project folder is the person's. A merge there is refused while something of theirs is in progress, and one that
//!   does not go through is taken back.
//! - What this is not: protection from the repository's own settings. A filter or merge driver that `.git/config` defines
//!   does run, and a `.gitattributes` file an agent wrote can choose which files it runs on.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub mod wait;

use wait::{wait_bounded, Drain, Waited};

const GIT: &str = "/usr/bin/git";
/// Who commits when it is this program and not the person.
const NAME: &str = "Agent Workroom";
const EMAIL: &str = "workroom@localhost"; // leak-gate: allow a made-up address, no machine
/// The mail address an agent's commits carry.
const AGENT_EMAIL: &str = "agent@workroom.localhost"; // leak-gate: allow a made-up address, no machine

/// The git command, set up the careful way. Every call in this file goes through here but `person_identity`, `clone`
/// and `fetch_upstream`. One that compares the files of a folder is kept out of the repositories it links to, for their
/// settings may name programs: a changed file there is no change here, another commit is. `git add` has no such option
/// ([`add_everything`]). And git is never let use a repository that `dir` only lies in: a task's folder that has lost its
/// own would have its work committed there, with all else that is in it. Who asks whether there is one calls [`around`].
fn command(dir: &Path, args: &[&str]) -> Command {
    let compares = ["status", "diff", "diff-files", "diff-index"].contains(&verb(args));
    let verb_at = args.iter().position(|a| compares && *a == verb(args));
    let (before, after) = args.split_at(verb_at.map_or(0, |at| at + 1));
    let mut c = Command::new(GIT);
    c.arg("-C")
        .arg(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "rerere.enabled=false",
            "-c",
            "safe.bareRepository=explicit",
            "-c",
            "advice.detachedHead=false",
        ])
        .args(before)
        .args(compares.then_some("--ignore-submodules=dirty"))
        .args(after)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        // No lock that a command takes only to tidy up (`git status` writing the index it refreshed): a read of a
        // work copy while its turn's commit runs would hold the commit's lock, and the commit would fail. What a
        // command needs to do it still takes its locks.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C.UTF-8")
        .stdin(std::process::Stdio::null());
    // By its real path: git goes by where it stands, not by a link that led there.
    // (No help below a folder with a colon in its name: git reads a list there, parted by colons.)
    if let Some(above) = std::fs::canonicalize(dir)
        .ok()
        .as_deref()
        .and_then(Path::parent)
    {
        c.env("GIT_CEILING_DIRECTORIES", above);
    }
    // A plain folder whose history Workroom keeps: its repository is named here, never by anything in the folder.
    if let Some((folder, git_dir)) = kept_for(dir) {
        c.env("GIT_DIR", git_dir).env("GIT_WORK_TREE", folder);
    }
    if verb(args) == "merge" {
        let settings = merge_settings(dir);
        c.env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (i, (key, value)) in settings.iter().enumerate() {
            c.env(format!("GIT_CONFIG_KEY_{i}"), key)
                .env(format!("GIT_CONFIG_VALUE_{i}"), value);
        }
    }
    c
}

/// The settings a merge runs with, over those of the repository.
fn merge_settings(dir: &Path) -> Vec<(OsString, &'static str)> {
    // It first runs a `git stash` that compares the files, and takes no option for it.
    let links = link_settings(dir).into_iter().map(|key| (key, "dirty"));
    // How the person's own merges go is for these. Of ours they would stop some (`merge.ff`, signatures), move the
    // person's edits into a stash, or write more into the message.
    let own = [
        ("merge.ff", "true"),
        ("merge.autoStash", "false"),
        ("merge.verifySignatures", "false"),
        ("merge.log", "false"),
    ];
    let mut all: Vec<_> = links.chain(own.map(|(k, v)| (k.into(), v))).collect();
    // The options of the branch that is checked out may be any, and the last word on them counts alone.
    if let Ok(branch) = one_line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]) {
        all.push((format!("branch.{branch}.mergeOptions").into(), "--ff"));
    }
    all
}

/// The setting for all, and each `submodule.NAME.ignore` git goes by in `dir`: of the repository's settings, and of
/// `.gitmodules` in the folder or, where it is not there, in the index, or else in the last commit. A `git stash` looks
/// into a repository the folder links to only where one says so.
fn link_settings(dir: &Path) -> Vec<OsString> {
    let (index, last) = ("--blob=:.gitmodules", "--blob=HEAD:.gitmodules");
    let mut keys = vec!["diff.ignoreSubmodules".into()];
    for place in [&[][..], &["-f", ".gitmodules"], &[index], &[last]] {
        let ask = [&["config", "-z", "--name-only"], place].concat();
        let ask = [&ask[..], &["--get-regexp", r"\.ignore$"]].concat();
        // An error is mostly that there is none. What came before one counts: git goes by that too.
        let said = command(dir, &ask).output().map_or(Vec::new(), |o| o.stdout);
        let named = said.split(|b| *b == 0);
        let named = named.filter(|k| k.starts_with(b"submodule."));
        keys.extend(named.map(|k| OsStr::from_bytes(k).to_owned()));
    }
    keys
}

/// Run git and give its exit code, its output and its errors.
fn run(dir: &Path, args: &[&str]) -> Result<(i32, String, String), String> {
    let out = command(dir, args)
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    Ok((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// Run git with `input` on its standard input, and give its output, or what it said when it failed. A commit message
/// goes this way (`-F -`): a message of any length is text git reads, not an argument the system may refuse as too
/// long.
fn git_with_input(dir: &Path, args: &[&str], input: impl AsRef<[u8]>) -> Result<String, String> {
    git_fed(command(dir, args), args, input)
}

/// [`git_with_input`] of a command made by the caller.
fn git_fed(mut command: Command, args: &[&str], input: impl AsRef<[u8]>) -> Result<String, String> {
    use std::io::Write;
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // Written from another thread, so git never waits on a full output while its input waits on it.
    let stdin = child.stdin.take();
    let input = input.as_ref().to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&input);
        }
    });
    let out = child
        .wait_with_output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let _ = writer.join();
    let (code, out, err) = (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    if code == 0 {
        Ok(out)
    } else {
        let said = if err.trim().is_empty() { out } else { err };
        Err(format!("git {} failed: {}", verb(args), said.trim()))
    }
}

/// Run git and give its output, or what it said when it failed.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let (code, out, err) = run(dir, args)?;
    if code == 0 {
        Ok(out)
    } else {
        let said = if err.trim().is_empty() { out } else { err };
        Err(format!("git {} failed: {}", verb(args), said.trim()))
    }
}

/// The git word a call is named by in an error: the first argument that is neither an option nor a `-c` value.
fn verb<'a>(args: &[&'a str]) -> &'a str {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-c" {
            i += 2;
        } else if args[i].starts_with('-') {
            i += 1;
        } else {
            return args[i];
        }
    }
    ""
}

/// Run git and take at most `max` bytes of what it prints; git is ended once that much has come. Says whether the
/// output was cut (then it ends on a line end). A huge diff is never held in memory whole.
fn git_capped(dir: &Path, args: &[&str], max: usize) -> Result<(String, bool), String> {
    use std::io::Read;
    let mut child = command(dir, args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(max as u64 + 1).read_to_end(&mut out);
    }
    let cut = out.len() > max;
    if cut {
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|e| format!("git could not be waited for: {e}"))?;
    if !cut && !status.success() {
        return Err(format!("git {} failed", verb(args)));
    }
    out.truncate(max);
    let mut text = String::from_utf8_lossy(&out).into_owned();
    if cut {
        if let Some(i) = text.rfind('\n') {
            text.truncate(i + 1);
        }
    }
    Ok((text, cut))
}

fn one_line(dir: &Path, args: &[&str]) -> Result<String, String> {
    git(dir, args).map(|s| s.trim().to_string())
}

/// What a folder is as a repository: the branch that is checked out and the commit it is at.
#[derive(Debug)]
pub struct Repo {
    pub branch: String,
    pub head: String,
}

/// The top folder of the repository that `dir` is in, be it its own or one further up.
fn around(dir: &Path) -> Option<String> {
    let mut up = command(dir, &["rev-parse", "--show-toplevel"]);
    let out = up.env_remove("GIT_CEILING_DIRECTORIES").output().ok()?;
    let top = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !top.is_empty()).then_some(top)
}

/// `path` must be the top folder of a git repository with at least one commit and a branch checked out.
pub fn inspect(path: &Path) -> Result<Repo, String> {
    let top = around(path).ok_or(format!("{} is not a git repository", path.display()))?;
    let same = std::fs::canonicalize(&top).ok() == std::fs::canonicalize(path).ok();
    if !same {
        return Err(format!(
            "{} is inside a repository, not its top folder ({top})",
            path.display()
        ));
    }
    let head = one_line(path, &["rev-parse", "--verify", "HEAD"])
        .map_err(|_| "the repository has no commit yet; make one first".to_string())?;
    let branch = one_line(path, &["symbolic-ref", "--short", "-q", "HEAD"]).map_err(|_| {
        "no branch is checked out there (detached HEAD); check out a branch first".to_string()
    })?;
    Ok(Repo { branch, head })
}

/// How many paths in the folder differ from its last commit: changed, staged, or not tracked (and not ignored). A
/// task starts from the last commit, so none of these are in its copy.
pub fn uncommitted(dir: &Path) -> Result<usize, String> {
    Ok(status_entries(dir)?.len())
}

/// The entries of `git status` for a folder, one per path, each as git writes it: two letters, a space and the path.
fn status_entries(dir: &Path) -> Result<Vec<String>, String> {
    let out = git(
        dir,
        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
    )?;
    // In -z form a rename or copy entry is followed by its old name as an entry of its own.
    let mut found = Vec::new();
    let mut entries = out.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = entries.next() {
        if matches!(e.as_bytes().first(), Some(b'R' | b'C')) {
            entries.next();
        }
        found.push(e.to_string());
    }
    Ok(found)
}

/// How many paths in a worktree hold work that is not committed: what [`uncommitted`] counts, but for build output
/// that [`commit_work`] leaves out of every commit (a `__pycache__` folder a test run wrote, say). That is nobody's
/// work, and the next build makes it again, so it does not keep a worktree that is done with.
pub fn uncommitted_work(dir: &Path) -> Result<usize, String> {
    let mut seen = Seen::default();
    Ok(status_entries(dir)?
        .iter()
        // Only a path git does not track can be build output: a changed tracked file is somebody's work wherever it is.
        .filter(|e| {
            !e.strip_prefix("?? ")
                .is_some_and(|path| build_output_of(dir, path, &mut seen).is_some())
        })
        .count())
}

/// The paths in a worktree that the ignore rules leave out of every commit and that are not build output (see
/// [`BUILD_OUTPUT`]) nor below one of the folders of `also` (paths from the top, such as the folders a check carries
/// in): a `.env` or a local settings file copied in by hand, say. [`uncommitted_work`] does not count them, yet they
/// are in no commit, so a worktree that holds one is not done with. A folder an ignore rule names is one entry; it is
/// looked into only to see whether it holds anything: one with nothing in it, or only such folders, is nobody's work
/// (a tool made it in passing) and is not named.
pub fn ignored_work(dir: &Path, also: &[String]) -> Result<Vec<String>, String> {
    let out = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
        ],
    )?;
    Ok(out
        .split('\0')
        .filter_map(|e| e.strip_prefix("!! "))
        // By name here: the project's own rules leave the folder out, whatever its tool wrote in it.
        .filter(|path| !in_named_folder(dir, path))
        .filter(|path| {
            let p = path.trim_end_matches('/');
            !also
                .iter()
                .any(|a| p == a || p.starts_with(&format!("{a}/")))
        })
        // Git ends the path of a real folder in `/`, never that of a link. A path with U+FFFD may stand for a name that
        // is not UTF-8, and then another folder than the one meant would be looked into: it is named.
        .filter(|path| {
            !(path.ends_with('/')
                && !path.contains(char::REPLACEMENT_CHARACTER)
                && holds_no_file(&dir.join(path)))
        })
        .map(str::to_string)
        .collect())
}

/// How many entries of an ignored folder are looked at to tell whether there is a file in it.
const MOST_LOOKED_AT: usize = 1000;

/// Is there nothing but folders in the folder at `top`, however deep? A link counts as a file and is not followed. A
/// folder that cannot be read, or that has too many in it to tell, holds something.
fn holds_no_file(top: &Path) -> bool {
    let mut open = vec![top.to_path_buf()];
    let mut looked = 0;
    while let Some(folder) = open.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return false;
        };
        for entry in entries {
            looked += 1;
            match entry {
                Ok(e) if looked <= MOST_LOOKED_AT && e.file_type().is_ok_and(|t| t.is_dir()) => {
                    open.push(e.path());
                }
                _ => return false,
            }
        }
    }
    true
}

/// The files a task's copy starts with, the ones in the commit at HEAD: how many, and their size in bytes.
pub fn committed_size(dir: &Path) -> Result<(u64, u64), String> {
    let (mut files, mut bytes) = (0, 0);
    each_committed(dir, "HEAD", |blob, size, _| {
        if blob {
            files += 1;
            bytes += size;
        }
    })?;
    Ok((files, bytes))
}

/// What is at the top of the commit at HEAD, each with its bytes and how many files and folders it is.
pub fn committed_parts(
    dir: &Path,
) -> Result<std::collections::BTreeMap<String, (u64, u64)>, String> {
    let mut parts = std::collections::BTreeMap::<String, (u64, u64)>::new();
    each_committed(dir, "HEAD", |_, size, name| {
        let top = name.split('/').next().unwrap_or(name);
        let part = parts.entry(top.to_string()).or_default();
        part.0 += size;
        part.1 += 1;
    })?;
    Ok(parts)
}

/// What a copy of `commit` holds: its bytes, its files and folders, and the bytes of all their paths together.
pub fn committed_whole(dir: &Path, commit: &str) -> Result<(u64, u64, u64), String> {
    let (mut bytes, mut entries, mut names) = (0, 0, 0);
    each_committed(dir, commit, |_, size, name| {
        bytes += size;
        entries += 1;
        names += name.len() as u64;
    })?;
    Ok((bytes, entries, names))
}

/// Tell `of` each entry of `commit`: whether it is a file, its size, and its path.
fn each_committed(
    dir: &Path,
    commit: &str,
    mut of: impl FnMut(bool, u64, &str),
) -> Result<(), String> {
    let out = git(dir, &["ls-tree", "-r", "-t", "-l", "-z", commit])?;
    for entry in out.split('\0').filter(|e| !e.is_empty()) {
        // "<mode> <type> <object> <size>\t<name>"; the size of a folder and of a submodule is "-".
        let (head, name) = entry.split_once('\t').unwrap_or((entry, ""));
        let mut words = head.split_whitespace().skip(1);
        let blob = words.next() == Some("blob");
        let size = words.nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        of(blob, size, name);
    }
    Ok(())
}

/// Whether the repository's ignore rules (its `.gitignore` files and `.git/info/exclude`) leave `path` out of a
/// commit. The path need not exist.
/// `check-ignore` refuses literal pathspecs, so this call goes without them: it is asked only about names this program
/// chose, never one an agent wrote.
pub fn ignores(dir: &Path, path: &str) -> bool {
    command(dir, &["check-ignore", "-q", "--no-index", "--", path])
        .env_remove("GIT_LITERAL_PATHSPECS")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.code() == Some(0))
}

/// The same by the rules of the files in `tree`, a folder with the files of one of `repo`'s commits.
pub fn ignores_in(repo: &Path, tree: &Path, path: &str) -> bool {
    if tree == repo {
        return ignores(repo, path);
    }
    let Ok(git_dir) = one_line(repo, &["rev-parse", "--absolute-git-dir"]) else {
        return false;
    };
    let work_tree = tree.to_string_lossy();
    let words = ["--git-dir", &git_dir, "--work-tree", &work_tree];
    let asked = ["check-ignore", "-q", "--no-index", "--", path];
    command(tree, &[&words[..], &asked].concat())
        .env_remove("GIT_LITERAL_PATHSPECS")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.code() == Some(0))
}

/// Is `path` (below `dir`) left out by the ignore rules and tracked in no part: something a commit cannot hold, such
/// as installed packages, that a check may be told to carry in from the worktree.
pub fn ignored_untracked(dir: &Path, path: &str) -> bool {
    ignores(dir, path)
        && run(dir, &["ls-files", "-z", "--", path])
            .is_ok_and(|(code, out, _)| code == 0 && out.is_empty())
}

// The parts of the crate, whose items are named as the crate's own.
mod aside;
pub use aside::*;
mod before_update;
pub use before_update::*;
mod changes;
pub use changes::*;
mod clash;
pub use clash::*;
mod clone;
pub use clone::*;
mod commit;
pub use commit::*;
mod cut;
pub use cut::*;
mod cut_off;
pub use cut_off::*;
mod held_nowhere;
pub use held_nowhere::*;
mod history;
pub use history::*;
mod in_name;
pub use in_name::*;
mod keeping;
pub use keeping::*;
mod left_out;
pub use left_out::*;
mod made;
pub use made::*;
pub mod made_again;
pub use made_again::{made_by_a_tool, may_be_built};
mod merge;
pub use merge::*;
mod never_saved;
pub(crate) use never_saved::*;
mod online;
pub use online::*;
mod remote;
pub use remote::*;
mod send;
pub use send::*;
mod sharing;
pub use sharing::*;
mod tracking;
pub use tracking::*;
mod view;
pub use view::*;
mod worktrees;
pub use worktrees::*;
#[cfg(test)]
mod tests;
