//! Files two sides changed, in a merge that is in progress: which they are, each side's version, and which of them are
//! settled.
//!
//! Git marks both sides only in text. Of any other file (a document, a picture), and of one a side removed, it leaves
//! one version in the folder, with nothing in it that says so. What says it is git's index, which keeps the file's
//! versions until it is settled there. So a file that cannot be marked is settled only when the index says so, and
//! nothing but [`accept`] and [`settle`] says it: neither what the file looks like, nor that a turn ended. The index
//! lies in git's own folder, so this holds over a restart. `git mergetool` works from the same three versions.
//!
//! A text the agent combined is taken with [`accept`] too, where the merge has to wait for another file: without that
//! the index would still name it, and nothing would tell it from one nobody has looked at.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// How much of a file git looks at to tell whether it is text (`buffer_is_binary`).
const LOOKED_AT: usize = 8000;

/// A file as one side has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    mode: String,
    /// What git keeps its content as.
    pub object: String,
}

impl Version {
    /// A plain file, not a link or a repository in the folder.
    pub fn is_plain(&self) -> bool {
        self.mode.starts_with("100")
    }

    /// How git has it: "100644" a plain file, "100755" one that can be started.
    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// A folder, which [`version_at`] also finds.
    pub fn is_folder(&self) -> bool {
        self.mode == "040000"
    }

    /// A plain file's version by its `object`, kept elsewhere; none for what is no object's full name.
    pub fn kept_as(object: &str) -> Option<Version> {
        (matches!(object.len(), 40 | 64) && object.bytes().all(|b| b.is_ascii_hexdigit())).then(
            || Version {
                mode: "100644".into(),
                object: object.into(),
            },
        )
    }
}

/// Keep what is in the folder for `file` in the repository, in no commit: a ref of its own, in no branch, holds it.
pub fn keep_written(dir: &Path, file: &str) -> Result<Version, String> {
    let object = one_line(dir, &["hash-object", "-w", "--", file])?;
    let v = Version::kept_as(&object).ok_or("git gave no name for it")?;
    git(
        dir,
        &[
            "update-ref",
            &format!("refs/workroom/written/{object}"),
            &object,
        ],
    )?;
    Ok(v)
}

/// Where a version comes from: what both sides started from, the folder the merge is made in, or what comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Start,
    Here,
    Incoming,
}

/// A file the two sides of a merge in progress do not agree on. A side that has none removed it, or never had it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub file: String,
    pub start: Option<Version>,
    pub here: Option<Version>,
    pub incoming: Option<Version>,
    /// Git marks the two sides in it, line by line.
    pub marks: bool,
}

impl Clash {
    pub fn side(&self, side: Side) -> Option<&Version> {
        match side {
            Side::Start => self.start.as_ref(),
            Side::Here => self.here.as_ref(),
            Side::Incoming => self.incoming.as_ref(),
        }
    }

    /// Both sides have the file: the two can be combined. Otherwise one removed what the other changed.
    pub fn both_have_it(&self) -> bool {
        self.here.is_some() && self.incoming.is_some()
    }

    /// Only one side ever had a file of this name, or neither has it now (both gave a file another name): there is no
    /// second version to choose.
    fn is_alone(&self) -> bool {
        let sides = usize::from(self.here.is_some()) + usize::from(self.incoming.is_some());
        sides == usize::from(self.start.is_none())
    }
}

/// Whether the file has both sides of a merge marked in it.
pub fn has_marks(path: &Path) -> bool {
    let Ok(text) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&text[..text.len().min(8 << 20)]).into_owned();
    text.lines().any(|l| l.starts_with("<<<<<<< "))
        && text.lines().any(|l| l.starts_with(">>>>>>> "))
}

/// The lines of a text that look like the marks git puts in.
fn mark_lines(text: &[u8]) -> BTreeSet<String> {
    String::from_utf8_lossy(text)
        .lines()
        .filter(|l| {
            *l == "======="
                || ["<<<<<<< ", "||||||| ", ">>>>>>> "]
                    .iter()
                    .any(|m| l.starts_with(m))
        })
        .map(str::to_string)
        .collect()
}

