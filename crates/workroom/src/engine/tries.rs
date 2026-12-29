//! One task given to two or three agents: making the attempts, starting them from one version of the project, and the
//! person's choice of the one to keep. What an attempt may not do before that is in `attempts.rs`.
//!
//! - **Only a person** asks for one: these are requests of the page's API alone. No tool of an agent's, no workflow
//!   action, no schedule and no hook comes here, and a request for a task that names `attempts` is refused
//!   (`new_task.rs`, `mcp_server.rs`).
//! - **Each attempt is a task**, made and started as any other: it asks for room and for the budgets by itself, and one
//!   that is refused can be started again while the others go on.
//! - **Only where new tasks follow the built-in workflow.** In a workflow of the person's own a step puts its own agent
//!   on the item, counts it against its limits and runs commands: three items there would be one agent three times.
//! - **The choice is written first**, in one step that only one request can make. All that follows from it (its entry in
//!   the record, the discards) is found from what is written ([`Engine::settle_tries`]), so a restart in between, or a
//!   turn that still has to end, only puts it off: every look at the clock goes on with it.
//!
//! A trial of a suggestion for an agent is two attempts made and ended by the same code; what is its own is in `trials.rs`.
//!
//! Area: Team.

use super::*;

/// How many agents one task is given to.
const FEWEST: usize = 2;
const MOST: usize = 3;

/// One look at a time settles what a choice leaves to do, so that nothing of it is recorded twice.
static SETTLING: Mutex<()> = Mutex::new(());

/// Refuse a key that is not one of `known`: nobody is to think that it did something.
pub(super) fn only_keys(of: &Value, known: &[&str], what: &str) -> R<()> {
    let keys = of
        .as_object()
        .ok_or_else(|| no(400, format!("{what} is an object")))?;
    match keys.keys().find(|k| !known.contains(&k.as_str())) {
        Some(k) => Err(no(
            400,
            format!("{what} has no {k:?}: it takes {}", known.join(", ")),
        )),
        None => Ok(()),
    }
}

/// Put `all` into an order drawn from the kernel's random numbers, each order as likely as any other.
fn mixed<T>(all: &mut [T]) -> R<()> {
    for last in (1..all.len()).rev() {
        let drawn = basics::random::random::<8>().map_err(|e| no(500, e))?;
        // Of two or three, what the division leaves over changes nothing one could see.
        let to = u64::from_le_bytes(drawn) % (last as u64 + 1);
        all.swap(last, to as usize);
    }
    Ok(())
}

impl Engine {
    /// `POST /api/projects/N/tries`: `{"title", "prompt", "mode", "goal", "attachments", "attempts": [{"agent" | "kind",
    /// "model", "effort"}, ...], "hide"}`. A task for each, none started yet. All are checked before the first is made.
    ///
    /// `hide`: who does which is not shown until the choice (`attempts_hidden.rs`). Then the tasks are made in an order
    /// that is drawn here, so that neither an attempt's place nor its task's number says where the form had it.
    pub fn create_try(&self, project_id: i64, body: &Value) -> R<Value> {
        const SHARED: [&str; 5] = ["title", "prompt", "mode", "goal", "attachments"];
        const OWN: [&str; 5] = ["agent", "no_named_agent", "kind", "model", "effort"];
        if body.get("also").is_some() {
            return Err(no(
                409,
                "A task that changes several projects can't be given to several agents yet.",
            ));
        }
        // `key_anyway` is for the notice of a key, which every request passes first (`api/key_notice.rs`).
        let known = [&SHARED[..], &["attempts", "hide", "key_anyway"]].concat();
        only_keys(body, &known, "the request")?;
        let hide = match &body["hide"] {
            Value::Null => false,
            Value::Bool(hide) => *hide,
            _ => {
                return Err(no(
                    400,
                    "hide is true or false: whether it is hidden who did what until you choose",
                ))
            }
        };
        let asked = body["attempts"]
            .as_array()
            .filter(|a| (FEWEST..=MOST).contains(&a.len()))
            .ok_or_else(|| no(400, "attempts: a list of two or three agents"))?;
        let mut bodies = Vec::new();
        for one in asked {
            only_keys(one, &OWN, "an attempt")?;
            let mut task = json!({ "project_id": project_id });
            for (from, keys) in [(body, &SHARED[..]), (one, &OWN[..])] {
                for key in keys.iter().filter(|k| !from[**k].is_null()) {
                    task[*key] = from[*key].clone();
                }
            }
            if self.could_make_task(&task)? != crate::workflows::BUILTIN {
                return Err(no(
                    409,
                    "This project's new tasks follow a workflow of your own. Its steps choose the agent and run by \
                     themselves, so a task there cannot be given to several agents yet.",
                ));
            }
            bodies.push(task);
        }
        if hide {
            mixed(&mut bodies)?;
        }
        let (id, made) = self.make_attempts(&bodies, |c, id, _| {
            let set = "UPDATE tries SET hidden = ?1 WHERE id = ?2";
            db::exec(c, set, params![hide, id]).map(|_| ())
        })?;
        self.happened(
            "person",
            "try.make",
            &format!("project/{project_id}"),
            json!({"try": id, "count": made.len(), "tasks": made, "tried": self.tried(id)?, "hidden": hide}),
        );
        self.emit(0, 0, "state", json!({ "project": project_id }));
        self.try_said(project_id, id)
    }

