//! A start of an item that rests in a step where nothing happens by itself: a workflow's first step is often a `To do`
//! column. Its workflow begins then: the item goes to the first step, in the file's order, that starts its agent when an
//! item comes in and takes one moved by hand. That is the step the item's page offers as its start. Whoever starts it
//! gets the same: the person, a script, the project's coordinator, or the end of a task it waited for.
//!
//! A step for work (its category is `active`, it names an agent, or it answers a turn's end) is not left: a start there is
//! its agent's turn, and to go on to the next step that starts one would leave its work out.
//!
//! Where no step does, there is nothing to begin, and the agent runs on the item's text where the item is.
//!
//! Area: Workflow.

use super::*;

/// What a person's start is called ([`Cause::by`]) that runs the agent where the item is, whatever its workflow would begin.
pub(in crate::engine) const HERE: &str = "here";

/// Whether a start of an item in this step is a turn there.
fn works_here(step: &Value) -> bool {
    let some = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty());
    starts_on_enter(step)
        || step["category"] == "active"
        || step["agent"].as_str().is_some_and(|a| !a.is_empty())
        || some(&step["on"]["turn_end"])
}

/// The step a start of an item in `step` leads to: none where that step is one for work.
fn begins_in<'a>(parsed: &'a Value, step: &str) -> Option<&'a str> {
    if step_of(parsed, step).is_none_or(|s| s["final"] == json!(true) || works_here(s)) {
        return None;
    }
    parsed["steps"]
        .as_array()?
        .iter()
        .find(|s| starts_on_enter(s) && s["manual"] != json!(false) && s["final"] != json!(true))?
        ["id"]
        .as_str()
}

impl Engine {
    /// An item that was not started yet is started, by `by`: its workflow begins. False: it has none of its own, or none
    /// of its steps begins it, or it can't be started now, which the start itself then says
    /// ([`Engine::begin_task_as`]): it does not leave its step for a start that is refused.
    ///
    /// Where the step the item is in starts its agent and that could not start, the person's start runs the step again,
    /// with its prompt.
    ///
    /// The person's start is a move by their hand. Anyone else's is one the workflow makes, which waits for room in a
    /// full step (`room.rs`).
    pub(in crate::engine) fn flow_begins(&self, task_id: i64, by: &str) -> R<bool> {
        let task = self.row("tasks", task_id)?;
        if !Self::on_own_workflow(&task)
            || task["state"] != TaskState::New
            || self.in_line(task_id)
            || Flow::of(&task).waiting_for_person() == "held"
            || self.task_held(task_id).is_some()
        {
            return Ok(false);
        }
        let sha = task["workflow_sha"].as_str().unwrap_or("").to_string();
        let parsed = self.version(&sha)?;
        let step = task["step"].as_str().unwrap_or("");
        let acting = super::super::acting::acting_for();
        let by_hand = by == "person" && acting.as_deref().is_none_or(|a| a == "person");
        let Some(to) = begins_in(&parsed, step).map(str::to_string) else {
            let again = by_hand
                && Flow::of(&task).waiting_for_person() == "flagged"
                && step_of(&parsed, step).is_some_and(starts_on_enter);
            if again {
                self.move_task(task_id, &json!({"step": step, "again": true}))?;
            }
            return Ok(again);
        };
        self.require_consent()?;
        if by_hand {
            self.move_task(task_id, &json!({"step": to}))?;
            return Ok(true);
        }
        let claim = self.flow_claim(task_id)?;
        let task = self.row("tasks", task_id)?;
        let workflow = task["workflow"].as_str().unwrap_or("").to_string();
        let at = At {
            task_id,
            actor: actor_of(&self.org_of_task(task_id), &workflow),
            workflow,
            sha,
            step: step_of(&parsed, task["step"].as_str().unwrap_or(""))
                .cloned()
                .unwrap_or(Value::Null),
            parsed,
            trigger: "start".into(),
        };
        let cause = Cause::event(acting.unwrap_or_else(|| by.to_string()), "start");
        let mut chain = Chain::new(cause.clone());
        match self.flow_enter(&at, &to, "", &mut chain) {
            Ok(true) => {
                // A message that waited for room came along, and the step's list begins anew.
                self.said_for_later(task_id, &mut chain);
                self.flow_arrived(claim, cause)
            }
            // It waits for room, and goes on by itself.
            Ok(false) => drop(claim),
            Err(why) => return Err(no(409, why)),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_leads_to_the_first_step_that_starts_its_agent_and_takes_items_by_hand() {
        let starts = json!({"enter": ["start_agent"]});
        let parsed = json!({"steps": [
            {"id": "todo"},
            {"id": "asks", "on": {"enter": ["wait_for_person"]}},
            {"id": "inner", "on": starts, "manual": false},
            {"id": "build", "on": starts},
            {"id": "read", "on": starts},
            {"id": "end", "final": true},
        ]});
        assert_eq!(begins_in(&parsed, "todo"), Some("build"));
        assert_eq!(begins_in(&parsed, "asks"), Some("build"));
        // Its agent has begun there, or could not: that is not gone round.
        assert_eq!(begins_in(&parsed, "read"), None);
        assert_eq!(begins_in(&parsed, "end"), None);
        assert_eq!(begins_in(&parsed, "nowhere"), None);
        // Work that a start sets off is not skipped for the review after it.
        for work in [
            json!({"id": "work", "category": "active"}),
            json!({"id": "work", "agent": "builder"}),
            json!({"id": "work", "on": {"turn_end": ["use_outcome"]}}),
        ] {
            let parsed = json!({"steps": [work, {"id": "review", "on": starts}]});
            assert_eq!(begins_in(&parsed, "work"), None);
        }
        let silent = json!({"steps": [{"id": "todo"}, {"id": "work"}]});
        assert_eq!(begins_in(&silent, "todo"), None);
    }
}
