//! A suggestion for an agent tried before the person decides on it: a task of that agent is done again by two attempts, the
//! first with the agent as it is, the second with the suggested note or skill (or without the one that is to go).
//!
//! It is one task given twice (`tries.rs`), and what an attempt may not do (`attempts.rs`) holds for both, always. What is
//! its own is here: which tasks can be done again, making the two, and when a trial is over. What the card and the page
//! show of it is in `trials_view.rs`; what each attempt is told is worked out in `suggestions.rs`.
//!
//! - **Only a person** starts one, by the page's own request ([`Engine::start_trial`], called from `api/routes.rs` alone).
//!   No tool, workflow, schedule, hook or `workroom task` command comes here (`tests/checks/test_agent_notes.py`).
//! - **The suggestion is the only difference.** Both are the named agent as it is now, start from the version the chosen
//!   task started from, and get its first message and files. What each is told is read at one moment.
//! - **Nothing of it is kept.** A trial ends as work of which no attempt was kept: when the person stops it, starts another
//!   one for the same suggestion, or decides the suggestion. The last is found from what is written
//!   ([`Engine::end_trials`]), so a restart in between only puts it off.
//! - **Organizations stay apart.** A trial is its suggestion's organization's. When its project goes to another one, it is
//!   over.
//!
//! Area: Team.

use super::agents_page::SAVING_ORG_FILES;
use super::*;
use crate::agent_files::NamedAgent;

/// What the record's entries of a trial are about: the agents, as an approval's are. Not a task: an agent that reads
/// another task's record would read the words there.
pub(super) const SUBJECT: &str = "agents";

/// How many tasks are offered.
const OFFERED: usize = 6;

/// One is started at a time, so that a suggestion never has two.
static STARTING: Mutex<()> = Mutex::new(());

/// A task that may be done again, as far as that is asked.
const TASKS: &str = "SELECT k.id, k.title, k.prompt, k.project_id, k.workflow, k.goal, k.room, k.lead_of, p.kind AS project_kind, \
       k.named_agent, k.model, k.own_agent, \
       k.id IN (SELECT a.task_id FROM attempts a JOIN trials r ON r.try_id = a.try_id) AS in_trial, \
       EXISTS (SELECT 1 FROM tasks o WHERE o.part_of = k.id) AS several, \
       EXISTS (SELECT 1 FROM meter m WHERE m.task_id = k.id AND m.agent = ?1 AND m.agent_life = ?2) AS its_own, \
       (SELECT u.head_start FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = k.id \
         ORDER BY u.id LIMIT 1) AS started_from \
     FROM seen_tasks k JOIN projects p ON p.id = k.project_id";

/// What the record says of a trial, at its start and at its end.
pub(super) fn in_record(trial: &Value, id: i64, tasks: &[i64]) -> Value {
    let mut detail = json!({"try": id, "task": trial["from_task"], "tasks": tasks});
    for key in [
        "suggestion",
        "org",
        "agent",
        "kind",
        "action",
        "note",
        "was",
        "text",
    ] {
        detail[key] = trial[key].clone();
    }
    detail
}

/// Whether a task is on a workflow of the person's own, whose steps a trial leaves out.
fn has_steps(task: &Value) -> bool {
    !["", crate::workflows::BUILTIN].contains(&task["workflow"].as_str().unwrap_or(""))
}

impl Engine {
    /// The row of the trial that a piece of work is; None for any other.
    pub(super) fn trial_row(&self, try_id: i64) -> R<Option<Value>> {
        self.db(|c| db::one(c, "SELECT * FROM trials WHERE try_id = ?1", params![try_id]))
    }

    /// Refuse to keep an attempt of a trial.
    pub(super) fn not_of_a_trial(&self, task: i64) -> R<()> {
        match self.trial_of(task)? {
            Some(_) => Err(no(
                409,
                "nothing of a trial is kept. Approve or dismiss the suggestion on its card",
            )),
            None => Ok(()),
        }
    }

