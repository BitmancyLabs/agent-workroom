//! A task's own workflow brings it to its last step: with nothing changed, that ends the task (`engine/done.rs`).

use std::time::Instant;

use super::super::maker::ANSWER;
use super::super::*;

/// How long a workflow that brought a task to its last step waits for the turn that did it to be over.
const AT_REST_WITHIN: Duration = Duration::from_secs(60);

impl Engine {
    /// The task's own workflow has brought it to a final step. In one of the `done` kind, with nothing changed, that
    /// ends the task here too: the person's workflow said so, and there is no Finish left to make. Any other is told
    /// as it always was: the task has ended for whoever waits for it, and its work waits for the person's Finish.
    /// `principal` is who or what set the workflow's run off, for the record.
    pub(in crate::engine) fn came_to_its_end(&self, task_id: i64, principal: &str) {
        let _ = self.db(|c| words_kept::drop_said(c, task_id));
        let ends = self.row("tasks", task_id).is_ok_and(|task| {
            let ended = self.ended_in_flow(&task, &mut HashMap::new());
            task["state"] != TaskState::New
                && ended["category"] == "done"
                && self.word_at_rest(&task) == ANSWER
        });
        let Some(me) = self
            .me
            .get()
            .and_then(std::sync::Weak::upgrade)
            .filter(|_| ends)
        else {
            self.child_ended(task_id);
            return;
        };
        // In a thread of its own: who moved the task here holds it still, and the turn whose end moved it is not
        // over. Whoever is at hand here goes along: the record says which person's step it was.
        let (engine, principal) = (me.clone(), principal.to_string());
        let started = std::thread::Builder::new()
            .name(format!("done-{task_id}"))
            .spawn(crate::people::carried(move || {
                acting::with_principal(&principal, || engine.end_when_at_rest(task_id))
            }));
        if started.is_err() {
            me.child_ended(task_id);
        }
    }

    fn end_when_at_rest(&self, task_id: i64) {
        let until = Instant::now() + AT_REST_WITHIN;
        while lock(&self.following).contains_key(&task_id)
            || lock(&self.flowing).contains(&task_id)
            || lock(&self.checking).contains_key(&task_id)
        {
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let ended = self.row("tasks", task_id).and_then(|task| {
            // Someone moved it on, or wrote to it, meanwhile.
            if !self.has_ended(&task) || TaskState::is_closed(&task) {
                return Ok(());
            }
            let by = format!(
                "workflow:{}/{}",
                self.org_of_task(task_id),
                task["workflow"].as_str().unwrap_or("")
            );
            self.mark_done(task_id, &by, json!({"step": task["step"]}))
                .map(|_| ())
        });
        if ended.is_err() {
            // It stays as it is, in its final step, which ends it for whoever waits for it.
            self.child_ended(task_id);
        }
    }
}
