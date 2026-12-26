//! A person's word to a task on a workflow: a comment that sets the step's actions off, and a chosen outcome.

use super::*;

/// What an agent is told of the words the person gave with an outcome they chose or a move they made; none where they gave
/// none.
pub(super) fn choice_told(choice: &Value) -> Option<String> {
    let said = choice["message"].as_str().filter(|m| !m.is_empty())?;
    let told = match choice["moved"].as_str() {
        // A move by hand says where the person put the item, not an outcome word.
        Some(how) => format!("The person {how}: {said}"),
        None => format!(
            "The person chose {}: {said}",
            choice["word"].as_str().unwrap_or("an outcome")
        ),
    };
    Some(match choice["earlier"].as_str() {
        Some(earlier) => format!("{earlier}\n\n{told}"),
        None => told,
    })
}

/// Whether words begin as those do, so that nobody has to say whose they are.
pub(in crate::engine) fn is_choice_told(said: &str) -> bool {
    let how = ["ran the step ", "moved the item ", "chose "];
    said.strip_prefix("The person ")
        .is_some_and(|said| how.iter().any(|how| said.starts_with(how)))
}

/// The words told ahead of a message, without those of the person's (`ahead`) that are told elsewhere: they stand last, as
/// whole paragraphs. The same words anywhere else are others.
fn without_ahead(preface: &str, ahead: &str) -> String {
    let preface = preface.trim();
    preface
        .strip_suffix(ahead.trim())
        .filter(|rest| rest.is_empty() || rest.ends_with("\n\n"))
        .unwrap_or(preface)
        .trim()
        .to_string()
}

/// Whether these words stand in the text as whole paragraphs.
fn has_paragraphs(text: &str, words: &str) -> bool {
    format!("\n\n{}\n\n", text.trim()).contains(&format!("\n\n{}\n\n", words.trim()))
}

/// What is left of a choice to tell once an agent was told `told`; none where that was nothing of it.
fn untold(mut choice: Value, told: &str) -> Option<Value> {
    if choice_told(&choice)? == told {
        return Some(json!({}));
    }
    let since = choice["earlier"].as_str()?.strip_prefix(told)?;
    let since = match since.strip_prefix("\n\n") {
        Some(since) => json!(since),
        None if since.is_empty() => Value::Null,
        None => return None,
    };
    choice["earlier"] = since;
    Some(choice)
}

impl Engine {
    /// Keep what the person said with an outcome or a move (null for nothing) until an agent is told it. What they said with
    /// an earlier one that no agent was told stays, or goes before the new words, as `earlier`. The message `waited`, for a
    /// command or for room, goes along, with new words or without: it is kept with its files to be told before them, and
    /// before all that follows until an agent is told.
    pub(in crate::engine) fn choice_made(
        &self,
        task_id: i64,
        mut new: Value,
        waited: Option<Comment>,
    ) {
        let mut old = self.flow_kept(task_id, "choice");
        if waited.is_some_and(|said| self.said_before_note(task_id, said)) {
            self.room_message_over(task_id);
            old = Value::Null;
        }
        self.older_than_note(task_id, choice_told(&old));
        if let Some(earlier) = choice_told(&old) {
            if new.is_null() {
                new = old.take();
            } else {
                new["earlier"] = json!(earlier);
            }
        }
        let new = if new.is_null() { json!({}) } else { new };
        self.flow_keep(task_id, "choice", &new);
    }