    /// Make a task of each of `bodies`, and the piece of work they are attempts at. `more` is written with that, in the
    /// same step; it is given the number of the work and of its tasks.
    pub(super) fn make_attempts(
        &self,
        bodies: &[Value],
        more: impl FnOnce(&Connection, i64, &[i64]) -> Result<(), String>,
    ) -> R<(i64, Vec<i64>)> {
        let mut made: Vec<i64> = Vec::new();
        let done = (|| {
            for task in bodies {
                if !made.is_empty() {
                    crate::test_hooks::wait(test_hook!("WORKROOM_TEST_BETWEEN_ATTEMPTS"));
                }
                made.push(self.create_task(task)?["id"].as_i64().unwrap_or(0));
            }
            self.db(|c| {
                let tx = db::write_tx(c)?;
                let id = db::insert(
                    &tx,
                    "INSERT INTO tries (project_id, title, created_ts, person_id) \
                     SELECT project_id, title, ?2, ?3 FROM tasks WHERE id = ?1",
                    params![made.first(), now(), people::at_hand()],
                )?;
                for (place, task) in (1i64..).zip(&made) {
                    db::exec(
                        &tx,
                        "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?3)",
                        params![task, id, place],
                    )?;
                }
                more(&tx, id, &made)?;
                tx.commit().map_err(|e| format!("database: {e}"))?;
                Ok(id)
            })
        })();
        match done {
            Ok(id) => Ok((id, made)),
            // Never one attempt alone, or tasks that know nothing of each other.
            Err(e) => {
                for task in made {
                    let _ = self.discard_unasked(task);
                }
                Err(e)
            }
        }
    }

    /// `POST /api/projects/N/tries/ID/start`: start every attempt that has not begun, one after the other. The answer says
    /// of each that could not start why; refused as a whole only when none could.
    pub fn start_try(self: &Arc<Self>, project_id: i64, id: i64) -> R<Value> {
        let row = self.try_row(project_id, id)?;
        if row["state"] != "open" {
            return Err(no(
                409,
                "the choice between these attempts is made: none starts again",
            ));
        }
        let mut refused: Vec<(i64, Refusal)> = Vec::new();
        let mut begun = 0;
        for a in self.attempts_in(id)? {
            let task = a["task"].as_i64().unwrap_or(0);
            if a["state"] != TaskState::New.as_str() {
                continue;
            }
            match self.start_task(task) {
                Ok(_) => begun += 1,
                Err(e) => {
                    // One whose turn was refused has told of it (`start_failed`); one that came to none has not.
                    if e.text.starts_with(attempts::NOT_STARTED) {
                        self.notice_not_started(task, &e.text);
                    }
                    refused.push((task, e));
                }
            }
        }
        for (task, e) in &mut refused {
            e.text = self.said_of(*task, &e.text);
        }
        if begun == 0 && !refused.is_empty() {
            return Err(refused.remove(0).1);
        }
        let mut view = self.try_said(project_id, id)?;
        for a in view["attempts"].as_array_mut().into_iter().flatten() {
            if let Some((_, e)) = refused.iter().find(|(t, _)| a["task"] == json!(t)) {
                a["refused"] = json!(e.text);
            }
        }
        Ok(view)
    }

