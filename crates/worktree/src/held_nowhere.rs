//! What lies in a task's copy and would be in no commit, asked before the copy goes: folders that can't be opened, and
//! git repositories of their own, of which a commit holds a link at most.
//!
//! Such a repository is not Workroom's, and its settings may name programs. Git is asked in it only what starts none; one
//! whose settings name a program for reading files is not looked through, and counts as holding work.

use super::*;
use std::collections::BTreeMap;
use std::io::ErrorKind;

/// A folder whose content no commit of the copy it lies in holds.
#[derive(Debug, PartialEq, Eq)]
pub struct HeldNowhere {
    pub folder: String,
    /// What follows "the folder NAME".
    pub why: String,
    /// The copy's commits link to it.
    pub link: bool,
}

/// Said of a repository whose history goes with the copy even where its folder is kept: a submodule's is not in it, until
/// it is moved there ([`histories_fit`]).
pub const HISTORY_APART: &str = "its history is not in that folder";

/// These folders and why, in words.
pub fn held_nowhere_words(found: &[HeldNowhere]) -> String {
    let each = found
        .iter()
        .map(|f| format!("the folder '{}' {}", f.folder, f.why));
    each.collect::<Vec<_>>().join(", ")
}

/// The folders in the copy `dir` of the project at `project` whose content no commit would hold, but for those the ignore
/// rules or [`commit_work`] leave out. A repository is one of them when it has a commit that neither its remotes, as last
/// seen from here, nor the project's own checkout of it hold, or work that is not committed there, or when that can't be
/// told. One with no commits is not: git doesn't take it in, and says so. One call of git where there is no repository.
pub fn held_nowhere(dir: &Path, project: &Path) -> Result<Vec<HeldNowhere>, String> {
    // Unlike `git status`, this looks into every folder: that one stops at the first new file of a folder.
    let args = [
        "ls-files",
        "-z",
        "--stage",
        "--others",
        "--exclude-standard",
    ];
    let out = command(dir, &args).output();
    let out = out.map_err(|e| format!("git could not be started: {e}"))?;
    let err = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let modules = git_dir_of(dir).is_some_and(|d| d.join("modules").is_dir());
        let apart = if modules {
            format!(". Of a submodule in it, {HISTORY_APART}")
        } else {
            String::new()
        };
        return Err(format!("git ls-files failed: {}{apart}", err.trim()));
    }
    let mut seen = Seen::default();
    let mut found: Vec<_> = err
        .lines()
        .filter_map(|l| l.strip_prefix("warning: could not open directory '"))
        .map(|l| l.rsplit_once("': ").unwrap_or((l, "")))
        .filter(|(folder, _)| build_output_of(dir, folder, &mut seen).is_none())
        .map(|(folder, why)| HeldNowhere {
            folder: folder.trim_end_matches('/').to_string(),
            why: format!("can't be read ({why})"),
            link: false,
        })
        .collect();
    // Each folder there is something in, and whether it is a link: git says nothing of a repository around tracked files.
    let mut folders = BTreeMap::new();
    for entry in out.stdout.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let (link, path) = staged(entry);
        let path = path.strip_suffix(b"/").unwrap_or(path);
        let path = Path::new(OsStr::from_bytes(path));
        // An untracked repository is one entry that ends in `/`.
        let own = link || entry.ends_with(b"/");
        let mut at = if own { Some(path) } else { path.parent() };
        while let Some(folder) = at.filter(|f| !f.as_os_str().is_empty()) {
            if folders.insert(folder, link && folder == path).is_some() {
                break;
            }
            at = folder.parent();
        }
    }
    for (folder, link) in folders {
        let at = dir.join(folder);
        let git = at.join(".git");
        match std::fs::symlink_metadata(&git) {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                continue
            }
            Ok(m) if m.is_dir() && holds_no_file(&git) => continue,
            _ => {}
        }
        let name = folder.to_string_lossy();
        if found.iter().any(|f| folder.starts_with(&f.folder))
            || !link && build_output_of(dir, &format!("{name}/"), &mut seen).is_some()
        {
            continue;
        }
        let Some(why) = only_there(dir, &at, &project.join(folder), link) else {
            continue;
        };
        found.push(HeldNowhere {
            folder: name.into_owned(),
            why: format!("is a git repository of its own {why}"),
            link,
        });
    }
    found.sort_by(|a, b| a.folder.cmp(&b.folder));
    Ok(found)
}

/// Whether an entry of `git ls-files --stage --others` is a link to a repository's commit, and its path.
fn staged(entry: &[u8]) -> (bool, &[u8]) {
    let tab = entry.iter().position(|b| *b == b'\t');
    let (head, path) = tab.map_or((entry, entry), |t| (&entry[..t], &entry[t + 1..]));
    let words: Vec<_> = head.split(|b| *b == b' ').collect();
    match words[..] {
        [mode, id, stage] if mode.len() == 6 && id.len() >= 40 && stage.len() == 1 => {
            (mode == b"160000", path)
        }
        _ => (false, entry),
    }
}

