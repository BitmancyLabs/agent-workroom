//! What a person sets for a whole project, besides its settings, as a Claude project has it: what its new tasks run
//! as (the agent, model and thinking level), and pausing or archiving the project.
//!
//! - New tasks: `projects.task_kind`, `task_model` and `task_effort`, each empty for none. A task made in the project
//!   that chooses nothing runs as these (`create_task_by`); one that chooses runs as it chose. A named agent's own
//!   model and thinking level come before the project's, as its program does.
//! - Pause: `projects.paused_ts` (0: not paused). Pausing stops every turn that runs in the project, its
//!   coordinator's included, and then no turn starts and no task is made in it (by the person, the coordinator, a
//!   schedule, a hook or another item) until the person resumes it. Messages wait in their task's line. Resuming
//!   starts nothing by itself: a task goes on when it is written to, as a Claude project's thread does.
//! - Archive: `projects.archived_ts` (0: not archived). The project leaves the side column, every task of it is
//!   archived as one the person archives is, and it is held as a paused one is. Unarchive brings the project back with
//!   the tasks it took along; one the person had archived before stays archived; no turn starts by itself.
//!
//! Each change is one entry in the record (`project.new_tasks`, `project.pause`, `project.resume`,
//! `project.archive`, `project.unarchive`); one that changes nothing writes none.

use super::*;