/// Whether the folder's file still has a mark of the merge: both sides marked, or a single line left of them. A single
/// line that one of the two versions has itself (a heading underlined with seven `=`) is the file's own.
fn holds_a_mark(dir: &Path, c: &Clash) -> Result<bool, String> {
    let path = dir.join(&c.file);
    if has_marks(&path) {
        return Ok(true);
    }
    if !c.marks && !c.is_alone() {
        return Ok(false);
    }
    let mut left = std::fs::read(&path).map_or_else(|_| BTreeSet::new(), |t| mark_lines(&t));
    for v in [&c.here, &c.incoming].into_iter().flatten() {
        if left.is_empty() {
            break;
        }
        let own = mark_lines(&read(dir, v, 8 << 20)?.0);
        left.retain(|l| !own.contains(l));
    }
    Ok(!left.is_empty())
}

/// While a merge is in progress in `dir`: the files not settled that still have a line of the marks git put in.
pub fn still_marked(dir: &Path) -> Result<Vec<String>, String> {
    if merge_head(dir).is_none() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for c in clashes(dir)? {
        if holds_a_mark(dir, &c)? {
            out.push(c.file);
        }
    }
    Ok(out)
}

/// The files not settled that git marked, so that a change in the folder is how they are combined: all that are not in
/// [`unsettled`].
pub fn marked_by_git(dir: &Path) -> Result<Vec<Clash>, String> {
    let mut out = clashes(dir)?;
    out.retain(|c| c.marks || c.is_alone());
    Ok(out)
}

/// The files not settled in the merge in progress in `dir`, by name.
pub fn clashes(dir: &Path) -> Result<Vec<Clash>, String> {
    let listed = git(dir, &["ls-files", "-u", "-z"])?;
    let mut found: BTreeMap<String, Clash> = BTreeMap::new();
    for entry in listed.split('\0').filter(|e| !e.is_empty()) {
        let Some((meta, file)) = entry.split_once('\t') else {
            continue;
        };
        let words: Vec<&str> = meta.split(' ').collect();
        let [mode, object, stage] = words[..] else {
            continue;
        };
        let version = Some(Version {
            mode: mode.into(),
            object: object.into(),
        });
        let c = found.entry(file.to_string()).or_insert_with(|| Clash {
            file: file.to_string(),
            start: None,
            here: None,
            incoming: None,
            marks: false,
        });
        match stage {
            "1" => c.start = version,
            "2" => c.here = version,
            _ => c.incoming = version,
        }
    }
    let mut out: Vec<Clash> = found.into_values().collect();
    for c in &mut out {
        c.marks = can_be_marked(dir, c)?;
    }
    Ok(out)
}

/// The files not settled that have no marks to say so. An agent or a person has to look at each.
pub fn unsettled(dir: &Path) -> Result<Vec<Clash>, String> {
    let mut out = clashes(dir)?;
    out.retain(|c| !c.marks && !c.is_alone());
    Ok(out)
}

