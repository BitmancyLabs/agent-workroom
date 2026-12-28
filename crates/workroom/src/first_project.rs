//! The checks a folder gets before it becomes a project: what a task's copy will hold, and what will go wrong in it
//! before it does. They read the folder and change nothing.
//!
//! The checks of it as a git repository (the commit a task starts from, what is not committed, what the ignore rules
//! leave out) are all in `repository`. A folder git does not track yet gets `untracked` in its place: what a first
//! commit of it would take, since adding it starts tracking it (each task's copy is made with git, whatever the work
//! is).
//!
//! What they do not do: say which programs or packages the project's work needs, or whether an agent can reach them.
//! That is the person's to know and to set (`agent.tools`, `agent.egress`). For the kinds of project it knows, the
//! page adds what this machine has of their usual tools and package caches that agents are not shown yet
//! (`sandbox_tools`), with the setting that shows them, and the language version the project asks for that agents have
//! only older (`runtimes`), with the folder of this machine that has one.

use std::path::Path;

use crate::checks::{check, Check, Status};

/// What a task's copy starts from, seen from a kind of project: the files that say it is one, the build output a task
/// would commit unless it is ignored, and where its packages are installed.
struct Kind {
    name: &'static str,
    /// A file at the top of the folder that says it is this kind; `*.py` means any file with that ending.
    markers: &'static [&'static str],
    /// Folders its tools write and nobody means to commit, as `.gitignore` lines.
    output: &'static [&'static str],
    /// Where its packages are usually installed: ignored, so in no commit and not in a check unless carried in.
    installed: &'static [&'static str],
}

const KINDS: [Kind; 5] = [
    Kind {
        name: "Python",
        markers: &["pyproject.toml", "setup.py", "requirements.txt", "*.py"],
        output: &["__pycache__/"],
        installed: &[".venv"],
    },
    Kind {
        name: "Node.js",
        markers: &["package.json"],
        output: &["node_modules/"],
        installed: &["node_modules"],
    },
    Kind {
        name: "Rust",
        markers: &["Cargo.toml"],
        output: &["target/"],
        installed: &[],
    },
    Kind {
        name: "Go",
        markers: &["go.mod"],
        output: &[],
        installed: &[],
    },
    Kind {
        name: "Ruby",
        markers: &["Gemfile"],
        output: &[],
        installed: &["vendor/bundle"],
    },
];

/// Above this, the size of a task's copy is worth a warning.
const LARGE: u64 = 1 << 30;

/// Every check of `dir`, the repository's first. `keep` says whether Workroom would keep its history itself, were it
/// a plain folder, and why not.
pub fn checks(dir: &Path, keep: &Result<(), String>, most: Most) -> Vec<Check> {
    let kinds = kinds(dir);
    let mut out = if worktree::is_kept(dir) {
        vec![check(
            "folder",
            Status::Pass,
            "Workroom keeps this folder's history itself. Your newest files are saved before each task starts, and only work you keep comes back here",
            vec![],
        )]
    } else {
        match worktree::inspect(dir) {
            Err(e) => untracked(dir, e, keep, most),
            Ok(_) => repository(dir, &kinds, most),
        }
    };
    out.extend(check_packages(&kinds));
    out.extend(setup_offer(dir));
    out.extend(packages_offer(dir));
    out
}

/// Lock files at a project's top, and the install each one makes from what it pins, with no network when the
/// package manager's cache that agents are shown holds the packages (`sandbox_tools`). Only installs whose packages
/// run from any folder are offered: a Python virtual environment holds the path it was made at, and the setup runs in
/// a folder of its own (`engine/setup.rs`).
const SETUPS: [(&str, &str); 3] = [
    ("package-lock.json", "npm ci --no-audit --no-fund"),
    ("pnpm-lock.yaml", "pnpm install --frozen-lockfile --offline"),
    ("yarn.lock", "yarn install --frozen-lockfile --offline"),
];

/// The setup a project's lock file says, when it has one of [`SETUPS`] at its top.
pub fn setup_for(dir: &Path) -> Option<&'static str> {
    SETUPS
        .iter()
        .find(|(file, _)| dir.join(file).is_file())
        .map(|(_, command)| *command)
}

/// A project whose lock file names its packages: a setup installs them before each task's agent starts, so no agent
/// has to ask for packages it cannot download. Said with the command, which the person sets; nothing is set here.
fn setup_offer(dir: &Path) -> Vec<Check> {
    let Some(command) = setup_for(dir) else {
        return vec![];
    };
    vec![check(
        "setup",
        Status::Pass,
        format!(
            "Its packages can be installed before each task's agent starts, from the package cache it is shown and with no network: set `{command}` as the project's setup (its settings, Setup before the agent starts)"
        ),
        vec![command.to_string()],
    )]
}

