//! "Go on in a new copy": the person's one press where git can't read a task's folder, or it is gone (`copy_unread.rs`).
//! Each copy of the task that is so, and no other, is set aside whole (`tidy.rs`) and made again on its branch, from the
//! last saved work. The task is not closed on the way. What waited for the folder then goes on by itself: a step that was
//! refused, or a first start, at once; a cut turn and messages with the clock's next look.
//!
//! Each copy is done whole before the next one, and says so in the conversation: stopped or refused in between, the next
//! press goes on from there.
//!
//! Area: Upkeep.

use super::*;

const ELSEWHERE: &str = "Nothing was moved. Switch that folder to another branch, then press again";

/// What a turn that was cut is told of its work, and what in a new copy instead.
fn instead() -> [(&'static str, &'static str); 4] {
    let [committed, kept] = not_kept::ALL_KEPT;
    let [work, nothing] = rest::NOTHING_LOST;
    [
        (committed, ""),
        (kept, ""),
        (work, "Go on from where it is."),
        (nothing, "Go on from where you were."),
    ]
}

impl Engine {
    pub(super) fn go_on_in_new_copy(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        if *body != json!({"new_copy": true}) {
            return Err(no(400, "new_copy is true, and goes alone"));
        }
        self.require_consent()?;
        self.not_given_up(task_id)?;
        if let Some(why) = self.task_held(task_id) {
            return Err(no(409, why));
        }
        self.not_while_flowing(task_id)?;
        let claim = self.flow_claim(task_id)?;
        // Let go of before anything starts: each start takes it, and it is one for all tasks.
        let gate = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        if TaskState::is_closed(&task) {
            let text = "this task is finished or discarded: write to it to take it up again";
            return Err(no(409, text));
        }
        self.nothing_at_work(task_id)?;
        let copies = self.unread_copies(&task);
        if let Some((_, unread)) = copies.iter().find(|(_, unread)| !unread.new_copy) {
            return Err(unread.refused());
        }
        for (copy, _) in &copies {
            self.can_be_made_again(copy, task["state"] == TaskState::New)?;
        }
        if copies.is_empty() {
            return self.task_view(task_id);
        }
        self.drop_task_lives(task_id);
        self.drop_task_copies(task_id);
        if copies.iter().any(|(copy, _)| copy["id"] == task_id) {
            self.clear_versions(task_id);
        }
        for (copy, _) in &copies {
            self.make_copy_again(task_id, copy)?;
        }
        if self.finish_combining(task_id) {
            self.finish_let_go(task_id, "its folder got a new copy");
        }
        drop(gate);
        let flow = actions::Flow::of(&task);
        let folder = |copy: &Value| copy["worktree"].as_str().unwrap_or("").to_string();
        if copies.iter().any(|(c, _)| flow.stopped_for(&folder(c))) {
            let again = json!({"step": task["step"], "again": true});
            self.move_task_with(claim, task_id, &again)?;
            return self.task_view(task_id);
        }
        drop(claim);
        // A first turn that never began. One that waits, for room or a reset, starts from there.
        let note = task["note"].as_str().unwrap_or("");
        let tried =
            task["workflow"] == crate::workflows::BUILTIN || note.starts_with("the start failed");
        let waits = || {
            let session = self.author_session(task_id);
            self.in_line(task_id)
                || session.is_ok_and(|s| self.waits_for_reset(s["id"].as_i64().unwrap_or(0)))
        };
        if task["state"] == TaskState::New && tried && !self.is_chat(task_id) && !waits() {
            return self.start_task(task_id);
        }
        self.task_view(task_id)
    }

    /// Nothing reads or writes in the task's copies now. The caller holds the item and the gate its turns start through.
    fn nothing_at_work(&self, task_id: i64) -> R<()> {
        let busy = if self.bringing_back(task_id) {
            "the work of this task's cut turn is still being brought back; press again in a moment"
        } else if self.running_session(task_id)?.is_some()
            || lock(&self.following).contains_key(&task_id)
        {
            "a turn is running in this task; wait for it or stop it first"
        } else if lock(&self.checking).contains_key(&task_id)
            || self.quick_after_runs(task_id)
            || self.check_line.busy(task_id)
        {
            "a check of this task is running; wait for it or stop it first"
        } else if self.finish_goes_on(task_id) {
            "this task's work is going into the project now; press again once that is done"
        } else {
            return self.finish_not_owed(task_id);
        };
        Err(no(409, busy))
    }

