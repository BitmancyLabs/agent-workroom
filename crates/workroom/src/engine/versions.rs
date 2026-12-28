//! Two versions of one file that git cannot mark in the file itself: a document, a spreadsheet, a picture, or a file
//! one side removed and the other changed. Git leaves one of them in the folder and says so nowhere the agent or the
//! person looks, so without this the other version was gone at the end of the agent's turn.
//!
//! - **What is not settled is read from git each time** (`worktree::unsettled`), never kept beside it: it holds over a
//!   restart, and no commit is made while there is any (`worktree::commit_work`).
//! - **The agent gets each version as a file** ([`Engine::put_versions`]): the task's, the project's and the one both
//!   started from, read-only and outside its work copy, as `git mergetool` hands them to a program. For a .docx or
//!   .xlsx it is told what each side changed. The files are gone once all is settled.
//! - **It is settled by the agent** only with a new file made of the two in a turn that ended well ([`counts`]).
//!   Otherwise **the person chooses** ([`Engine::settle_versions`]): one, the other, or both, the second beside the
//!   first with whose it is in its name, as Dropbox names a conflicted copy. It is the choice a plain folder's Finish
//!   asks for (`kept.rs`), with the same words here.
//! - **A file that one side took apart** (split, renamed, put into another) while the other changed it is the agent's to
//!   settle too: the change belongs in the files its text went to (`moved.rs`). Where none are found it was removed, and
//!   the person is asked at once; they can have the agent look all the same.
//! - **A version that was not kept can be fetched** from the line in the conversation that says so
//!   ([`Engine::version_file`]), as Excel lets one open an unmerged copy, but for as long as the history has it.

use std::collections::{BTreeMap, BTreeSet};

use base64ct::{Base64, Encoding};
use worktree::{Choice, Clash, Side, Version};

use super::combining::Told;
use super::*;

/// The folder the versions are in, below `shares::SHARE_ROOT`.
pub(super) const SHOWN_AS: &str = "both-versions";
/// How the outcome of a turn that left a file to choose starts; the page knows it by these words too.
pub(super) const WAITS: &str = "Two versions wait for your choice";
/// The largest version read for what changed in it, and the largest given to the page.
const MAX_READ: usize = 32 << 20;
const MAX_GIVEN: usize = 256 << 20;
/// How many changes of one side are told, and how long each is.
const TOLD: usize = 40;
const TOLD_LONG: usize = 300;

/// Who changed a file in the project since the task began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Who {
    You,
    /// Another task, by its title.
    Task(String),
    /// Not known, or more than one.
    Newer,
}

fn quoted(title: &str) -> String {
    format!("\u{201c}{title}\u{201d}")
}

impl Who {
    /// That they changed these files, to go on from after a capital or a comma.
    fn changed(&self, files: &str) -> String {
        match self {
            Who::You => format!("you changed {files} too"),
            Who::Task(t) => format!("the task {} changed {files} too", quoted(t)),
            Who::Newer => format!("the project has a newer version of {files}"),
        }
    }

    /// That they removed `file`, a name or "this file".
    fn removed(&self, file: &str) -> String {
        match self {
            Who::You => format!("you removed {file}"),
            Who::Task(t) => format!("the task {} removed {file}", quoted(t)),
            Who::Newer => format!("{file} is no longer in the project"),
        }
    }

    /// The project's version, by whose it is.
    fn version(&self) -> String {
        match self {
            Who::You => "your version".into(),
            Who::Task(t) => format!("the version from the task {}", quoted(t)),
            Who::Newer => "the newer version".into(),
        }
    }

    /// The task's own version, next to that one.
    fn ours(&self) -> &'static str {
        match self {
            Who::You => "the agent's version",
            _ => "this task's version",
        }
    }

    /// The project's version in the name of a file the agent reads.
    fn label(&self) -> String {
        match self {
            Who::You => "the person's version".into(),
            Who::Task(t) => format!("from the task {}", in_a_name(t)),
            Who::Newer => "a newer version".into(),
        }
    }

    /// The task's version in the name of the second file, where the person keeps both.
    fn copy_label(&self, title: &str) -> String {
        match self {
            Who::You => "agent's version".into(),
            _ => format!("from {}", in_a_name(title)),
        }
    }
}

/// A task's title as part of a file's name, on any system the file may be copied to.
fn in_a_name(title: &str) -> String {
    let plain: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let short = subject_line(&words, 60);
    let short = short.trim_end_matches(['.', ' ']);
    if short.is_empty() {
        "another task".into()
    } else {
        short.into()
    }
}

fn first_big(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Names in words: "a, b and c".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// That the person has to choose a version of these files, as a sentence without its end.
pub(super) fn waits_words<S: AsRef<str>>(files: &[S]) -> String {
    let files: Vec<&str> = files.iter().map(AsRef::as_ref).collect();
    format!("{WAITS}: {}", listed(&files))
}

/// Who else changed these files, as a sentence without its end.
fn changed_words(files: &[(String, Who)]) -> String {
    let mut by: Vec<(&Who, Vec<&str>)> = Vec::new();
    for (file, who) in files {
        match by.iter_mut().find(|(w, _)| *w == who) {
            Some((_, names)) => names.push(file),
            None => by.push((who, vec![file])),
        }
    }
    let all: Vec<String> = by.iter().map(|(w, n)| w.changed(&listed(n))).collect();
    first_big(&all.join(", and "))
}

/// What was done to these files in the project, changed or removed, as a sentence without its end.
fn done_words(two: &[TwoVersions]) -> String {
    let (removed, changed): (Vec<_>, Vec<_>) = two.iter().partition(|t| t.theirs.is_none());
    let changed: Vec<(String, Who)> = changed
        .into_iter()
        .map(|t| (t.file.clone(), t.who.clone()))
        .collect();
    let removed: Vec<String> = removed.iter().map(|t| t.who.removed(&t.file)).collect();
    let removed = removed.join(", and ");
    match (changed.is_empty(), removed.is_empty()) {
        (_, true) => changed_words(&changed),
        (true, _) => first_big(&removed),
        _ => format!("{}, and {removed}", changed_words(&changed)),
    }
}

/// What the agent does about the files of an update, for the line that says so.
pub(super) struct Doing {
    /// What was found of their text, as sentences.
    pub found: String,
    pub does: &'static str,
    pub to_do: &'static str,
    pub now: &'static str,
}

/// `files`: all it is asked about, those in `open` and those that are marked.
pub(super) fn doing(files: &[String], open: &[TwoVersions]) -> Doing {
    let found: Vec<String> = open.iter().filter_map(TwoVersions::went_words).collect();
    let found = match found.is_empty() {
        true => String::new(),
        false => format!("{}. ", found.join(". ")),
    };
    let only = |of: fn(&TwoVersions) -> bool| {
        files
            .iter()
            .all(|f| open.iter().any(|t| t.file == *f && of(t)))
    };
    let (does, to_do, now) = if only(TwoVersions::can_be_looked_for) {
        (
            "looks where the change belongs",
            "look where the change belongs",
            "looking where the change belongs",
        )
    } else if only(|t| t.moved.went.is_some()) {
        (
            "brings the change over to it",
            "bring the change over to it",
            "bringing the change over to it",
        )
    } else {
        (
            "combines the two versions",
            "combine the two versions",
            "combining the two versions",
        )
    };
    Doing {
        found,
        does,
        to_do,
        now,
    }
}

/// Where a task's work and the project meet: the commit each side is at, and the one they parted at.
pub(super) struct Meeting {
    /// A folder git answers in for both.
    pub(super) dir: PathBuf,
    project: Value,
    task_id: i64,
    title: String,
    pub(super) start: String,
    pub(super) theirs: String,
    pub(super) ours: String,
    pub(super) read: moved::Read,
}

/// The versions of one file, and who changed the project's.
#[derive(Clone, Debug)]
pub(super) struct TwoVersions {
    pub file: String,
    pub who: Who,
    pub(super) start: Option<Version>,
    pub(super) ours: Option<Version>,
    pub(super) theirs: Option<Version>,
    /// Where its text went, when one side took it apart.
    pub(super) moved: moved::Moved,
}

impl TwoVersions {
    pub(super) fn both_have_it(&self) -> bool {
        self.ours.is_some() && self.theirs.is_some()
    }

    /// Its agent can settle it: make one file of the two, or bring the change over to where the text went.
    pub(super) fn for_the_agent(&self) -> bool {
        self.both_have_it() || self.moved.went.is_some()
    }

    /// One side removed it, and its text was found nowhere: the agent can look, if the person wants that.
    pub(super) fn can_be_looked_for(&self) -> bool {
        !self.for_the_agent() && self.moved.has_text
    }

    /// Whose change it is that has to come over to the files the text of `file` went to.
    fn change_words(&self) -> String {
        match (self.moved_ours(), &self.who) {
            (false, _) => format!("This task's change to {}", self.file),
            (true, Who::You) => format!("Your change to {}", self.file),
            (true, Who::Task(t)) => {
                format!("The change from the task {} to {}", quoted(t), self.file)
            }
            (true, Who::Newer) => format!("The newer change to {}", self.file),
        }
    }

    /// It was this task that took the file apart or removed it, and the project that changed it.
    pub(super) fn moved_ours(&self) -> bool {
        match &self.moved.went {
            Some(w) => w.ours,
            None => self.ours.is_none(),
        }
    }

    /// Where its text is now, as a sentence without its end.
    fn went_words(&self) -> Option<String> {
        let went = self.moved.went.as_ref()?;
        let part = if self.both_have_it() {
            "Part of the text"
        } else {
            "The text"
        };
        Some(format!(
            "{part} of {} is now in {}",
            self.file,
            names(&went.files)
        ))
    }
}

fn names(files: &[String]) -> String {
    listed(&files.iter().map(String::as_str).collect::<Vec<_>>())
}

/// A version to be fetched later, as a line of the conversation has it.
fn to_get(says: String, name: String, v: &Version) -> Value {
    json!({"says": says, "name": name, "object": v.object})
}

/// What a version changed since `start`, in lines a person reads: a document's paragraphs, a spreadsheet's cells
/// (their values, not their formulas or their look). None when that cannot be read.
fn changes(file: &str, start: &[u8], now: &[u8]) -> Option<Vec<String>> {
    let (a, b) = (office::read(file, start), office::read(file, now));
    let mut out = match (a["kind"].as_str(), b["kind"].as_str()) {
        (Some("document"), Some("document")) => {
            paragraphs_changed(&strings(&a["paragraphs"]), &strings(&b["paragraphs"]))
        }
        (Some("sheets"), Some("sheets")) => cells_changed(&a["sheets"], &b["sheets"]),
        _ if office::kind_of(file).is_none() => {
            let text = |b: &[u8]| moved::text_of(file, b).map(|t| t.pieces);
            paragraphs_changed(&text(start)?, &text(now)?)
        }
        _ => return None,
    };
    if out.is_empty() {
        out.push("nothing in its text (its look, pictures or formulas may differ)".into());
    }
    if out.len() > TOLD {
        let more = out.len() - TOLD;
        out.truncate(TOLD);
        out.push(format!("and {more} more changes"));
    }
    Some(out)
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|s| s.as_str().unwrap_or("").to_string())
        .collect()
}