/// The lists of packages at a project's top, by path from it: `requirements*.txt`, those in `requirements/`, and
/// `uv.lock`. A list with no line naming a package is left out.
pub fn python_lists(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let names = |d: &Path| -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(d)
            .map(|e| {
                e.flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter_map(|e| e.file_name().to_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        n.sort();
        n
    };
    let names_any = |text: &str| {
        text.lines()
            .map(str::trim)
            .any(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('-'))
    };
    for name in names(dir) {
        if name.starts_with("requirements")
            && name.ends_with(".txt")
            && std::fs::read_to_string(dir.join(&name)).is_ok_and(|t| names_any(&t))
        {
            out.push(name);
        }
    }
    for name in names(&dir.join("requirements")) {
        if name.ends_with(".txt")
            && std::fs::read_to_string(dir.join("requirements").join(&name))
                .is_ok_and(|t| names_any(&t))
        {
            out.push(format!("requirements/{name}"));
        }
    }
    if dir.join("uv.lock").is_file() {
        out.push("uv.lock".into());
    }
    out
}

/// A project whose lists pin Python packages: agents and checks have no network to download them, so the person is
/// told of the button that downloads them once (`engine/packages.rs`). Said; nothing is downloaded here.
fn packages_offer(dir: &Path) -> Vec<Check> {
    let found = python_lists(dir);
    if found.is_empty() {
        return vec![];
    }
    vec![check(
        "python packages",
        Status::Pass,
        format!(
            "It lists the Python packages it needs ({}). Agents and checks have no network to download them: once it is a project, press Download packages in its settings, and Workroom downloads them once for agents and checks to install from",
            found.join(", ")
        ),
        vec![],
    )]
}

/// The kinds of project the folder looks like, by name ("Rust", "Node.js").
pub fn kind_names(dir: &Path) -> Vec<&'static str> {
    kinds(dir).iter().map(|k| k.name).collect()
}

fn kinds(dir: &Path) -> Vec<&'static Kind> {
    let top: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let has = |m: &str| match m.strip_prefix('*') {
        Some(end) => top.iter().any(|f| f.ends_with(end)),
        None => top.iter().any(|f| f == m),
    };
    KINDS
        .iter()
        .filter(|k| k.markers.iter().any(|m| has(m)))
        .collect()
}

use crate::words::and_list as list;

/// A folder that is not a repository with a commit. Adding it has Workroom keep its history in Workroom's own data
/// folder, with nothing written here, so say what each task's copy would hold: every file but build output, secrets
/// included unless they are moved out first. The words are for someone who has never heard of git.
fn untracked(dir: &Path, why: String, keep: &Result<(), String>, most: Most) -> Vec<Check> {
    if let Err(not) = keep {
        // In a git repository already: git's own reason (no commit yet, not its top folder) is the one to fix.
        if not.contains("already") {
            return vec![check("folder", Status::Fail, why, vec![])];
        }
        return vec![check(
            "folder",
            Status::Fail,
            format!("this folder cannot be a project: {not}"),
            vec![format!("Workroom does not take this folder on: {not}.")],
        )];
    }
    let mut out = vec![check(
        "folder",
        Status::Pass,
        "a plain folder. Workroom keeps its history itself, in Workroom's own data folder, and puts nothing in this folder: each task works on a copy, and only work you keep comes back here. Nothing leaves this machine",
        vec![],
    )];
    let c = crate::folders::contents(dir, most, std::time::Duration::from_secs(3));
    if c.over {
        // Before anything else: a task here could not start.
        out.insert(
            0,
            too_big(
                "This folder",
                c.bytes > most.bytes,
                most,
                "You can still add it, but no task can start in it until it is smaller. Better: go back and pick one of the folders in it, the one this work is about. Or move big files that agents do not need somewhere else first",
                "The biggest parts, as far as Workroom counted before it stopped:",
                &c.parts,
            ),
        );
    } else {
        let counted = format!(
            "{}{} {}, {}",
            if c.cut { "more than " } else { "" },
            c.files,
            if c.files == 1 { "file" } else { "files" },
            size(c.bytes)
        );
        let slow = if c.cut {
            let most = match most.bytes {
                u64::MAX => String::new(),
                bytes => format!(": an agent can work with {} at most", size_words(bytes)),
            };
            format!(
                ". Workroom stopped counting after a few seconds, so there may be much more{most}"
            )
        } else {
            String::new()
        };
        let left: String = left_out_groups(&c.left)
            .iter()
            .map(|g| {
                let more = if g.more > 0 {
                    format!(" and {} more", g.more)
                } else {
                    String::new()
                };
                let own = g.own.map_or(String::new(), |own| format!(". {own}"));
                format!(". Left out: {}{more} ({}){own}", g.paths.join(", "), g.why)
            })
            .collect();
        out.push(check(
            "files",
            if c.bytes > LARGE || c.cut {
                Status::Warn
            } else {
                Status::Pass
            },
            format!("{counted} go into each task's copy{slow}{left}. What the system and office programs leave beside your files (.DS_Store, Thumbs.db, ~$ files of open documents) is left out too"),
            vec![],
        ));
    }
    if !c.large.is_empty() && !c.over {
        let mut fix = vec![
            "Move them out of the folder before you add it, unless the agents need them:"
                .to_string(),
        ];
        fix.extend(c.large.iter().map(|(p, n)| format!("{p} ({})", size(*n))));
        out.push(check(
            "large files",
            Status::Warn,
            format!("these files are {} or more. Each task's copy holds them, and Workroom's history of the folder keeps every version of them, so it grows by their size each time one changes", size(crate::folders::BIG_FILE)),
            fix,
        ));
    }
    // A folder a sync program keeps in step is no risk here: the history is in Workroom's data folder, not in it.
    if !c.secrets.is_empty() {
        let mut fix = vec!["Move them out of the folder before you add it:".to_string()];
        fix.extend(c.secrets.iter().cloned());
        out.push(check(
            "secrets",
            Status::Warn,
            "these names usually hold a password, key or token. Every task's copy would have them, and so would the agent working in it",
            fix,
        ));
    }
    out
}