    /// Why the task cannot be done again for the suggestion `s`, to follow "The task it came from can't be done again:".
    /// `task` is its row of [`TASKS`].
    fn not_again(
        &self,
        s: &Value,
        task: Option<&Value>,
        placed: &placing::Placing,
    ) -> Option<String> {
        let gone = "it is not there any more";
        let Some(task) = task else {
            return Some(gone.into());
        };
        let (id, org) = (
            task["id"].as_i64().unwrap_or(0),
            s["org"].as_str().unwrap_or(""),
        );
        if self.org_of_task(id) != org || placed.of_task(id) != Some(placed.of_org(org)) {
            return Some("it is in another organization than the agent".into());
        }
        if task["its_own"] != json!(1) {
            return Some("another agent did it".into());
        }
        if task["project_kind"] == chats::CHATS {
            return Some("it is a quick chat, which has no project".into());
        }
        let in_room = task["room"].as_str().is_some_and(|r| !r.is_empty());
        if in_room || task["lead_of"].as_i64().unwrap_or(0) != 0 {
            return Some("it is a conversation and no task of a project".into());
        }
        if task["in_trial"] == json!(1) {
            return Some("it was made for a trial itself".into());
        }
        if task["several"] == json!(1) {
            return Some("it changed several projects".into());
        }
        let project_id = task["project_id"].as_i64().unwrap_or(0);
        let Ok(project) = self.project(project_id) else {
            return Some("its project is not there any more".into());
        };
        let folder = Path::new(project.folder());
        if !folder.is_dir() {
            return Some("its project's folder is not there any more".into());
        }
        if let Some(why) = self.project_held(project_id, 0) {
            return Some(why);
        }
        // Done again it is a new task, so its agent must be for that project still (`for_project.rs`).
        let row = self.row("projects", project_id).ok()?;
        if let Err(r) = self.agent_for_project(&row, s["agent"].as_str().unwrap_or("")) {
            return Some(r.text);
        }
        let from = task["started_from"].as_str().unwrap_or("");
        if from.is_empty() || worktree::rev_parse(folder, from).is_err() {
            return Some("its project does not have the version it started from any more".into());
        }
        None
    }

    /// The task `id` as [`TASKS`] reads it for the suggestion `s`.
    fn task_to_try(&self, s: &Value, id: i64) -> R<Option<Value>> {
        self.db(|c| {
            db::one(
                c,
                &format!("{TASKS} WHERE k.id = ?3"),
                params![s["agent"].as_str(), s["life"].as_i64(), id],
            )
        })
    }

    /// `GET /api/suggestions/N/trial`: the tasks that can be done again for a suggestion that waits, the one it came from
    /// first where it can be, else why it cannot (`why`); and for each whether its workflow's steps are left out. `now`:
    /// what the agent runs as today, as both attempts will; a task that ran on another model has what it ran on (`ran`).
    pub fn tasks_to_try(&self, id: i64) -> R<Value> {
        let s = self.open_suggestion(id)?;
        let from = s["from_task"].as_i64().unwrap_or(0);
        let placed = self.placed()?;
        let first = self.task_to_try(&s, from)?;
        let why = self.not_again(&s, first.as_ref(), &placed);
        // The agent's tasks, the newest first: each is looked at only until enough are found.
        let others = self.db(|c| {
            db::rows(
                c,
                "SELECT DISTINCT task_id AS id FROM meter WHERE agent = ?1 AND agent_life = ?2 AND task_id != ?3 \
                 ORDER BY task_id DESC",
                params![s["agent"].as_str(), s["life"].as_i64(), from],
            )
        })?;
        let others = others
            .iter()
            .filter_map(|t| self.task_to_try(&s, t["id"].as_i64()?).ok()?)
            .filter(|t| self.not_again(&s, Some(t), &placed).is_none());
        let word = |key: &str| s[key].as_str().unwrap_or("");
        let now = crate::orgs::root()
            .and_then(|root| {
                let agents = crate::orgs::agents_of(&root, word("org"));
                crate::agent_files::find(&agents, word("agent"))
            })
            .and_then(|listed| listed.agent.ok());
        let tasks: Vec<Value> = first
            .filter(|_| why.is_none())
            .into_iter()
            .chain(others)
            .take(OFFERED)
            .map(|t| {
                let ran = now.as_ref().and_then(|now| self.ran_on_other(&s, &t, now));
                json!({"id": t["id"], "title": t["title"], "stepless": has_steps(&t), "ran": ran})
            })
            .collect();
        let now = now.map(|a| {
            json!({"runs_as": a.runs_as(), "runs_as_name": self.account_name(a.runs_as()), "model": a.model,
                "effort": a.effort})
        });
        Ok(json!({"tasks": tasks, "from": from, "why": why.unwrap_or_default(), "now": now}))
    }

