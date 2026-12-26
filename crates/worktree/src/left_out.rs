//! What a plain folder's history leaves out, decided by what is in a folder and never by its name alone, and said by
//! name so that nothing is missing without a word.
//!
//! Git leaves a file out by lines in an exclude file, and a line knows only names. So the lines Workroom writes in the
//! exclude file of a history it keeps are looked at again each time before files are taken in ([`stage_all`]): a line
//! that covers a folder of the person's own goes, and one for a folder a tool made ([`made_by_a_tool`]) comes. A task's
//! worktree has the same exclude file, and is looked at in the same way before its work is committed.

use super::commit::BUILD_OUTPUT;
use super::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const HEADING: &str = "# Folders that tools made, and what the system and office programs leave beside your files: Workroom leaves them out of commits";

/// Why something in a folder is not in its history, and so in no task's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// A tool made it and makes it again ([`made_by_a_tool`]).
    Made,
    /// A `.gitignore` file in the folder says so.
    Rule,
    /// It is a git repository of its own.
    Repository,
}

/// Something that is left out: its path below the folder, without a `/` at the end.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Left {
    pub why: Why,
    pub path: String,
}

/// Whether `dir` is the top of a git repository, which another repository takes in only as a link to a commit. A
/// `.git` folder without what git itself asks of one is none: git then takes the files around it in as any others.
pub fn own_repository(dir: &Path) -> bool {
    let git = dir.join(".git");
    std::fs::symlink_metadata(&git).is_ok_and(|m| {
        m.is_file()
            || (m.is_dir()
                && git.join("HEAD").exists()
                && git.join("objects").is_dir()
                && git.join("refs").is_dir())
    })
}

/// The folders below `top` that a tool may have made ([`may_be_built`]), each with whether one did, and the
/// repositories. Neither a repository nor a folder a tool made is looked into, and no link is followed.
#[derive(Default)]
struct Look {
    named: Vec<(String, bool)>,
    repositories: Vec<String>,
    /// There is a `.gitignore` file, whose rules only git reads.
    rules: bool,
    /// It was stopped before it had looked everywhere.
    cut: bool,
}

impl Look {
    /// The folders a tool made, but for one whose name cannot be written as a line: git takes that one in.
    fn made(&self) -> BTreeSet<String> {
        self.named
            .iter()
            .filter(|(path, made)| *made && !path.contains('\n'))
            .map(|(path, _)| path.clone())
            .collect()
    }
}

/// Look through `top` for as long as `go_on` says so, which is asked before each entry.
fn look(top: &Path, go_on: &mut dyn FnMut() -> bool) -> Look {
    let mut found = Look::default();
    let mut open = vec![(top.to_path_buf(), String::new())];
    while let Some((at, rel)) = open.pop() {
        let Ok(read) = std::fs::read_dir(&at) else {
            continue;
        };
        for e in read.flatten() {
            if !go_on() {
                found.cut = true;
                return found;
            }
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                found.rules |= e.file_name() == ".gitignore";
                continue;
            }
            // A name that is not text cannot be written as a line, so what is below it is left to git.
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            if name == ".git" || is_clutter(&name, true) {
                continue;
            }
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if own_repository(&e.path()) {
                found.repositories.push(path);
                continue;
            }
            if may_be_built(&path) {
                let made = made_by_a_tool(&e.path());
                found.named.push((path.clone(), made));
                if made {
                    continue;
                }
            }
            open.push((e.path(), path));
        }
    }
    found
}

/// The exclude line for the one folder at `path`, with what a pattern gives a meaning to taken as it is written.
fn line_for(path: &str) -> String {
    let mut line = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[') {
            line.push('\\');
        }
        line.push(c);
    }
    line.push('/');
    line
}

/// The lines for the folders of `tree` that tools made, starting from the lines there were (`None`: there were none
/// yet). A name's general line (`node_modules/`) stands while no folder of a person's own has that name; from then on
/// each folder a tool made has a line of its own. A line for a folder that is not in this tree stays: another task's
/// copy may have it. In a `kept` history what a folder is now decides alone: the files of a tool's folder that the
/// history holds are followed by git all the same. In a git project of the person's own, a folder git holds something
/// in is the project's own. The folders tools made are given with the lines.
fn folder_lines(
    tree: &Path,
    had: Option<Vec<String>>,
    kept: bool,
) -> (Vec<String>, BTreeSet<String>) {
    let general = |name: &str| format!("{name}/");
    let mut lines = had.unwrap_or_else(|| {
        BUILD_OUTPUT
            .iter()
            .filter(|n| **n != "target")
            .map(|n| general(n))
            .collect()
    });
    let name_of = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let found = look(tree, &mut || true);
    let theirs: std::collections::HashSet<String> = found
        .named
        .iter()
        .filter(|(_, made)| !made)
        .flat_map(|(path, _)| [line_for(path), general(&name_of(path))])
        .collect();
    lines.retain(|l| !theirs.contains(l));
    let made = found.made();
    for path in &made {
        let own = line_for(path);
        if lines.contains(&own) || lines.contains(&general(&name_of(path))) {
            continue;
        }
        let tracked =
            || git(tree, &["ls-files", "-z", "--", path]).is_ok_and(|held| !held.is_empty());
        if kept || !tracked() {
            lines.push(own);
        }
    }
    // A program that was never built here: its first build is left out from the start.
    let target = line_for("target");
    let builds = ["Cargo.toml", "pom.xml", "build.sbt"]
        .iter()
        .any(|f| tree.join(f).is_file());
    if builds && !lines.contains(&target) && !tree.join("target").exists() {
        lines.push(target);
    }
    (lines, made)
}