use crate::copy_size::{bytes_words as size_words, count_words, MORE_IN_SETTINGS};
use crate::folders::Most;

/// The note on a folder that holds more than an agent can work with, before it is added. A note only: it can be added.
/// `parts` are what is at its top, each with its bytes and its files and folders.
fn too_big(
    what: &str,
    by_bytes: bool,
    most: Most,
    help: &str,
    biggest: &str,
    parts: &std::collections::BTreeMap<String, (u64, u64)>,
) -> Check {
    let words = |n: u64| {
        if by_bytes {
            size_words(n)
        } else {
            format!("{} files and folders", count_words(n))
        }
    };
    let mut sizes: Vec<(&String, u64)> = parts
        .iter()
        .map(|(name, (bytes, entries))| (name, if by_bytes { *bytes } else { *entries }))
        .collect();
    sizes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    // The number of files has no setting.
    let more = if by_bytes {
        format!(". You can also allow more, with {MORE_IN_SETTINGS}")
    } else {
        String::new()
    };
    let limit = words(if by_bytes { most.bytes } else { most.entries });
    let mut lines = vec![biggest.to_string()];
    lines.extend(
        sizes
            .iter()
            .take(4)
            .map(|(name, n)| format!("{name} ({})", words(*n))),
    );
    check(
        "too big",
        Status::Warn,
        format!("{what} holds more than {limit}. That is the most an agent can work with, so it can't work with all of it. {help}{more}"),
        lines,
    )
}

/// Things that are left out of a folder's history and copies for one reason, in words for a person.
pub struct LeftGroup {
    pub why: &'static str,
    /// What to do about something of the person's own in one of them, which is left out with it: a whole sentence but
    /// for its full stop.
    pub own: Option<&'static str>,
    pub paths: Vec<String>,
    /// How many more there are than `paths` names.
    pub more: usize,
}

/// What is left out, by why, the most telling first. The words follow "Left out: NAMES".
pub fn left_out_groups(left: &[worktree::Left]) -> Vec<LeftGroup> {
    const NAMED: usize = 12;
    [
        (
            worktree::Why::Made,
            "a program made it and can make it again",
        ),
        (
            worktree::Why::Rule,
            "a list in the folder, a file called .gitignore, says to leave it out",
        ),
        (
            worktree::Why::Repository,
            "a project with a history of its own; add it as a project to have agents work in it",
        ),
    ]
    .into_iter()
    .filter_map(|(why, words)| {
        let all: Vec<&str> = left
            .iter()
            .filter(|l| l.why == why)
            .map(|l| l.path.as_str())
            .collect();
        (!all.is_empty()).then(|| LeftGroup {
            why: words,
            own: (why == worktree::Why::Made).then_some(
                "If you keep something of your own in one of these, move it out and agents see it",
            ),
            paths: all.iter().take(NAMED).map(|p| p.to_string()).collect(),
            more: all.len().saturating_sub(NAMED),
        })
    })
    .collect()
}