    /// What the agent of the suggestion `s` ran on in the task `t`, where that was another model than its file names `now`:
    /// the one chosen for the task, and the one that answered its first turn. None too where it is not known.
    fn ran_on_other(&self, s: &Value, t: &Value, now: &NamedAgent) -> Option<Value> {
        let first = self.db(|c| {
            db::one(
                c,
                "SELECT account, kind, model FROM meter WHERE task_id = ?1 AND agent = ?2 AND agent_life = ?3 \
                 ORDER BY turn_id LIMIT 1",
                params![t["id"].as_i64(), s["agent"].as_str(), s["life"].as_i64()],
            )
        });
        let first = first.ok()??;
        // The task's own choice, also where a step of its workflow has put another agent on it since.
        let own = [Some(who_runs::who_in(t)), who_runs::own_in(t)];
        let chosen = own
            .into_iter()
            .flatten()
            .find(|who| Some(who["named_agent"].as_str()) == s["agent"].as_str())
            .map_or_else(String::new, |who| who["model"].clone());
        let other = if chosen.is_empty() && now.model.is_empty() {
            // Both were left to the program, so only another program says that it was another model.
            first["kind"] != json!(now.kind)
        } else {
            chosen != now.model && first["model"] != json!(now.model)
        };
        other.then(|| {
            let account = first["account"].as_str().unwrap_or("");
            json!({"runs_as": account, "runs_as_name": self.account_name(account), "model": chosen,
                "answered": first["model"]})
        })
    }