fn paragraphs_changed(a: &[String], b: &[String]) -> Vec<String> {
    let same_first = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same_first..], &b[same_first..]);
    let same_last = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - same_last], &b[..b.len() - same_last]);
    // The longest run of paragraphs both have, in order. A document changed nearly throughout is told as one change.
    let (n, m) = (a.len(), b.len());
    let mut long = vec![vec![0u32; m + 1]; if n * m <= 1 << 20 { n + 1 } else { 0 }];
    if !long.is_empty() {
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                long[i][j] = if a[i] == b[j] {
                    long[i + 1][j + 1] + 1
                } else {
                    long[i + 1][j].max(long[i][j + 1])
                };
            }
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let (from_i, from_j) = (i, j);
        while i < n || j < m {
            if i < n && j < m && a[i] == b[j] {
                break;
            }
            if j >= m || (i < n && (long.is_empty() || long[i + 1][j] >= long[i][j + 1])) {
                i += 1;
            } else {
                j += 1;
            }
        }
        let (gone, new) = (&a[from_i..i], &b[from_j..j]);
        for k in 0..gone.len().max(new.len()) {
            let say = |s: &String| quoted(&clip(&s.replace('\n', " "), TOLD_LONG));
            out.push(match (gone.get(k), new.get(k)) {
                (Some(g), Some(n)) => format!("was {}, now {}", say(g), say(n)),
                (Some(g), None) => format!("removed {}", say(g)),
                (None, Some(n)) => format!("added {}", say(n)),
                (None, None) => continue,
            });
        }
        while i < n && j < m && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        }
    }
    out
}

/// A cell's name as a spreadsheet shows it: B4.
fn cell_name(row: usize, col: usize) -> String {
    let mut letters = String::new();
    let mut n = col + 1;
    while n > 0 {
        letters.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    format!("{letters}{}", row + 1)
}

fn cells_changed(a: &Value, b: &Value) -> Vec<String> {
    let sheets = |v: &Value| -> Vec<(String, Value)> {
        v.as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                (
                    s["name"].as_str().unwrap_or("").to_string(),
                    s["rows"].clone(),
                )
            })
            .collect()
    };
    let (a, b) = (sheets(a), sheets(b));
    let mut out = Vec::new();
    for (name, _) in a.iter().filter(|(n, _)| !b.iter().any(|(m, _)| m == n)) {
        out.push(format!("removed the sheet {}", quoted(name)));
    }
    for (name, rows) in &b {
        let was = a.iter().find(|(n, _)| n == name).map(|(_, r)| r);
        if was.is_none() {
            out.push(format!("added the sheet {}", quoted(name)));
        }
        let was = was.unwrap_or(&Value::Null);
        let len = |v: &Value| v.as_array().map_or(0, Vec::len);
        for r in 0..len(rows).max(len(was)) {
            for c in 0..len(&rows[r]).max(len(&was[r])) {
                let cell = |v: &Value| v[r][c].as_str().unwrap_or("").to_string();
                let (x, y) = (cell(was), cell(rows));
                if x != y {
                    let say = |s: &str| {
                        if s.is_empty() {
                            "empty".to_string()
                        } else {
                            clip(s, TOLD_LONG)
                        }
                    };
                    out.push(format!(
                        "{name}, {}: was {}, now {}",
                        cell_name(r, c),
                        say(&x),
                        say(&y)
                    ));
                }
            }
        }
    }
    out
}

pub(super) fn words_of(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || ".,-".contains(c)))
        .map(|w| w.trim_matches(|c: char| ".,-".contains(c)).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The words of an office file's text; none when it cannot be read.
fn words_in(file: &str, bytes: &[u8]) -> Option<BTreeSet<String>> {
    fn all(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::String(s) => out.extend(words_of(s)),
            Value::Array(a) => a.iter().for_each(|v| all(v, out)),
            Value::Object(o) => o.values().for_each(|v| all(v, out)),
            _ => {}
        }
    }
    let got = office::read(file, bytes);
    if got["kind"] == "unreadable" {
        return None;
    }
    let mut out = BTreeSet::new();
    all(
        if got["kind"] == "document" {
            &got["paragraphs"]
        } else {
            &got["sheets"]
        },
        &mut out,
    );
    Some(out)
}

/// Whether what the agent wrote is made of both, as far as that can be read: a document or spreadsheet opens, and has
/// something of what each side brought in. An agent that only went on with its own version has nothing of the other's.
/// Else why not, in words.
fn counts(
    file: &str,
    start: Option<&[u8]>,
    ours: &[u8],
    theirs: &[u8],
    wrote: &[u8],
) -> Result<(), &'static str> {
    let (Some(a), Some(b)) = (words_in(file, ours), words_in(file, theirs)) else {
        return Ok(());
    };
    let Some(now) = words_in(file, wrote) else {
        return Err("what the agent wrote cannot be opened");
    };
    let before = start.and_then(|s| words_in(file, s)).unwrap_or_default();
    let has_of = |side: &BTreeSet<String>, other: &BTreeSet<String>| {
        let mut new = side
            .iter()
            .filter(|w| !before.contains(*w) && !other.contains(*w))
            .peekable();
        new.peek().is_none() || new.any(|w| now.contains(w))
    };
    if has_of(&a, &b) && has_of(&b, &a) {
        Ok(())
    } else {
        Err("what the agent wrote has nothing of one of the two")
    }
}

/// The change of `file` at a commit, when a task's Finish made it: the task's number. Workroom's own message.
pub(super) fn finished_task(message: &str) -> Option<i64> {
    let first = message.lines().next()?;
    let rest = first.strip_prefix("Merge task T")?;
    let (id, _) = rest.split_once(':')?;
    first
        .ends_with("(Workroom)")
        .then(|| id.parse().ok())
        .flatten()
}

impl Engine {
    fn meeting(
        &self,
        dir: &Path,
        task: &Value,
        project: &Value,
        ours: &str,
        theirs: &str,
    ) -> Meeting {
        Meeting {
            dir: dir.to_path_buf(),
            project: project.clone(),
            task_id: task["id"].as_i64().unwrap_or(0),
            title: task["title"].as_str().unwrap_or("").trim().to_string(),
            start: worktree::parted_at(dir, ours, theirs).unwrap_or_default(),
            theirs: theirs.into(),
            ours: ours.into(),
            read: moved::Read::default(),
        }
    }

    /// Who changed `file` in the project since the two parted. Known only where every change to it is one's.
    fn who_changed(&self, m: &Meeting, file: &str) -> Who {
        if m.start.is_empty() {
            return Who::Newer;
        }
        let made = worktree::changes_to(&m.dir, &m.start, &m.theirs, file).unwrap_or_default();
        let mut who: Option<Who> = None;
        for c in &made {
            let this = self.who_made(m, c);
            if who.as_ref().is_some_and(|w| *w != this) {
                return Who::Newer;
            }
            who = Some(this);
        }
        who.unwrap_or(Who::Newer)
    }