/// The checks that read `dir` as a git repository. Each task is a branch and a worktree from the commit checked out,
/// so what is not in that commit is not in the copy, and what the agent leaves is committed unless it is ignored.
fn repository(dir: &Path, kinds: &[&Kind], most: Most) -> Vec<Check> {
    let repo = match worktree::inspect(dir) {
        Ok(r) => r,
        Err(e) => return vec![check("repository", Status::Fail, e, vec![])],
    };
    let mut out = vec![check(
        "repository",
        Status::Pass,
        format!(
            "git, branch {} at {}. Each task gets a branch and a copy of its own from here",
            repo.branch,
            &repo.head[..repo.head.len().min(10)]
        ),
        vec![],
    )];
    out.push(match worktree::uncommitted(dir) {
        Ok(0) => check(
            "uncommitted",
            Status::Pass,
            "nothing: a task's copy is the folder as it is",
            vec![],
        ),
        Ok(n) => check(
            "uncommitted",
            Status::Warn,
            format!(
                "{n} {} not committed. Tasks start from your last commit, so {} not in a task's copy",
                if n == 1 { "change is" } else { "changes are" },
                if n == 1 { "it is" } else { "they are" },
            ),
            vec!["Commit what the agent should see before you start a task.".into()],
        ),
        Err(e) => check("uncommitted", Status::Warn, e, vec![]),
    });
    // Build output the last commit already holds: a task commits its changes there like any other file's, so they
    // come to the base branch with its Finish, and clash with the same files changed by the person's own runs.
    let tracked = worktree::tracked_build_output(dir).unwrap_or_default();
    let wanted: Vec<(&str, &str)> = kinds
        .iter()
        .flat_map(|k| k.output.iter().map(move |o| (k.name, *o)))
        .collect();
    // Each kind's output folders the ignore rules miss, but for the ones committed already, whose lines come with
    // taking them out.
    let missing: Vec<&str> = wanted
        .iter()
        .filter(|(_, o)| !worktree::ignores(dir, &format!("{o}x")))
        .filter(|(_, o)| {
            !tracked
                .iter()
                .any(|(f, _)| f.rsplit('/').next() == Some(o.trim_end_matches('/')))
        })
        .map(|(_, o)| *o)
        .collect();
    if !tracked.is_empty() {
        let folders: Vec<String> = tracked.iter().map(|(f, _)| format!("{f}/")).collect();
        let files: usize = tracked.iter().map(|(_, n)| n).sum();
        // Only the lines the ignore rules do not have yet.
        let mut lines: Vec<String> = tracked
            .iter()
            .filter(|(f, _)| !worktree::ignores(dir, &format!("{f}/x")))
            .map(|(f, _)| worktree::ignore_line(f))
            .collect();
        lines.sort();
        lines.dedup();
        // Another kind's output that is not committed, and that nothing leaves out either, is told with it.
        lines.extend(missing.iter().map(|o| o.to_string()));
        let mut fix =
            vec!["Take them out of git, keeping the files on disk, in this folder:".to_string()];
        fix.extend(
            tracked
                .iter()
                .map(|(f, _)| format!("git rm -r --cached -- {}", worktree::shell_word(f))),
        );
        if lines.is_empty() {
            fix.push("Then commit.".to_string());
        } else {
            fix.push("Add these lines to .gitignore, then commit both:".to_string());
            fix.extend(lines);
        }
        out.push(check(
            "build output",
            Status::Warn,
            format!(
                "{} {} committed already ({files} {}). A task commits its changes to {} like any other file's, so they come with its Finish, and a Finish is refused while your own runs have changed the same files here{}",
                list(&folders),
                if folders.len() == 1 { "is" } else { "are" },
                if files == 1 { "file" } else { "files" },
                if files == 1 { "it" } else { "them" },
                if missing.is_empty() {
                    String::new()
                } else {
                    format!(". The ignore rules do not leave out {} either", list(&missing))
                },
            ),
            fix,
        ));
    } else if !wanted.is_empty() {
        let shown = |v: &[&str]| list(v);
        out.push(if missing.is_empty() {
            let all: Vec<&str> = wanted.iter().map(|(_, o)| *o).collect();
            check(
                "build output",
                Status::Pass,
                format!("{} left out by the ignore rules", shown(&all)),
                vec![],
            )
        } else {
            let mut fix = vec!["Add these lines to .gitignore and commit it:".to_string()];
            fix.extend(missing.iter().map(|s| s.to_string()));
            check(
                "build output",
                Status::Warn,
                format!(
                    "The ignore rules do not leave out {}. A task leaves it out of its commits while nothing in it is committed, but your own commits and tools do not",
                    shown(&missing)
                ),
                fix,
            )
        });
    }
    let parts = worktree::committed_parts(dir).unwrap_or_default();
    let (bytes, entries) = parts
        .values()
        .fold((0, 0), |sum, p| (sum.0 + p.0, sum.1 + p.1));
    if bytes > most.bytes || entries > most.entries {
        out.insert(
            0,
            too_big(
                "This project",
                bytes > most.bytes,
                most,
                "You can still add it, but no task can start in it until it is smaller. Better: add a smaller project, or take big files that agents do not need out of this one first",
                "The biggest parts:",
                &parts,
            ),
        );
    }
    out.push(match worktree::committed_size(dir) {
        Ok((files, bytes)) => check(
            "size",
            if bytes > LARGE {
                Status::Warn
            } else {
                Status::Pass
            },
            format!(
                "{files} {}, {}. Each task copies them once",
                if files == 1 { "file" } else { "files" },
                size(bytes)
            ),
            vec![],
        ),
        Err(e) => check("size", Status::Warn, e, vec![]),
    });
    out.extend(synced(dir));
    // Workroom passes the project's instruction files to the agent as the task's copy has them: only committed ones.
    for name in crate::folders::PROJECT_NOTE_FILES {
        let committed = worktree::file_at(dir, "HEAD", name, 1 << 20);
        let here = dir.join(name).is_file();
        match (committed, here) {
            (Some(text), _) => out.push(check(
                name,
                Status::Pass,
                format!(
                    "{} lines, committed: it is in the copy, and the agent is given it",
                    text.lines().count()
                ),
                vec![],
            )),
            (None, true) => out.push(check(
                name,
                Status::Warn,
                "there is one, but it is not committed, so it is not in the copy",
                vec!["Commit it if the agent should read it.".into()],
            )),
            (None, false) => {}
        }
    }
    out
}