/// Bring the exclude file (`info/exclude` in the git folder, which is never committed) up to what is in `dir`. In a
/// history Workroom keeps the file is Workroom's own and is written anew. In a repository of the person's, only lines
/// that are missing are added. Gives the folders in `dir` that tools made.
pub(crate) fn leave_out_build_output(dir: &Path) -> Result<BTreeSet<String>, String> {
    let exclude = dir.join(one_line(dir, &["rev-parse", "--git-path", "info/exclude"])?);
    let had = std::fs::read_to_string(&exclude).unwrap_or_default();
    let had_lines: Vec<String> = had
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    let (text, made) = if of_a_kept_history(dir) {
        let clutter = |l: &str| CLUTTER.contains(&l);
        let before = had_lines.iter().any(|l| clutter(l)).then(|| {
            had_lines
                .iter()
                .filter(|l| !clutter(l))
                .cloned()
                .collect::<Vec<_>>()
        });
        let (lines, made) = folder_lines(dir, before, true);
        let all: Vec<&str> = [HEADING]
            .into_iter()
            .chain(lines.iter().map(String::as_str))
            .chain(CLUTTER)
            .collect();
        (format!("{}\n", all.join("\n")), made)
    } else {
        let (lines, made) = folder_lines(dir, None, false);
        let missing: Vec<String> = lines
            .into_iter()
            .chain(CLUTTER.iter().map(|l| l.to_string()))
            .filter(|l| !had_lines.contains(l))
            .collect();
        if missing.is_empty() {
            return Ok(made);
        }
        let between = if had.is_empty() || had.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        (
            format!("{had}{between}{HEADING}\n{}\n", missing.join("\n")),
            made,
        )
    };
    if text == had {
        return Ok(made);
    }
    let said = |e: std::io::Error| format!("{}: {e}", exclude.display());
    if let Some(parent) = exclude.parent() {
        std::fs::create_dir_all(parent).map_err(said)?;
    }
    // Put in place whole: another git call may be reading it.
    let new = exclude.with_file_name("exclude.new");
    std::fs::write(&new, text).map_err(said)?;
    std::fs::rename(&new, &exclude).map_err(said)?;
    Ok(made)
}

/// Whether `dir` is a folder whose history Workroom keeps, or a task's worktree of one.
pub(crate) fn of_a_kept_history(dir: &Path) -> bool {
    is_kept(dir)
        || one_line(dir, &["rev-parse", "--git-common-dir"])
            .is_ok_and(|common| keeps_a_history(&dir.join(common)))
}

/// Stage everything in `dir` but what is left out. For a plain folder whose history Workroom keeps, and a task's
/// worktree of one, what is left out is looked at again first; one at a time, since they share the exclude file. Gives
/// the folders tools made there; nothing for a git project of the person's own.
pub(crate) fn stage_all(dir: &Path) -> Result<Option<BTreeSet<String>>, String> {
    stage_all_by(dir, &|args| git(dir, args))
}

/// [`stage_all`] with git as the caller runs it in `dir`, which may be with an index of its own.
pub(crate) fn stage_all_by(dir: &Path, git: Git) -> Result<Option<BTreeSet<String>>, String> {
    let add = || git(&["add", "-A"]).map(|_| ());
    if !of_a_kept_history(dir) {
        return add().map(|()| None);
    }
    alone(dir, || {
        let made = leave_out_build_output(dir)?;
        add().map(|()| Some(made))
    })
}