/// Whether git joins this file by its lines, as it decides that itself: text on every side, and not named otherwise
/// in the project's attributes.
fn can_be_marked(dir: &Path, c: &Clash) -> Result<bool, String> {
    let sides: Vec<&Version> = [&c.start, &c.here, &c.incoming]
        .into_iter()
        .flatten()
        .collect();
    if !c.both_have_it() || !sides.iter().all(|v| v.is_plain()) {
        return Ok(false);
    }
    let said = git(dir, &["check-attr", "-z", "merge", "--", &c.file])?;
    if !matches!(
        said.split('\0').nth(2),
        Some("unspecified" | "set" | "text")
    ) {
        return Ok(false);
    }
    for v in sides {
        if read(dir, v, LOOKED_AT)?.0.contains(&0) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The first `max` bytes of a version, and whether there are more.
pub fn read(dir: &Path, v: &Version, max: usize) -> Result<(Vec<u8>, bool), String> {
    use std::io::Read;
    let mut child = command(dir, &["cat-file", "blob", &v.object])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let mut out = Vec::new();
    let got = match child.stdout.take() {
        Some(from) => from.take(max as u64 + 1).read_to_end(&mut out),
        None => Ok(0),
    };
    let cut = out.len() > max;
    if cut {
        let _ = child.kill();
    }
    let ended = child.wait();
    got.map_err(|e| format!("a version could not be read: {e}"))?;
    if !cut && !ended.is_ok_and(|s| s.success()) {
        return Err("a version could not be read from the history".into());
    }
    out.truncate(max);
    Ok((out, cut))
}

/// Read many versions in one go: `each` gets the number of each in turn and what is in it, or none for one that is
/// larger than `max` or not there.
pub fn read_each(
    dir: &Path,
    versions: &[&Version],
    max: usize,
    mut each: impl FnMut(usize, Option<&[u8]>),
) -> Result<(), String> {
    use std::io::{BufRead, Read, Write};
    if versions.is_empty() {
        return Ok(());
    }
    let failed = |e: std::io::Error| format!("the versions could not be read: {e}");
    let mut child = command(dir, &["cat-file", "--batch"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let (Some(mut ask), Some(answers)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("git could not be asked".into());
    };
    let names: String = versions.iter().map(|v| format!("{}\n", v.object)).collect();
    let mut answers = std::io::BufReader::new(answers);
    let mut read = || -> std::io::Result<()> {
        for n in 0..versions.len() {
            let mut head = String::new();
            answers.read_line(&mut head)?;
            // NAME blob SIZE, then the bytes and a line's end; or NAME missing.
            let words: Vec<&str> = head.trim_end().split(' ').collect();
            let Some(size) = words.get(2).and_then(|s| s.parse::<u64>().ok()) else {
                if words.len() < 2 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                each(n, None);
                continue;
            };
            let mut content = answers.by_ref().take(size + 1);
            if words[1] != "blob" || size > max as u64 {
                std::io::copy(&mut content, &mut std::io::sink())?;
                each(n, None);
                continue;
            }
            let mut bytes = Vec::new();
            content.read_to_end(&mut bytes)?;
            if bytes.len() as u64 != size + 1 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            each(n, Some(&bytes[..size as usize]));
        }
        Ok(())
    };
    // Asked on a thread of its own: git answers while it is still being asked, and would wait for a reader.
    let done = std::thread::scope(|s| {
        s.spawn(move || ask.write_all(names.as_bytes()));
        let done = read();
        if done.is_err() {
            let _ = child.kill();
        }
        done
    });
    let _ = child.wait();
    done.map_err(failed)
}

/// Write a version whole as a new file at `to`, without holding it in memory.
pub fn write_version(dir: &Path, v: &Version, to: &Path) -> Result<(), String> {
    let file = std::fs::File::create(to)
        .map_err(|e| format!("{} could not be written: {e}", to.display()))?;
    let ended = command(dir, &["cat-file", "blob", &v.object])
        .stdout(file)
        .stderr(std::process::Stdio::null())
        .status();
    if ended.is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(format!("{} could not be written", to.display()))
    }
}

/// A file as a commit has it.
pub fn version_at(dir: &Path, commit: &str, file: &str) -> Option<Version> {
    if file.is_empty() || file.starts_with('/') || commit.starts_with('-') {
        return None;
    }
    let listed = git(dir, &["ls-tree", "-z", "--full-tree", commit, "--", file]).ok()?;
    let (meta, named) = listed.split('\0').next()?.split_once('\t')?;
    let words: Vec<&str> = meta.split(' ').collect();
    match words[..] {
        [mode, _, object] if named == file => Some(Version {
            mode: mode.into(),
            object: object.into(),
        }),
        _ => None,
    }
}

/// A file that is there at one commit, and was not, or was another, at an earlier one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Came {
    pub file: String,
    pub was: Option<Version>,
    pub now: Version,
}

/// The plain files that came or changed between two commits, new ones first. A file with a new name is a new one.
pub fn came(dir: &Path, from: &str, to: &str) -> Result<Vec<Came>, String> {
    let listed = git(
        dir,
        &[
            "diff-tree",
            "-r",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-abbrev",
            "--diff-filter=AM",
            from,
            to,
        ],
    )?;
    let mut out = Vec::new();
    let mut parts = listed.split('\0');
    while let (Some(meta), Some(file)) = (parts.next(), parts.next()) {
        let words: Vec<&str> = meta.trim_start_matches(':').split(' ').collect();
        let [old_mode, mode, old, now, _] = words[..] else {
            continue;
        };
        let version = |mode: &str, object: &str| Version {
            mode: mode.into(),
            object: object.into(),
        };
        let came = Came {
            file: file.into(),
            was: (old_mode != "000000").then(|| version(old_mode, old)),
            now: version(mode, now),
        };
        if came.now.is_plain() {
            out.push(came);
        }
    }
    out.sort_by_key(|c| c.was.is_some());
    Ok(out)
}

/// Whether what is in the folder is a new version made of the two: a plain file that is neither side's, nor the one
/// both started from.
pub fn is_combined(dir: &Path, c: &Clash) -> bool {
    std::fs::symlink_metadata(dir.join(&c.file)).is_ok_and(|m| m.is_file())
        && one_line(dir, &["hash-object", "--", &c.file]).is_ok_and(|now| {
            ![&c.start, &c.here, &c.incoming]
                .into_iter()
                .flatten()
                .any(|v| v.object == now)
        })
}

/// Take what is in the folder for the file as what the two became: it is settled.
pub fn accept(dir: &Path, file: &str) -> Result<(), String> {
    git(dir, &["add", "-A", "--", file]).map(|_| ())
}

/// Put one version of a file in the folder, or remove the file, and with that settle it. `-u`: the index knows the file it
/// wrote, or git would take it for an edit of the person's and not take the merge back over it.
pub(crate) fn put(dir: &Path, file: &str, version: Option<&Version>) -> Result<(), String> {
    let Some(v) = version else {
        git(dir, &["update-index", "--force-remove", "--", file])?;
        return match std::fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{file} could not be removed: {e}"))
            }
            _ => Ok(()),
        };
    };
    let entry = format!("{},{},{file}", v.mode, v.object);
    git(
        dir,
        &["update-index", "--add", "--replace", "--cacheinfo", &entry],
    )?;
    git(dir, &["checkout-index", "-f", "-u", "--", file]).map(|_| ())
}

