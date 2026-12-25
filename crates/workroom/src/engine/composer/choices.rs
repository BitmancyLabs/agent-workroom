//! The choices a person makes for a task's next turn, among what its agent offers (`offers.rs`).

use super::*;

impl Engine {
    /// The model, thinking level or mode of a task, for its next turn. Each change is written to the record and shown
    /// in the conversation.
    pub fn set_config(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        if !body["model"].is_null() || !body["effort"].is_null() {
            self.not_an_attempt(task_id, "changed")?;
        }
        // The agent it was made to run as, where a step has put another on it: the choice is for that one.
        let own = who_runs::own_in(&task).filter(|_| who_runs::another_is_on(&task));
        // Another agent than that one takes the next message, or worked last: said with the choice, by its name.
        let to = self.reply_to(&task);
        let steps = match own.is_some() || to["of"] == "step" {
            true if to["of"] == "step" => to["name"].as_str(),
            true => task["agent_name"].as_str(),
            false => None,
        };
        let other_program = own
            .as_ref()
            .is_some_and(|o| task["runs_program"].as_str() != o.get("runs_program").map(|p| &**p));
        let kind = own.as_ref().and_then(|own| own.get("kind"));
        let chosen_for = || self.agent_of_task_as(task_id, kind.map(String::as_str));
        let report: Value = task["agent_report"]
            .as_str()
            .filter(|_| !other_program)
            .and_then(|s| serde_json::from_str(s).ok())
            .or_else(|| self.offer_of(&chosen_for().ok()?))
            .unwrap_or(Value::Null);
        // A choice is said by the name the agent gave it.
        let named = |list: &str, value: &str| {
            report[list]
                .as_array()
                .into_iter()
                .flatten()
                .find(|m| m["value"] == value)
                .and_then(|m| m["name"].as_str())
                .unwrap_or(value)
                .to_string()
        };
        let mut kept_first = false;
        let mut said = Vec::new();
        let mut changed = serde_json::Map::new();
        for key in ["model", "effort", "mode"] {
            let Some(value) = body.get(key).filter(|v| !v.is_null()) else {
                continue;
            };
            let value = value
                .as_str()
                .ok_or_else(|| no(400, format!("{key} is text")))?
                .trim()
                .to_string();
            if key == "mode" {
                if !MODES.contains(&value.as_str()) {
                    return Err(no(400, "mode is ask, accept-edits or plan"));
                }
                if value == "accept-edits"
                    && chosen_for()?.rules.edits == agent::rules::Answer::Deny
                {
                    return Err(no(
                        409,
                        "your rules do not let an agent change files (rules.edits is deny)",
                    ));
                }
            } else if !valid_choice(&value) {
                return Err(no(400, format!("{key} is a name the agent offered")));
            }
            // On a workflow whose steps may put other agents on it, what it was made with is kept first: a step's agent
            // that names no mode works in that one, however the person changes the item's own.
            if Self::on_own_workflow(&task) && who_runs::own_in(&task).is_none() && !kept_first {
                self.keep_own_agent(&self.row("tasks", task_id)?)?;
                kept_first = true;
            }
            let before = match own.as_ref().and_then(|own| own.get(key)) {
                Some(kept) => kept.clone(),
                None => task[key].as_str().unwrap_or("").to_string(),
            };
            if before == value {
                continue;
            }
            changed.insert(key.into(), json!({"from": before, "to": value}));
            said.push(match key {
                "model" if value.is_empty() => "the model to the agent's default".to_string(),
                "model" => format!("the model to {}", named("models", &value)),
                "effort" if value.is_empty() => "thinking to the agent's default".to_string(),
                "effort" => format!("thinking to {}", named("efforts", &value).to_lowercase()),
                _ => format!(
                    "the mode to {}",
                    match value.as_str() {
                        "accept-edits" => "edits go ahead",
                        "plan" => "plan first",
                        _ => "asks before edits",
                    }
                ),
            });
            self.put_choice(task_id, key, &value)?;
        }
        if changed.is_empty() {
            return self.task_view(task_id);
        }
        let (modes, models) = (
            changed.contains_key("mode"),
            changed.keys().any(|k| k != "mode"),
        );
        self.happened(
            "person",
            "task.config",
            &subject(task_id),
            Value::Object(changed),
        );
        let applies = if let Some(name) = steps {
            let name = if name.is_empty() {
                "The step's agent"
            } else {
                name
            };
            let mut words = String::from("It is for the item's own agent, from its next turn.");
            if modes {
                words += &format!(" {name} works in the mode its own page names. Where that names none, it never works more freely than this.");
            }
            if models {
                words += &format!(" {name} keeps the model and thinking level of its own page.");
            }
            words
        } else if self.running_session(task_id)?.is_some() {
            "It applies from the next turn, after this one.".into()
        } else {
            "It applies from the next turn.".into()
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You set {}. {applies}", said.join(" and ")), "config": true}),
        );
        self.task_view(task_id)
    }
}