/// The folders of `made` that the history holds files in: of those, something is left out only when git does not hold
/// everything in them. Nothing when git does not answer `until` then.
pub(crate) fn wholly_held(
    dir: &Path,
    made: &BTreeSet<String>,
    until: Instant,
) -> Option<BTreeSet<String>> {
    if made.is_empty() {
        return Some(BTreeSet::new());
    }
    let mut held = ask(dir, None, until, &["--cached"])?;
    held.sort();
    let mut whole = BTreeSet::new();
    for folder in made {
        let below = format!("{folder}/");
        let at = held.partition_point(|h| *h < below);
        if !held.get(at).is_some_and(|h| h.starts_with(&below)) {
            continue;
        }
        // No rule is given, so this is every file git does not hold.
        let others = [
            "--others",
            "--directory",
            "--no-empty-directory",
            "--",
            folder,
        ];
        let new = ask(dir, None, until, &others)?;
        let clutter = |path: &String| {
            let name = path.trim_end_matches('/');
            is_clutter(name.rsplit('/').next().unwrap_or(name), path.ends_with('/'))
        };
        if new.iter().all(clutter) {
            whole.insert(folder.clone());
        }
    }
    Some(whole)
}

/// What [`left_out_of`] found.
#[derive(Debug, PartialEq, Eq)]
pub struct LeftNow {
    pub left: Vec<Left>,
    /// The time was over before it had looked everywhere: there may be more.
    pub cut: bool,
}

/// What the next save of the kept `folder` leaves out, sorted, but for what the system and office programs leave beside
/// the files ([`CLUTTER`]). A folder that is left out whole is one entry. It only reads, and holds nothing another
/// command waits for, so a task starts and work is kept while it looks; it stops once the time `within` is over.
pub fn left_out_of(folder: &Path, within: Duration) -> Result<LeftNow, String> {
    let until = Instant::now() + within;
    left_now(folder, until, &mut || Instant::now() < until)
}