    /// `POST /api/suggestions/N/trial`, `{"task": N, "text", "was"}`: do that task twice, once with the suggestion. `text`
    /// and `was` are what the card shows, as for an approval: the person's own words are what is tried. All is checked
    /// before a task is made. An attempt that could not start says why (`refused`), and the other goes on.
    pub fn start_trial(self: &Arc<Self>, id: i64, body: &Value) -> R<Value> {
        tries::only_keys(body, &["task", "text", "was", "key_anyway"], "the request")?;
        let from = body["task"]
            .as_i64()
            .ok_or_else(|| no(400, "task is the number of the task to do again"))?;
        let _one = lock(&STARTING);
        // What the agent has, and what it would have, at one moment. Nothing of it is written.
        let (s, words) = {
            let _files = lock(&SAVING_ORG_FILES);
            self.note_change_ended(id)?;
            let s = self.open_suggestion(id)?;
            if s["kind"] == "advice" {
                return Err(no(
                    400,
                    "advice changes no note or skill: there is nothing to try",
                ));
            }
            let words = self.words_to_try(&s, body)?;
            (s, words)
        };
        let task = self.task_to_try(&s, from)?;
        if let Some(why) = self.not_again(&s, task.as_ref(), &self.placed()?) {
            return Err(no(409, format!("Task {from} can't be done again: {why}.")));
        }
        let task = task.unwrap_or_default();
        let project_id = task["project_id"].as_i64().unwrap_or(0);
        let mut again = json!({
            "project_id": project_id, "title": task["title"], "prompt": task["prompt"], "agent": s["agent"],
            "workflow": crate::workflows::BUILTIN,
        });
        // The goal it was in, with its notes, where that still takes tasks.
        let goal = task["goal"].as_str().filter(|g| !g.is_empty());
        let org = s["org"].as_str().unwrap_or("");
        if let Some(goal) = goal.filter(|g| goals::goal_for_task(org, g).is_ok()) {
            again["goal"] = json!(goal);
        }
        self.could_make_task(&again)?;
        self.no_trial_runs(id)?;
        let title = format!(
            "Trial of a {} for {}",
            s["kind"].as_str().unwrap_or("note"),
            words.agent_name
        );
        let row = json!({
            "suggestion": id, "org": org, "agent": s["agent"], "kind": s["kind"], "action": s["action"],
            "note": words.note, "was": words.was, "text": words.text, "from_task": from,
        });
        // Until the step that makes them a trial, the two are told what any task of the agent is: a stop in between leaves
        // no task that knows the words.
        let (made, tasks) = self.make_attempts(&[again.clone(), again], |c, made, tasks| {
            // The agent's file may have been saved between the two.
            who_runs::made_as(c, tasks[0], tasks[1])?;
            for (task, told) in tasks.iter().zip([&words.without, &words.with]) {
                who_runs::tell_for_trial(c, *task, &told.notes, &told.skills)?;
            }
            db::exec(
                c,
                "UPDATE tries SET title = ?1, base_sha = ?2 WHERE id = ?3",
                params![title, task["started_from"].as_str(), made],
            )?;
            for t in tasks {
                db::exec(
                    c,
                    "INSERT INTO task_attachments (task_id, extra) SELECT ?1, extra FROM task_attachments WHERE task_id = ?2",
                    params![t, from],
                )?;
            }
            let text = |key: &str| row[key].as_str().unwrap_or("").to_string();
            db::exec(
                c,
                "INSERT INTO trials (try_id, suggestion, org, agent, agent_name, kind, action, note, was, text, from_task, stepless) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![made, id, org, text("agent"), words.agent_name, text("kind"), text("action"), text("note"),
                    text("was"), text("text"), from, has_steps(&task)],
            )
            .map(|_| ())
        })?;
        self.happened(
            "person",
            "suggestion.try",
            SUBJECT,
            in_record(&row, made, &tasks),
        );
        self.emit(0, 0, "state", json!({"suggestion": id, "org": org}));
        // Where neither could start, each says why on the card, and can be started again on the page.
        self.start_try(project_id, made)
            .or_else(|_| self.try_said(project_id, made))
    }

    /// A trial of this suggestion that still works is not taken away by another one; one whose attempts have ended is over
    /// with it.
    fn no_trial_runs(&self, suggestion: i64) -> R<()> {
        let open = self.db(|c| {
            db::rows(
                c,
                "SELECT t.id, t.project_id, EXISTS (SELECT 1 FROM attempts a JOIN tasks k ON k.id = a.task_id \
                   WHERE a.try_id = t.id AND (k.state = 'working' OR k.id IN (SELECT task_id FROM turn_line) \
                     OR k.id IN (SELECT task_id FROM resume_after_limit))) AS runs \
                 FROM trials r JOIN tries t ON t.id = r.try_id WHERE r.suggestion = ?1 AND t.state = 'open'",
                params![suggestion],
            )
        })?;
        if open.iter().any(|t| t["runs"] == json!(1)) {
            return Err(conflict(
                "a trial of this suggestion still runs. Wait for it, or stop it on its page",
            ));
        }
        let int = |t: &Value, key: &str| t[key].as_i64().unwrap_or(0);
        for t in &open {
            self.choose(int(t, "project_id"), int(t, "id"), 0)?;
        }
        Ok(())
    }

    /// Write that a trial is over whose suggestion does not wait any more, by the person who decided it, or whose project is
    /// in another organization by now, by the one who moved it. Where nobody is known for either, it is the one who started
    /// the trial: the discards that follow are a person's steps. They are done as after any choice
    /// ([`Engine::settle_tries`]).
    pub(super) fn end_trials(&self) {
        self.save_once("trials whose suggestion is decided", |c| {
            db::exec(
                c,
                "UPDATE tries SET state = 'none', decided_ts = ?1, chosen_by = COALESCE((SELECT NULLIF(s.person_id, '') \
                   FROM trials r JOIN suggestions s ON s.id = r.suggestion WHERE r.try_id = tries.id), person_id) \
                 WHERE state = 'open' AND id IN (SELECT r.try_id FROM trials r WHERE NOT EXISTS \
                   (SELECT 1 FROM suggestions s WHERE s.id = r.suggestion AND s.state = 'open'))",
                params![now()],
            )
            .map(|_| ())
        });
        let open = self.db(|c| {
            db::rows(
                c,
                "SELECT t.id, t.project_id, r.org FROM trials r JOIN tries t ON t.id = r.try_id WHERE t.state = 'open'",
                [],
            )
        });
        for t in open.unwrap_or_default() {
            // A project that cannot be read now ends nothing: a later look does.
            let project = self.row("projects", t["project_id"].as_i64().unwrap_or(0));
            if project.is_err() || self.trial_is_here(&t) {
                continue;
            }
            let id = t["id"].as_i64().unwrap_or(0);
            self.save_once(
                &format!("that trial {id} ended after its project moved"),
                |c| {
                    db::exec(
                        c,
                        "UPDATE tries SET state = 'none', decided_ts = ?1, chosen_by = COALESCE(NULLIF(?3, ''), person_id) \
                         WHERE id = ?2 AND state = 'open'",
                        params![now(), id, people::at_hand()],
                    )
                    .map(|_| ())
                },
            );
        }
    }

    /// Whether a trial's project is still in the organization the trial is of. `row` has the project's number and `org`.
    pub(super) fn trial_is_here(&self, row: &Value) -> bool {
        self.row("projects", row["project_id"].as_i64().unwrap_or(0))
            .is_ok_and(|p| json!(self.org_of_project(&p)) == row["org"])
    }
}

#[cfg(test)]
#[path = "trials_tests.rs"]
mod tests;
