//! Whether git can read a task's folder, and its copies of other projects, before anything is to write there: its `.git`
//! may be gone or point nowhere, or the project was moved away. What the agent did there could be saved in no commit.
//!
//! One question ([`Engine::copy_unread`]) and one sentence ([`Unread::said`]) for all who ask: a turn's start
//! (`turn/begin.rs`), a message that waits for it (`composer/`), Update, Finish, Discard and a check. Git's own words are
//! never in the sentence, only under Details.
//!
//! Area: Accounts and agents.

use super::*;

/// How long after a first no git is asked again, before anybody hears of it: it may have failed for a moment.
const ASKED_AGAIN: Duration = Duration::from_millis(300);
/// How much is kept of what git says.
const GIT_SAID: usize = 500;

/// Why a task's folder can't be read.
pub(super) struct Unread {
    /// What can't be read, and where it is.
    pub what: String,
    /// What the person can do, after what is so of the folder.
    then: &'static str,
    /// The same to who asked for something that is refused: that does not go by itself later.
    again: &'static str,
    git: String,
    /// It is no folder to set aside: it may be well, as its project can't be read or git does not start, or it is gone.
    pub away: bool,
    /// The task can go on in a new copy (`new_copy.rs`): its project is well, and only this folder is not.
    pub new_copy: bool,
}

impl Unread {
    /// The sentence, without its last full stop.
    pub(super) fn said(&self) -> String {
        self.with(self.then)
    }

    /// The same where what was asked for is refused, and does not wait.
    pub(super) fn refused(&self) -> Refusal {
        no(409, self.with(self.again))
    }

    fn with(&self, then: &str) -> String {
        let kept = (!self.away).then_some(" Nothing in it was changed.");
        format!("{}.{} {then}", self.what, kept.unwrap_or_default())
    }

    /// A line of the conversation about it, without its text. With `new_copy` the page offers that press beside it.
    pub(super) fn note(&self) -> Value {
        json!({"error": true, "warn": true, "output": self.git, "unread": self.what, "new_copy": self.new_copy})
    }
}

/// Whether git can read a project's folder: a repository, or a plain folder whose history Workroom keeps.
pub(super) fn can_read(repo: &Path) -> bool {
    worktree::is_worktree(repo) || (worktree::is_kept(repo) && worktree::head(repo).is_ok())
}

impl Engine {
    /// Why git can't read this copy of the task `task_id` (its own row, or a part's), if it can't. Asked twice, but where
    /// the conversation says so already.
    pub(super) fn copy_unread(&self, copy: &Value, task_id: i64) -> Option<Unread> {
        let first = self.copy_unread_now(copy, task_id)?;
        if self.unread_told(task_id).0 == first.what {
            return Some(first);
        }
        std::thread::sleep(ASKED_AGAIN);
        self.copy_unread_now(copy, task_id)
    }

