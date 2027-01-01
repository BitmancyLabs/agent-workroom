//! Where a task stands, for a program that follows it: one word, what waits for an answer, and the few things a
//! reader asks next (the last reply, the check, what went wrong). `workroom task` prints it (`task_cli/`).
//!
//! The page works out the same from the whole view of a task (`stageOf` in web-app/src/lib/words.ts); a script should not
//! have to. A wait for the task is held here too, so that it ends when the task is at rest and not a moment before: a
//! turn that has ended is followed by the check, the workflow or a waiting message, and between the two the task's row
//! says `idle` while nothing is over yet ([`Engine::following`]).

use std::time::Instant;

use super::at_once::AtOnce;
use super::attempts_row::{one_row_each, say_choice};
use super::*;

/// The longest one request waits. A client that waits longer asks again, so a connection is never held for hours.
const LONGEST_WAIT: u64 = 50;
/// A wait looks when something happened to its task (`stirred.rs`), and this often without news, for what nobody tells of.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The least time between two looks at a task that goes on: what happens in one go is one look.
const LOOK_PAUSE: Duration = Duration::from_millis(50);
/// How much of a failed check's output is told.
const CHECK_END: usize = 4000;

/// The words for a task that goes on by itself: a wait for it goes on too. Whose move the others wait for is said in
/// `whose_move.rs`. `agent_paused` is none of them: a wait ends, as nobody knows when the person starts the agent again.
const GOES_ON: &[&str] = &[
    "working",
    "resting",
    "restarting",
    "starts_later",
    "in_line",
    "waits_for_room",
    "waits_for_tasks",
    "waits_for_items",
    "line_to_finish",
    "finishing",
    "online",
];

/// Held by a turn's thread from its start until what follows the turn has begun.
pub(super) struct Following {
    engine: Arc<Engine>,
    task_id: i64,
}

impl Drop for Following {
    fn drop(&mut self) {
        let mut following = lock(&self.engine.following);
        let mut over = false;
        if let Some(n) = following.get_mut(&self.task_id) {
            *n -= 1;
            if *n == 0 {
                following.remove(&self.task_id);
                over = true;
            }
        }
        drop(following);
        if over {
            self.engine.at_rest_now(self.task_id);
        }
    }
}

/// Held by a turn's thread: gone with it, whatever became of the turn, so that nothing waits for a thread that is over.
pub(super) struct ToFollow {
    engine: Arc<Engine>,
    turn_id: i64,
}

impl Drop for ToFollow {
    fn drop(&mut self) {
        self.engine.turn_is_taken_up(self.turn_id);
    }
}

impl Engine {
    /// A turn starts on the task: until its workflow has taken up its end, or the answer is dropped, nothing else
    /// starts on the task by itself ([`Engine::turn_to_follow`]).
    pub(super) fn to_follow(self: &Arc<Self>, task_id: i64, turn_id: i64) -> ToFollow {
        lock(&self.to_follow).insert(turn_id, task_id);
        ToFollow {
            engine: self.clone(),
            turn_id,
        }
    }

    /// A turn starts on the task: it is not at rest until the answer is dropped.
    pub(super) fn following(self: &Arc<Self>, task_id: i64) -> Following {
        *lock(&self.following).entry(task_id).or_default() += 1;
        Following {
            engine: self.clone(),
            task_id,
        }
    }

    /// `GET /api/tasks/N/status`: where the task stands. With `wait`, the answer comes when the task no longer goes on
    /// by itself, or after so many seconds (at most [`LONGEST_WAIT`]), whichever is first.
    pub fn task_status(&self, task_id: i64, wait: u64) -> R<Value> {
        self.task_status_when(task_id, wait, || ())
    }

    /// The same. `row_read` is called each time the task's row has been read: a test lets something happen there.
    ///
    /// The word is put together from several reads. A cut turn that starts between two of them has taken away what
    /// waited by the second, while the row of the first still says that nothing runs, and so for all that goes from one
    /// place to another: together they read as a task at rest, and whoever waits for it would stop. So a task is at rest
    /// when two looks in a row say so, the second begun once the first has ended.
    pub(super) fn task_status_when(
        &self,
        task_id: i64,
        wait: u64,
        row_read: impl Fn(),
    ) -> R<Value> {
        let until = Instant::now() + Duration::from_secs(wait.min(LONGEST_WAIT));
        let (mut before, mut choice) = ("", Vec::new());
        let mut news = self.stirred.watch(task_id);
        loop {
            news.looks();
            let all = waits::HoldsAll::default();
            let (task, standing, own) = self.standing_when(task_id, &all, &row_read)?;
            // Of one that goes on by itself this is asked when its word is new, not at every look: it may run git.
            let at_rest = !GOES_ON.contains(&standing);
            choice = match at_rest || !choice.is_empty() || standing != before {
                true => self.choice_waits(&task),
                false => Vec::new(),
            };
            let at_rest = at_rest || !choice.is_empty();
            if standing == before && at_rest || !at_rest && Instant::now() >= until {
                return self.status_of(task, standing, &choice, &own);
            }
            before = standing;
            if !at_rest {
                std::thread::sleep(LOOK_PAUSE);
                let left = until.saturating_duration_since(Instant::now());
                news.wait(LOOK_EVERY.min(left));
            }
        }
    }