/// Settle one file both sides changed, in the merge in progress, as the person chose. `mine` is the side whose version
/// is [`Choice::Mine`]; the other is the agent's. Gives the name of the second version where both are kept.
pub(crate) fn settle_as(
    dir: &Path,
    file: &str,
    choice: &Choice,
    mine: Side,
) -> Result<Option<String>, String> {
    let all = clashes(dir)?;
    let c = all
        .iter()
        .find(|c| c.file == file)
        .ok_or_else(|| format!("{file} is settled already"))?;
    let agents = match mine {
        Side::Incoming => Side::Here,
        _ => Side::Incoming,
    };
    let (mine, agents) = (c.side(mine), c.side(agents));
    let mut second = None;
    let kept = match choice {
        Choice::Mine => mine,
        Choice::Agents => agents,
        Choice::Both(named) => {
            if let (Some(_), Some(theirs)) = (mine, agents) {
                if theirs.mode == "160000" {
                    return Err(format!(
                        "{file} is a repository of its own, so only one version of it can be kept"
                    ));
                }
                let name = beside(dir, file, named);
                put(dir, &name, Some(theirs))?;
                second = Some(name);
            }
            mine.or(agents)
        }
    };
    put(dir, file, kept)?;
    Ok(second)
}

/// Settle a file of a task's update from the project as the person chose: [`Choice::Mine`] is what the project has,
/// [`Choice::Agents`] the task's own version.
pub fn settle_update(dir: &Path, file: &str, choice: &Choice) -> Result<Option<String>, String> {
    settle_as(dir, file, choice, Side::Incoming)
}

/// Settle a file of a task's update that one side removed as removed: what the other side changed in it is elsewhere.
pub fn settle_removed(dir: &Path, file: &str) -> Result<(), String> {
    put(dir, file, None)
}