/// The sync program whose folder `dir` is in, by the folder names those programs make: Dropbox, iCloud Drive, OneDrive,
/// Google Drive, or any folder macOS keeps under Library/CloudStorage. None elsewhere. A guess from the path: a synced
/// folder under another name is not seen.
fn synced_by(dir: &Path) -> Option<&'static str> {
    let path = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let parts: Vec<String> = path
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let after_cloud = parts
        .windows(2)
        .find(|w| w[0] == "CloudStorage")
        .map(|w| w[1].clone());
    let named = |p: &str| -> Option<&'static str> {
        if p.starts_with("Dropbox") {
            Some("Dropbox")
        } else if p == "Mobile Documents" || p == "iCloud Drive" || p.starts_with("iCloud") {
            Some("iCloud Drive")
        } else if p.starts_with("OneDrive") {
            Some("OneDrive")
        } else if p.starts_with("Google Drive") || p.starts_with("GoogleDrive") || p == "My Drive" {
            Some("Google Drive")
        } else {
            None
        }
    };
    parts
        .iter()
        .find_map(|p| named(p))
        .or_else(|| after_cloud.map(|p| named(&p).unwrap_or("a cloud storage program")))
}

/// A repository a sync program keeps in step with other machines: git's own folder (.git) in it is synced too. A plain
/// folder has no such risk: Workroom keeps its history outside it.
fn synced(dir: &Path) -> Option<Check> {
    let by = synced_by(dir)?;
    let words = format!("this repository is kept in sync by {by}, its .git folder too: a sync while git writes (a Finish here, say) can damage it. Tasks work in copies outside it, in Workroom's data folder");
    Some(check(
        "sync",
        Status::Warn,
        words,
        vec![format!("If you can, keep the project outside the folder {by} syncs, or tell {by} not to sync its .git folder. Adding it here works; this is a risk to know, not a fault.")],
    ))
}