    /// `GET /api/tasks`: the tasks, newest first, each with where it stands: those of one project (`project`) or all,
    /// without the finished, discarded and archived ones unless `all`. Quick chats are not among them.
    pub fn tasks_standing(&self, project: Option<i64>, all: bool) -> R<Value> {
        if let Some(id) = project {
            self.row("projects", id).map_err(named_in_body)?;
        }
        let (rows, mut tried) = self.db(|c| {
            let rows = db::rows(
                c,
                "SELECT t.id FROM seen_tasks t JOIN projects p ON p.id = t.project_id WHERE p.kind != ?1 \
                 AND (?2 = 0 OR t.project_id = ?2) \
                 AND (?3 OR (t.state NOT IN ('merged', 'done', 'discarded') AND t.archived_ts = 0)) ORDER BY t.id DESC",
                params![chats::CHATS, project.unwrap_or(0), all],
            )?;
            Ok((rows, attempts::tried_rows(c, 0)?))
        })?;
        self.with_names(&mut tried);
        let all_held = waits::HoldsAll::default();
        let mut tasks: Vec<Value> = rows
            .iter()
            .filter_map(|r| self.standing(r["id"].as_i64()?, &all_held).ok())
            .map(|(task, standing, own)| {
                let choice = self.choice_waits(&task);
                self.in_short(task, standing, &choice, &own)
            })
            .collect();
        // One row for all attempts at the same work; those that were not kept beside the other discarded tasks.
        tried.retain(|a| project.is_none_or(|p| a["project_id"] == json!(p)));
        let pieces = self.pieces_with(&tried, &tasks);
        for task in &mut tasks {
            say_choice(&pieces, task["id"].as_i64().unwrap_or(0), &mut task["move"]);
            task["needs_you"] = json!(task["move"]["who"] == "you");
        }
        Ok(json!({ "tasks": one_row_each(tasks, &tried, &pieces, all) }))
    }

    /// The task's row, with what its next turn waits for (`waits`, or `line`), the word for where it stands, and the
    /// rows that say so, all read now as of one moment (`at_once.rs`).
    pub(super) fn standing(
        &self,
        task_id: i64,
        all: &waits::HoldsAll,
    ) -> R<(Value, &'static str, AtOnce)> {
        self.standing_when(task_id, all, || ())
    }

    fn standing_when(
        &self,
        task_id: i64,
        all: &waits::HoldsAll,
        row_read: impl Fn(),
    ) -> R<(Value, &'static str, AtOnce)> {
        let (task, own) = self.at_once(Some(task_id), |c| {
            db::one(c, "SELECT * FROM tasks WHERE id = ?1", params![task_id])
        })?;
        row_read();
        let mut task = task.ok_or_else(|| not_found("task", task_id))?;
        let word = self.word_for(&mut task, own.is_busy(task_id), all, &own)?;
        Ok((task, word, own))
    }

