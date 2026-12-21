//! A person moves a task to another of the agents its project offers: what it runs as from its next turn on. This is
//! the fix in place for a task whose agent was turned off or whose account was removed, and works for any task the
//! person wants another login on. A task is never moved by itself to another agent (`agent_of_task`); only this, by
//! the person, and `agent.fallback`, which the person set up, move it.

use super::*;

/// The key of the task's kept facts (`workflow_kept`) that holds a move by the person until the next turn has begun,
/// so that the agent of that turn is told first that its conversation is new.
pub(super) const MOVED_KEY: &str = "runs_as_moved";

impl Engine {
    /// `POST /api/tasks/N/runs-as` with `{"runs_as": WORD}`: the task runs as that agent from its next turn: a kind's
    /// word (its own default login) or an account's id, of those its project offers. Refused while a turn runs, for a
    /// task that is finished or thrown away, and while a step of its workflow has put a named agent of its own on it
    /// (that agent's file says what it runs as). The conversation so far stays with the agent that had it: the next
    /// turn begins a new one in the same work, and its agent is told so first. To another kind of program, the
    /// task's model and thinking level, which name the first program's, go back to the new one's defaults.
    pub fn set_runs_as(&self, task_id: i64, body: &Value) -> R<Value> {
        let want = body["runs_as"]
            .as_str()
            .map(str::trim)
            .ok_or_else(|| {
                no(
                    400,
                    "runs_as is the word of an agent this task's project offers",
                )
            })?
            .to_string();
        let task = self.task(task_id)?;
        if matches!(task.state.as_str(), "merged" | "discarded") {
            return Err(no(
                409,
                "this task is finished: start a new one to run it as another agent",
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn of this task is running: stop it, or wait for it to end, then choose who runs it",
            ));
        }
        let row = self.row("tasks", task_id)?;
        let own = actions::own_agent_of(&row);
        if !task.own_agent.is_empty()
            && own["named_agent"].as_str() != Some(task.named_agent.as_str())
        {
            return Err(no(
                409,
                format!(
                    "the step this item is in has its own agent, {}: what it runs as is set in its file, on the Agents page",
                    if task.agent_name.is_empty() { &task.named_agent } else { &task.agent_name }
                ),
            ));
        }
        let project = self.row("projects", task.project_id)?;
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let Some(agent) = self.agent_of_kind(&dir, &want) else {
            let offered: Vec<String> = self
                .agents_offered(&dir)
                .iter()
                .map(|a| self.account_name(&a.id))
                .collect();
            return Err(no(
                400,
                format!(
                    "this task's project can run {}, not {want:?}",
                    crate::words::or_list(&offered.iter().map(String::as_str).collect::<Vec<_>>())
                ),
            ));
        };
        // The project's own agent is kept as empty, as a new task keeps it: the task runs whatever the project runs.
        let kind = if agent.id == self.agent_for(&dir).id {
            String::new()
        } else {
            want.clone()
        };
        let from_agent = self.agent_of_kind(&dir, &task.kind);
        let from = from_agent
            .as_ref()
            .map_or_else(|| task.kind.clone(), |a| a.id.clone());
        if kind == task.kind && from_agent.is_some() {
            return self.task_view(task_id);
        }
        // Another program, or one whose program is gone: the model and thinking level named the first one's.
        let other_kind = from_agent.as_ref().is_none_or(|a| a.kind != agent.kind);
        let mode = if task.mode == "accept-edits" && agent.rules.edits == agent::rules::Answer::Deny
        {
            "ask"
        } else {
            task.mode.as_str()
        };
        let own_agent = if task.own_agent.is_empty() {
            String::new()
        } else {
            let mut own = own.clone();
            own["kind"] = json!(kind);
            own.to_string()
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET kind = ?1, mode = ?2, own_agent = ?3, \
                 model = CASE WHEN ?4 THEN '' ELSE model END, effort = CASE WHEN ?4 THEN '' ELSE effort END, \
                 agent_report = CASE WHEN ?4 THEN '' ELSE agent_report END WHERE id = ?5",
                params![kind, mode, own_agent, other_kind, task_id],
            )?;
            // The conversation is kept by the account it was had with: the other one starts a new one.
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '', agent = ?1 WHERE task_id = ?2",
                params![agent.id, task_id],
            )
        })?;
        self.flow_keep(task_id, MOVED_KEY, &json!({"from": from, "to": agent.id}));
        self.rec(
            "person",
            "task.runs_as",
            &subject(task_id),
            json!({"from": from, "to": agent.id, "kind": kind, "model_reset": other_kind,
                "mode": if mode != task.mode { json!(mode) } else { Value::Null }}),
        )
        .map_err(|e| no(500, e))?;
        let to_name = self.account_name(&agent.id);
        let reset = if other_kind {
            " It is another agent program, so the model and thinking level are its own defaults."
        } else {
            ""
        };
        let ask = if mode != task.mode {
            " Your rules do not let it change files without asking, so it asks first."
        } else {
            ""
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You moved this task to {to_name}. Its next turn starts a new conversation in the same work.{reset}{ask}"),
                "runs_as": {"from": from, "to": agent.id}}),
        );
        self.task_view(task_id)
    }

    /// What the agent of a turn after a move by the person is told first, and the move, until a turn has begun.
    pub(super) fn moved_told(&self, task_id: i64) -> Option<String> {
        let moved = self.flow_kept(task_id, MOVED_KEY);
        let (from, to) = (moved["from"].as_str()?, moved["to"].as_str()?);
        Some(format!(
            "The person moved this item from {} to you ({}). The conversation so far stayed with {}: this is a new one, \
             in the same work. Look at what is there before you go on.",
            self.account_name(from),
            self.account_name(to),
            self.account_name(from)
        ))
    }

    /// A turn has begun after a move: its agent was told, and the next turn is not.
    pub(super) fn moved_said(&self, task_id: i64) {
        self.flow_keep(task_id, MOVED_KEY, &Value::Null);
    }
}