/// Settle the files of a merge in progress that have no second version ([`Clash::is_alone`]): where both sides gave a
/// file another name, each new name gets its own side's version, whole. Git gives a file that is not text the same
/// content under both names, and the other side's would be gone. One that has marks is left as it is, unless
/// `marked_too`. Says whether there was any.
pub(crate) fn settle_alone(dir: &Path, marked_too: bool) -> Result<bool, String> {
    if merge_head(dir).is_none() {
        return Ok(false);
    }
    let mut any = false;
    for c in clashes(dir)?.iter().filter(|c| c.is_alone()) {
        if !marked_too && has_marks(&dir.join(&c.file)) {
            continue;
        }
        let own = match (&c.here, &c.incoming) {
            (Some(v), _) => Some(version_at(dir, "HEAD", &c.file).unwrap_or(v.clone())),
            (_, Some(v)) => Some(version_at(dir, "MERGE_HEAD", &c.file).unwrap_or(v.clone())),
            _ => None,
        };
        put(dir, &c.file, own.as_ref())?;
        any = true;
    }
    Ok(any)
}

/// While a merge is in progress: put a file back as the merge has it, and one that is not settled as not settled. The
/// last commit's version would be this side's alone, and the other side's change would be gone. False when the merge
/// has no such file.
pub(super) fn as_merged(dir: &Path, file: &str) -> Result<bool, String> {
    let all = clashes(dir)?;
    let Some(c) = all.iter().find(|c| c.file == file) else {
        if git(dir, &["ls-files", "-z", "--", file])?.is_empty() {
            return Ok(false);
        }
        git(dir, &["checkout-index", "-f", "--", file])?;
        return Ok(true);
    };
    if c.marks {
        git(dir, &["checkout", "-q", "--merge", "--", file])?;
    } else {
        let stage = if c.here.is_some() { "2" } else { "3" };
        let stage = format!("--stage={stage}");
        git(dir, &["checkout-index", "-f", &stage, "--", file])?;
    }
    Ok(true)
}

/// A commit that changed a file, as the project's own line has it: what a finished task brought is one such commit.
#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub commit: String,
    /// It joined two lines of work.
    pub joined: bool,
    pub email: String,
    pub message: String,
}

/// The changes to `file` between two commits, newest first.
pub fn changes_to(dir: &Path, from: &str, to: &str, file: &str) -> Result<Vec<Change>, String> {
    let out = git(
        dir,
        &[
            "log",
            "--first-parent",
            "-z",
            "--format=%H%x1f%P%x1f%ae%x1f%B",
            &format!("{from}..{to}"),
            "--",
            file,
        ],
    )?;
    Ok(out
        .split('\0')
        .filter_map(|c| {
            let parts: Vec<&str> = c.trim_start().splitn(4, '\u{1f}').collect();
            let [commit, parents, email, message] = parts[..] else {
                return None;
            };
            Some(Change {
                commit: commit.into(),
                joined: parents.contains(' '),
                email: email.into(),
                message: message.trim().into(),
            })
        })
        .collect())
}

/// The commits of a line of work since `from`, newest first, without those of the work it joined: each with whether it
/// joined two.
pub fn line_of_work(dir: &Path, from: &str, to: &str) -> Result<Vec<(String, bool)>, String> {
    let range = format!("{from}..{to}");
    let out = git(dir, &["log", "--first-parent", "--format=%H %P", &range])?;
    Ok(out
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(commit, parents)| (commit.into(), parents.contains(' ')))
        .collect())
}

/// The commit two lines of work parted at.
pub fn parted_at(dir: &Path, a: &str, b: &str) -> Option<String> {
    one_line(dir, &["merge-base", a, b])
        .ok()
        .filter(|s| !s.is_empty())
}

/// Whether a commit's mail address is the one the person's own commits in `repo` carry. Not known, it is not theirs.
pub fn is_the_persons(repo: &Path, email: &str) -> bool {
    let theirs = person_identity(repo).1;
    theirs != EMAIL && theirs.eq_ignore_ascii_case(email)
}