    /// The word for where the task stands, its own row read now (`standing`'s second part).
    #[cfg(test)]
    pub(super) fn standing_word(&self, task_id: i64) -> &'static str {
        self.standing(task_id, &waits::HoldsAll::default())
            .unwrap()
            .1
    }

    /// `standing`'s second part: the word for a row that is read. `busy`: something held the task as it was read.
    /// `rows`: those read with it, of the task or of all. For a task at rest nothing else is read.
    pub(super) fn word_for(
        &self,
        task: &mut Value,
        busy: bool,
        all: &waits::HoldsAll,
        rows: &AtOnce,
    ) -> R<&'static str> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        match TaskState::of(task) {
            Some(TaskState::Discarded) => return Ok("discarded"),
            Some(TaskState::Done) => return Ok("done"),
            Some(TaskState::Merged) if !busy => {
                // Its work is in, and the start of the project's command after Finish is not written yet. Asked first:
                // what goes on now and ends meanwhile has said it. Work that was merged online is not in the line
                // for that: its pull request's row says it.
                if rows.lands_from_online(task_id) || self.finish_goes_on(task_id) {
                    return Ok("finishing");
                }
                let said = self.after_finish_said(task_id)?;
                // One that did not go well is told at once, also where the command for all that was finished together
                // is still to come.
                let runs = match said["after_finish"].as_str() {
                    Some("started") => true,
                    Some("done") | None => self.finish_group_owed(task_id),
                    _ => false,
                };
                return Ok(if runs { "finishing" } else { "finished" });
            }
            _ => {}
        }
        if rows.pending.contains_key(&task_id) {
            return Ok("asks");
        }
        // Its finished work waits to go into the project, for its check perhaps (`finish_line.rs`).
        let finish = rows.finish(task_id);
        let in_finish = finish["state"].as_str().unwrap_or("");
        if ["waits", "going"].contains(&in_finish) {
            return Ok("line_to_finish");
        }
        if busy || task["state"] == TaskState::Working {
            return Ok("working");
        }
        let flow = actions::Flow::of(task);
        if flow.waiting_for_person() == "held" {
            return Ok("held");
        }
        // A task of the state has both on it already: they are not worked out twice.
        let said = task.get("waits").is_some();
        let waits = if said {
            task["waits"].clone()
        } else {
            self.waits_for(task, rows.to_start.get(&task_id), all)
        };
        // One that is being started is in the line still, and not in its view.
        let in_line = rows.in_line.contains(&task_id);
        let line = if in_line && said {
            task["line"].clone()
        } else if in_line {
            self.say_line(task_id, all.line_of(self, task_id), &waits, all)
        } else {
            Value::Null
        };
        let what = if line.is_null() { &waits } else { &line }["for"]
            .as_str()
            .unwrap_or("");
        let word = match what {
            "limit" => "resting",
            "consent" => "before_you_start",
            "restart" => "restarting",
            "refused" => "starts_later",
            "paused" => "agent_paused",
            // A turn of it is being started: nothing says any more what it waits for.
            _ if in_line && line.is_null() => return Ok("working"),
            _ if in_line => "in_line",
            _ => "",
        };
        if !word.is_empty() {
            (task["waits"], task["line"]) = (waits, line);
            return Ok(word);
        }
        // Its agent combined it for the line, which has not looked at it yet, or its check runs.
        if in_finish == "combines" {
            return Ok("line_to_finish");
        }
        // Its finished work is in a pull request (`finish_pull.rs`): somebody merges that, or the person has to act on it.
        // One with newer work than that is a task like any other.
        let checks = flow.waits_for_check() || flow.waits_for_command();
        match rows.online(task_id) {
            pull_stands::Stands::Waits => return Ok("online"),
            // Over there, and its workflow goes on here by itself: that is said first.
            pull_stands::Stands::Yours if pull_stands::over(rows.pull(task_id)) && checks => {
                return Ok("working")
            }
            pull_stands::Stands::Yours => return Ok("online_back"),
            pull_stands::Stands::None | pull_stands::Stands::MovedOn => {}
        }
        // One that the person finished and that did not go in is theirs, whatever its workflow waits for.
        if task_facts::waits_for_room(task) && in_finish != "left" {
            if !said {
                task["line"] = self
                    .room_waits_view()
                    .remove(&task_id)
                    .unwrap_or(Value::Null);
            }
            return Ok("waits_for_room");
        }
        if said && task["line"]["for"] == "after" {
            return Ok("waits_for_tasks");
        }
        if !said && task["state"] == TaskState::New && self.waits_for_tasks(task_id) {
            task["line"] = self.waits_view(all).remove(&task_id).unwrap_or(Value::Null);
            return Ok("waits_for_tasks");
        }
        if !flow.waiting_for_person().is_empty() {
            return Ok("decide");
        }
        if checks {
            return Ok("working");
        }
        // Only where their end takes it further.
        if flow.waits_for_items() && self.items_take_on(task, &mut rows.versions.borrow_mut()) {
            return Ok("waits_for_items");
        }
        if task["state"] == TaskState::New {
            return Ok("not_started");
        }
        // The agent asked to read a folder and ended its turn: it goes on when it is answered.
        if rows.asked.contains(&task_id) {
            return Ok("asks");
        }
        // Its last turn was to combine it, and failed at that: why it did not go in says both.
        if finish_combine::not_combined_yet(finish) {
            return Ok("sent_back");
        }
        let turn = rows.last_turn(task_id);
        match turn["state"].as_str() {
            // Its step ended it, having its answer already: nothing was left undone.
            Some("stopped") if ended_early::is_so(turn) => {}
            Some("failed") => return Ok("failed"),
            Some("stopped") => return Ok("stopped"),
            Some("interrupted") => return Ok("interrupted"),
            _ => {}
        }
        if rows.is_chat(task) {
            return Ok("answered");
        }
        // On the commit the task is at, as the page says it of the check: git is not asked. Where that commit was never
        // kept, the latest check is what is known of the work.
        if let Some(check) = rows.checks.get(&task_id) {
            if check["head"] != "" && [&check["head"], &json!("")].contains(&&task["head_sha"]) {
                match check["state"].as_str() {
                    Some("failed" | "error") => return Ok("check_failed"),
                    Some("unsure") => return Ok("check_unsure"),
                    _ => {}
                }
            }
        }
        // Finished, and not in the project: also once its agent has put right what kept it out, until the person
        // finishes it again.
        if in_finish == "left" {
            return Ok("sent_back");
        }
        // No check of all its work has run: what the quick one found is left to the person.
        if let Some((quick, true)) = rows.quick_of(task) {
            if quick["state"] == "found" {
                return Ok("quick_check_found");
            }
        }
        // The same where its workflow or its pull request had what kept it out: the task itself says so.
        if task["kept_out"].as_str().is_some_and(|k| !k.is_empty()) {
            return Ok("sent_back");
        }
        // Its own workflow has ended, and there is nothing on its branch to merge.
        let ended = self.ended_in_flow(task, &mut rows.versions.borrow_mut());
        if ended["category"] == "done" && ended["changed"] == json!(false) {
            return Ok("ended");
        }
        Ok(self.word_of_files(task, || rows.unfetched.contains(&task_id)))
    }

    /// Whether an update of the task waits for the person to choose between two versions of a file, and Workroom takes
    /// that choice now (`settle_now` in `versions.rs`): those files, none where no choice waits. Its last turn does not
    /// say it: there may have been none, or one since that failed. The command and the page both go by this.
    ///
    /// For nearly every task this is one look at whether a file is there. Git is asked only of one that rests in the
    /// middle of an update in which the person was asked, and git's word is the last: a file that is settled waits for
    /// nobody, whoever settled it.
    pub(super) fn choice_waits(&self, task: &Value) -> Vec<String> {
        let id = task["id"].as_i64().unwrap_or(0);
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let can_be_made = !self.choice_asks(task).is_empty()
            && matches!(self.running_session(id), Ok(None))
            && !lock(&self.following).contains_key(&id)
            && !self.in_line(id)
            && self.not_while_flowing(id).is_ok();
        if !can_be_made {
            return Vec::new();
        }
        let open = worktree::unsettled(wt).unwrap_or_default();
        open.into_iter().map(|c| c.file).collect()
    }

    /// `choice`: [`Engine::choice_waits`].
    fn in_short(&self, mut task: Value, standing: &str, choice: &[String], own: &AtOnce) -> Value {
        let next = self.whose_move(&task, standing, choice, own);
        self.say_runs_as(&mut task);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null);
        // Said wherever a task is: that only the quick check has looked at it.
        let quick = match self.quick_standing(task["id"].as_i64().unwrap_or(0)) {
            Value::Null => Value::Null,
            q => json!({"state": q["state"], "current": q["current"], "words": q["words"]}),
        };
        // Which of the project's two checks its step waits for, null for neither.
        let step_waits = match standing {
            "working" => actions::Flow::of(&task).check_waited_for(),
            _ => Value::Null,
        };
        json!({
            "quick_check": quick, "step_waits": step_waits, "choice_waits": !choice.is_empty(),
            "id": task["id"], "title": task["title"], "project": project["name"], "project_id": task["project_id"],
            "state": task["state"], "standing": standing, "needs_you": next["who"] == "you", "move": next,
            "runs_as": task["runs_as"], "runs_as_name": task["runs_as_name"], "agent": actions::own_agent_of(&task)["agent_name"],
            "model": task["model"], "created_ts": task["created_ts"], "waits": task["waits"], "line": task["line"],
        })
    }

    fn status_of(&self, task: Value, standing: &str, choice: &[String], own: &AtOnce) -> R<Value> {
        let id = task["id"].as_i64().unwrap_or(0);
        let check = match self.last_check(id) {
            Value::Null => Value::Null,
            c => check_shown(&c),
        };
        let after_merge = TaskState::of(&task) == Some(TaskState::Merged);
        let after = if after_merge {
            self.after_finish_said(id)?
        } else {
            Value::Null
        };
        let proposals = self.db(|c| {
            db::rows(
                c,
                "SELECT id, title FROM proposals WHERE from_task = ?1 AND state = 'open' ORDER BY id",
                params![id],
            )
        })?;
        // Messages to another project it asked to send, still to be allowed or not.
        let crossings = self.db(|c| {
            db::rows(
                c,
                "SELECT id, project_named, reply_to, text FROM crossings WHERE from_task = ?1 AND state = 'open' ORDER BY id",
                params![id],
            )
        })?;
        // One in an open pull request is finished already.
        let finish_offered = TaskState::of(&task) == Some(TaskState::Idle)
            && !GOES_ON.contains(&standing)
            && (standing != "online_back"
                || self.pull_row(id).is_some_and(|r| pull_stands::over(&r)));
        let place = self.finish_place(id);
        // Why its Finish did not go in, unless its place says a newer reason.
        let newer = place["state"] == "left" && place["kind"] != "check";
        let mut kept_out: Value = match task["kept_out"].as_str() {
            Some(kept) if standing == "sent_back" && !newer => {
                serde_json::from_str(kept).unwrap_or_default()
            }
            _ => Value::Null,
        };
        if kept_out.is_object() {
            kept_out =
                json!({"why": kept_out["why"], "mended": kept_out["head"] != task["head_sha"]});
        }
        let mut out = json!({
            "crossings": crossings,
            "waiting": self.waits_for_answer(id, &task)?,
            "last_reply": self.last_reply(id)?,
            "last_turn": self.last_author_turn(id)?,
            "check": check,
            "errors": self.errors_now(id)?,
            "note": task["note"],
            "command_waits": self.heavy_view().remove(&id),
            "finish_line": place, "kept_out": kept_out,
            "queued": self.queued(id)?.len(),
            "proposals": proposals,
            "branch": task["branch"], "head": task["head_sha"],
            // Of one that rests with Finish on offer, as the page offers it: the files that have a person merge it online.
            "person_merges": if finish_offered { self.person_merges(&task) } else { None },
            // Of a finished task: that its check had not passed on what went in.
            "went_in_check": if after_merge { self.not_passed(id, task["head_sha"].as_str().unwrap_or("")) } else { Value::Null },
            "after_finish": if after.is_null() { Value::Null } else { json!({"state": after["after_finish"], "text": after["text"]}) },
        });
        if let (Some(out), Value::Object(short)) = (
            out.as_object_mut(),
            self.in_short(task, standing, choice, own),
        ) {
            out.extend(short);
        }
        self.say_attempt(&mut out, "move");
        if let Some(a) = self.hidden_attempt(id) {
            attempts_hidden::leave_out(&mut out, &a);
        }
        out["needs_you"] = json!(out["move"]["who"] == "you");
        // Never in `check`, which says whether the project's check passed.
        let quick = self.quick_standing(id);
        if !quick.is_null() {
            let output = if quick["state"] == "nothing" {
                String::new()
            } else {
                check::tail(quick["output"].as_str().unwrap_or(""), CHECK_END)
            };
            out["quick_check"] = json!({
                "state": quick["state"], "current": quick["current"], "words": quick["words"], "command": quick["command"],
                "exit_code": quick["exit_code"], "why": quick["why"], "output": output,
            });
        }
        Ok(out)
    }

    /// What waits for the person's answer, each with what answers it: `request`, the number of a permission or a
    /// question (`POST /api/permissions/N/answer`), or `share`, that of a folder asked for.
    fn waits_for_answer(&self, task_id: i64, task: &Value) -> R<Vec<Value>> {
        let (asked, folders) = self.db(|c| {
            Ok((
                db::rows(
                    c,
                    "SELECT id, tool, input, asked_ts FROM permissions WHERE task_id = ?1 AND state = 'pending' ORDER BY id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    "SELECT id, what, why FROM shares WHERE task_id = ?1 AND state = 'asked' ORDER BY id",
                    params![task_id],
                )?,
            ))
        })?;
        let mut out: Vec<Value> = asked.iter().map(asked_for).collect();
        // Discarded, the item asks for no folder any more (`shares.rs` lists none of it either).
        if TaskState::of(task) != Some(TaskState::Discarded) {
            out.extend(folders.iter().map(
                |f| json!({"kind": "folder", "share": f["id"], "what": f["what"], "why": f["why"]}),
            ));
        }
        let flow = actions::Flow::of(task);
        if !TaskState::is_closed(task) && !flow.waiting_for_person().is_empty() {
            out.push(json!({"kind": "workflow", "what": flow.why().unwrap_or_default()}));
        }
        Ok(out)
    }

    /// The last thing the agent said, whole.
    fn last_reply(&self, task_id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT ts, data FROM events WHERE task_id = ?1 AND kind = 'say' ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        })?;
        Ok(row.map_or(
            Value::Null,
            |r| json!({"ts": r["ts"], "text": data_of(&r)["text"]}),
        ))
    }

    /// What went wrong since the task was last at rest before its last turn: the notes the page shows as errors.
    fn errors_now(&self, task_id: i64) -> R<Vec<Value>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT ts, data FROM events WHERE task_id = ?1 AND kind = 'note' AND id > COALESCE((SELECT MAX(id) FROM events \
                 WHERE task_id = ?1 AND kind = 'state' AND id < COALESCE((SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'prompt'), 0)), 0) \
                 ORDER BY id",
                params![task_id],
            )
        })?;
        Ok(rows
            .iter()
            .map(|r| (r, data_of(r)))
            .filter(|(_, data)| data["error"] == json!(true))
            .map(|(r, data)| json!({"ts": r["ts"], "text": data["text"]}))
            .collect())
    }

    /// The last note about the project's own command after Finish: its data, or null when none ran.
    fn after_finish_said(&self, task_id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                 AND json_extract(data, '$.after_finish') IS NOT NULL ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        })?;
        Ok(row.as_ref().map_or(Value::Null, data_of))
    }
}