/// Where the git folder of `dir` is, a worktree's own entry in its repository.
fn git_dir_of(dir: &Path) -> Option<PathBuf> {
    let at = ask_only(dir, &["rev-parse", "--absolute-git-dir"]).ok()?;
    Path::new(at.trim_end()).canonicalize().ok()
}

/// What the repository at `at`, in the copy `dir`, holds that would go with it, or why that can't be told, as the end of
/// "a repository of its own". `twin` is where the project has its own checkout of it, if it has one.
fn only_there(dir: &Path, at: &Path, twin: &Path, link: bool) -> Option<String> {
    let unread = |e: String| {
        let said = e.split_once(" failed: ").map_or(&*e, |(_, said)| said);
        let said = said.lines().next().unwrap_or("git gave no reason");
        format!("that can't be looked into ({said})")
    };
    let top = match ask_only(at, &["rev-parse", "--show-toplevel"]) {
        Ok(top) => Path::new(top.trim_end()).canonicalize().ok(),
        Err(e) => return Some(unread(e)),
    };
    let (here, history) = (at.canonicalize().unwrap_or_default(), git_dir_of(at));
    let below = |of: &Path| history.as_ref().is_some_and(|h| h.starts_with(of));
    let apart = !below(&here);
    if top.as_ref() != Some(&here) || apart && !git_dir_of(dir).is_some_and(|entry| below(&entry)) {
        return Some("whose history is kept somewhere else".to_string());
    }
    let why = match unsaved(at, twin, link) {
        Ok(why) => why?.to_string(),
        Err(e) => unread(e),
    };
    Some(if apart {
        format!("{why}, and {HISTORY_APART}")
    } else {
        why
    })
}

/// The work in the repository at `at` that would go with it. An error is git's reason why it can't be told.
pub(crate) fn unsaved(at: &Path, twin: &Path, link: bool) -> Result<Option<&'static str>, String> {
    let ask = |args: &[&str]| ask_only(at, args);
    let programs = r"^(filter|hook)\.|^remote\..*\.promisor$|^extensions\.partialclone$";
    if !ask(&["config", "--name-only", "--get-regexp", programs])?.is_empty() {
        let why = "whose settings name programs, so nobody looked for unsaved work in it";
        return Ok(Some(why));
    }
    // HEAD is one of `--all`, also where it is on no branch.
    if ask(&["rev-list", "--max-count=1", "--all"])?.is_empty() && !link {
        return Ok(None);
    }
    let held = ask_only(twin, &["rev-list", "--no-walk", "--all"]).unwrap_or_default();
    let mut new = vec!["rev-list", "--max-count=1", "--ignore-missing"];
    new.extend(
        ["--all", "--not", "--remotes"]
            .into_iter()
            .chain(held.lines()),
    );
    if !ask(&new)?.is_empty() {
        return Ok(Some("with commits that are nowhere else"));
    }
    // One in this one is looked at in the same way.
    let open = !held_nowhere(at, twin)?.is_empty() || uncommitted_work(at)? > 0;
    Ok(open.then_some("with work in it that is not committed there"))
}

/// Ask git in the repository at `at` itself, never in one around it. Anything it says beside its answer is an error.
fn ask_only(at: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(at, args)
        .env("GIT_CEILING_DIRECTORIES", at.parent().unwrap_or(at))
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // 1 is `git config` that found nothing.
    if matches!(out.status.code(), Some(0 | 1)) && out.stderr.is_empty() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// How many repositories the copy's commits link to are not in it any more: somebody took them out.
pub fn links_taken_out(dir: &Path) -> Result<usize, String> {
    let gone = git(dir, &["diff-files", "--raw", "--diff-filter=D"])?;
    Ok(gone.lines().filter(|l| l.starts_with(":160000 ")).count())
}

/// `git add -A`, which looks for changes inside each repository the index links to, and starts what that one's settings
/// name: those are left out of it, and only the commit each is at is taken in.
pub(crate) fn add_everything(dir: &Path, git: Git) -> Result<(), String> {
    let index = git(&["ls-files", "-z", "--stage"])?;
    let links: Vec<_> = index
        .split('\0')
        .filter_map(|e| Some(e.strip_prefix("160000 ")?.split_once('\t')?.1))
        .filter(|link| std::fs::symlink_metadata(dir.join(link).join(".git")).is_ok())
        .collect();
    if links.is_empty() {
        return git(&["add", "-A"]).map(drop);
    }
    let but = links.iter().map(|l| format!(":(top,exclude,literal){l}"));
    let but: Vec<_> = but.collect();
    let mut add = vec!["--no-literal-pathspecs", "add", "-A", "--", "."];
    add.extend(but.iter().map(String::as_str));
    git(&add)?;
    git(&[&["update-index", "--"], &links[..]].concat()).map(drop)
}