    fn copy_unread_now(&self, copy: &Value, task_id: i64) -> Option<Unread> {
        // One that has none yet gets it as it starts.
        let folder = copy["worktree"].as_str().filter(|w| !w.is_empty())?;
        let (wt, there) = (Path::new(folder), Path::new(folder).is_dir());
        if there && worktree::is_worktree(wt) {
            return None;
        }
        let project = self
            .row("projects", copy["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        let repo = project.folder();
        let git = worktree::head(if there { wt } else { Path::new(repo) }).err();
        let git = clip(&git.unwrap_or_default(), GIT_SAID);
        let other = project["name"].as_str().filter(|_| copy["id"] != task_id);
        let whose = other.map_or("This task's folder".to_string(), |name| {
            format!("This task's copy of {name}")
        });
        let mut new_copy = false;
        let (what, then, again, away) = if git.starts_with("git could not be started") {
            let what = format!("Git could not be started, so nothing can be saved in {folder}");
            let then = "What waits here goes on by itself once it can be";
            (what, then, "Try again once it can be", true)
        } else if !can_read(Path::new(repo)) {
            let what = match other {
                Some(name) => format!("The folder of the project {name} can't be read"),
                None => "The project's folder can't be read".to_string(),
            };
            let then = "Put it back, and what waits here goes on by itself";
            let what = format!("{what}. It was at {repo}");
            (what, then, "Put it back, then try again", true)
        } else if there {
            new_copy = true;
            let what = format!("{whose} can't be read as a git copy any more: {folder}");
            let then = "\"Go on in a new copy\", in this task's conversation on Workroom's page, sets it aside whole, and the task goes on from its last saved work";
            (what, then, then, false)
        } else {
            new_copy = true;
            let what = format!("{whose} is not there any more: {folder}");
            let then = "\"Go on in a new copy\", in this task's conversation on Workroom's page, makes it again, and the task goes on from its last saved work";
            (what, then, then, true)
        };
        Some(Unread {
            what,
            then,
            again,
            git,
            away,
            new_copy,
        })
    }

    /// The copies of the task that can't be read, each with why. A finished or discarded task has none on purpose, and
    /// neither has a part whose work is in its project.
    pub(super) fn unread_copies(&self, task: &Value) -> Vec<(Value, Unread)> {
        if TaskState::is_closed(task) {
            return Vec::new();
        }
        let id = task["id"].as_i64().unwrap_or(0);
        let mut copies = self.parts_of(id).unwrap_or_default();
        copies.retain(|p| !TaskState::is_closed(p));
        copies.insert(0, task.clone());
        let unread = |copy: Value| self.copy_unread(&copy, id).map(|unread| (copy, unread));
        copies.into_iter().filter_map(unread).collect()
    }

    /// The one to say: one that a new copy does not help goes first, as that press is refused while it stands.
    pub(super) fn copies_unread(&self, task: &Value) -> Option<Unread> {
        let all = self
            .unread_copies(task)
            .into_iter()
            .map(|(_, unread)| unread);
        all.min_by_key(|unread| unread.new_copy)
    }

    /// The same before a turn, where that turn may write, or is a step's own: that one's end needs git too. `ask`: what
    /// Workroom asks for with it, which changes the work whatever the step lets its own agent do.
    pub(super) fn unread_for_turn(
        &self,
        task: &Value,
        ask: writer::Ask,
        by: &str,
    ) -> Option<Unread> {
        let keeps_nothing = || self.step_access(task).is_ok_and(Access::keeps_nothing);
        // Once a step of its own was refused, a message waits behind that one.
        let told = || self.unread_told(task["id"].as_i64().unwrap_or(0)).0;
        let own = by.starts_with("workflow:");
        if ask == writer::Ask::Nothing && !own && keeps_nothing() && told().is_empty() {
            return None;
        }
        self.copies_unread(task)
    }

    /// Refuse what needs the task's folder where that can't be read. What the person asked for says it in the
    /// conversation too, with the press; a workflow that stops for it says it there itself ([`Engine::with_unread`]).
    pub(super) fn needs_its_copies(&self, task: &Value, by: &str) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let refused = |unread: Unread| Err(self.unread_refused(id, by, &unread));
        self.copies_unread(task).map_or(Ok(()), refused)
    }

    pub(super) fn unread_refused(&self, task_id: i64, by: &str, unread: &Unread) -> Refusal {
        if !by.starts_with("workflow") {
            self.say_unread(task_id, unread);
        }
        unread.refused()
    }

    /// The line that says a workflow stopped for `why`, with what the press beside it needs where a folder is the reason.
    pub(super) fn with_unread(&self, task_id: i64, why: &str, mut note: Value) -> Value {
        let task = self.row("tasks", task_id).unwrap_or_default();
        let unread = self.copies_unread(&task).filter(|u| why.contains(&u.what));
        if let (Some(unread), Some(note)) = (unread, note.as_object_mut()) {
            note.extend(unread.note().as_object().cloned().unwrap_or_default());
        }
        note
    }

    /// Say it in the conversation: once for each reason, however many messages and looks come after it.
    pub(super) fn say_unread(&self, task_id: i64, unread: &Unread) {
        if self.unread_told(task_id) != (unread.what.clone(), unread.new_copy) {
            let mut note = unread.note();
            note["text"] = json!(format!("{}.", unread.said()));
            self.emit(task_id, 0, "note", note);
        }
    }

    /// What the conversation said last of it since the task's last turn began, it was taken up again or got a new copy, and
    /// whether with the press for one; empty for nothing.
    pub(super) fn unread_told(&self, task_id: i64) -> (String, bool) {
        let sql = "SELECT json_extract(data, '$.unread') AS what, json_extract(data, '$.new_copy') = 1 AS new FROM events \
                   WHERE task_id = ?1 AND (kind = 'prompt' OR kind = 'note' AND json_valid(data) \
                   AND (json_extract(data, '$.unread') IS NOT NULL OR json_extract(data, '$.new_copy_made') IS NOT NULL \
                   OR json_extract(data, '$.reopened') = 1)) ORDER BY id DESC LIMIT 1";
        let last = self.db(|c| db::one(c, sql, params![task_id])).ok();
        let last = last.flatten().unwrap_or_default();
        let what = last["what"].as_str().unwrap_or("").to_string();
        (what, last["new"] == 1)
    }

    /// Why work that lies in the task's folder could not be saved, and the note that says so but for its text: this where
    /// the folder can't be read, else what git said (`why`).
    pub(super) fn not_saved_why(&self, task_id: i64, why: &str) -> (String, Value) {
        let task = self.row("tasks", task_id).unwrap_or_default();
        match self.copies_unread(&task) {
            Some(unread) => (format!("{}. {}", unread.what, unread.then), unread.note()),
            None => (clip(why, 600), json!({"error": true})),
        }
    }
}