/// The last check as the status has it: with the end of its output where it did not pass, or could not run.
fn check_shown(c: &Value) -> Value {
    let told = matches!(c["state"].as_str(), Some("failed" | "unsure" | "error"));
    let output = c["output"].as_str().filter(|_| told).unwrap_or("");
    json!({
        "state": c["state"], "current": c["current"], "command": c["command"], "exit_code": c["exit_code"],
        "why": c["why"], "output": check::tail(output, CHECK_END),
    })
}

fn data_of(row: &Value) -> Value {
    row["data"]
        .as_str()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null)
}

/// What the agent calls a request of no kind Workroom knows, where it gave it a title, and all it holds.
fn unnamed(tool: &str, stored: &Value) -> Option<String> {
    let name = called(tool, stored).map(|name| format!("The agent calls it: {name}\n"));
    (tool == rules::UNNAMED_TOOL).then(|| name.unwrap_or_default() + &stored["input"].to_string())
}

/// One request of an agent's as a program reads it. What would run or change is told whole, never cut short: whoever
/// allows it must be able to see all of it.
fn asked_for(row: &Value) -> Value {
    let input: Value = row["input"]
        .as_str()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    let tool = row["tool"].as_str().unwrap_or("");
    let mut out = json!({"request": row["id"], "tool": tool, "asked_ts": row["asked_ts"]});
    if tool == rules::QUESTION_TOOL {
        let questions = input["questions"].as_array().cloned().unwrap_or_default();
        out["kind"] = json!("question");
        out["what"] = json!(summarize(tool, &input));
        out["questions"] = questions
            .iter()
            .map(|q| {
                let options: Vec<&Value> = q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|o| &o["label"])
                    .collect();
                json!({"question": q["question"], "options": options, "several": q["multiSelect"] == json!(true)})
            })
            .collect();
    } else {
        let plan = (tool == rules::PLAN_TOOL).then(|| input["plan"].as_str().unwrap_or(""));
        out["kind"] = json!(if plan.is_some() { "plan" } else { "permission" });
        out["what"] = json!(plan
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .or_else(|| rules::command_of(tool, &input))
            .or_else(|| unnamed(tool, &input))
            .unwrap_or_else(|| summarize(tool, &input)));
        out["input"] = input;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(name: &str) -> (testdir::TestDir, Arc<Engine>) {
        let dir = testdir::TestDir::new("wr", name);
        let engine = crate::engine::tests::engine_in(&dir, "");
        (dir, engine)
    }

    /// A task in `state` whose last turn ended as `turn` says, in a project of its own.
    fn task(e: &Engine, state: &str, turn: &str) -> i64 {
        e.db(|c| {
            let p = {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                project_folder::for_a_test(c, "p", &format!("/nonexistent/{n}"))
            }?;
            let t = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', ?2, 1)",
                params![p, state],
            )?;
            let s = db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)",
                params![t],
            )?;
            if !turn.is_empty() {
                db::insert(
                    c,
                    "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, 'p', ?2, 1)",
                    params![s, turn],
                )?;
            }
            Ok(t)
        })
        .unwrap()
    }

    fn event(e: &Engine, task: i64, kind: &str, data: Value) {
        e.emit(task, 0, kind, data);
    }

    #[test]
    fn a_task_stands_where_its_row_its_turn_and_its_asks_say() {
        let (_dir, e) = engine("standing-words");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let word = |id: i64| e.standing(id, &waits::HoldsAll::default()).unwrap().1;
        for (state, turn, want) in [
            ("new", "", "not_started"),
            ("working", "", "working"),
            ("idle", "done", "ready"),
            ("idle", "failed", "failed"),
            ("idle", "stopped", "stopped"),
            ("idle", "interrupted", "interrupted"),
            ("merged", "done", "finished"),
            ("done", "done", "done"),
            ("discarded", "done", "discarded"),
        ] {
            assert_eq!(word(task(&e, state, turn)), want, "{state} {turn}");
        }
        // A turn that its own step ended was not cut short by anyone: the work is as after any turn.
        let id = task(&e, "idle", "stopped");
        e.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET outcome = 'ended early: the project''s check had failed already' \
                 WHERE session_id = (SELECT id FROM sessions WHERE task_id = ?1)",
                params![id],
            )
        })
        .unwrap();
        assert_eq!(word(id), "ready");
        let id = task(&e, "working", "");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, params![id])).unwrap();
        set("INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, 1, 1, 'r', 'Bash', '{\"command\":\"ls\"}', 'pending', 1)");
        assert_eq!(word(id), "asks");
        let v = e.task_status(id, 5).unwrap();
        assert_eq!(v["needs_you"], true);
        assert_eq!(v["waiting"][0]["what"], "ls");
        // A turn cut by its account's limit goes on by itself.
        set("UPDATE permissions SET state = 'allowed' WHERE task_id = ?1");
        set("UPDATE tasks SET state = 'idle' WHERE id = ?1");
        set("INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt) VALUES (1, ?1, 9, 1, 'p')");
        assert_eq!(word(id), "resting");
        // A merged task whose project's command after Finish runs is not over yet.
        let id = task(&e, "merged", "done");
        event(
            &e,
            id,
            "note",
            json!({"text": "x", "after_finish": "started"}),
        );
        assert_eq!(word(id), "finishing");
        event(
            &e,
            id,
            "note",
            json!({"text": "y", "after_finish": "failed"}),
        );
        assert_eq!(word(id), "finished");
        assert_eq!(
            e.task_status(id, 0).unwrap()["after_finish"]["state"],
            "failed"
        );
    }

    #[test]
    fn a_choice_waits_from_its_ask_until_git_has_no_such_file_open() {
        let (dir, e) = engine("standing-choice");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let wt = dir.path().join("copy");
        let git = |script: &str| {
            let script = format!("git() {{ command git -c user.name=a -c user.email=a@example.invalid \"$@\"; }}\n{script}");
            let mut sh = std::process::Command::new("sh");
            sh.args(["-c", &script]).current_dir(&wt).output().unwrap();
        };
        std::fs::create_dir(&wt).unwrap();
        git("git init -q -b main . && echo a | tee gone text && git add . && git commit -qm a && git checkout -qb task \
             && echo b | tee gone text && git commit -qam b && git checkout -q main && git rm -q gone && echo c > text \
             && git commit -qam c && git checkout -q task; git merge -q main");
        assert_eq!(worktree::unsettled(&wt).unwrap().len(), 1);
        let id = task(&e, "idle", "done");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, params![id])).unwrap();
        e.db(|c| {
            let sql = "UPDATE tasks SET worktree = ?1 WHERE id = ?2";
            db::exec(c, sql, params![wt.to_str(), id])
        })
        .unwrap();
        let waits = || e.task_status(id, 0).unwrap()["choice_waits"] == true;
        assert!(!waits(), "nobody was asked");
        event(
            &e,
            id,
            "note",
            json!({"text": "x", "ask_versions": ["gone"]}),
        );
        assert!(waits());
        set("UPDATE turns SET state = 'failed', outcome = 'other' WHERE session_id = (SELECT id FROM sessions WHERE task_id = ?1)");
        assert!(waits(), "whatever became of a turn since");
        // A turn that a restart holds goes on by itself, and the choice can be made meanwhile: a wait ends at once.
        set("INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why) VALUES (1, ?1, 9, 1, 'p', 'restart')");
        let (asked, now) = (Instant::now(), e.task_status(id, 20).unwrap());
        assert_eq!(
            (&now["standing"], &now["choice_waits"]),
            (&json!("restarting"), &json!(true))
        );
        assert!(now["move"]["why"] == "choice" && asked.elapsed() < Duration::from_secs(10));
        set("DELETE FROM resume_after_limit WHERE task_id = ?1");
        let follows = e.following(id);
        assert!(!waits(), "a turn's end is not over");
        drop(follows);
        // The ask of an update before this one.
        set("UPDATE events SET ts = 5 WHERE task_id = ?1");
        assert!(!waits());
        set("UPDATE events SET ts = 4000000000 WHERE task_id = ?1");
        assert!(waits());
        // Chosen, and a text is left for the agent: the update is under way still.
        git("git rm -q gone");
        assert!(worktree::merging(&wt) && !waits());
    }

    /// The task's top line and the card of an attempt read the check from the task's view, and have no Details.
    #[test]
    fn a_push_check_that_stopped_the_check_points_to_no_details_outside_the_conversation() {
        let (_dir, e) = engine("standing-push-check");
        let id = task(&e, "idle", "done");
        let output = "push-check: refused\nnotes.txt:3: Maple Street";
        let why = push_refused::hook_words(output).unwrap();
        let sql = "INSERT INTO checks (task_id, head, command, state, why, output, started_ts) VALUES (?1, 'h', 'x', 'error', ?2, ?3, 1)";
        e.db(|c| db::exec(c, sql, params![id, why, output]))
            .unwrap();
        let (view, asked) = (
            e.task_view(id).unwrap(),
            e.task_status(id, 0).unwrap()["check"].take(),
        );
        for check in [&view["check"], &asked] {
            let why = check["why"].as_str().unwrap();
            assert!(why.ends_with("nothing was sent"), "{why}");
            assert_eq!(check["output"], output);
        }
    }

    #[test]
    fn a_finished_task_says_how_its_check_stood_on_what_went_in() {
        let (_dir, e) = engine("standing-went-in");
        let id = task(&e, "merged", "done");
        e.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET head_sha = 'new' WHERE id = ?1",
                params![id],
            )
        })
        .unwrap();
        let said = || e.task_status(id, 0).unwrap()["went_in_check"]["words"].clone();
        assert_eq!(said(), Value::Null, "a task that had no check");
        for (state, why, head, words) in [
            ("failed", "", "new", json!("failed")),
            ("error", "no room", "new", json!("could not run")),
            (
                "error",
                check::STOPPED,
                "new",
                json!("was stopped before its end"),
            ),
            ("unsure", "", "new", json!("is not known to have passed")),
            ("running", "", "new", json!("is not known to have passed")),
            ("running", "", "old", json!("has not run on this version")),
            (
                "failed",
                "",
                "old",
                json!("has not run since an earlier version, where it failed"),
            ),
            (
                "passed",
                "",
                "old",
                json!("has not run since an earlier version, where it passed"),
            ),
            ("passed", "", "new", Value::Null),
        ] {
            e.db(|c| {
                db::exec(
                    c,
                    "INSERT INTO checks (task_id, head, command, state, why, started_ts) VALUES (?1, ?2, 'x', ?3, ?4, 1)",
                    params![id, head, state, why],
                )
            })
            .unwrap();
            assert_eq!(said(), words, "{state} {why} on {head}");
        }
    }

    #[test]
    fn a_task_that_goes_on_while_it_is_looked_at_is_not_at_rest() {
        let (_dir, e) = engine("standing-starts");
        let hash = e.consent_view().unwrap()["hash"].clone();
        e.accept_consent(hash.as_str().unwrap()).unwrap();
        let id = task(&e, "idle", "interrupted");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, params![id])).unwrap();
        set("INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why) VALUES (1, ?1, 9, 1, 'p', 'restart')");
        let stands = |status: Value| status["standing"].as_str().unwrap().to_string();
        assert_eq!(stands(e.task_status(id, 0).unwrap()), "restarting");
        // As a turn's start writes them, between the read of the row and that of what waits.
        let starts = || {
            set("UPDATE tasks SET state = 'working' WHERE id = ?1");
            set("DELETE FROM resume_after_limit WHERE task_id = ?1");
        };
        assert_eq!(
            stands(e.task_status_when(id, 1, starts).unwrap()),
            "working"
        );
        // At rest for good, it is said without a wait, also to one who would wait.
        set("UPDATE tasks SET state = 'idle' WHERE id = ?1");
        let asked = Instant::now();
        assert_eq!(stands(e.task_status(id, 20).unwrap()), "interrupted");
        assert!(asked.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_wait_lasts_until_what_follows_the_turn_has_begun() {
        let (_dir, e) = engine("standing-wait");
        let id = task(&e, "idle", "done");
        // The turn has ended and the row says idle, but its check has not been started yet.
        let follows = e.following(id);
        let now = e.standing(id, &waits::HoldsAll::default()).unwrap().1;
        assert_eq!(now, "working");
        let (me, asked) = (e.clone(), Instant::now());
        let waited = std::thread::spawn(move || me.task_status(id, 20).unwrap());
        std::thread::sleep(Duration::from_millis(600));
        assert!(!waited.is_finished());
        // The check takes over before the turn's thread lets go.
        lock(&e.checking).insert(id, None);
        drop(follows);
        std::thread::sleep(Duration::from_millis(400));
        assert!(!waited.is_finished());
        lock(&e.checking).remove(&id);
        assert_eq!(waited.join().unwrap()["standing"], "ready");
        assert!(asked.elapsed() < Duration::from_secs(15));
        assert!(lock(&e.following).is_empty());
        // Time up: the answer says it still works.
        let _follows = e.following(id);
        assert_eq!(e.task_status(id, 1).unwrap()["standing"], "working");
    }

    #[test]
    fn errors_are_those_of_the_last_turn_with_what_kept_it_from_starting() {
        let (_dir, e) = engine("standing-errors");
        let id = task(&e, "idle", "done");
        let wrong = |t: &str| event(&e, id, "note", json!({"text": t, "error": true}));
        event(&e, id, "state", json!({"state": "new"}));
        wrong("setup failed");
        event(&e, id, "prompt", json!({"text": "p"}));
        event(&e, id, "note", json!({"text": "only a note"}));
        let said = |v: Vec<Value>| -> Vec<String> {
            v.iter()
                .map(|x| x["text"].as_str().unwrap().into())
                .collect()
        };
        assert_eq!(said(e.errors_now(id).unwrap()), ["setup failed"]);
        event(&e, id, "state", json!({"state": "working"}));
        wrong("turn failed");
        event(&e, id, "state", json!({"state": "idle"}));
        assert_eq!(
            said(e.errors_now(id).unwrap()),
            ["setup failed", "turn failed"]
        );
        event(&e, id, "prompt", json!({"text": "again"}));
        assert!(e.errors_now(id).unwrap().is_empty());
    }

    #[test]
    fn a_command_asked_for_is_told_whole_and_a_question_with_its_options() {
        let long = format!("echo {}; rm -rf build", "x".repeat(2000));
        let row = json!({"id": 3, "tool": "Bash", "asked_ts": 1, "input": json!({"command": long}).to_string()});
        assert_eq!(asked_for(&row)["what"], json!(long));
        let input = json!({"questions": [{"question": "Which?", "options": [{"label": "A"}, {"label": "B"}], "multiSelect": true}]});
        let q =
            asked_for(&json!({"id": 4, "tool": rules::QUESTION_TOOL, "input": input.to_string()}));
        assert_eq!(q["kind"], "question");
        assert_eq!(
            q["questions"],
            json!([{"question": "Which?", "options": ["A", "B"], "several": true}])
        );
    }
}