    /// `POST /api/projects/N/tries/ID/show`: who does which attempt is shown from now on, before the choice. The person's
    /// own decision, and for good: what was seen can't be hidden again.
    pub fn show_who(&self, project_id: i64, id: i64) -> R<Value> {
        self.try_row(project_id, id)?;
        let shown = self.db(|c| {
            db::exec(
                c,
                "UPDATE tries SET hidden = 0 WHERE id = ?1 AND hidden = 1 AND state = 'open'",
                params![id],
            )
        })?;
        if shown > 0 {
            self.happened(
                "person",
                "try.show",
                &format!("project/{project_id}"),
                json!({"try": id}),
            );
            self.emit(0, 0, "state", json!({ "project": project_id }));
        }
        self.try_said(project_id, id)
    }

    /// `POST /api/projects/N/tries/ID/keep`, `{"task": N}`: that attempt goes on as a task of its own, and the others are
    /// stopped and discarded.
    pub fn keep_attempt(&self, project_id: i64, id: i64, body: &Value) -> R<Value> {
        let task = body["task"]
            .as_i64()
            .ok_or_else(|| no(400, "task is the number of the attempt to keep"))?;
        let open = self.try_row(project_id, id)?["state"] == "open";
        let attempts = self.attempts_in(id)?;
        let Some(a) = attempts.iter().find(|a| a["task"] == json!(task)) else {
            return Err(no(404, format!("task {task} is not one of these attempts")));
        };
        self.not_of_a_trial(task)?;
        // Once the choice is made, that is what is said (`choose`), and not how this attempt ended by it.
        if open && a["state"] == TaskState::Discarded.as_str() {
            return Err(no(
                409,
                "this attempt was discarded, so it cannot be kept. Keep another one",
            ));
        }
        if open && a["state"] == TaskState::New.as_str() {
            return Err(no(
                409,
                "this attempt has not begun, so there is nothing of it to keep yet",
            ));
        }
        self.choose(project_id, id, task)
    }

    /// `POST /api/projects/N/tries/ID/none`: no attempt is kept, and all are stopped and discarded.
    pub fn keep_no_attempt(&self, project_id: i64, id: i64) -> R<Value> {
        self.try_row(project_id, id)?;
        self.choose(project_id, id, 0)
    }

    /// Write the choice, which can be made once: of two at the same moment one wins, and the other is told so. An attempt
    /// that was discarded in that moment is not chosen. Nor is anything beside one that an earlier Workroom finished: that
    /// one is the choice, also where the clock has not looked since.
    pub(super) fn choose(&self, project_id: i64, id: i64, task: i64) -> R<Value> {
        let chosen = self.db(|c| {
            db::exec(
                c,
                "UPDATE tries SET state = CASE ?1 WHEN 0 THEN 'none' ELSE 'kept' END, kept_task = ?1, decided_ts = ?2, \
                   chosen_by = ?3 \
                 WHERE id = ?4 AND state = 'open' AND (?1 = 0 OR EXISTS (SELECT 1 FROM attempts a JOIN tasks k \
                   ON k.id = a.task_id WHERE a.try_id = ?4 AND a.task_id = ?1 AND k.state != 'discarded')) \
                 AND NOT EXISTS (SELECT 1 FROM attempts b JOIN tasks k ON k.id = b.task_id WHERE b.try_id = ?4 \
                   AND b.task_id != ?1 AND (k.state = 'merged' OR k.merge_sha != ''))",
                params![task, now(), people::at_hand(), id],
            )
        })?;
        if chosen == 0 {
            self.settle_tries();
            let row = self.try_row(project_id, id)?;
            return Err(no(
                409,
                match row["kept_task"].as_i64().unwrap_or(0) {
                    _ if row["state"] == "open" => {
                        "this attempt was discarded just now, so it cannot be kept".to_string()
                    }
                    0 => "the choice is made already: none of these attempts was kept".to_string(),
                    kept => format!("the choice is made already: task {kept} was kept"),
                },
            ));
        }
        self.settle_tries();
        self.try_said(project_id, id)
    }