/// [`left_out_of`], looking through the folders for as long as `go_on` says so, and asking git until `until`.
pub(crate) fn left_now(
    folder: &Path,
    until: Instant,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<LeftNow, String> {
    std::fs::read_dir(folder).map_err(|e| format!("{} cannot be read: {e}", folder.display()))?;
    let found = look(folder, go_on);
    let mut cut = found.cut;
    let made = found.made();
    // A folder the history holds everything in has nothing that is left out. Asked also when the look took all the time.
    let a_moment = until.max(Instant::now() + Duration::from_secs(1));
    let whole = wholly_held(folder, &made, a_moment).unwrap_or_else(|| {
        cut = true;
        BTreeSet::new()
    });
    let mut ignored: Vec<String> = made.difference(&whole).cloned().collect();
    if found.rules && !cut {
        match in_a_scratch_folder(|beside| left_by_the_rules(folder, None, beside, &made, until)) {
            Some(all) => {
                // Where the history holds a file in a tool's folder, git names what else is in it piece by piece: the
                // folder is named instead. One that is in a folder the rules leave out is left out with that.
                let inside = |path: &str, of: &dyn Fn(&str) -> bool| {
                    path.match_indices('/').any(|(i, _)| of(&path[..i]))
                };
                let by_rule: BTreeSet<String> = all
                    .into_iter()
                    .filter(|p| !made.contains(p) && !inside(p, &|up| made.contains(up)))
                    .collect();
                ignored.retain(|p| !inside(p, &|up| by_rule.contains(up)));
                ignored.extend(by_rule);
            }
            None => cut = true,
        }
    }
    Ok(LeftNow {
        left: sort_out(folder, found.repositories, &made, ignored),
        cut,
    })
}

/// `made` are the folders of `folder` that tools made, `ignored` the paths git leaves out.
fn sort_out(
    folder: &Path,
    repositories: Vec<String>,
    made: &BTreeSet<String>,
    ignored: Vec<String>,
) -> Vec<Left> {
    let repositories: BTreeSet<String> = repositories.into_iter().collect();
    let mut out: BTreeSet<Left> = repositories
        .iter()
        .map(|path| Left {
            why: Why::Repository,
            path: path.clone(),
        })
        .collect();
    for path in ignored {
        let name = path.rsplit('/').next().unwrap_or(&path);
        let dir = std::fs::symlink_metadata(folder.join(&path)).is_ok_and(|m| m.is_dir());
        if is_clutter(name, dir) || repositories.contains(&path) {
            continue;
        }
        let why = if made.contains(&path) {
            Why::Made
        } else {
            Why::Rule
        };
        out.insert(Left { why, path });
    }
    out.into_iter().collect()
}

/// What a plain folder's first save would take in, by git itself: for a folder with `.gitignore` files of its own,
/// whose rules only git reads.
pub struct TakenIn {
    /// Each file's path below the folder.
    pub files: Vec<String>,
    pub left: Vec<Left>,
}

/// Ask git what a history of `folder` would take in, with an empty repository beside the system's other temporary
/// files; nothing is written into the folder. Nothing when there is no whole answer `within` that time.
pub fn taken_in(folder: &Path, within: Duration) -> Option<TakenIn> {
    let until = Instant::now() + within;
    let found = look(folder, &mut || Instant::now() < until);
    if found.cut {
        return None;
    }
    let made = found.made();
    in_a_scratch_folder(|beside| {
        let empty = beside.join("empty.git");
        std::fs::create_dir(&empty).ok()?;
        git(&empty, &["init", "-q", "--bare", "."]).ok()?;
        let ignored = left_by_the_rules(folder, Some(&empty), beside, &made, until)?;
        let files = by_the_rules(folder, Some(&empty), beside, until, &[])?;
        Some(TakenIn {
            // A repository inside is named with a `/` at its end.
            files: files.into_iter().filter(|f| !f.ends_with('/')).collect(),
            left: sort_out(folder, found.repositories, &made, ignored),
        })
    })
}

/// Do `work` with an empty folder beside the system's other temporary files, which is gone after it.
fn in_a_scratch_folder<T>(work: impl FnOnce(&Path) -> Option<T>) -> Option<T> {
    static NTH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nth = NTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let beside = std::env::temp_dir().join(format!("workroom-look-{}-{nth}", std::process::id()));
    std::fs::create_dir(&beside).ok()?;
    let answer = work(&beside);
    let _ = std::fs::remove_dir_all(&beside);
    answer
}

/// What git leaves out of `folder` by the folder's own `.gitignore` files, with the folders in `made` and [`CLUTTER`]
/// left out as well. The lines are put in `beside`, never in an exclude file that others read.
fn left_by_the_rules(
    folder: &Path,
    git_dir: Option<&Path>,
    beside: &Path,
    made: &BTreeSet<String>,
    until: Instant,
) -> Option<Vec<String>> {
    let lines: Vec<String> = made
        .iter()
        .map(|path| line_for(path))
        .chain(CLUTTER.iter().map(|l| l.to_string()))
        .collect();
    std::fs::write(beside.join("lines"), lines.join("\n")).ok()?;
    let listed = by_the_rules(
        folder,
        git_dir,
        beside,
        until,
        &["--ignored", "--directory"],
    )?;
    Some(only_ruled_out(
        listed
            .iter()
            .map(|p| p.trim_end_matches('/').to_string())
            .collect(),
    ))
}

/// Files git does not hold, by the lines [`left_by_the_rules`] put in `beside` and the folder's own `.gitignore` files.
fn by_the_rules(
    folder: &Path,
    git_dir: Option<&Path>,
    beside: &Path,
    until: Instant,
    options: &[&str],
) -> Option<Vec<String>> {
    let lines = format!("--exclude-from={}", beside.join("lines").display());
    let mut args = vec!["--others", "--exclude-per-directory=.gitignore", &lines];
    args.extend(options);
    ask(folder, git_dir, until, &args)
}

/// The paths `git ls-files` names in `folder` with these options, by the repository at `git_dir` (the folder's own when
/// none is given). Nothing when it fails or is not done `until` then.
fn ask(
    folder: &Path,
    git_dir: Option<&Path>,
    until: Instant,
    options: &[&str],
) -> Option<Vec<String>> {
    const MOST: u64 = 128 << 20;
    // With no time left it is not asked at all: on a busy machine it may have answered before it is looked at.
    if Instant::now() >= until {
        return None;
    }
    let mut args = vec!["ls-files", "-z"];
    args.extend(options);
    let mut asked = command(folder, &args);
    if let Some(git_dir) = git_dir {
        asked.env("GIT_DIR", git_dir).env("GIT_WORK_TREE", folder);
    }
    let mut child = asked
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let out = Drain::start(child.stdout.take(), MOST);
    let left = until.saturating_duration_since(Instant::now());
    let ended = wait_bounded(&mut child, left, None, |c| {
        let _ = c.kill();
    });
    let ended = matches!(ended, Ok(Waited::Ended(s)) if s.success());
    let text = out.text(Duration::from_secs(1));
    (ended && (text.len() as u64) < MOST).then(|| split_names(&text))
}

/// Git names a folder that no rule leaves out as well when all that is in it is left out: only what the rules
/// themselves leave out is taken.
pub(crate) fn only_ruled_out(listed: Vec<String>) -> Vec<String> {
    let listed: BTreeSet<String> = listed.into_iter().filter(|p| !p.is_empty()).collect();
    let around: BTreeSet<&str> = listed
        .iter()
        .flat_map(|p| p.match_indices('/').map(|(i, _)| &p[..i]))
        .collect();
    listed
        .iter()
        .filter(|p| !around.contains(p.as_str()))
        .cloned()
        .collect()
}