impl Engine {
    /// A person's project, for a change of its own: the quick chats' project is Workroom's.
    pub(super) fn persons_project(&self, project_id: i64, what: &str) -> R<rows::Project> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, format!("quick chats are not a project to {what}")));
        }
        Ok(project)
    }

    /// Save a change the person made to a project's row (`sql` with its `values`), then write it to the record as
    /// `action`, then tell the open pages, and give the project's new row. For a change with nothing else to do between
    /// these steps.
    pub(super) fn save_project_setting(
        &self,
        project_id: i64,
        sql: &str,
        values: impl rusqlite::Params,
        action: &str,
        detail: Value,
    ) -> R<Value> {
        self.db(|c| db::exec(c, sql, values))?;
        self.happened("person", action, &format!("project/{project_id}"), detail);
        self.emit(0, 0, "state", json!({"project": project_id}));
        self.row("projects", project_id)
    }

    /// `POST /api/projects/ID/new-tasks` with `{"kind", "model", "effort"}`, each optional and empty for none: what
    /// a task made in the project runs as when it chooses nothing.
    pub fn set_new_tasks(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.persons_project(project_id, "set up")?;
        let given = |key: &str| -> R<Option<String>> {
            match body.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
                Some(_) => Err(no(400, format!("{key}: text, empty for none"))),
            }
        };
        let (kind, model, effort) = (given("kind")?, given("model")?, given("effort")?);
        if kind.is_none() && model.is_none() && effort.is_none() {
            return Err(no(
                400,
                "send {\"kind\": ...}, {\"model\": ...}, {\"effort\": ...} or more of them",
            ));
        }
        let kind = kind.unwrap_or_else(|| project.task_kind.clone());
        let model = model.unwrap_or_else(|| project.task_model.clone());
        let effort = effort.unwrap_or_else(|| project.task_effort.clone());
        if !composer::valid_choice(&model) || !composer::valid_choice(&effort) {
            return Err(no(
                400,
                "a model or thinking level is a name the agent offers: letters, digits, dots and dashes",
            ));
        }
        let dir = project.folder();
        if !kind.is_empty() && self.agent_of_kind(dir, &kind).is_none() {
            let offered: Vec<String> = self
                .agents_offered(dir)
                .iter()
                .map(|a| a.id.clone())
                .collect();
            return Err(no(
                400,
                format!(
                    "this project's tasks can run {} (agent.kinds names more), not {kind:?}",
                    offered.join(", ")
                ),
            ));
        }
        if kind == project.task_kind && model == project.task_model && effort == project.task_effort
        {
            return self.row("projects", project_id);
        }
        self.save_project_setting(
            project_id,
            "UPDATE projects SET task_kind = ?1, task_model = ?2, task_effort = ?3 WHERE id = ?4",
            params![kind, model, effort, project_id],
            "project.new_tasks",
            json!({"project": project_id, "kind": kind, "model": model, "effort": effort,
                "was": {"kind": project.task_kind, "model": project.task_model, "effort": project.task_effort}}),
        )
    }

    /// What a task made in the project with `body` runs as, where it chooses nothing: the project's agent (empty:
    /// none set), and its model and thinking level when the task runs that agent and no named agent gives its own.
    pub(super) fn new_task_defaults(
        project: &Value,
        body: &Value,
        named: bool,
    ) -> (String, Option<String>, Option<String>) {
        let own = |key: &str| project[key].as_str().unwrap_or("").trim().to_string();
        let kind = own("task_kind");
        let chosen = body["kind"].as_str().unwrap_or("").trim();
        let runs_its_agent = !named && (chosen.is_empty() || chosen == kind);
        let pick = |key: &str| Some(own(key)).filter(|v| runs_its_agent && !v.is_empty());
        (kind, pick("task_model"), pick("task_effort"))
    }

    /// Why no turn may start in this task and no task be made in its project now, or `None`: its project (for a
    /// coordinator's conversation, the project it coordinates) is paused or archived.
    pub(super) fn project_held(&self, project_id: i64, lead_of: i64) -> Option<String> {
        let id = if lead_of > 0 { lead_of } else { project_id };
        let project = self.project(id).ok()?;
        let name = project.name.as_str();
        if project.archived_ts > 0 {
            return Some(format!(
                "the project {name:?} is archived: unarchive it on its page first"
            ));
        }
        if project.paused_ts > 0 {
            return Some(format!(
                "the project {name:?} is paused: resume it on its page first"
            ));
        }
        None
    }

    /// The same, for a task by its id. The other projects it changes hold it as its own does.
    pub(super) fn task_held(&self, task_id: i64) -> Option<String> {
        let task = self.task(task_id).ok()?;
        self.project_held(task.project_id, task.lead_of)
            .or_else(|| self.parts_held(&task))
    }

    /// Stop what runs in the project now (its tasks' turns and workflow commands, those of other projects' tasks that
    /// change it too, and its coordinator's turn), and give the tasks that were stopped. The project is held first, so nothing it stops starts again.
    fn stop_project(&self, project_id: i64) -> Vec<i64> {
        let commands = json!(self.commands_that_run()).to_string();
        let ids = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id FROM tasks t WHERE (t.project_id = ?1 OR t.lead_of = ?1 \
                     OR t.id IN (SELECT part_of FROM tasks WHERE project_id = ?1 AND part_of != 0 AND state != 'discarded')) AND (t.state = 'working' \
                     OR EXISTS (SELECT 1 FROM sessions s WHERE s.task_id = t.id AND s.state = 'running') \
                     OR t.id IN (SELECT value FROM json_each(?2))) ORDER BY t.id",
                    params![project_id, commands],
                )
            })
            .unwrap_or_default();
        ids.iter()
            .filter_map(|r| r["id"].as_i64())
            .filter(|&id| self.stop_running(id).is_ok())
            .collect()
    }

    /// `POST /api/projects/ID/pause`: pause the project, or resume it with `{"paused": false}`.
    pub fn pause_project(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.persons_project(project_id, "pause")?;
        let paused = yes_or_no(body, "paused")?;
        let ts = if paused { now().max(1) } else { 0 };
        let changed = self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET paused_ts = ?1 WHERE id = ?2 AND (paused_ts > 0) != ?3",
                params![ts, project_id, paused],
            )
        })?;
        let mut stopped = Vec::new();
        if changed > 0 {
            if paused {
                stopped = self.stop_project(project_id);
            }
            let action = if paused {
                "project.pause"
            } else {
                "project.resume"
            };
            let mut detail = json!({"project": project_id, "name": project.name});
            if paused {
                detail["stopped"] = json!(stopped);
            }
            self.happened("person", action, &format!("project/{project_id}"), detail);
            self.emit(0, 0, "state", json!({"project": project_id}));
            if !paused {
                self.check_waits_again(None);
            }
        }
        Ok(json!({"ok": true, "paused": paused, "stopped": stopped}))
    }

    /// `POST /api/projects/ID/archive`: archive the project, or bring it back with `{"archived": false}`.
    pub fn archive_project(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.persons_project(project_id, "archive")?;
        let archived = yes_or_no(body, "archived")?;
        let ts = if archived { now().max(1) } else { 0 };
        let seen_ids = |rows: &[Value]| -> Vec<i64> {
            let mut ids: Vec<i64> = rows
                .iter()
                .filter(|r| r["side_of"].as_i64() == Some(0) && r["part_of"].as_i64() == Some(0))
                .filter_map(|r| r["id"].as_i64())
                .collect();
            ids.sort_unstable();
            ids
        };
        let (changed, stopped, tasks) = if archived {
            let changed = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE projects SET archived_ts = ?1 WHERE id = ?2 AND (archived_ts > 0) != ?3",
                    params![ts, project_id, archived],
                )
            })?;
            let (mut stopped, mut tasks) = (Vec::new(), Vec::new());
            if changed > 0 {
                stopped = self.stop_project(project_id);
                // `archived_working` stays 0, also for a task whose stop has not ended yet: the person stopped it and put
                // it away in one press, so a stop that ends in this second is no news to them.
                let rows = self.db(|c| {
                    db::rows(
                        c,
                        "UPDATE tasks SET archived_ts = ?1, later = '' WHERE project_id = ?2 AND archived_ts = 0 \
                         AND state != 'discarded' \
                         AND EXISTS (SELECT 1 FROM projects WHERE id = ?2 AND archived_ts = ?1) \
                         RETURNING id, side_of, part_of",
                        params![ts, project_id],
                    )
                })?;
                tasks = seen_ids(&rows);
            }
            (changed, stopped, tasks)
        } else {
            let (back, changed) = self.db(|c| {
                // Tasks first: if Workroom ends between the two, the project is still archived and a second press finishes it.
                let back = db::rows(
                    c,
                    "UPDATE tasks SET archived_ts = 0, archived_working = 0 WHERE project_id = ?1 AND archived_ts > 0 \
                     AND state != 'discarded' AND archived_ts = (SELECT archived_ts FROM projects WHERE id = ?1) \
                     RETURNING id, side_of, part_of",
                    params![project_id],
                )?;
                let changed = db::exec(
                    c,
                    "UPDATE projects SET archived_ts = 0 WHERE id = ?1 AND archived_ts > 0",
                    params![project_id],
                )?;
                Ok((back, changed))
            })?;
            (changed, Vec::new(), seen_ids(&back))
        };
        if changed > 0 {
            let action = if archived {
                "project.archive"
            } else {
                "project.unarchive"
            };
            let mut detail = json!({"project": project_id, "name": project.name, "tasks": tasks});
            if archived {
                detail["stopped"] = json!(stopped);
            }
            self.happened("person", action, &format!("project/{project_id}"), detail);
            self.emit(0, 0, "state", json!({"project": project_id}));
            if !archived {
                self.check_waits_again(None);
            }
        }
        Ok(json!({"ok": true, "archived": archived, "stopped": stopped, "tasks": tasks}))
    }
}

/// `body[key]`: true when it is not said, else true or false. A word such as "false" read as true would do the
/// opposite of what was asked, so it is refused.
fn yes_or_no(body: &Value, key: &str) -> R<bool> {
    match &body[key] {
        Value::Null => Ok(true),
        Value::Bool(b) => Ok(*b),
        _ => Err(no(400, format!("{key} is true or false"))),
    }
}