    /// The piece of work and where each of its attempts stands, as an action is answered. What its page shows of each is
    /// read by itself (`attempts_view.rs`).
    pub(super) fn try_said(&self, project_id: i64, id: i64) -> R<Value> {
        let row = self.try_row(project_id, id)?;
        let (asked, open) = (row["hidden"] == json!(1), row["state"] == "open");
        let mut attempts = self.attempts_in(id)?;
        if asked && open {
            let first = attempts.first().and_then(|a| a["task"].as_i64());
            let tried = self.tried_now(first.unwrap_or(0))?;
            for one in &mut attempts {
                if let Some(a) = tried.iter().find(|a| a["task_id"] == one["task"]) {
                    attempts_hidden::say_without_names(one, a);
                }
            }
        }
        Ok(json!({
            "id": row["id"], "project_id": row["project_id"], "title": row["title"], "state": row["state"],
            "kept_task": row["kept_task"], "base_sha": row["base_sha"], "created_ts": row["created_ts"],
            "decided_ts": row["decided_ts"], "attempts": attempts,
            // Who does what is hidden now; and that it was, until the choice.
            "hidden": asked && open, "was_hidden": asked && !open,
        }))
    }

    /// The piece of work `id` of this project; another project's is not there for it.
    pub(super) fn try_row(&self, project_id: i64, id: i64) -> R<Value> {
        self.row("tries", id)
            .ok()
            .filter(|t| t["project_id"].as_i64() == Some(project_id))
            .ok_or_else(|| {
                no(
                    404,
                    format!("there is no such work of several agents: {id}"),
                )
            })
    }

    /// Its attempts in their order, the one the person named them in or the one that was drawn: each task with where it
    /// stands, and whether a list shows it in a row of its own (`attempts::UNDER_A_TRY`).
    fn attempts_in(&self, id: i64) -> R<Vec<Value>> {
        let mut rows = self.db(|c| {
            db::rows(
                c,
                &format!(
                    "SELECT k.id AS task, a.place, k.state, k.note, k.base_sha, k.id NOT IN ({}) AS own_row \
                     FROM attempts a JOIN tasks k ON k.id = a.task_id WHERE a.try_id = ?1 ORDER BY a.place",
                    attempts::UNDER_A_TRY
                ),
                params![id],
            )
        })?;
        for r in &mut rows {
            r["own_row"] = json!(r["own_row"] == json!(1));
        }
        Ok(rows)
    }

    /// Who the attempts were given to and how each stands, for the record.
    fn tried(&self, id: i64) -> R<Vec<Value>> {
        let mut out = Vec::new();
        for a in self.attempts_in(id)? {
            let task_id = a["task"].as_i64().unwrap_or(0);
            let t = self.task(task_id)?;
            out.push(
                json!({"task": task_id, "account": self.agent_id(task_id), "named_agent": t.named_agent,
                "model": t.model, "effort": t.effort, "state": t.state}),
            );
        }
        Ok(out)
    }

    /// Bring every choice to its end: write it in the record, and stop and discard the attempts that were not kept. Asked
    /// right after a choice and with every look at the clock, for what a running turn or a restart left to do.
    ///
    /// It also takes in what was done to the attempts without a choice. Each can be discarded by itself: with the last of
    /// them the work is over. And an earlier Workroom, which knows nothing of attempts, may have finished one: that one is
    /// the one that was kept. And a trial is over once the person has decided its suggestion ([`Engine::end_trials`]).
    pub fn settle_tries(&self) {
        let _one = lock(&SETTLING);
        self.end_trials();
        const MERGED: &str = "SELECT MIN(k.id) FROM attempts a JOIN tasks k ON k.id = a.task_id \
             WHERE a.try_id = t.id AND (k.state = 'merged' OR k.merge_sha != '')";
        const LEFT: &str =
            "SELECT 1 FROM attempts a JOIN tasks k ON k.id = a.task_id WHERE a.try_id = t.id \
             AND a.task_id != t.kept_task AND k.state NOT IN ('merged', 'discarded')";
        let open = self.db(|c| {
            db::rows(
                c,
                &format!(
                    "SELECT t.id, ({MERGED}) AS merged FROM tries t \
                     WHERE t.state = 'open' AND (({MERGED}) IS NOT NULL OR NOT EXISTS ({LEFT}))"
                ),
                [],
            )
        });
        for t in open.unwrap_or_default() {
            let kept = t["merged"].as_i64().unwrap_or(0);
            let id = t["id"].as_i64().unwrap_or(0);
            self.save_once(&format!("the outcome of try {id}"), |c| {
                db::exec(
                    c,
                    "UPDATE tries SET state = CASE ?1 WHEN 0 THEN 'none' ELSE 'kept' END, kept_task = ?1, \
                       decided_ts = ?2 WHERE id = ?3 AND state = 'open'",
                    params![kept, now(), id],
                )
                .map(|_| ())
            });
        }
        let undone = self.db(|c| {
            db::rows(
                c,
                &format!(
                    "SELECT t.* FROM tries t WHERE t.state != 'open' AND (t.recorded = 0 OR EXISTS ({LEFT}))"
                ),
                [],
            )
        })
        .unwrap_or_default();
        // Held here, a choice is written and nothing of it is settled: whoever looks next waits for the lock, the clock too.
        if !undone.is_empty() {
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_AFTER_CHOICE"));
        }
        for t in undone {
            let by = t["chosen_by"].as_str().unwrap_or("");
            people::by(by, || self.settle_try(&t, !by.is_empty()));
        }
    }