    /// Whether the step a task is in says what a person's message sets off (`on: comment`).
    pub(in crate::engine) fn takes_comment(&self, task: &Value) -> R<bool> {
        if !Self::on_own_workflow(task) {
            return Ok(false);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        Ok(
            step_of(&parsed, task["step"].as_str().unwrap_or("")).is_some_and(|s| {
                s["final"] != json!(true)
                    && s["on"]["comment"].as_array().is_some_and(|a| !a.is_empty())
            }),
        )
    }

    /// A person wrote to a task whose step says what a message sets off: run that, with the message. Returns
    /// whether the step took it; a step with no `comment` list leaves the message to go to the agent as before.
    pub(in crate::engine) fn flow_comment(
        &self,
        task_id: i64,
        text: &str,
        extra: &composer::Extra,
    ) -> R<bool> {
        let task = self.row("tasks", task_id)?;
        if !self.takes_comment(&task)? {
            return Ok(false);
        }
        let claim = self.flow_claim(task_id)?;
        self.flow_comment_held(claim, &task, text, extra)?;
        Ok(true)
    }

    /// The same, with the task held already and its step known to take a message.
    pub(in crate::engine) fn flow_comment_held(
        &self,
        claim: Claim,
        task: &Value,
        text: &str,
        extra: &composer::Extra,
    ) -> R<()> {
        let task_id = claim.task_id;
        let mut entry = json!({"step": task["step"], "text": clip_clean(text, 2000), "attachments": extra.shown()});
        extra.count_marks(&mut entry);
        self.rec("person", "task.comment", &subject(task_id), entry)
            .map_err(|e| no(500, e))?;
        let mut said = json!({"text": format!("You wrote: {}", clip(text, 2000)), "comment": true, "by": "person"});
        extra.show_marks(&mut said);
        self.emit(task_id, 0, "note", said);
        let mut chain = Chain::new(Cause::person("comment"));
        chain.comment = Some((text.to_string(), extra.clone()));
        self.flow_go_with(claim, "comment", chain);
        Ok(())
    }

    /// What the person said with an outcome or a move, and no agent was told, goes with the turn of their next message,
    /// ahead of it. Gives those words, for [`Self::choice_went`]. Not with what Workroom asks for itself: that turn is
    /// told nothing of what the person said for the next one.
    pub(in crate::engine) fn choice_with_message(
        &self,
        task_id: i64,
        extra: &mut composer::Extra,
    ) -> Option<String> {
        // A message older than they are is told between them and what came before it (`begin_in`), which is told there alone.
        if let Some(ahead) = extra.ahead.as_ref().filter(|a| !a.is_empty()) {
            extra.preface = without_ahead(&extra.preface, ahead);
        }
        if extra.ask != crate::engine::writer::Ask::Nothing {
            return None;
        }
        let told = choice_told(&self.flow_kept(task_id, "choice"))?;
        // It stands there already where the turn waited in line since. What was kept from before it is told ahead of the
        // message, and it then with that.
        let older = extra.ahead.is_some();
        if !has_paragraphs(&extra.preface, &told) && !self.choice_behind_said(task_id, older) {
            extra.preface = [std::mem::take(&mut extra.preface), told.clone()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
        }
        Some(told)
    }

    /// The turn `turn` of that message began: its agent was told `told`, and the next one is not told it again. What the
    /// person chose since stays. One that waits in line has no number yet.
    pub(in crate::engine) fn choice_went(&self, task_id: i64, turn: i64, told: Option<String>) {
        let Some(told) = told.filter(|_| turn > 0) else {
            return;
        };
        let _one_at_a_time = self.starting.of(task_id);
        let choice = self.flow_kept(task_id, "choice");
        if let Some(left) = untold(choice, &told) {
            self.flow_keep(task_id, "choice", &left);
        }
    }

    /// A person chooses one of the words the task's step offers, as the agent or a command would report it. The
    /// task goes where the step says the word leads, by the person's hand: no limit of the workflow's holds it, and
    /// every step has its full number of tries again (`limits.rs`).
    pub fn pick_outcome(&self, task_id: i64, body: &Value) -> R<Value> {
        let word = body["word"]
            .as_str()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .ok_or_else(|| no(400, "say which outcome: {\"word\": \"WORD\"}"))?
            .to_string();
        // Why, in the person's words: optional. It is recorded with the move and given to the next agent.
        let message = person_message(
            body,
            "an outcome",
            "{\"word\": \"WORD\", \"message\": \"why\"}",
        )?;
        self.not_for_a_chat(task_id, "choose an outcome for")?;
        let claim = self.flow_claim(task_id)?;
        let waited = self.message_that_waits(&self.row("tasks", task_id)?);
        let moved = (|| {
            // The same lock a turn starts under: no turn of this task starts while it is being moved.
            let _one_at_a_time = self.starting.of(task_id);
            let task = self.row("tasks", task_id)?;
            let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
            if !Self::on_own_workflow(&task) {
                return Err(no(
                    409,
                    "this task is on the built-in workflow, whose steps follow the task: start it, merge it or discard it",
                ));
            }
            if TaskState::parse(&text("state")).is_some_and(TaskState::closed) {
                return Err(no(409, format!("this task is {}", text("state"))));
            }
            if self.running_session(task_id)?.is_some() {
                return Err(no(
                    409,
                    "a turn is running in this task; wait for it or stop it first",
                ));
            }
            let (workflow, sha, from) = (text("workflow"), text("workflow_sha"), text("step"));
            let parsed = self.version(&sha)?;
            let step = step_of(&parsed, &from).ok_or_else(|| {
                no(
                    409,
                    format!("the step {from:?} is not in the task's workflow"),
                )
            })?;
            // Only a word of the step the task is in now.
            let to = follow(step, &word).map_err(|why| no(400, why))?;
            let target = step_of(&parsed, &to)
                .ok_or_else(|| no(500, format!("the workflow has no step {to:?}")))?;
            let mut visits = visits_of(&task);
            let flow = Flow::of(&task)
                .rested()
                .entering(target)
                .fresh_round(&visits)
                .text();
            let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
            visits[to.as_str()] = json!(count);
            let mut detail = json!({"from": from, "to": to, "workflow": workflow, "workflow_sha": sha, "visits": count,
                "fresh_round": true, "category": target["category"], "word": word, "by": "outcome", "head": self.head_now(task_id)});
            if !message.is_empty() {
                detail["message"] = json!(message);
            }
            // The record first: a move that is not in it does not happen.
            self.rec("person", "task.move", &subject(task_id), detail)
            .map_err(|e| {
                no(
                    500,
                    format!("the choice could not be written to the record ({e}), so the task was not moved"),
                )
            })?;
            if from != to {
                self.turn_stays_behind(task_id, target)?;
            }
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET step_ts = CAST(strftime('%s', 'now') AS INTEGER), step = ?1, visits = ?2, flow = ?3 WHERE id = ?4",
                    params![to, visits.to_string(), flow, task_id],
                )
            })?;
            // The word may lead to the step the item is in: a turn of its last visit is over too.
            self.drop_left(task_id);
            let name = |s: &Value| s["name"].as_str().unwrap_or("").to_string();
            // Kept with the item, as its note is, until an agent is started on it: that agent is told the word
            // and the person's words, whichever step starts it. What was said before it and not told yet stays.
            self.choice_made(
                task_id,
                if message.is_empty() {
                    Value::Null
                } else {
                    json!({"word": word, "message": message, "from": from, "to": to, "ts": now()})
                },
                waited,
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": self.moved_goes_along(&task, target, if message.is_empty() {
                        format!("Moved from {} to {} by a person ({word}).", name(step), name(target))
                    } else {
                        format!("Moved from {} to {} by a person ({word}): {message}", name(step), name(target))
                    }),
                    "moved": {"from": from, "to": to, "word": word, "by": "person", "message": message}}),
            );
            self.flow_state(task_id);
            Ok(
                json!({"ok": true, "word": word, "from": from, "step": to, "visits": count, "message": message}),
            )
        })();
        match moved {
            Ok(mut v) => {
                self.flow_put_by_hand(claim, "outcome");
                v["task"] = self.row("tasks", task_id)?;
                Ok(v)
            }
            Err(refused) => Err(refused),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_told_elsewhere_are_taken_off_the_end_as_whole_paragraphs_alone() {
        for (preface, ahead, left) in [
            ("It ended yesterday.", "yes", "It ended yesterday."),
            (
                "It said:\n\nof course, yes",
                "yes",
                "It said:\n\nof course, yes",
            ),
            ("yes\n\nIt was reopened.", "yes", "yes\n\nIt was reopened."),
            ("It ended yesterday.\n\nyes", "yes", "It ended yesterday."),
            (
                "Reopened.\n\nyes\n\nand blue",
                "yes\n\nand blue",
                "Reopened.",
            ),
            ("yes", "yes", ""),
            ("Reopened.\n\nyes\n", "\nyes\n", "Reopened."),
        ] {
            assert_eq!(without_ahead(preface, ahead), left, "{preface:?}");
        }
    }

    #[test]
    fn words_told_already_are_found_as_whole_paragraphs_alone() {
        let told = "The person chose ok: yes";
        for (preface, there) in [
            ("The person chose ok: yesterday", false),
            ("He wrote: The person chose ok: yes", false),
            ("The person chose ok: yes", true),
            ("Reopened.\n\nThe person chose ok: yes\n\nMore.", true),
            ("", false),
        ] {
            assert_eq!(has_paragraphs(preface, told), there, "{preface:?}");
        }
    }

    /// The person may choose anew between a turn's beginning and the moment its words are taken away.
    #[test]
    fn only_what_a_turn_was_told_goes() {
        let first = json!({"word": "ok", "message": "yes"});
        let told = choice_told(&first).unwrap();
        assert_eq!(untold(first, &told), Some(json!({})));
        let since = |earlier: &str| json!({"word": "no", "message": "blue", "earlier": earlier});
        let left = |earlier: &str| choice_told(&untold(since(earlier), &told)?);
        assert_eq!(left(&told).unwrap(), "The person chose no: blue");
        assert_eq!(
            left(&format!("{told}\n\nThe person chose ok: green")).unwrap(),
            "The person chose ok: green\n\nThe person chose no: blue"
        );
        assert_eq!(left(&format!("{told}terday")), None);
        assert_eq!(
            untold(json!({"word": "no", "message": "blue"}), &told),
            None
        );
        assert_eq!(untold(json!({}), &told), None);
    }
}
