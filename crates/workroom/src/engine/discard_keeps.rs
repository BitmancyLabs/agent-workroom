//! What lies in a task's copies when it is discarded is saved before anything goes: on its branch, or, while two versions
//! of a file are not combined there, beside it (`worktree::save_beside`), so that the branch keeps its last good commit.
//! The conversation says where, and so does the reopening. That is found again by what the Discard wrote down, never by a
//! branch's name: another Workroom may work in the same repository.
//!
//! Area: Finish.

use super::not_kept::Tree;
use super::*;

/// How many files a line of the conversation offers or names.
const MOST: usize = 20;

/// What was saved beside the branches of a task's copies, told as its Discard goes on.
#[derive(Default)]
pub(super) struct Beside {
    /// What the line that says the task is discarded says of it, and the files to get there.
    text: String,
    get: Vec<Value>,
    /// Each for the record: of which task or part, where, and which files hold two versions.
    pub saved: Vec<Value>,
    /// The copies that git can't read: they are to be set aside whole (`Engine::set_copy_aside`).
    pub unreadable: Vec<Value>,
}

impl Beside {
    /// The line that says the task is discarded, beginning with `text`.
    pub(super) fn note(self, text: String) -> Value {
        let mut note = json!({"text": text + &self.text});
        if !self.saved.is_empty() {
            note["get"] = json!(self.get);
            note["saved_beside"] = json!(self.saved);
        }
        note
    }

    fn add(&mut self, id: i64, within: &str, project: &Value, saved: &worktree::SavedBeside) {
        let (branch, dir) = (&saved.branch, Path::new(project.folder()));
        let (place, all) = if kept::is_kept(project) {
            let all = "all stay with the project, and this task's agent can bring them back if you write to it again";
            (
                format!("with the project{}", within.replacen(" in", "", 1)),
                all,
            )
        } else {
            let place = format!("beside it, on the branch {branch}{within}");
            (place, "all are on that branch")
        };
        let of = |there: bool| saved.files.iter().filter(move |f| f.0 == there);
        let (n, had) = (of(true).count(), self.get.len());
        for (_, file) in of(true).take(MOST - had) {
            let v = worktree::version_at(dir, branch, file).filter(|v| v.is_plain());
            self.get.extend(v.map(|v| {
                json!({"says": format!("Get {file}{within}"), "name": file.rsplit('/').next(), "object": v.object, "part": id})
            }));
        }
        let got = self.get.len() - had;
        self.text += &format!(" Work that was not combined yet is saved {place}. You can get {got} of its {n} files here; {all}.");
        let gone: Vec<_> = of(false).map(|f| f.1.clone()).collect();
        for (what, files) in [("Two versions", &saved.open), ("Removed", &gone)] {
            if !files.is_empty() {
                let named = files[..files.len().min(MOST)].join(", ");
                self.text += &match files.len().saturating_sub(MOST) {
                    0 => format!(" {what}: {named}."),
                    more => format!(" {what}: {named} and {more} more."),
                };
            }
        }
        self.saved.push(json!({"task": id, "place": place, "branch": branch, "files": saved.files.len(), "not_combined": saved.open}));
    }
}