    /// Whether the turn that runs in the task was told to stop, and is still bringing its work back.
    fn stop_is_asked(&self, task_id: i64) -> bool {
        let Ok(Some(s)) = self.running_session(task_id) else {
            return false;
        };
        let live = lock(&self.live)
            .get(&s["id"].as_i64().unwrap_or(0))
            .cloned();
        live.is_some_and(|l| l.stop_asked.load(Ordering::SeqCst))
    }

    /// What is left to do of one choice; `by_person`: a person made it, and Workroom did not only find it made.
    fn settle_try(&self, row: &Value, by_person: bool) {
        let int = |key: &str| row[key].as_i64().unwrap_or(0);
        let (id, kept) = (int("id"), int("kept_task"));
        let attempts = self.attempts_in(id).unwrap_or_default();
        let tasks: Vec<i64> = attempts.iter().filter_map(|a| a["task"].as_i64()).collect();
        if int("recorded") == 0 {
            // Not known for sure: a later look tells it, rather than in the words of other work now.
            let Ok(trial) = self.trial_row(id) else {
                return;
            };
            let actor = if by_person { "person" } else { "workroom" };
            let tried = self.tried(id).unwrap_or_default();
            let mut detail = json!({"try": id, "count": tasks.len(), "tasks": tasks, "tried": tried, "kept": kept});
            if let Some(trial) = &trial {
                detail = trials::in_record(trial, id, &tasks);
                detail["tried"] = json!(tried);
                self.happened(actor, "suggestion.try_end", trials::SUBJECT, detail);
            } else if kept != 0 {
                self.happened(actor, "try.keep", &subject(kept), detail);
            } else {
                let project = format!("project/{}", int("project_id"));
                self.happened(actor, "try.none", &project, detail);
            }
            // After the entry: a stop between the two says it twice rather than never.
            self.save_may_lose(&format!("that try {id} was recorded"), |c| {
                db::exec(
                    c,
                    "UPDATE tries SET recorded = 1 WHERE id = ?1",
                    params![id],
                )
                .map(|_| ())
            });
            for task in &tasks {
                let text = match kept {
                    0 if trial.is_some() => {
                        "The trial is over. This attempt is discarded, and can still be looked at.".to_string()
                    }
                    0 => "None of the attempts at this work was kept.".to_string(),
                    k if k == *task => {
                        "This attempt was kept. It goes on as a task like any other.".to_string()
                    }
                    k => format!(
                        "Another attempt at the same work was kept, task {k}. This one is discarded."
                    ),
                };
                self.tell(*task, 0, &text);
            }
            self.read_choice_notices(id);
            self.emit(0, 0, "state", json!({ "project": int("project_id") }));
        }
        for a in &attempts {
            let task = a["task"].as_i64().unwrap_or(0);
            let ended = a["state"].as_str().and_then(TaskState::parse);
            if task == kept || ended.is_some_and(TaskState::closed) {
                continue;
            }
            // What runs is stopped first, and what waits to run does not begin. A turn that takes a moment to end is
            // discarded with a later look, and is not stopped again by it: each stop is an entry in the record.
            if !self.stop_is_asked(task) {
                let _ = self.stop_running(task);
            }
            self.drop_resume(task);
            let _ = self.discard_unasked(task);
        }
    }
}

#[cfg(test)]
#[path = "tries_tests.rs"]
mod tests;
