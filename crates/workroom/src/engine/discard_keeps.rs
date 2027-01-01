//! What lies in a task's copies when it is discarded is saved before anything goes: on its branch, or, while two versions
//! of a file are not combined there, beside it (`worktree::save_beside`), so that the branch keeps its last good commit.
//! The conversation says where, and so does the reopening. That is found again by what the Discard wrote down, never by a
//! branch's name: another Workroom may work in the same repository.
//!
//! What can't be saved holds the Discard back, and the refusal names the folder and why. Pressed again with just that
//! still in the way, the folder is set aside (`Engine::aside_now`). What was told is in memory only: a restart forgets it.
//!
//! Area: Finish.

use super::not_kept::Tree;
use super::*;
use std::time::Instant;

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
    /// The copies to set aside whole (`Engine::set_copy_aside`): one that git can't read, or, with why, one whose work
    /// can't be saved.
    pub aside: Vec<(Value, Option<String>)>,
}

/// The last refusal of a task's Discard: why each copy could not be saved, the task's last turn then, and when it was told.
pub(super) type Told = ((Vec<(i64, String)>, i64), Instant);

/// A copy whose work can't be saved: its row, " in PROJECT" where the task works in several, why, and whether that
/// is a refusal each time: room can be made, and the history of a submodule that can't be moved into its folder would go.
type Failed = (Value, String, String, bool);

/// A reason without what changes by itself from one try to the next: the name of git's temporary file in its own store,
/// and the number of a process. Any other word may be a file's name: where in doubt, it is another reason.
fn steady(why: &str) -> String {
    let (mut kept, mut before, mut quotes) = (String::new(), "", 0);
    for word in why.split_inclusive(char::is_whitespace) {
        let temporary = word.find("/tmp_obj_").filter(|at| {
            let store = word[..*at].strip_suffix(|c: char| c.is_ascii_hexdigit());
            let store = store.and_then(|s| s.strip_suffix(|c: char| c.is_ascii_hexdigit()));
            word.trim_start_matches(['\'', '"', '(']).starts_with('/')
                && store.is_some_and(|s| s.ends_with("/objects/"))
        });
        let bare = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        // Between quotation marks stands a name.
        let process = matches!(before.trim_end().trim_start_matches('('), "pid" | "process")
            && quotes % 2 == 0;
        match temporary {
            // Without the two letters of the folder it lies in, too: they come from the file's own sum.
            Some(at) => kept.push_str(&word[..at - 2]),
            None if process && !bare.is_empty() && bare.bytes().all(|b| b.is_ascii_digit()) => {}
            None => kept.push_str(word),
        }
        quotes += word.matches(['\'', '"']).count();
        before = word;
    }
    kept
}