impl Engine {
    /// Save what is not committed yet in the task's copy and in its copies of other projects. An error means that one
    /// could not be saved, and that nothing was let go. A folder that is no working worktree any more has nothing git can
    /// save, and a task whose project is gone could never be discarded otherwise: it is to be set aside as it is.
    pub(super) fn save_copies(&self, task: &Value) -> R<Beside> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let mut beside = Beside::default();
        for copy in [vec![task.clone()], self.parts_of(task_id)?].concat() {
            let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
            if !wt.is_dir() {
                continue;
            }
            if !worktree::is_worktree(wt) {
                beside.unreadable.push(copy);
                continue;
            }
            let id = copy["id"].as_i64().unwrap_or(0);
            let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0))?;
            let name = project["name"].as_str().filter(|_| id != task_id);
            let within = name.map_or(String::new(), |n| format!(" in {n}"));
            let saved = self.save_copy(task_id, &copy, wt, name);
            let saved = saved.map_err(|e| {
                let free = crate::disk::free_now(&self.home);
                let why = if e.contains("No space left") || free.is_some_and(|b| b < 1 << 20) {
                    "there is no room left on the disk"
                } else {
                    e.split_once(" failed: ").map_or(&*e, |(_, said)| said)
                };
                no(409, format!("nothing was discarded: the work not saved yet{within} could not be saved: {why}. The task's folder is {}", wt.display()))
            })?;
            if let Some(saved) = saved {
                beside.add(id, &within, &project, &saved);
            }
        }
        Ok(beside)
    }

    /// Where the last Discard set the task's folder aside (`Engine::set_copy_aside`). One set aside before the task was
    /// last taken up again, or its keep undone, says nothing of what that Discard saved.
    pub(super) fn lies_aside(&self, task_id: i64) -> Option<String> {
        let sql = "SELECT json_extract(data, '$.set_aside') AS at FROM events WHERE task_id = ?1 AND kind = 'note' \
                   AND json_valid(data) AND json_extract(data, '$.set_aside') IS NOT NULL \
                   AND id > (SELECT COALESCE(MAX(id), 0) FROM events WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                   AND (json_extract(data, '$.reopened') = 1 OR json_extract(data, '$.unkept') = 1)) ORDER BY id DESC LIMIT 1";
        let row = self.db(|c| db::one(c, sql, params![task_id])).ok()??;
        row["at"].as_str().map(str::to_string)
    }

    fn save_copy(
        &self,
        task_id: i64,
        copy: &Value,
        wt: &Path,
        project: Option<&str>,
    ) -> Result<Option<worktree::SavedBeside>, String> {
        // Asked first, as it writes nothing: with nothing to save, a full disk is no hindrance.
        if worktree::uncommitted_work(wt)? == 0 {
            return Ok(None);
        }
        if worktree::merge_head(wt).is_none() && worktree::unmerged(wt)?.is_empty() {
            let id = copy["id"].as_i64().unwrap_or(0);
            let saved = self.save_rest(id, wt, "work not yet committed, at discard");
            return saved.map(|_| None);
        }
        let within = project.map_or(String::new(), |name| format!("{name}/"));
        self.drop_tokens(task_id, 0, &Tree { wt, within }, &[])?;
        let branch = copy["branch"].as_str().unwrap_or("");
        let name = branch.rsplit('/').next().unwrap_or("");
        let what = format!("T{task_id}: work not combined yet, at discard");
        worktree::save_beside(wt, name, &what)
    }

    /// What discarding the task left beside its branches and is there still: as the end of a sentence that says the branch
    /// is back, for the person and for the agent.
    pub(super) fn lies_beside(&self, task_id: i64) -> R<Option<(String, String)>> {
        let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%\"saved_beside\":%' ORDER BY id";
        let notes = self.db(|c| db::rows(c, sql, params![task_id]))?;
        let copies = self.copies_of_parts(task_id).unwrap_or_default();
        let (mut person, mut agent) = (Vec::new(), Vec::new());
        for note in notes {
            let note: Value =
                serde_json::from_str(note["data"].as_str().unwrap_or("")).unwrap_or_default();
            for b in note["saved_beside"].as_array().into_iter().flatten() {
                let (id, branch) = (b["task"].as_i64().unwrap_or(0), &b["branch"]);
                let branch = branch.as_str().unwrap_or("");
                let of = self.row("tasks", id)?["project_id"].as_i64().unwrap_or(0);
                let project = self.row("projects", of)?;
                let here = copies.iter().find(|c| c.id == id);
                let here = here.map_or(String::new(), |c| format!(" in {}", c.here()));
                let told = format!("the branch {branch}{here}");
                let there = worktree::branch_exists(Path::new(project.folder()), branch);
                if there && !agent.contains(&told) {
                    agent.push(told);
                    person.push(b["place"].as_str().unwrap_or("").to_string());
                }
            }
        }
        let and = |places: Vec<String>| places.join(", and ");
        Ok((!agent.is_empty()).then(|| {
            (
                format!(". Unfinished work is saved {}.", and(person)),
                format!(
                    ", and beside it {} holds work that was not combined and has files with marks in them: take from it \
                     (`git show BRANCH:FILE`) only what you are asked for.",
                    and(agent)
                ),
            )
        }))
    }
}