fn size(bytes: u64) -> String {
    const MB: f64 = (1 << 20) as f64;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// A task's check gets the commit's files, so packages an agent installs (ignored, in no commit) are not in it unless the
/// project names their folder for the check to carry in.
fn check_packages(kinds: &[&Kind]) -> Vec<Check> {
    let with: Vec<&&Kind> = kinds.iter().filter(|k| !k.installed.is_empty()).collect();
    if with.is_empty() {
        return vec![];
    }
    let names: Vec<String> = with.iter().map(|k| k.name.to_string()).collect();
    let folders: Vec<String> = with
        .iter()
        .flat_map(|k| k.installed.iter().map(|f| f.to_string()))
        .collect();
    vec![check(
        "check packages",
        Status::Pass,
        format!(
            "A task's check gets the files of its commit only, with no network. If it needs the {} packages an agent installs, name {} as folders the check carries in, beside the check command",
            list(&names),
            list(&folders)
        ),
        vec![],
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    use testdir::TestDir as Temp;

    const MOST: Most = Most {
        bytes: 4 << 30,
        entries: 200_000,
    };

    fn look(dir: &Path, keep: &Result<(), String>) -> Vec<Check> {
        checks(dir, keep, MOST)
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("/usr/bin/git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Inside a Workroom task GIT_DIR points nowhere on purpose; these repositories are the tests' own.
            .env_remove("GIT_DIR")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A repository with the given files, all committed.
    fn repo(name: &str, files: &[(&str, &str)]) -> Temp {
        let dir = Temp::new("workroom-first-project", name);
        git(&dir, &["init", "-q", "-b", "main"]);
        for (f, body) in files {
            std::fs::write(dir.join(f), body).unwrap();
        }
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        dir
    }

    fn find<'a>(checks: &'a [Check], name: &str) -> Option<&'a Check> {
        checks.iter().find(|c| c.name == name)
    }

    #[test]
    fn a_project_with_a_lock_file_is_offered_the_setup_that_installs_from_it() {
        let node = repo(
            "node-lock",
            &[("package.json", "{}\n"), ("package-lock.json", "{}\n")],
        );
        let node_checks = look(node.path(), &Ok(()));
        let offer = find(&node_checks, "setup").expect("a lock file gets a setup offer");
        assert_eq!(offer.fix, ["npm ci --no-audit --no-fund"]);
        assert!(
            offer.words.contains("Setup before the agent starts"),
            "{}",
            offer.words
        );
        let pnpm = repo(
            "pnpm-lock",
            &[("package.json", "{}\n"), ("pnpm-lock.yaml", "x\n")],
        );
        assert_eq!(
            setup_for(pnpm.path()),
            Some("pnpm install --frozen-lockfile --offline")
        );
        // No lock file, or a kind whose install holds its own folder's path: nothing is offered.
        let bare = repo("no-lock", &[("package.json", "{}\n")]);
        assert!(find(&look(bare.path(), &Ok(())), "setup").is_none());
        let py = repo("py-lock", &[("pyproject.toml", "\n"), ("uv.lock", "\n")]);
        assert!(find(&look(py.path(), &Ok(())), "setup").is_none());
    }

    #[test]
    fn a_projects_lists_are_its_requirements_files_and_its_uv_lock_and_the_person_is_told_of_the_download(
    ) {
        let d = Temp::new("workroom-first-project", "python-lists");
        assert!(python_lists(&d).is_empty());
        std::fs::write(
            d.join("requirements-ci.txt"),
            "# pinned\nrequests==2.32.3 \\\n  --hash=sha256:aa\n",
        )
        .unwrap();
        std::fs::write(
            d.join("requirements-empty.txt"),
            "# nothing\n-r requirements-ci.txt\n",
        )
        .unwrap();
        std::fs::write(d.join("notes.txt"), "requests\n").unwrap();
        std::fs::create_dir_all(d.join("requirements")).unwrap();
        std::fs::write(d.join("requirements/dev.txt"), "pytest==8.3.4\n").unwrap();
        std::fs::write(d.join("uv.lock"), "version = 1\n").unwrap();
        assert_eq!(
            python_lists(&d),
            vec!["requirements-ci.txt", "requirements/dev.txt", "uv.lock"]
        );
        let told = packages_offer(&d);
        assert!(told.len() == 1 && told[0].words.contains("Download packages"));
    }

    #[test]
    fn a_python_project_without_a_gitignore_is_told_its_build_output_would_be_committed() {
        let t = repo("py", &[("app.py", "print(1)\n")]);
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").expect("a Python project gets the check");
        assert_eq!(out.status, Status::Warn);
        assert!(out.words.contains("__pycache__/"), "{}", out.words);
        assert!(out.fix.iter().any(|l| l == "__pycache__/"));
        // Packages an agent installs are not in a check unless the project names their folder.
        let pk = find(&checks, "check packages").expect("a Python project is told about its check");
        assert!(
            pk.words.contains(".venv") && pk.words.contains("carries in"),
            "{}",
            pk.words
        );
        // Ignored, it passes.
        std::fs::write(t.join(".gitignore"), "__pycache__/\n").unwrap();
        let checks = look(t.path(), &Ok(()));
        assert_eq!(find(&checks, "build output").unwrap().status, Status::Pass);
        // The new .gitignore is not committed yet, and that is said too.
        let unc = find(&checks, "uncommitted").unwrap();
        assert_eq!(unc.status, Status::Warn);
        assert!(
            unc.words.starts_with("1 change is not committed"),
            "{}",
            unc.words
        );
    }

    #[test]
    fn build_output_that_is_committed_already_is_said_with_how_to_take_it_out() {
        let t = repo("py-tracked", &[("app.py", "print(1)\n")]);
        for d in ["__pycache__", "tests/__pycache__"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
            std::fs::write(t.join(d).join("app.cpython-312.pyc"), "x").unwrap();
        }
        std::fs::write(t.join("tests/__pycache__/more.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn);
        assert!(
            out.words.starts_with("__pycache__/ and tests/__pycache__/ are committed already (3 files). A task commits its changes to them like any other file's"),
            "{}",
            out.words
        );
        assert!(!out.words.contains("anyway"), "{}", out.words);
        assert_eq!(
            out.fix,
            vec![
                "Take them out of git, keeping the files on disk, in this folder:",
                "git rm -r --cached -- __pycache__",
                "git rm -r --cached -- tests/__pycache__",
                "Add these lines to .gitignore, then commit both:",
                "__pycache__/",
            ]
        );
        // With the ignore rules already leaving them out, only the commit is left to do.
        std::fs::write(t.join(".gitignore"), "__pycache__/\n").unwrap();
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn, "{}", out.words);
        assert_eq!(out.fix.last().unwrap(), "Then commit.");
        // Taken out as it says, the check passes.
        git(
            t.path(),
            &[
                "rm",
                "-r",
                "-q",
                "--cached",
                "__pycache__",
                "tests/__pycache__",
            ],
        );
        git(t.path(), &["add", ".gitignore"]);
        git(t.path(), &["commit", "-q", "-m", "no pyc"]);
        let checks = look(t.path(), &Ok(()));
        assert_eq!(find(&checks, "build output").unwrap().status, Status::Pass);
    }

    #[test]
    fn committed_build_output_does_not_hide_another_kind_s_output_the_ignore_rules_miss() {
        let t = repo(
            "py-and-node",
            &[("app.py", "print(1)\n"), ("package.json", "{}\n")],
        );
        std::fs::create_dir_all(t.join("__pycache__")).unwrap();
        std::fs::write(t.join("__pycache__/app.cpython-312.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn);
        assert!(
            out.words.starts_with("__pycache__/ is committed already"),
            "{}",
            out.words
        );
        // node_modules/ is not committed, but nothing leaves it out either: that is said with it.
        assert!(
            out.words
                .ends_with("The ignore rules do not leave out node_modules/ either"),
            "{}",
            out.words
        );
        assert_eq!(
            out.fix[out.fix.len() - 3..],
            [
                "Add these lines to .gitignore, then commit both:",
                "__pycache__/",
                "node_modules/"
            ]
        );
        // With node_modules/ ignored, only the committed output is left to tell.
        std::fs::write(t.join(".gitignore"), "node_modules/\n").unwrap();
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert!(!out.words.contains("node_modules"), "{}", out.words);
        assert_eq!(out.fix.last().unwrap(), "__pycache__/");
        assert_eq!(
            checks.iter().filter(|c| c.name == "build output").count(),
            1
        );
    }

    #[test]
    fn the_commands_to_take_committed_build_output_out_work_on_a_folder_whose_name_starts_with_a_dash(
    ) {
        let t = repo("py-dash", &[("app.py", "print(1)\n")]);
        let d = t.join("-odd dir/__pycache__");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("m.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = look(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        let commands: Vec<&String> = out.fix.iter().filter(|l| l.starts_with("git ")).collect();
        assert_eq!(commands.len(), 1, "{:?}", out.fix);
        // Run as the person would paste it: without `--` git reads the name as an option.
        let ran = std::process::Command::new("sh")
            .args(["-c", commands[0]])
            .current_dir(t.path())
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}: {}",
            commands[0],
            String::from_utf8_lossy(&ran.stderr)
        );
        assert!(d.join("m.pyc").is_file(), "the files stay on disk");
    }

    #[test]
    fn the_promise_about_build_output_is_what_a_task_commit_does() {
        // Not ignored and not committed: a task's commit leaves it out, as the check says.
        let t = repo("py-promise", &[("app.py", "print(1)\n")]);
        let said = find(&look(t.path(), &Ok(())), "build output")
            .unwrap()
            .words
            .clone();
        assert!(
            said.contains("A task leaves it out of its commits while nothing in it is committed"),
            "{said}"
        );
        std::fs::create_dir(t.join("__pycache__")).unwrap();
        std::fs::write(t.join("__pycache__/app.pyc"), "x").unwrap();
        std::fs::write(t.join("app.py"), "print(2)\n").unwrap();
        let done = worktree::commit_work(t.path(), "work", "agent").unwrap();
        assert_eq!(done.left_out, vec!["__pycache__".to_string()]);
    }

    #[test]
    fn a_plain_folder_is_kept_by_workroom_and_told_in_words_without_git() {
        let t = Temp::new("workroom-first-project", "plain");
        std::fs::write(t.join("chapter1.md"), "It was a dark night.\n").unwrap();
        std::fs::write(t.join(".env"), "KEY=1\n").unwrap();
        let checks = look(t.path(), &Ok(()));
        let folder = find(&checks, "folder").unwrap();
        assert_eq!(folder.status, Status::Pass);
        assert!(
            folder.words.contains("puts nothing in this folder"),
            "{}",
            folder.words
        );
        // Someone who has never heard of git reads these: no git word in any of them.
        for c in &checks {
            let all = format!("{} {}", c.words, c.fix.join(" ")).to_lowercase();
            for word in ["git", "commit", "branch", "repository"] {
                assert!(!all.contains(word), "{word} in {}: {all}", c.name);
            }
        }
        let files = find(&checks, "files").unwrap();
        assert!(files.words.starts_with("2 files"), "{}", files.words);
        assert_eq!(find(&checks, "secrets").unwrap().fix[1], ".env");
        // Nothing of git is asked of it yet.
        assert!(find(&checks, "uncommitted").is_none());
        assert!(find(&checks, "size").is_none());
        assert!(!t.join(".git").exists(), "checking changes nothing");
        // Where Workroom will not start tracking, it cannot be added, and the reason is the fix.
        let refused = look(t.path(), &Err("it is your home folder".into()));
        let folder = find(&refused, "folder").unwrap();
        assert_eq!(folder.status, Status::Fail);
        assert!(folder.fix[0].contains("home folder"), "{:?}", folder.fix);
        assert!(find(&refused, "files").is_none());
    }

    #[test]
    fn a_folder_too_big_for_an_agent_is_said_first_with_its_biggest_parts_and_can_be_added() {
        let t = Temp::new("workroom-first-project", "too-big");
        // Files with no data on the disk: only their size is read.
        for (file, gb) in [("Videos/launch.mp4", 3), ("Exports/all.csv", 2)] {
            std::fs::create_dir_all(t.join(file).parent().unwrap()).unwrap();
            let f = std::fs::File::create(t.join(file)).unwrap();
            f.set_len(gb << 30).unwrap();
        }
        let checks = look(t.path(), &Ok(()));
        let note = &checks[0];
        assert_eq!((note.name, note.status), ("too big", Status::Warn));
        assert!(
            note.words.starts_with(
                "This folder holds more than 4 GB. That is the most an agent can work with"
            ) && note.words.contains("pick one of the folders in it"),
            "{}",
            note.words
        );
        assert_eq!(note.fix[1..], ["Videos (3 GB)", "Exports (2 GB)"]);
        assert!(crate::checks::blocking(&checks) == 0, "a note, no refusal");
        assert!(find(&checks, "files").is_none());
        for c in &checks {
            let all = format!("{} {}", c.words, c.fix.join(" ")).to_lowercase();
            for word in ["git", "commit", "sandbox", "build", "repository"] {
                assert!(!all.contains(word), "{word} in {}: {all}", c.name);
            }
        }
    }

    #[test]
    fn a_git_project_too_big_for_an_agent_is_said_first_too() {
        let most = MOST;
        let parts = [
            ("a".to_string(), (5, most.entries)),
            ("b".to_string(), (9, 2)),
        ];
        let note = too_big("This project", false, most, "Help", "Parts:", &parts.into());
        assert!(
            note.words
                .starts_with("This project holds more than 200,000 files and folders."),
            "{}",
            note.words
        );
        assert_eq!(note.fix[1], "a (200,000 files and folders)");
        let t = repo("small", &[("a.txt", "x")]);
        assert!(find(&look(t.path(), &Ok(())), "too big").is_none());
    }

    #[test]
    fn what_a_plain_folder_leaves_out_is_said_by_name() {
        let t = Temp::new("workroom-first-project", "left-out");
        for file in ["target/groups.xlsx", "web/node_modules/p/package.json"] {
            std::fs::create_dir_all(t.join(file).parent().unwrap()).unwrap();
            std::fs::write(t.join(file), "x").unwrap();
        }
        let checks = look(t.path(), &Ok(()));
        let words = &find(&checks, "files").unwrap().words;
        assert!(
            words.starts_with("1 file, 1 KB go into each task's copy. Left out: web/node_modules (a program made it and can make it again). If you keep something of your own in one of these, move it out and agents see it. What the system"),
            "{words}"
        );
    }

    #[test]
    fn a_plain_folder_in_a_synced_place_is_no_risk_and_large_files_are_listed() {
        let t = Temp::new("workroom-first-project", "synced");
        let notes = t.join("Dropbox (Personal)/notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("chapter.md"), "words\n").unwrap();
        std::fs::write(notes.join(".DS_Store"), "x").unwrap();
        std::fs::write(notes.join("~$draft.docx"), "x").unwrap();
        let big = std::fs::File::create(notes.join("interview.mov")).unwrap();
        big.set_len(crate::folders::BIG_FILE).unwrap();
        let checks = look(&notes, &Ok(()));
        // Workroom keeps the history in its own data folder, so nothing of it is synced.
        assert!(find(&checks, "sync").is_none());
        let files = find(&checks, "files").unwrap();
        assert!(
            files.words.starts_with("2 files"),
            "the leftovers are not counted: {}",
            files.words
        );
        let large = find(&checks, "large files").expect("the video is named");
        assert_eq!(large.fix[1], "interview.mov (50 MB)");
        assert_eq!(
            synced_by(Path::new(
                "/srv/someone/Library/CloudStorage/GoogleDrive-me/My Drive/x"
            )),
            Some("Google Drive")
        );
        assert_eq!(
            synced_by(Path::new(
                "/srv/someone/Library/Mobile Documents/com~apple~CloudDocs/x"
            )),
            Some("iCloud Drive")
        );
        assert_eq!(
            synced_by(Path::new("/srv/someone/OneDrive - Work/x")),
            Some("OneDrive")
        );
        assert_eq!(
            synced_by(Path::new("/srv/someone/Library/CloudStorage/Box-Box/x")),
            Some("a cloud storage program")
        );
        assert_eq!(synced_by(Path::new("/srv/someone/work/notes")), None);
    }

    #[test]
    fn size_and_claude_md_are_read_from_the_commit() {
        let t = repo(
            "size",
            &[
                ("README", "hello\n"),
                ("CLAUDE.md", "one\ntwo\n"),
                ("AGENTS.md", "three\n"),
            ],
        );
        let checks = look(t.path(), &Ok(()));
        let size = find(&checks, "size").unwrap();
        assert!(size.words.starts_with("3 files, 1 KB"), "{}", size.words);
        let md = find(&checks, "CLAUDE.md").unwrap();
        assert_eq!(md.status, Status::Pass);
        assert!(md.words.starts_with("2 lines"), "{}", md.words);
        let agents = find(&checks, "AGENTS.md").unwrap();
        assert_eq!(agents.status, Status::Pass);
        assert!(agents.words.starts_with("1 line"), "{}", agents.words);
        // No language seen: no build output row.
        assert!(find(&checks, "build output").is_none());
    }
}