    fn who_made(&self, m: &Meeting, c: &worktree::Change) -> Who {
        let project = m.project["id"].as_i64().unwrap_or(0);
        let task = self
            .db(|db| {
                db::one(
                    db,
                    "SELECT id, title FROM seen_tasks WHERE id != ?2 AND ((project_id = ?1 AND (merge_sha = ?3 OR id = ?4)) \
                       OR id = (SELECT part_of FROM tasks WHERE project_id = ?1 AND part_of = ?4)) \
                     ORDER BY merge_sha = ?3 DESC LIMIT 1",
                    params![project, m.task_id, c.commit, finished_task(&c.message).unwrap_or(0)],
                )
            })
            .ok()
            .flatten();
        if let Some(t) = task {
            let title = subject_line(t["title"].as_str().unwrap_or(""), 80);
            return if title.is_empty() {
                Who::Newer
            } else {
                Who::Task(title)
            };
        }
        let yours = if kept::is_kept(&m.project) {
            // A command for after Finish may write into the folder too.
            c.message.starts_with(kept::YOUR_OWN) && after_finish::commands(&m.project).is_empty()
        } else {
            !c.joined
                && !c.message.contains("(Workroom)")
                && !c.message.to_lowercase().contains("co-authored-by:")
                && worktree::is_the_persons(&m.dir, &c.email)
        };
        if yours {
            Who::You
        } else {
            Who::Newer
        }
    }

    /// `c`, of a merge into the task (`into_task`) or of the task into the project.
    fn two_of(&self, m: &Meeting, c: &Clash, into_task: bool) -> TwoVersions {
        let (ours, theirs) = if into_task {
            (Side::Here, Side::Incoming)
        } else {
            (Side::Incoming, Side::Here)
        };
        self.versions_of(
            m,
            &c.file,
            [Side::Start, ours, theirs].map(|s| c.side(s).cloned()),
        )
    }

    /// The versions of a file: the one before both, the task's and the project's.
    fn versions_of(
        &self,
        m: &Meeting,
        file: &str,
        [start, ours, theirs]: [Option<Version>; 3],
    ) -> TwoVersions {
        let mut two = TwoVersions {
            file: file.into(),
            who: self.who_changed(m, file),
            start,
            ours,
            theirs,
            moved: moved::Moved::default(),
        };
        two.moved = moved::of(m, &two);
        two
    }

    /// What the agent is told of the texts both sides are marked in where one side gave part of its text to other files:
    /// a change in that part belongs there.
    pub(super) fn told_of_parts(&self, task: &Value, project: &Value, marked: &[String]) -> String {
        let Some(m) = self.update_under_way(task, project) else {
            return String::new();
        };
        let parts: Vec<String> = worktree::marked_by_git(&m.dir)
            .unwrap_or_default()
            .iter()
            .filter(|c| marked.contains(&c.file))
            .filter_map(|c| self.two_of(&m, c, true).went_words())
            .collect();
        if parts.is_empty() {
            return String::new();
        }
        format!(
            "\n\n{}. A change the other side made in that part belongs there: bring it into those files, not back into \
             the old one.",
            parts.join(". ")
        )
    }

    /// The update a task is in the middle of, when it is in one.
    fn update_under_way(&self, task: &Value, project: &Value) -> Option<Meeting> {
        let wt = Path::new(task["worktree"].as_str().filter(|w| !w.is_empty())?);
        let theirs = worktree::merge_head(wt)?;
        let ours = worktree::head(wt).ok()?;
        Some(self.meeting(wt, task, project, &ours, &theirs))
    }

    /// The files of a task's update that are not settled and have no marks to show it.
    pub(super) fn open_versions(
        &self,
        task: &Value,
        project: &Value,
    ) -> Result<Vec<TwoVersions>, String> {
        let Some(m) = self.update_under_way(task, project) else {
            return Ok(Vec::new());
        };
        Ok(worktree::unsettled(&m.dir)?
            .iter()
            .map(|c| self.two_of(&m, c, true))
            .collect())
    }

    /// Each version of these files of the update under way, which git marked and which have no mark left.
    pub(super) fn unsure_versions(
        &self,
        task: &Value,
        project: &Value,
        files: &[String],
    ) -> Result<Vec<TwoVersions>, String> {
        let Some(m) = self.update_under_way(task, project) else {
            return Ok(Vec::new());
        };
        Ok(worktree::marked_by_git(&m.dir)?
            .iter()
            .filter(|c| files.contains(&c.file))
            .map(|c| self.two_of(&m, c, true))
            .collect())
    }

    /// Who else changed these files of the update under way, as a sentence without its end.
    pub(super) fn who_changed_words(
        &self,
        task: &Value,
        project: &Value,
        files: &[String],
    ) -> String {
        let Some(m) = self.update_under_way(task, project) else {
            let named: Vec<(String, Who)> = files.iter().map(|f| (f.clone(), Who::Newer)).collect();
            return changed_words(&named);
        };
        let clashes = worktree::clashes(&m.dir).unwrap_or_default();
        let removed = |f: &String| {
            clashes.iter().any(|c| {
                c.file == *f && c.incoming.is_none() && c.here.is_some() && c.start.is_some()
            })
        };
        let (gone, changed): (Vec<&String>, Vec<&String>) = files.iter().partition(|f| removed(f));
        let named: Vec<(String, Who)> = changed
            .into_iter()
            .map(|f| (f.clone(), self.who_changed(&m, f)))
            .collect();
        let gone: Vec<String> = gone
            .into_iter()
            .map(|f| self.who_changed(&m, f).removed(f))
            .collect();
        match (named.is_empty(), gone.is_empty()) {
            (_, true) => changed_words(&named),
            (true, _) => first_big(&gone.join(", and ")),
            _ => format!("{}, and {}", changed_words(&named), gone.join(", and ")),
        }
    }

    /// The same at Finish, where the task's work at `seen` clashes with the project as it is now.
    pub(super) fn who_changed_at_finish(
        &self,
        task: &Value,
        project: &Value,
        seen: &str,
        files: &[String],
    ) -> String {
        let repo = Path::new(project.folder());
        let base = project.base_branch();
        let tip = worktree::head_of(repo, base).unwrap_or_default();
        let m = self.meeting(repo, task, project, seen, &tip);
        let named: Vec<(String, Who)> = files
            .iter()
            .map(|f| (f.clone(), self.who_changed(&m, f)))
            .collect();
        changed_words(&named)
    }

    // ------------------------------------------------------------------ what the agent gets