    /// Asked of every copy before anything is moved: its branch is there, and free. A task that never `began` has nothing
    /// on it, and may begin on a new one.
    fn can_be_made_again(&self, copy: &Value, never_began: bool) -> R<()> {
        let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0))?;
        let repo = Path::new(project.folder());
        let (branch, wt) = (copy["branch"].as_str(), copy["worktree"].as_str());
        let (branch, wt) = (branch.unwrap_or(""), Path::new(wt.unwrap_or("")));
        if !worktree::branch_exists(repo, branch) {
            let text = format!("The branch {branch}, which holds this task's saved work, is not in the project any more, so no new copy can be made of it. Nothing was moved");
            return if never_began {
                Ok(())
            } else {
                Err(no(409, text))
            };
        }
        match worktree::checked_out_at(repo, branch) {
            Ok(Some(at)) if at != wt && at.canonicalize().ok() != wt.canonicalize().ok() => {
                let text = format!("The branch {branch} is checked out in {}, so no new copy can be made on it. {ELSEWHERE}", at.display());
                Err(no(409, text))
            }
            _ => Ok(()),
        }
    }

    fn make_copy_again(&self, task_id: i64, copy: &Value) -> R<()> {
        let id = copy["id"].as_i64().unwrap_or(0);
        let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0))?;
        let repo = Path::new(project.folder());
        let (branch, wt) = (copy["branch"].as_str(), copy["worktree"].as_str());
        let (branch, wt) = (branch.unwrap_or(""), Path::new(wt.unwrap_or("")));
        let moved = match wt.is_dir() {
            true => self.set_copy_aside(copy, None).map_err(|e| no(409, e))?,
            false => None,
        };
        worktree::drop_joining(repo, wt);
        // Not moved now: a press before this one, or a stop in the middle, may have.
        let before = moved.map(|at| at.to_string_lossy().into_owned());
        let before = before.or_else(|| self.lies_aside(task_id, Some(id)));
        let had = worktree::branch_exists(repo, branch);
        let made = worktree::worktree_readd(repo, wt, branch, project.base_branch());
        let name = project["name"].as_str().filter(|_| id != task_id);
        let whose = name.map_or(String::new(), |name| format!(" of {name}"));
        let head = made.map_err(|e| {
            let (why, no_room) = discard_keeps::why_not(&e, crate::disk::free_now(&self.home));
            let why = if no_room { why } else { "git refused it, with the words under Details in the conversation".into() };
            let at = before.as_ref().map_or(String::new(), |at| {
                format!(" The folder from before is at {at}, with everything in it.")
            });
            let text = format!("The new copy{whose} could not be made: {why}.{at} Once that is mended, press \"Go on in a new copy\" again.");
            let unread = self.copy_unread(copy, task_id);
            let mut note = unread.map_or(json!({"error": true}), |unread| unread.note());
            (note["text"], note["output"]) = (json!(text), json!(clip(&e, 500)));
            self.emit(task_id, 0, "note", note);
            no(409, text)
        })?;
        self.db(|c| {
            let sql = "UPDATE tasks SET head_sha = ?1, base_sha = CASE WHEN ?2 THEN base_sha ELSE ?1 END WHERE id = ?3";
            db::exec(c, sql, params![head, had, id])
        })?;
        let detail =
            json!({"what": "folder made again", "folder": wt, "head": head, "was": before});
        self.note(id, "person", "work.problem", detail);
        let (person, agent) = match &before {
            Some(at) => (
                format!("Its folder from before is at {at}: files that were not saved are only in there."),
                format!("The folder from before is at {at}, outside your sandbox: ask the person for what you need from it."),
            ),
            None => ("Files that were not saved are not in it.".into(), "The folder from before is gone.".into()),
        };
        let text = format!(
            "The task goes on in a new copy{whose}, made from its last saved work. {person}"
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text, "new_copy_made": id}),
        );
        let told = format!("Your working folder{whose} was made again from the task's last saved work: files that were not saved are not in it. {agent}");
        let kept = self.flow_kept(task_id, words_kept::NEW_COPY);
        let earlier = kept["told"].as_str().filter(|_| kept["turn"].is_null());
        let told = earlier.map_or(told.clone(), |earlier| format!("{earlier} {told}"));
        self.flow_keep(task_id, words_kept::NEW_COPY, &json!({"told": told}));
        self.not_kept_after_all(task_id)
    }

    /// A turn that waits was told that all it had written is there. In the new copy it is not.
    fn not_kept_after_all(&self, task_id: i64) -> R<()> {
        let waiting = [
            "UPDATE resume_after_limit SET prompt = replace(prompt, ?2, ?3), extra = replace(extra, ?2, ?3) WHERE task_id = ?1",
            "UPDATE turn_line SET prompt = replace(prompt, ?2, ?3), extra = replace(extra, ?2, ?3) WHERE task_id = ?1",
            "UPDATE turn_behind SET turn = replace(turn, ?2, ?3) WHERE task_id = ?1",
        ];
        self.db(|c| {
            for sql in waiting {
                for (said, now) in instead() {
                    db::exec(c, sql, params![task_id, said, now])?;
                }
            }
            Ok(())
        })
    }

    /// The same for a turn on its way already: what it is asked was read before the press, and it waited for the item's
    /// start meanwhile. Asked under that lock.
    pub(super) fn words_in_new_copy(
        &self,
        task_id: i64,
        text: &str,
        extra: &mut composer::Extra,
    ) -> String {
        let waited = extra.has_row || extra.from_line;
        let kept = waited.then(|| self.flow_kept(task_id, words_kept::NEW_COPY));
        if !kept.is_some_and(|k| k.is_object() && k["turn"].is_null()) {
            return text.to_string();
        }
        let as_it_is = |words: &str| {
            let words = words.to_string();
            instead()
                .iter()
                .fold(words, |words, (said, now)| words.replace(said, now))
        };
        extra.preface = as_it_is(&extra.preface);
        as_it_is(text)
    }
}