/// Why a copy could not be saved, in words for the person, and whether that is a refusal each time ([`Failed`]).
pub(super) fn why_not(e: &str, free: Option<u64>) -> (String, bool) {
    if e.contains("Disk quota exceeded") {
        return ("the disk quota is used up".to_string(), true);
    }
    if e.contains("No space left") || free.is_some_and(|b| b < 1 << 20) {
        return ("there is no room left on the disk".to_string(), true);
    }
    let why = e.split_once(" failed: ").map_or(e, |(_, said)| said);
    let apart = why.contains(worktree::HISTORY_APART);
    (why.trim().trim_end_matches('.').replace('\n', " "), apart)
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
    /// save: it is to be set aside as it is. While its project can't be read, it may be well again later, so the person's
    /// first press is refused; the next goes through, as a task whose project is gone could never be discarded otherwise.
    /// All copies are looked at before a refusal. `pressed` is when the person asked for the Discard ([`Engine::aside_now`]).
    pub(super) fn save_copies(&self, task: &Value, pressed: Option<Instant>) -> R<Beside> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let mut beside = Beside::default();
        let mut failed = Vec::new();
        let copies = [vec![task.clone()], self.parts_of(task_id)?].concat();
        let several = copies.len() > 1;
        for copy in copies {
            let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
            if !wt.is_dir() {
                continue;
            }
            if let Some(unread) = self.copy_unread(&copy, task_id) {
                match pressed {
                    Some(_) if unread.away => {
                        failed.push((copy, String::new(), unread.what, false));
                    }
                    _ => beside.aside.push((copy, None)),
                }
                continue;
            }
            let id = copy["id"].as_i64().unwrap_or(0);
            let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0))?;
            let name = project["name"].as_str().filter(|_| id != task_id);
            let within = name.map_or(String::new(), |n| format!(" in {n}"));
            match self.save_copy(task_id, &copy, &project, name) {
                Ok(Some(saved)) => beside.add(id, &within, &project, &saved),
                Ok(None) => {}
                Err(e) => {
                    let (why, no_room) = why_not(&e, crate::disk::free_now(&self.home));
                    let name = project["name"].as_str().filter(|_| several);
                    let within = name.map_or(String::new(), |n| format!(" in {n}"));
                    failed.push((copy, within, why, no_room));
                }
            }
        }
        if failed.is_empty() {
            lock(&self.not_saved).remove(&task_id);
        } else {
            self.aside_now(task_id, &failed, pressed)?;
            let aside = failed
                .into_iter()
                .map(|(copy, _, why, _)| (copy, Some(why)));
            beside.aside.extend(aside);
        }
        Ok(beside)
    }

    /// The work in these copies can't be saved: may they be set aside? Only where the person was told just that before they
    /// pressed, with no turn since: a double click came before it was told. Else it is refused, with each folder and why.
    /// Workroom's own Discard is no press, and changes nothing of what the person was told.
    fn aside_now(&self, task_id: i64, failed: &[Failed], pressed: Option<Instant>) -> R<()> {
        let last = "SELECT COALESCE(MAX(t.id), 0) AS id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1";
        let last = self.db(|c| db::one(c, last, params![task_id]))?;
        let turn = last.and_then(|t| t["id"].as_i64()).unwrap_or(0);
        let id = |copy: &Value| copy["id"].as_i64().unwrap_or(0);
        let whys = failed.iter().map(|f| (id(&f.0), steady(&f.2)));
        let now = (whys.collect(), turn);
        let no_room = failed.iter().any(|f| f.3);
        if let Some(pressed) = pressed {
            let mut told = lock(&self.not_saved);
            let before = told.get(&task_id).filter(|(was, _)| *was == now);
            if no_room {
                told.remove(&task_id);
            } else if before.is_some_and(|(_, at)| pressed > *at) {
                return Ok(());
            } else {
                told.insert(task_id, (now, Instant::now()));
            }
        }
        let each = failed.iter().map(|(copy, within, why, _)| {
            let folder = copy["worktree"].as_str().unwrap_or("");
            format!("the work not saved yet{within} could not be saved: {why}. The task's folder is {folder}")
        });
        let apart = failed.iter().any(|f| f.2.contains(worktree::HISTORY_APART));
        let next = match failed {
            _ if apart => "Commit and push what is in each repository named here, or, if nobody needs it, take its folder out. Then discard the task again.",
            _ if no_room => "Make room, then discard the task again.",
            [_] => "If you discard the task again and this is still in the way, that folder is set aside with everything in it, and the task is discarded.",
            _ => "If you discard the task again and all this is still in the way, those folders are set aside with everything in them, and the task is discarded.",
        };
        let each = each.collect::<Vec<_>>().join(". Also, ");
        Err(no(409, format!("nothing was discarded: {each}. {next}")))
    }

    /// Where the last Discard set the task's folder aside (`Engine::set_copy_aside`). One set aside before the task was
    /// last taken up again, or its keep undone, says nothing of what that Discard saved; nor does one that a new copy took
    /// the place of (`new_copy.rs`), nor what lay there before the task was started (`before_start`). With `copy` only that copy's: the task's own, or a part's.
    pub(super) fn lies_aside(&self, task_id: i64, copy: Option<i64>) -> Option<String> {
        let sql = "SELECT json_extract(e.data, '$.set_aside') AS at FROM events e WHERE task_id = ?1 AND kind = 'note' \
                   AND json_valid(data) AND json_extract(data, '$.set_aside') IS NOT NULL \
                   AND json_extract(data, '$.before_start') IS NULL \
                   AND id > (SELECT COALESCE(MAX(id), 0) FROM events WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                   AND (json_extract(data, '$.reopened') = 1 OR json_extract(data, '$.unkept') = 1)) \
                   AND (?2 IS NULL OR instr(json_extract(e.data, '$.set_aside'), 'unreadable-copies/t' || ?2 || '-') > 0) \
                   AND NOT EXISTS (SELECT 1 FROM events m WHERE m.task_id = ?1 AND m.kind = 'note' AND m.id > e.id \
                   AND json_valid(m.data) AND instr(json_extract(e.data, '$.set_aside'), \
                   'unreadable-copies/t' || json_extract(m.data, '$.new_copy_made') || '-') > 0) ORDER BY id DESC LIMIT 1";
        let row = self
            .db(|c| db::one(c, sql, params![task_id, copy]))
            .ok()??;
        row["at"].as_str().map(str::to_string)
    }

    fn save_copy(
        &self,
        task_id: i64,
        copy: &Value,
        of: &Value,
        project: Option<&str>,
    ) -> Result<Option<worktree::SavedBeside>, String> {
        let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
        // Git would leave out what is in them with no more than a warning, and it would go with the copy.
        let repo = Path::new(of.folder());
        let mut held_nowhere = worktree::held_nowhere(wt, repo)?;
        if !held_nowhere.is_empty() {
            worktree::histories_fit(repo, wt, &mut held_nowhere, tidy::swap);
            return Err(worktree::held_nowhere_words(&held_nowhere));
        }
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

#[cfg(test)]
#[path = "discard_keeps_tests.rs"]
mod tests;