    /// Beside Workroom's data folder, not in it: no sandbox is shown any of that.
    fn versions_dir(&self, task_id: i64) -> PathBuf {
        let name = self
            .home
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "workroom".into());
        self.home
            .with_file_name(format!("{name}-versions"))
            .join(format!("t{task_id}"))
    }

    /// The names the versions of a file have there: the task's, the project's and the one before both.
    fn names_of(two: &TwoVersions) -> [(String, Option<&Version>); 3] {
        let plain = |v: &'_ Option<Version>| v.as_ref().is_some_and(Version::is_plain);
        [
            ("this task's version".to_string(), &two.ours),
            (two.who.label(), &two.theirs),
            ("before both changes".to_string(), &two.start),
        ]
        .map(|(label, v)| {
            (
                worktree::labelled(&two.file, &label),
                v.as_ref().filter(|_| plain(v)),
            )
        })
    }

    /// Whether the person had the agent look for where the text of a removed file belongs, which was found nowhere.
    pub(super) fn asked_to_look(&self, task_id: i64, two: &TwoVersions) -> bool {
        let top = self.versions_dir(task_id);
        two.can_be_looked_for()
            && Self::names_of(two)
                .iter()
                .any(|(name, v)| v.is_some() && top.join(name).exists())
    }

    /// Put each version of these files where the task's agent can read it, in place of what was there. `look`: also of
    /// those it is only to look for.
    pub(super) fn put_versions(
        &self,
        task: &Value,
        two: &[TwoVersions],
        look: bool,
    ) -> Result<(), String> {
        use std::os::unix::fs::DirBuilderExt;
        let task_id = task["id"].as_i64().unwrap_or(0);
        self.clear_versions(task_id);
        let top = self.versions_dir(task_id);
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        for (name, v) in two
            .iter()
            .filter(|t| t.for_the_agent() || (look && t.can_be_looked_for()))
            .flat_map(Self::names_of)
        {
            let Some(v) = v else { continue };
            let to = top.join(name);
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(to.parent().unwrap_or(&top))
                .map_err(|e| format!("{} could not be made: {e}", top.display()))?;
            worktree::write_version(wt, v, &to)?;
        }
        Ok(())
    }

    pub(super) fn clear_versions(&self, task_id: i64) {
        let _ = std::fs::remove_dir_all(self.versions_dir(task_id));
    }

    /// The read-only bind of a task's versions, while its update waits for them. What a stop of Workroom left behind
    /// is removed here.
    pub(super) fn versions_bind(&self, task_id: i64) -> Option<(String, String)> {
        let dir = self.versions_dir(task_id);
        if !dir.is_dir() {
            return None;
        }
        let task = self.row("tasks", task_id).ok()?;
        if worktree::merge_head(Path::new(task["worktree"].as_str().unwrap_or(""))).is_none() {
            self.clear_versions(task_id);
            return None;
        }
        Some((
            dir.to_string_lossy().into_owned(),
            format!("{}/{SHOWN_AS}", shares::SHARE_ROOT),
        ))
    }

    /// What each side changed in a file, when it can be read: the task's, the project's.
    fn changes_of(dir: &Path, two: &TwoVersions) -> [Option<Vec<String>>; 2] {
        let read = |v: &Option<Version>| {
            v.as_ref()
                .filter(|v| v.is_plain())
                .and_then(|v| worktree::read(dir, v, MAX_READ).ok())
                .filter(|(_, cut)| !cut)
                .map(|(bytes, _)| bytes)
        };
        let Some(start) = read(&two.start) else {
            return [None, None];
        };
        [&two.ours, &two.theirs].map(|v| read(v).and_then(|now| changes(&two.file, &start, &now)))
    }

    /// What the agent's standing instructions say at each turn while files wait to be settled, for a turn that is about
    /// something else. What the files hold is told in the turn that asks for them alone ([`Engine::told_of_versions`]):
    /// it is other people's text, and no instruction.
    pub(super) fn versions_note(&self, task_id: i64) -> Option<String> {
        self.versions_bind(task_id)?;
        let task = self.row("tasks", task_id).ok()?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        let open = self.open_versions(&task, &project).ok()?;
        let names: Vec<&str> = open
            .iter()
            .filter(|t| t.both_have_it())
            .map(|t| t.file.as_str())
            .collect();
        let apart: Vec<String> = open.iter().filter_map(TwoVersions::went_words).collect();
        let apart = if apart.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nThe project was brought into this task, and one side had taken a file apart that the other changed. \
                 {}. The change is not in those files yet: bring it over only when you are asked to.",
                apart.join(". ")
            )
        };
        let both = (!names.is_empty()).then(|| {
            format!(
                "\n\nThe project was brought into this task, and there are two versions of these files, not yet made \
                 into one: {}. Your work copy has this task's version of each. The others are in {}/{SHOWN_AS}, \
                 read-only. Change such a file only to make one file of both versions; if you cannot, leave it as it \
                 is, and Workroom asks the person which version to keep.",
                names.join(", "),
                shares::SHARE_ROOT
            )
        });
        let all = both.unwrap_or_default() + &apart;
        (!all.is_empty()).then_some(all)
    }

    /// What the agent is told when it is asked to make one file of two versions: which files, where each version is,
    /// what each side changed, and what to do. Empty when there is none for it. `look`: it is to look for where the text
    /// of the others belongs.
    pub(super) fn told_of_versions(wt: &Path, open: &[TwoVersions], look: bool) -> String {
        let (apart, open): (Vec<_>, Vec<_>) = open.iter().partition(|t| t.moved.went.is_some());
        let (two, removed): (Vec<_>, Vec<_>) = open.into_iter().partition(|t| t.both_have_it());
        let (sought, removed): (Vec<_>, Vec<_>) = removed
            .into_iter()
            .partition(|t| look && t.can_be_looked_for());
        let mut out = Self::told_of_two(wt, &two);
        let mut add = |more: String| {
            if !more.is_empty() {
                out.push_str(if out.is_empty() { "" } else { "\n\n" });
                out.push_str(&more);
            }
        };
        add(Self::told_of_apart(wt, &apart));
        add(Self::told_of_sought(wt, &sought));
        if !removed.is_empty() && !out.is_empty() {
            let names: Vec<&str> = removed.iter().map(|t| t.file.as_str()).collect();
            out.push_str(&format!(
                "\n\nOne side removed {} and the other changed it. Leave that as it is: Workroom asks the person.",
                names.join(", ")
            ));
        }
        out
    }

    /// What the agent is told of files with no mark left that no turn which ended well combined
    /// ([`Engine::unsure_versions`]): what is in the file does not say whether both sides are.
    pub(super) fn told_of_unsure(unsure: &[TwoVersions]) -> String {
        if unsure.is_empty() {
            return String::new();
        }
        let at = format!("{}/{SHOWN_AS}", shares::SHARE_ROOT);
        let names: Vec<&str> = unsure.iter().map(|t| t.file.as_str()).collect();
        let mut out = format!(
            "These files have no marker line left, but no turn that ended well combined them: {}. Each may have been \
             written by an agent that did not know of the project's version, so do not leave one because it looks whole: \
             read it whole and compare it with its versions, which are outside your work copy, read-only:",
            names.join(", ")
        );
        for t in unsure {
            out.push_str(&format!("\n\n{}:", t.file));
            let sides = [
                "this task's version",
                "the project's version",
                "before both changes",
            ];
            for (side, (name, v)) in sides.into_iter().zip(Self::names_of(t)) {
                // Only what was put there (`put_versions`).
                if v.is_some() && t.for_the_agent() {
                    out.push_str(&format!("\n- {side}: {at}/{name}"));
                }
            }
        }
        out.push_str(
            "\n\nWhere a file does not keep what both sides meant, put that right; where it does, leave it.",
        );
        out
    }

    /// Where the agent finds the version one side changed and the one before, and what that side changed.
    fn told_of_change(wt: &Path, t: &TwoVersions) -> String {
        let at = format!("{}/{SHOWN_AS}", shares::SHARE_ROOT);
        let mut out = String::new();
        let [ours, theirs] = Self::changes_of(wt, t);
        for ((name, v), told) in Self::names_of(t).into_iter().zip([ours, theirs, None]) {
            if v.is_some() {
                out.push_str(&format!("\n- {at}/{name}"));
            }
            for line in told.into_iter().flatten() {
                out.push_str(&format!("\n  - {line}"));
            }
        }
        out
    }

    /// Of files one side took apart while the other changed them.
    fn told_of_apart(wt: &Path, apart: &[&TwoVersions]) -> String {
        if apart.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "One side took these files apart (split them, gave them another name, or put them into another file), and the \
             other side changed them meanwhile. The change is not in the files the text went to yet, and would be lost. \
             The versions are outside your work copy, read-only:",
        );
        for t in apart {
            let by = if t.moved_ours() {
                "you did, in this task"
            } else {
                "the project has it so"
            };
            out.push_str(&format!(
                "\n\n{} ({by}). {}. {}, to be brought over:",
                t.file,
                t.went_words().unwrap_or_default(),
                t.change_words()
            ));
            out.push_str(&Self::told_of_change(wt, t));
        }
        out.push_str(
            "\n\nBring each of these changes into the file that has the passage now, and keep everything else there as it \
             is. What the change removed must be removed there too. ",
        );
        let gone: Vec<&str> = apart
            .iter()
            .filter(|t| !t.both_have_it())
            .map(|t| t.file.as_str())
            .collect();
        if !gone.is_empty() {
            out.push_str(&format!(
                "Leave {} as it is, also where it still lies in your work copy: Workroom takes it away when the change is \
                 in the other files. ",
                gone.join(", ")
            ));
        }
        let left: Vec<&str> = apart
            .iter()
            .filter(|t| t.both_have_it())
            .map(|t| t.file.as_str())
            .collect();
        if !left.is_empty() {
            out.push_str(&format!(
                "{} must end without the part that went to the other files, and with what both sides changed in the rest. ",
                left.join(", ")
            ));
        }
        out.push_str(
            "Open what you wrote and check it. If you cannot do it (no program here writes such a file), change nothing and \
             say so in your reply: Workroom then asks the person.",
        );
        out
    }

    /// Of files one side removed, whose text was found nowhere, and that the person had it look for.
    fn told_of_sought(wt: &Path, sought: &[&TwoVersions]) -> String {
        if sought.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "One side removed these files, and the other changed them meanwhile. Workroom did not find their text in other \
             files, and the person asks you to look where the change belongs. The versions are outside your work copy, \
             read-only:",
        );
        for t in sought {
            out.push_str(&format!("\n\n{}. {}:", t.file, t.change_words()));
            out.push_str(&Self::told_of_change(wt, t));
        }
        out.push_str(
            "\n\nLook whether what those files said is in others now, in other words or in another form. Where it is, bring \
             the change into them, and keep everything else there as it is. Leave the removed files as they are. Where the \
             change belongs nowhere, change nothing and say so in your reply: Workroom then asks the person.",
        );
        out
    }

    /// Of files that both sides have and that cannot be marked.
    fn told_of_two(wt: &Path, two: &[&TwoVersions]) -> String {
        if two.is_empty() {
            return String::new();
        }
        let at = format!("{}/{SHOWN_AS}", shares::SHARE_ROOT);
        let names: Vec<&str> = two.iter().map(|t| t.file.as_str()).collect();
        let mut out = format!(
            "Both sides changed these files, which cannot be marked: {}. Your work copy has this task's version of each \
             and nothing of the other's. Each version is a file in {at}, read-only and outside your work copy:",
            names.join(", ")
        );
        for t in two {
            out.push_str(&format!("\n\n{} ({}):", t.file, t.who.changed("it")));
            out.push_str(&Self::told_of_change(wt, t));
        }
        out.push_str(
            "\n\nMake one file of the versions that keeps what both sides changed, and write it at its own place in \
             your work copy. Open what you wrote and check that both changes are in it. If you cannot (no program here \
             writes such a file, or it is a picture or a scan), leave the file as it is and say so in your reply: \
             Workroom then asks the person which version to keep. Never put one side's version there as the result, \
             and do not copy the files of that folder into your work copy.",
        );
        out
    }

    // ------------------------------------------------------------------ the end of the agent's turn

    /// Whether a turn that may conclude nothing could write since this update began: while it is open nothing is
    /// committed, so such a turn started on the commit the branch is at still.
    fn untold_wrote_since(&self, task_id: i64, dir: &Path) -> Result<bool, String> {
        let head = worktree::head(dir)?;
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 AND t.head_start = ?2 \
                 AND t.told_combine = 0 AND t.read_only = 0 LIMIT 1",
                params![task_id, head],
            )
        })
        .map(|found| found.is_some())
        .map_err(|e| e.text)
    }

    /// At the end of a turn in an update's middle: take the files the agent made of both versions, when the turn ended
    /// well, and give those still to be settled. `removed` are the files the agent itself removed in this turn: one the
    /// project removed too is settled, as both sides agree. A file that is only not there (a turn that was cut, a copy
    /// that had to be cleared) is not in it, and is asked about. `brought` are the files it changed. A turn that may not
    /// conclude the update (`concludes`, `turn/keep_work.rs`) settles none, and one that a message started only files it
    /// changed.
    pub(super) fn agent_settled(
        &self,
        task_id: i64,
        sid: i64,
        (concludes, told): (Result<(), &'static str>, Told),
        brought: &[String],
        removed: &[String],
    ) -> Result<Vec<TwoVersions>, String> {
        let task = self.row("tasks", task_id).map_err(|e| e.text)?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map_err(|e| e.text)?;
        let Some(m) = self.update_under_way(&task, &project) else {
            return Ok(Vec::new());
        };
        let mut left = Vec::new();
        for c in worktree::unsettled(&m.dir)? {
            let two = self.two_of(&m, &c, true);
            if two.moved.went.is_some() || self.asked_to_look(task_id, &two) {
                if concludes.is_err() || !self.brought_over(&m, &c, &two, sid, brought)? {
                    left.push(two);
                }
                continue;
            }
            if concludes.is_ok()
                && two.theirs.is_none()
                && removed.contains(&c.file)
                && std::fs::symlink_metadata(m.dir.join(&c.file)).is_err()
            {
                worktree::accept(&m.dir, &c.file)?;
                self.say_both_removed(task_id, sid, &two);
                continue;
            }
            let changed = brought.contains(&c.file);
            let left_alone = concludes.is_ok() && told == Told::Message && !changed;
            if left_alone || !worktree::is_combined(&m.dir, &c) {
                left.push(two);
                continue;
            }
            let why = if concludes.is_err() {
                concludes
            } else if !two.both_have_it() {
                Err("one side had removed the file")
            } else if !changed && self.untold_wrote_since(task_id, &m.dir)? {
                Err("an agent that was not asked to combine them may have written it")
            } else {
                self.made_of_both(&m.dir, &two)?
            };
            match why {
                Ok(()) => {
                    worktree::accept(&m.dir, &c.file)?;
                    self.emit(task_id, sid, "note", json!({
                        "text": format!("{}. The agent made one file of the two versions.", first_big(&two.who.changed(&two.file))),
                        "get": Self::get_both(&two),
                    }));
                    self.note(
                        task_id,
                        &self.agent_actor(task_id),
                        "task.version",
                        json!({"file": two.file, "kept": "one file made of both"}),
                    );
                }
                Err(why) => {
                    // The person chooses between the two versions: what the agent wrote is not one, and stays to be had.
                    if let Ok(v) = worktree::keep_written(&m.dir, &c.file) {
                        let name = worktree::labelled(&c.file, "what the agent wrote");
                        let what = if changed {
                            format!("The agent changed {} in this turn, but that", c.file)
                        } else {
                            format!("{} was changed in an earlier turn, but that", c.file)
                        };
                        self.emit(task_id, sid, "note", json!({
                            "text": format!("{what} does not count as made of both versions: {why}."),
                            "get": [to_get("Get what the agent wrote".into(), name, &v)],
                        }));
                    }
                    left.push(two);
                }
            }
        }
        Ok(left)
    }

    /// Settle a file one side took apart when the other side's change to it is in the files its text went to. False: it
    /// is not there, or that cannot be told.
    fn brought_over(
        &self,
        m: &Meeting,
        c: &Clash,
        two: &TwoVersions,
        sid: i64,
        brought: &[String],
    ) -> Result<bool, String> {
        let wrote = worktree::is_combined(&m.dir, c)
            .then(|| worktree::keep_written(&m.dir, &c.file).ok())
            .flatten()
            .map(|v| {
                let name = worktree::labelled(&c.file, "what the agent wrote");
                to_get("Get what the agent wrote".into(), name, &v)
            });
        let places = match moved::came_over(m, two, brought) {
            Ok(places) => places,
            Err(why) => {
                if !brought.is_empty() {
                    self.emit(m.task_id, sid, "note", json!({
                        "text": format!("{} does not count as brought over to the other files: {why}.", two.change_words()),
                        "get": wrote.into_iter().collect::<Vec<_>>(),
                    }));
                }
                return Ok(false);
            }
        };
        let mut text = format!("{} is now in {}.", two.change_words(), names(&places));
        let (version, whose) = if two.moved_ours() {
            (two.theirs.as_ref(), two.who.version())
        } else {
            (two.ours.as_ref(), two.who.ours().to_string())
        };
        let mut get: Vec<Value> = Self::get_one(two, version, &whose).into_iter().collect();
        if two.both_have_it() {
            worktree::accept(&m.dir, &c.file)?;
        } else {
            worktree::settle_removed(&m.dir, &c.file)?;
            text.push_str(&format!(" {} stays removed.", c.file));
            get.extend(wrote);
        }
        self.emit(
            m.task_id,
            sid,
            "note",
            json!({"text": text, "get": get, "brought_over": c.file}),
        );
        self.note(
            m.task_id,
            &self.agent_actor(m.task_id),
            "task.version",
            json!({"file": c.file, "kept": format!("its change, now in {}", names(&places))}),
        );
        Ok(true)
    }

    /// Say that a file the project removed is settled, as the agent removed it here too.
    fn say_both_removed(&self, task_id: i64, sid: i64, two: &TwoVersions) {
        let get = Self::get_one(two, two.ours.as_ref(), two.who.ours());
        let kept = if get.is_some() {
            format!(
                " {} was not kept; you can get it here at any time.",
                first_big(two.who.ours())
            )
        } else {
            String::new()
        };
        self.emit(task_id, sid, "note", json!({
            "text": format!("{}. This task had changed it, and now the agent removed it here too, so it stays removed.{kept}",
                first_big(&two.who.removed(&two.file))),
            "get": get.into_iter().collect::<Vec<_>>(),
        }));
        self.note(
            task_id,
            &self.agent_actor(task_id),
            "task.version",
            json!({"file": two.file, "kept": "its removal, which both sides made"}),
        );
    }

    /// At the end of a turn that ended well, in an update that has to wait for another file: take the texts the agent
    /// combined in it as settled, so that nobody is asked to combine them again. Those are the files git marked that
    /// this turn changed (`brought`) or `removed` and that have no mark left. One it did not touch stays open.
    pub(super) fn take_combined(
        &self,
        task_id: i64,
        sid: i64,
        brought: &[String],
        removed: &[String],
    ) -> Result<(), String> {
        let task = self.row("tasks", task_id).map_err(|e| e.text)?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map_err(|e| e.text)?;
        let Some(m) = self.update_under_way(&task, &project) else {
            return Ok(());
        };
        let still = worktree::still_marked(&m.dir)?;
        let mut combined = Vec::new();
        for c in worktree::marked_by_git(&m.dir)? {
            if still.contains(&c.file) {
                continue;
            }
            let there = std::fs::symlink_metadata(m.dir.join(&c.file)).is_ok();
            if there && brought.contains(&c.file) {
                worktree::accept(&m.dir, &c.file)?;
                combined.push((c.file.clone(), self.who_changed(&m, &c.file)));
            } else if !there && removed.contains(&c.file) {
                let two = self.two_of(&m, &c, true);
                worktree::accept(&m.dir, &c.file)?;
                self.emit(task_id, sid, "note", json!({
                    "text": format!("{}. The agent removed it when it combined the two versions.", first_big(&two.who.changed(&two.file))),
                    "get": Self::get_both(&two),
                }));
            }
        }
        if !combined.is_empty() {
            self.tell(
                task_id,
                sid,
                &format!(
                    "{}. The agent combined the two versions.",
                    changed_words(&combined)
                ),
            );
        }
        Ok(())
    }

    fn made_of_both(
        &self,
        dir: &Path,
        two: &TwoVersions,
    ) -> Result<Result<(), &'static str>, String> {
        if office::kind_of(&two.file).is_none() {
            return Ok(Ok(()));
        }
        let read = |v: &Option<Version>| match v {
            Some(v) => worktree::read(dir, v, MAX_READ).map(|(b, cut)| (!cut).then_some(b)),
            None => Ok(None),
        };
        let (start, ours, theirs) = (read(&two.start)?, read(&two.ours)?, read(&two.theirs)?);
        let (Some(ours), Some(theirs)) = (ours, theirs) else {
            return Ok(Ok(()));
        };
        let wrote = std::fs::read(dir.join(&two.file))
            .map_err(|e| format!("{} could not be read: {e}", two.file))?;
        Ok(counts(&two.file, start.as_deref(), &ours, &theirs, &wrote))
    }

    /// Both versions of a file, to be fetched later.
    fn get_both(two: &TwoVersions) -> Vec<Value> {
        [
            (two.ours.as_ref(), two.who.ours().to_string()),
            (two.theirs.as_ref(), two.who.version()),
        ]
        .into_iter()
        .filter_map(|(v, says)| Self::get_one(two, v, &says))
        .collect()
    }

    fn get_one(two: &TwoVersions, v: Option<&Version>, says: &str) -> Option<Value> {
        let v = v.filter(|v| v.is_plain())?;
        let label = if says == two.who.ours() {
            says.trim_start_matches("the ").to_string()
        } else if two.who == Who::You {
            "your version".into()
        } else {
            two.who.label()
        };
        Some(to_get(
            format!("Get {says}"),
            worktree::labelled(&two.file, &label),
            v,
        ))
    }

    /// Ask the person which version to keep. Gives the outcome of the turn that led here.
    pub(super) fn ask_which_version(&self, task_id: i64, sid: i64, two: &[TwoVersions]) -> String {
        let files: Vec<&str> = two.iter().map(|t| t.file.as_str()).collect();
        let apart: Vec<String> = two.iter().filter_map(TwoVersions::went_words).collect();
        let why = if !apart.is_empty() {
            &format!("{}, and the change was not brought over.", apart.join(". "))
        } else if two.iter().all(TwoVersions::both_have_it) {
            "The agent did not make one file of the two versions."
        } else if two.iter().any(TwoVersions::both_have_it) {
            "The two versions are not one file yet, and one of them may be a removed file."
        } else {
            "One of the two removed it, and the other changed it."
        };
        self.emit(task_id, sid, "note", json!({
            "text": format!("{}. {why} Choose which version to keep. Until then nothing is lost: both are kept apart.", done_words(two)),
            "ask_versions": files,
        }));
        waits_words(&files)
    }

    // ------------------------------------------------------------------ the person's choice

    /// One file to choose for, as the page shows it.
    fn choice_shown(dir: &Path, title: &str, two: &TwoVersions) -> Value {
        let [ours, theirs] = Self::changes_of(dir, two);
        let side = |v: &Option<Version>, changes: Option<Vec<String>>| json!({"removed": v.is_none(), "changes": changes});
        let mut theirs = side(&two.theirs, theirs);
        let mut ours = side(&two.ours, ours);
        theirs["who"] = json!(match &two.who {
            Who::You => "Mine".to_string(),
            Who::Task(t) => format!("From {}", quoted(t)),
            Who::Newer => "The newer one".to_string(),
        });
        ours["who"] = json!(match two.who {
            Who::You => "The agent's",
            _ => "This task's",
        });
        json!({
            "file": two.file,
            "went": two.moved.went.as_ref().map(|w| &w.files),
            "came": two.moved.came_with,
            "says": first_big(&if two.theirs.is_none() { two.who.removed("this file") } else { two.who.changed("this file") }),
            "you": two.who == Who::You,
            "theirs": theirs,
            "ours": ours,
            "second": two.both_have_it().then(|| worktree::labelled(&two.file, &two.who.copy_label(title))),
        })
    }

    /// Finish refused until the person chose. `under_way`: the choice is for the task's own copy (`settle_versions`),
    /// not for a Finish with `choices`.
    fn choose_first(
        &self,
        dir: &Path,
        title: &str,
        two: &[TwoVersions],
        under_way: bool,
    ) -> Refusal {
        let files: Vec<&str> = two.iter().map(|t| t.file.as_str()).collect();
        let text = if two.iter().all(|t| t.who == Who::You) && !under_way {
            format!(
                "Not kept yet: you and the agent both changed {} since the task began. Choose for each which version \
                 to keep: yours, the agent's, or both (the agent's is saved beside yours). Nothing in your folder changed.",
                files.join(", ")
            )
        } else {
            format!(
                "Not finished yet, and nothing changed. {}. Choose for each which version to keep, or keep both.",
                done_words(two)
            )
        };
        Refusal {
            status: 409,
            text,
            api: Some(json!({
                "both_changed": files,
                "versions": two.iter().map(|t| Self::choice_shown(dir, title, t)).collect::<Vec<_>>(),
                "under_way": under_way,
                "agent": two.iter().any(TwoVersions::for_the_agent),
                "look": two.iter().any(TwoVersions::can_be_looked_for),
            })),
        }
    }

    /// Why a task's work did not come into a plain folder, in words without git, and what the person chooses from.
    pub(super) fn keep_refused(
        &self,
        why: worktree::KeepRefused,
        task: &Value,
        project: &Value,
        seen: &str,
    ) -> Refusal {
        match why {
            worktree::KeepRefused::BothChanged(files) => {
                let folder = Path::new(project.folder());
                let base = project.base_branch();
                let tip = worktree::head_of(folder, base).unwrap_or_default();
                let m = self.meeting(folder, task, project, seen, &tip);
                let two: Vec<TwoVersions> =
                    files.iter().map(|c| self.two_of(&m, c, false)).collect();
                self.choose_first(folder, &m.title, &two, false)
            }
            worktree::KeepRefused::Other(e) => no(
                409,
                format!("Not kept: {e}. Nothing in your folder changed."),
            ),
        }
    }

    /// Finish refused while an update waits for the person's choice; None when it waits for nothing of theirs.
    pub(super) fn choice_before_finish(&self, task: &Value, project: &Value) -> Option<Refusal> {
        let two = self
            .open_versions(task, project)
            .ok()
            .filter(|t| !t.is_empty())?;
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let title = task["title"].as_str().unwrap_or("").trim();
        Some(self.choose_first(wt, title, &two, true))
    }

    /// The person's choices from a request's `choices`: an object of file names, each `mine`, `agent` or `both`.
    /// `mine` is the project's version, also where another task made it.
    fn choices(&self, m: &Meeting, given: Option<&Value>) -> R<BTreeMap<String, Choice>> {
        let Some(given) = given.filter(|v| !v.is_null()) else {
            return Ok(BTreeMap::new());
        };
        let Some(map) = given.as_object() else {
            return Err(no(
                400,
                "`choices` must name each file with mine, agent or both",
            ));
        };
        map.iter()
            .map(|(file, word)| {
                let label = self.who_changed(m, file).copy_label(&m.title);
                word.as_str()
                    .and_then(|w| Choice::parse(w, &label))
                    .map(|c| (file.clone(), c))
                    .ok_or_else(|| {
                        no(
                            400,
                            format!("the choice for {file} must be mine, agent or both"),
                        )
                    })
            })
            .collect()
    }

    /// The choices of a Finish of the task's work at `seen` into a plain folder.
    pub(super) fn choices_at_finish(
        &self,
        task: &Value,
        project: &Value,
        seen: &str,
        given: Option<&Value>,
    ) -> R<BTreeMap<String, Choice>> {
        let folder = Path::new(project.folder());
        let base = project.base_branch();
        let tip = worktree::head_of(folder, base).map_err(|e| no(409, e))?;
        self.choices(&self.meeting(folder, task, project, seen, &tip), given)
    }

    /// Say which version was kept of a file, whose the other was, and where to get it.
    fn say_kept(&self, task_id: i64, two: &TwoVersions, choice: &Choice, second: Option<&str>) {
        let (file, ours, theirs) = (&two.file, two.who.ours(), two.who.version());
        let kept_one = |v: &Option<Version>, whose: &str, other: &Option<Version>, others: &str| {
            let mut text = match v {
                Some(_) => format!("You kept {whose} of {file}."),
                None => format!("You left {file} removed."),
            };
            text.push_str(&match other {
                Some(_) => format!(
                    " {} was not kept; you can get it here at any time.",
                    first_big(others)
                ),
                None => " The other side had removed it.".to_string(),
            });
            let get = Self::get_one(two, other.as_ref(), others);
            (text, get.into_iter().collect::<Vec<_>>())
        };
        let (text, get, word) = match (choice, second) {
            (Choice::Mine, _) => {
                let (t, g) = kept_one(&two.theirs, &theirs, &two.ours, ours);
                (t, g, theirs.clone())
            }
            (Choice::Agents, _) => {
                let (t, g) = kept_one(&two.ours, ours, &two.theirs, &theirs);
                (t, g, ours.to_string())
            }
            (Choice::Both(_), Some(second)) => (
                format!("You kept both versions of {file}: {theirs} under its own name, and {ours} beside it as {second}."),
                Vec::new(),
                "both".to_string(),
            ),
            (Choice::Both(_), None) => (
                format!("You kept {file}, which one side had removed."),
                Vec::new(),
                "the changed version".to_string(),
            ),
        };
        let changed = if two.moved_ours() {
            &two.theirs
        } else {
            &two.ours
        };
        let kept = match choice {
            Choice::Mine => &two.theirs,
            Choice::Agents => &two.ours,
            Choice::Both(_) => changed,
        };
        let twice = match two.went_words() {
            Some(went) if kept == changed => format!(" {went} too, so that is there twice now."),
            _ => String::new(),
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text + &twice, "get": get, "kept_version": file}),
        );
        self.note(
            task_id,
            "person",
            "task.version",
            json!({"file": file, "kept": word, "second": second}),
        );
    }

    /// The same after a Finish into a plain folder with choices, which made the commit `sha`.
    pub(super) fn say_kept_at_finish(
        &self,
        task: &Value,
        project: &Value,
        seen: &str,
        sha: &str,
        choices: &BTreeMap<String, Choice>,
    ) {
        let folder = Path::new(project.folder());
        let Some(before) = worktree::parent(folder, sha).filter(|_| !choices.is_empty()) else {
            return;
        };
        let m = self.meeting(folder, task, project, seen, &before);
        for (file, choice) in choices {
            let at = |commit: &str| worktree::version_at(folder, commit, file);
            let two = self.versions_of(&m, file, [at(&m.start), at(&m.ours), at(&m.theirs)]);
            // A choice for a file only one side changed settled nothing.
            if two.ours == two.theirs || two.start == two.ours || two.start == two.theirs {
                continue;
            }
            let second = match choice {
                Choice::Both(label) => (1..100)
                    .map(|n| match n {
                        1 => worktree::labelled(file, label),
                        n => worktree::labelled(file, &format!("{label} {n}")),
                    })
                    .find(|name| {
                        worktree::version_at(folder, sha, name).is_some()
                            && worktree::version_at(folder, &before, name).is_none()
                    }),
                _ => None,
            };
            self.say_kept(m.task_id, &two, choice, second.as_deref());
        }
    }

    /// `GET /api/tasks/N/versions`: the files the person is asked about now, as a refused Finish gives them.
    pub fn versions_view(&self, task_id: i64) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        Ok(self
            .choice_before_finish(&task, &project)
            .and_then(|r| r.api)
            .unwrap_or_else(
                || json!({"both_changed": [], "versions": [], "under_way": false, "agent": false, "look": false}),
            ))
    }

    /// `POST /api/tasks/N/versions` with `{"choices": {FILE: "mine" | "agent" | "both"}}`: settle the files an update
    /// waits for as the person chose, and end the update when nothing else is open.
    pub fn settle_versions(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        if let Err((stopped, e)) = self.settle_now(task_id, body)? {
            // The choice is kept and the update waits: what follows an update waits with it.
            self.tell_failed(
                task_id,
                0,
                &format!(
                    "Your choice is kept. {stopped}: {}. Once that is put right, update the task again to go on.",
                    e.text.trim_end_matches('.')
                ),
            );
            // Nothing else tells the lists that the choice no longer waits.
            self.at_rest_now(task_id);
            return self.task_view(task_id);
        }
        self.finish_combines_again(task_id);
        self.update_is_through(task_id);
        self.task_view(task_id)
    }

    /// The outer error is a refusal. The inner one comes once every choice is kept: what did not go on after it, in
    /// words, and why.
    fn settle_now(
        self: &Arc<Self>,
        task_id: i64,
        body: &Value,
    ) -> R<Result<(), (&'static str, Refusal)>> {
        self.not_for_a_chat(task_id, "choose a version in")?;
        let held = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        let at_work =
            "the agent is at work in this task; wait for it or stop it first, then choose";
        let why = match TaskState::of(&task) {
            _ if self.running_session(task_id)?.is_some() => at_work,
            Some(TaskState::Idle) => "",
            Some(TaskState::New) => "this task has not started: there is nothing to choose in it",
            Some(TaskState::Merged) => {
                "this task is finished already: there is nothing to choose in it"
            }
            Some(TaskState::Done) => {
                "this task is closed already: there is nothing to choose in it"
            }
            Some(TaskState::Discarded) => {
                "this task is discarded already: there is nothing to choose in it"
            }
            _ => at_work,
        };
        if !why.is_empty() {
            return Err(no(409, why));
        }
        // Its turn would start later, on versions that are settled by then.
        if self.in_line(task_id) {
            return Err(no(
                409,
                "the agent's turn waits in line in this task; take it out of the line first, then choose",
            ));
        }
        self.not_while_flowing(task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let Some(m) = self.update_under_way(&task, &project) else {
            return Err(no(409, "there is nothing to choose in this task any more"));
        };
        let open = self
            .open_versions(&task, &project)
            .map_err(|e| no(500, e))?;
        let choices = self.choices(&m, body.get("choices"))?;
        if open.is_empty() || open.iter().any(|t| !choices.contains_key(&t.file)) {
            return Err(self
                .choice_before_finish(&task, &project)
                .unwrap_or_else(|| no(409, "there is nothing to choose in this task any more")));
        }
        for two in &open {
            let choice = &choices[&two.file];
            let second = worktree::settle_update(&m.dir, &two.file, choice).map_err(|e| {
                no(
                    500,
                    format!("{} could not be kept as you chose: {e}", two.file),
                )
            })?;
            self.say_kept(task_id, two, choice, second.as_deref());
        }
        // The work copies in the sandboxes are of the files before the choice.
        self.drop_task_lives(task_id);
        self.clear_versions(task_id);
        self.no_longer_waits(task_id);
        // Text the agent has still to combine: it goes on with that. What it combined in a turn that ended well is
        // settled (`take_combined`), so this is a file that has a mark left, that it did not touch, or that it was at
        // when its turn was cut.
        let not_through = "The update is not through yet";
        let left = match worktree::unmerged(&m.dir) {
            Ok(left) => left,
            Err(e) => return Ok(Err((not_through, no(500, e)))),
        };
        if !left.is_empty() {
            drop(held);
            // A turn that waits in line, or for a restart, is no error: the update goes on.
            let asked = self.update_by(task_id, "person");
            let stopped = "The agent has not gone on with the other files yet";
            return Ok(asked.map(drop).map_err(|e| (stopped, e)));
        }
        if let Err(e) = self.end_update(task_id, &m.dir) {
            return Ok(Err((not_through, e)));
        }
        drop(held);
        // The files a command writes were to be written at the end of the turn that combined the rest. This update has
        // no such turn any more, so they are written now.
        if self.made_waits(task_id) {
            if let Err(e) = self.update_by(task_id, "person") {
                self.tell_failed(
                    task_id,
                    0,
                    &format!(
                        "Your choice is kept. The files a command writes are not written again yet: {}.",
                        e.text.trim_end_matches('.')
                    ),
                );
            }
            return Ok(Ok(()));
        }
        self.check_after_turn(task_id);
        Ok(Ok(()))
    }

    /// Commit an update in which every file is settled. The caller holds the task.
    pub(super) fn end_update(&self, task_id: i64, wt: &Path) -> R<()> {
        let tip =
            worktree::merge_head(wt).ok_or_else(|| no(409, "this task is up to date already"))?;
        self.commit_rest(task_id, 0, wt, "brought up to date with the project")
            .map_err(|e| no(409, e))?;
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![tip, head, task_id],
            )
        })?;
        self.drop_task_lives(task_id);
        self.clear_versions(task_id);
        // Where only the project's version was kept, the page offers no Finish: there is nothing to add.
        let next = if worktree::same_files(wt, &tip, &head) {
            "It has no change of its own left, so there is nothing to finish: discard it, or tell the agent what to do next."
        } else {
            "Look at the result, then finish."
        };
        self.tell(
            task_id,
            0,
            &format!("This task has the project's newest files now. {next}"),
        );
        self.set_task(task_id, TaskState::Idle, "brought up to date");
        Ok(())
    }

    /// The turn that ended with a file to choose is not a failed one once the person chose.
    fn no_longer_waits(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET state = 'done', outcome = 'finished; the person chose which version to keep' \
                 WHERE state = 'failed' AND outcome LIKE ?1 \
                 AND session_id IN (SELECT id FROM sessions WHERE task_id = ?2)",
                params![format!("{WAITS}%"), task_id],
            )
        });
    }

    /// `GET /api/tasks/N/version?note=EVENT&n=I`: a version a line of the conversation offers, as `{"name", "data"}`
    /// (base64). Only what such a line names is given.
    pub fn version_file(&self, task_id: i64, note: i64, n: usize) -> R<Value> {
        let gone = || no(404, "that version is not there");
        let event = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT data FROM events WHERE id = ?1 AND task_id = ?2 AND kind = 'note'",
                    params![note, task_id],
                )
            })?
            .ok_or_else(gone)?;
        let data: Value =
            serde_json::from_str(event["data"].as_str().unwrap_or("")).unwrap_or(Value::Null);
        let v =
            Version::kept_as(data["get"][n]["object"].as_str().unwrap_or("")).ok_or_else(gone)?;
        // One saved in another project of the task's names its part there (`discard_keeps.rs`).
        let task = self.row("tasks", data["get"][n]["part"].as_i64().unwrap_or(task_id))?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let repo = Path::new(project.folder());
        let (bytes, cut) = worktree::read(repo, &v, MAX_GIVEN)
            .map_err(|_| no(410, "this version is no longer in the project's history"))?;
        if cut {
            return Err(no(413, "this version is too big to get from the page"));
        }
        Ok(
            json!({"name": data["get"][n]["name"], "bytes": bytes.len(), "data": Base64::encode_string(&bytes)}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::finish_line::tests::{place, Place};
    use super::*;

    /// A task whose update left `b.txt`, which the project removed, to the person, and `a.txt` to its agent where
    /// `more`. Its project is paused, so no turn starts.
    fn waits(name: &str, more: bool) -> (Place, i64) {
        let p = place(name, false);
        let hash = crate::consent::hash(&p.e.facts());
        p.e.accept_consent(&hash).unwrap();
        let folder = p.dir.join("project");
        let t = p.task("b.txt", "task's\n");
        std::fs::remove_file(folder.join("b.txt")).unwrap();
        if more {
            p.works(t, "a.txt", "task's\n");
            std::fs::write(folder.join("a.txt"), "project's\n").unwrap();
        }
        worktree::commit_all(&folder, "newer", "test").unwrap();
        pause(&p, 5);
        assert_eq!(p.e.update(t, false).is_err(), more);
        let view = p.e.versions_view(t).unwrap();
        assert_eq!(view["both_changed"], json!(["b.txt"]));
        (p, t)
    }

    fn pause(p: &Place, ts: i64) {
        let sql = format!("UPDATE projects SET paused_ts = {ts} WHERE id = ?1");
        p.set(&sql, p.project);
    }

    fn keep(p: &Place, t: i64) -> R<Value> {
        p.e.settle_versions(t, &json!({"choices": {"b.txt": "agent"}}))
    }

    /// The lines of the conversation in the answer, from the one that says what was kept.
    fn told(view: &Value) -> Vec<&str> {
        let events = view["events"].as_array().unwrap();
        let kept = |e: &Value| e["data"]["kept_version"] == "b.txt";
        let texts = events.iter().skip_while(|e| !kept(e));
        texts.filter_map(|e| e["data"]["text"].as_str()).collect()
    }

    #[test]
    fn a_choice_is_refused_with_what_is_true_of_the_task() {
        let p = place("choose-refused", false);
        let t = p.task("a.txt", "two\n");
        for (state, says) in [
            ("new", "this task has not started: there is nothing"),
            ("merged", "this task is finished already: there is"),
            ("done", "this task is closed already: there is"),
            ("discarded", "this task is discarded already: there is"),
            ("working", "the agent is at work in this task"),
            ("idle", "there is nothing to choose in this task any more"),
        ] {
            let sql = format!("UPDATE tasks SET state = '{state}' WHERE id = ?1");
            p.set(&sql, t);
            let said = keep(&p, t).unwrap_err().text;
            assert!(said.starts_with(says), "{state}: {said}");
        }
        // The end of its turn is still handled.
        let sql = "UPDATE sessions SET state = 'running' WHERE task_id = ?1";
        p.set(sql, t);
        assert!(keep(&p, t).unwrap_err().text.contains("is at work"));
    }

    #[test]
    fn a_kept_choice_is_answered_as_kept_where_the_agent_cannot_go_on() {
        let (p, t) = waits("choose-paused", true);
        let view = keep(&p, t).unwrap();
        let lines = told(&view);
        assert_eq!(
            *lines.last().unwrap(),
            "Your choice is kept. The agent has not gone on with the other files yet: the project \"p\" is paused: \
             resume it on its page first. Once that is put right, update the task again to go on."
        );
        assert!(!p.e.versions_dir(t).exists());
        let again = keep(&p, t).unwrap_err().text;
        assert_eq!(again, "there is nothing to choose in this task any more");
    }

    #[test]
    fn a_kept_choice_whose_agent_waits_for_a_restart_goes_on() {
        let (p, t) = waits("choose-held", true);
        pause(&p, 0);
        let ask = restart::Ask {
            wait: Some(60),
            ..Default::default()
        };
        p.e.restart_ask(ask, restart::How::InPlace, 0).unwrap();
        let view = keep(&p, t).unwrap();
        let lines = told(&view).join("\n");
        assert!(lines.contains("once Workroom has restarted."), "{lines}");
        assert!(!lines.contains("Your choice is kept"), "{lines}");
    }

    #[test]
    fn a_kept_choice_whose_update_cannot_be_committed_is_kept_and_an_update_ends_it() {
        let (p, t) = waits("choose-uncommitted", false);
        // Git makes no commit while another holds the branch.
        let heads = p.dir.join("project/.git/refs/heads");
        let lock = heads.join(format!("task/t{t}.lock"));
        std::fs::write(&lock, "").unwrap();
        let view = keep(&p, t).unwrap();
        let last = told(&view).last().unwrap().to_string();
        assert!(
            last.starts_with("Your choice is kept. The update is not through yet: "),
            "{last}"
        );
        std::fs::remove_file(&lock).unwrap();
        p.e.update(t, false).unwrap();
        assert!(!p.e.combining(t));
    }

    fn docx(paragraphs: &[&str]) -> Vec<u8> {
        let body: String = paragraphs
            .iter()
            .map(|p| format!("<w:p><w:r><w:t>{p}</w:t></w:r></w:p>"))
            .collect();
        let xml = format!("<w:document><w:body>{body}</w:body></w:document>");
        office::tests::zip_of(&[("word/document.xml", &xml)])
    }

    #[test]
    fn what_changed_in_a_document_is_told_by_paragraph() {
        let start = docx(&["Offer", "The price is 100.", "Delivery in May.", "Regards"]);
        let now = docx(&[
            "Offer",
            "The price is 120.",
            "Delivery in May.",
            "Two years.",
            "Regards",
        ]);
        assert_eq!(
            changes("o.docx", &start, &now).unwrap(),
            [
                "was \u{201c}The price is 100.\u{201d}, now \u{201c}The price is 120.\u{201d}",
                "added \u{201c}Two years.\u{201d}"
            ]
        );
        assert_eq!(
            changes("o.docx", &now, &start).unwrap()[1],
            "removed \u{201c}Two years.\u{201d}"
        );
        assert!(changes("o.docx", &start, &start).unwrap()[0].starts_with("nothing in its text"));
        assert!(changes("o.docx", &start, b"PK\0").is_none());
        assert!(changes("o.png", &start, &now).is_none());
        let many: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let told = changes("o.docx", &docx(&[]), &docx(&many)).unwrap();
        assert_eq!(told.len(), TOLD + 1);
        assert_eq!(told[TOLD], "and 60 more changes");
    }

    #[test]
    fn what_changed_in_a_spreadsheet_is_told_by_cell() {
        let a = json!([{"name": "Budget", "rows": [["Rent", "100"], ["Food"]]}, {"name": "Old", "rows": []}]);
        let b = json!([{"name": "Budget", "rows": [["Rent", "120"], ["Food", "40"]]}, {"name": "New", "rows": [["x"]]}]);
        assert_eq!(
            cells_changed(&a, &b),
            [
                "removed the sheet \u{201c}Old\u{201d}",
                "Budget, B1: was 100, now 120",
                "Budget, B2: was empty, now 40",
                "added the sheet \u{201c}New\u{201d}",
                "New, A1: was empty, now x",
            ]
        );
        assert_eq!(cell_name(3, 1), "B4");
        assert_eq!(cell_name(0, 27), "AB1");
    }

    /// The most usual way to combine two offers changes one paragraph into what neither side had.
    #[test]
    fn a_document_counts_as_made_of_both_when_it_has_something_of_each() {
        let start = docx(&["The price is 100, delivery in April."]);
        let ours = docx(&["The price is 100, delivery in May."]);
        let theirs = docx(&["The price is 120, delivery in April."]);
        let is = |wrote: &[u8]| counts("o.docx", Some(&start), &ours, &theirs, wrote);
        assert!(is(&docx(&["The price is 120, delivery in May."])).is_ok());
        // It went on with its own version, or took the other's and changed something else.
        assert!(is(&docx(&["The price is 100, delivery in May.", "Regards"])).is_err());
        assert!(is(&docx(&["The price is 120, delivery in April.", "Regards"])).is_err());
        assert!(is(b"half a file").unwrap_err().contains("cannot be opened"));
        // A side that only took something away brought nothing that could be looked for.
        let less = docx(&["The price is 100."]);
        assert!(counts(
            "o.docx",
            Some(&start),
            &less,
            &theirs,
            &docx(&["The price is 120."])
        )
        .is_ok());
        // What cannot be read is the agent's word.
        assert!(counts("o.docx", None, b"x", b"y", b"z").is_ok());
    }

    #[test]
    fn who_changed_a_file_is_said_in_words() {
        let t = Who::Task("Autumn budget".into());
        let of = |f: &str, w: &Who| (f.to_string(), w.clone());
        assert_eq!(
            changed_words(&[of("a.docx", &t), of("b.txt", &Who::You), of("c.xlsx", &t)]),
            "The task \u{201c}Autumn budget\u{201d} changed a.docx and c.xlsx too, and you changed b.txt too"
        );
        assert_eq!(
            changed_words(&[of("a.docx", &Who::Newer)]),
            "The project has a newer version of a.docx"
        );
        assert_eq!(in_a_name("Q3/Q4: \"new\" prices..."), "Q3 Q4 new prices");
        assert_eq!(in_a_name("///"), "another task");
    }

    #[test]
    fn a_finish_names_its_task() {
        assert_eq!(
            finished_task("Merge task T12: Offer (Workroom)\n\nx"),
            Some(12)
        );
        assert_eq!(finished_task("Merge task T12: Offer"), None);
        assert_eq!(finished_task("Add T12: (Workroom)"), None);
    }
}
