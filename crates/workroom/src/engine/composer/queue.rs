//! Messages waiting in a task's queue while a turn runs or its account rests.

use super::*;

/// At most this many messages wait in a task.
pub(super) const MAX_QUEUED: usize = 20;
/// The words of one waiting message, as a changed one may hold.
const MAX_QUEUED_TEXT: usize = 200_000;

impl Engine {
    /// The messages that wait in a task, oldest first, without their attachments' contents.
    pub(in crate::engine) fn queued(&self, task_id: i64) -> R<Vec<Value>> {
        self.db(|c| queued_in(c, task_id))
    }

    /// Send a waiting message now: the running turn is stopped, and the message goes when it has ended.
    pub fn queued_now(self: &Arc<Self>, task_id: i64, id: i64) -> R<Value> {
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET now = 1 WHERE id = ?1 AND task_id = ?2",
                params![id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        if let Some(s) = self.running_session(task_id)? {
            // Claude Code takes it into the running turn without stopping it; any other agent is stopped first.
            let sid = s["id"].as_i64().unwrap_or(0);
            let live = lock(&self.live).get(&sid).cloned();
            // Not before the turn's conversation has a name: it goes in then (`turn/stream.rs`), or after the turn.
            let goes_in_later = self.is_unnamed(sid)
                && self
                    .agent_of_task(task_id)
                    .is_ok_and(|a| a.kind == AgentKind::Claude)
                && !Extra::stored_in(&self.row("queued", id)?).after_turn;
            if !goes_in_later
                && live.is_none_or(|live| live.went_in(self.steer(&live, Some(id))) == 0)
            {
                self.stop(task_id)?;
            }
        } else if self.in_line(task_id) {
            // The one that goes when the task's place comes, and the person does not wait for room for it.
            self.line_now(task_id)?;
        } else {
            // As one that is sent now: before a command of the item's workflow that waits (`prompt_for`).
            let over = self.message_comes_first(task_id, Some(id))?;
            self.send_queued(task_id);
            let stays = || {
                self.queued(task_id)
                    .is_ok_and(|q| q.iter().any(|m| m["id"] == id))
            };
            match over {
                // One that waits in line for room went: its place there is for it.
                Some(over) if stays() && !self.in_line(task_id) => {
                    self.command_wait_back(task_id, over);
                }
                Some(over) => self.command_gave_way(task_id, &over),
                None => {}
            }
        }
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Take a waiting message back: it is not sent. Its words are given back, for the page to put in the box.
    pub fn queued_drop(&self, task_id: i64, id: i64) -> R<Value> {
        // Where a turn took it just now, that turn has its words too: nothing of it is given back.
        let row = self.db(|c| {
            let sql = "SELECT id FROM queued WHERE id = ?1 AND task_id = ?2";
            match db::one(c, sql, params![id, task_id])? {
                Some(_) => take_queued(c, id),
                None => Ok(None),
            }
        })?;
        let Some(row) = row else {
            return Err(no(404, "that message is not waiting any more"));
        };
        self.told_first_stays(task_id, &Extra::whole_in(&row).preface);
        self.line_message_dropped(task_id)?;
        self.happened(
            "person",
            "prompt.unqueue",
            &subject(task_id),
            json!({"queued": id}),
        );
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        Ok(json!({"text": row["text"]}))
    }

    /// Move a waiting message to another place in the line: `to` counts from 0, the first to go.
    pub fn queued_move(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let to = body["to"]
            .as_u64()
            .ok_or_else(|| no(400, "to is the place, counted from 0"))?;
        let mut order: Vec<i64> = self
            .queued(task_id)?
            .iter()
            .filter_map(|q| q["id"].as_i64())
            .collect();
        let Some(at) = order.iter().position(|q| *q == id) else {
            return Err(no(404, "that message is not waiting any more"));
        };
        order.remove(at);
        let to = usize::try_from(to).unwrap_or(usize::MAX).min(order.len());
        order.insert(to, id);
        let held_until = self.held_until(task_id, false);
        let placed = self.db(|c| {
            for (i, q) in order.iter().enumerate() {
                db::exec(
                    c,
                    "UPDATE queued SET pos = ?1 WHERE id = ?2 AND task_id = ?3",
                    params![i as i64 + 1, q, task_id],
                )?;
            }
            place_to_first(c, task_id, held_until)
        })?;
        if placed > 0 {
            self.line_soon();
        }
        self.happened(
            "person",
            "prompt.queue.move",
            &subject(task_id),
            json!({"queued": id, "to": to}),
        );
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Change the words of a waiting message. Its attachments stay with it.
    pub fn queued_edit(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            return Err(no(400, "a waiting message needs text; remove it instead"));
        }
        if text.len() > MAX_QUEUED_TEXT {
            return Err(no(413, "that message is too long"));
        }
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET text = ?1 WHERE id = ?2 AND task_id = ?3",
                params![text, id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        self.happened(
            "person",
            "prompt.queue.edit",
            &subject(task_id),
            json!({"queued": id, "text": clip_clean(&text, 2000)}),
        );
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// After a turn: the first waiting message is sent, when the task is free for it. A turn that failed holds the
    /// messages back, unless the person asked for one to go now, so that nothing goes on from a state no one has seen.
    /// On a workflow of the person's own the message goes as one written now would: not while the workflow acts on
    /// the item (the end of that run sends it, `flow_done`), and through the step's `comment` list where it has
    /// one. An item that waits for the person (its step asked, or the workflow stopped) keeps it in the line, shown,
    /// until the person sends it; but one that was promised to go by itself (`rest`) goes there too, as their answer.
    pub(in crate::engine) fn send_queued(self: &Arc<Self>, task_id: i64) {
        // Workroom waits to restart: the message keeps its place in the line, and the next start sends it.
        if self.starts_no_turns() {
            return;
        }
        // An update from the base asked for while the turn ran goes first: the message goes to the updated files.
        self.update_waiting(task_id);
        // Then what the item's workflow does with a turn whose agent asked for that update.
        self.outcome_after_update(task_id);
        // The task waits in line for room: its messages go from there, or after what it waits with.
        if !self.in_line(task_id) {
            self.send_waiting(task_id, None);
        }
    }

    /// Whether a message that was promised to go by itself waits in the task, for a new one to go behind. Not where the new
    /// one is refused (a paused project, "Before you start"), nor before the item is let in, where it would only stand.
    pub(super) fn promised_waits(&self, task: &Value) -> R<bool> {
        let id = task["id"].as_i64().unwrap_or(0);
        let refused = || self.task_held(id).is_some() || self.require_consent().is_err();
        Ok(self.has_row(id, "queued", "rest = 1 AND held = 0")?
            && actions::Flow::of(task).waiting_for_person() != "held"
            && (self.takes_comment(task)? || !refused()))
    }

    /// The task's place in the line for room has come (`turn_line.rs`), with the person's message `queued` and what the
    /// agent is told before it: that message goes, or, where they took it back meanwhile, the first that waits.
    pub(in crate::engine) fn send_from_line(
        self: &Arc<Self>,
        task_id: i64,
        queued: i64,
        preface: &str,
    ) {
        self.send_waiting(task_id, Some((queued, preface)));
        let none_goes = self.message_goes(task_id).is_ok_and(|goes| !goes);
        if none_goes && self.leave_line(task_id) {
            self.line_soon();
            self.lead_after_line(task_id);
        }
    }

    /// The message that goes next in the task by itself ([`next_queued`]), `first` being the one its place in the line
    /// for room is for (0 for none). A turn that failed or was stopped holds back what was written before it ended, and
    /// an item that waits for the person (`waits`) all that was not promised to go by itself.
    pub(in crate::engine) fn next_message(
        &self,
        task_id: i64,
        first: i64,
        waits: bool,
    ) -> R<Option<Value>> {
        let held_until = self.held_until(task_id, waits);
        self.db(|c| next_queued(c, task_id, first, held_until))
    }

    /// Up to when a message was written that [`Engine::next_message`] holds back; none where it holds back none.
    fn held_until(&self, task_id: i64, waits: bool) -> Option<i64> {
        let last = self.last_author_turn(task_id).unwrap_or(Value::Null);
        if waits {
            Some(i64::MAX)
        } else if last.is_null() || last["state"] == "done" {
            None
        } else {
            // 0 where the end was not kept: then all of it is held back.
            let ended = last["ended_ts"].as_i64().filter(|ts| *ts > 0);
            Some(ended.unwrap_or(i64::MAX))
        }
    }

    fn send_waiting(self: &Arc<Self>, task_id: i64, from_line: Option<(i64, &str)>) {
        // Not while its workflow acts on it, nor before that has taken up the end of its agent's turn.
        let Ok(task) = self.row_at_rest(task_id) else {
            return;
        };
        if task["state"] != TaskState::Idle || !matches!(self.running_session(task_id), Ok(None)) {
            return;
        }
        // Of two calls that both see the task idle, a test holds the first here.
        let first = |f: &String| std::fs::read(f).is_ok_and(|said| said.is_empty());
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SEND_HOLD").filter(first));
        // Its project is paused or archived: the message waits in the line, to send once it is written to again.
        if self.task_held(task_id).is_some() {
            return;
        }
        // "Before you start" is not accepted: the message waits for that, and `resume_tick` sends it then.
        if self.require_consent().is_err() {
            return;
        }
        // Its account rests: the message waits for the reset, when `resume_tick` sends it.
        let account = self.agent_id(task_id);
        if self.resting(&account).is_some() && self.fallback_to(task_id).is_none() {
            return;
        }
        let first = from_line.map_or(0, |(q, _)| q);
        let flow = actions::Flow::of(&task);
        let waits = from_line.is_none() && !flow.waiting_for_person().is_empty();
        self.join_noes(task_id);
        let Ok(Some(next)) = self.next_message(task_id, first, waits) else {
            return;
        };
        let now = next["now"].as_i64() == Some(1) || from_line.is_some();
        let after_rest = next["rest"].as_i64() == Some(1);
        // One that waited for the reset goes only once the margin after it has passed, as `resume_tick` sends it.
        // Asked with the clock of this moment: a tick that began the second before the reset, and so did not count
        // the account as just reset, must not find it free here and send the message at the reset itself. A message
        // that did not wait for the rest is not held by it.
        if after_rest && self.just_reset(&account, crate::clock::clock()) {
            return;
        }
        // An item from outside starts nothing until the person lets it in.
        if !now && flow.waiting_for_person() == "held" {
            return;
        }
        // It was promised to go after the task's cut turn, which would not start again once this one has: the clock's look
        // takes that turn first, and this goes once it has ended.
        if !now && after_rest && self.cut_turn_goes_first(task_id) {
            return;
        }
        // Git can't read the task's folder: the message waits for that, and each look asks again. Asked only here, where one
        // would go. A place in the line for room is given to others meanwhile.
        if let Some(unread) = self.unread_for_turn(&task, writer::Ask::Nothing, "person") {
            self.say_unread(task_id, &unread);
            if let Some((_, preface)) = from_line {
                // Where that can't be read, the next look asks again.
                let Ok(preface) = self.kept_with_message(task_id, preface) else {
                    return;
                };
                self.save_once(
                    &format!("that a queued message of task {task_id} waits"),
                    |c| {
                        db::exec(
                            c,
                            "UPDATE queued SET rest = 1, extra = CASE WHEN ?2 != '' AND json_valid(extra) \
                             THEN json_set(extra, '$.preface', ?2) ELSE extra END WHERE id = ?1",
                            params![next["id"].as_i64(), preface],
                        )
                        .map(|_| ())
                    },
                );
                if self.leave_line(task_id) {
                    self.line_soon();
                    self.lead_after_line(task_id);
                }
            }
            return;
        }
        let whose = people::of(&next);
        people::by(whose, || self.send_now(&task, &next, from_line));
    }

    /// Whether a cut turn of the task starts at the clock's next look (`resume_tick`). Not one that was refused: that is
    /// tried again minutes later, and the person was told that a message goes on before it. Nor one whose account rests
    /// until later: the message may go to another account meanwhile. Yes where that can't be read.
    fn cut_turn_goes_first(&self, task_id: i64) -> bool {
        let sql = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND tries = 0 AND at <= ?2";
        let now = crate::clock::clock();
        !matches!(
            self.db(|c| db::one(c, sql, params![task_id, now])),
            Ok(None)
        )
    }

    /// A waiting message could not go: the page puts its words, and the places it replies to, back in the box.
    fn message_back(&self, task_id: i64, why: &str, text: &str, extra: &Extra) {
        self.told_first_stays(task_id, &extra.preface);
        let mut note = json!({"text": format!("A waiting message could not be sent: {why}. It is back in the box."), "error": true, "text_back": text});
        if !extra.marks.is_empty() {
            note["marks_back"] = extra.marks_stored();
        }
        self.emit(task_id, 0, "note", note);
    }

    /// Send this message, that waits in a task at rest, as whoever wrote it.
    pub(in crate::engine) fn send_now(
        self: &Arc<Self>,
        task: &Value,
        next: &Value,
        from_line: Option<(i64, &str)>,
    ) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let id = next["id"].as_i64().unwrap_or(0);
        let mut extra = Extra::whole_in(next);
        let text = next["text"].as_str().unwrap_or("").to_string();
        // A turn that has begun since the task was seen idle: the message stays where it is, and goes after that turn.
        let begun = || !matches!(self.running_session(task_id), Ok(None));
        if self.takes_comment(task).unwrap_or(false) {
            // The step's list is what happens with the message. The item is held for it before the message leaves
            // the line, so that no reader finds the message gone and nothing at work on the item.
            let (Ok(claim), false) = (self.flow_claim(task_id), begun()) else {
                return;
            };
            // What the list starts asks for room itself.
            if from_line.is_some() {
                self.leave_line(task_id);
            }
            // Said with the item's row before the message is out of the line, where a next start would find it.
            self.message_begins(task_id);
            // What goes is the message as it is when it leaves the line, with any change the person made till then.
            let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) else {
                return;
            };
            let text = taken["text"].as_str().unwrap_or("").to_string();
            let extra = Extra::whole_in(&taken);
            if let Err(e) = self.flow_comment_held(claim, task, &text, &extra) {
                self.message_back(task_id, &e.text, &text, &extra);
            }
            if let Ok(q) = self.queued(task_id) {
                self.emit(task_id, 0, "queue", json!({"queued": q}));
            }
            return;
        }
        // The message leaves the line as its turn begins (`begin_turn_with`), not before.
        extra.queued = Some(id);
        // What the message was kept with joins it below, with what others that wait were.
        extra.preface = from_line.map_or("", |(_, preface)| preface).to_string();
        extra.from_line = from_line.is_some();
        // Where that can't be read, the message waits as it is for the next look.
        let Ok(first) = self.with_told_first(task_id, &text, &mut extra) else {
            return;
        };
        let told = self.choice_with_message(task_id, &text, &mut extra);
        let started = self.author_session(task_id).and_then(|s| {
            self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "person", extra)
        });
        if let Ok(turn) = started {
            self.first_was_told(task_id, turn, &first);
            self.choice_went(task_id, turn, told);
        }
        if let Err(e) = started {
            if e.status == 409 && begun() {
                return;
            }
            // Taken out of the line meanwhile, which keeps the message; else the task leaves the line with it.
            let left_line = from_line.is_some();
            if left_line && !self.leave_line(task_id) {
                return;
            }
            if left_line {
                self.line_soon();
            }
            // Given back to the person, as it is now, unless another turn took it or the person dropped it meanwhile.
            if let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) {
                let text = taken["text"].as_str().unwrap_or("");
                self.message_back(task_id, &e.text, text, &Extra::whole_in(&taken));
            }
            if left_line {
                self.lead_after_line(task_id);
            }
        }
        if let Ok(q) = self.queued(task_id) {
            self.emit(task_id, 0, "queue", json!({"queued": q}));
        }
    }
}

/// Keep a message of the person at hand as the last that waits in a task. `rest`: it waits for the account's reset
/// (`rest.rs`). Its number is `new_number` in the engine's own file, given to no later one, so a press on a message
/// that has gone reaches no other.
pub(in crate::engine) fn queue_message(
    c: &Connection,
    task_id: i64,
    text: &str,
    stored: &str,
    rest: bool,
) -> Result<i64, String> {
    let id = new_number(c, "queued")?;
    db::exec(
        c,
        "INSERT INTO queued (id, task_id, text, extra, created_ts, rest, person_id, pos) VALUES \
         (?1, ?2, ?3, ?4, ?5, ?6, ?7, \
         (SELECT COALESCE(MAX(pos), 0) + 1 FROM queued WHERE task_id = ?2))",
        params![id, task_id, text, stored, now(), rest, people::at_hand()],
    )?;
    Ok(id)
}

/// The message that goes next in a task: one the person asked to go now, else `first`, the one its place in the line for
/// room is for (it was sent already, or was due), else the first that waits. Of the others, those written up to
/// `held_until` go only if they were promised to go by themselves: they waited for the account's reset or a restart
/// (`rest`), also when the cut turn that was to go first was not started again. One that is held back keeps its place,
/// and does not hold those behind it.
fn next_queued(
    c: &Connection,
    task_id: i64,
    first: i64,
    held_until: Option<i64>,
) -> Result<Option<Value>, String> {
    db::one(
        c,
        "SELECT * FROM queued WHERE task_id = ?1 AND (held = 0 OR now = 1) \
         AND (now = 1 OR rest = 1 OR id = ?2 OR ?3 IS NULL OR created_ts > ?3) \
         ORDER BY now DESC, id = ?2 DESC, pos, id LIMIT 1",
        params![task_id, first, held_until],
    )
}

/// The waiting messages were put in another order: a place in the line that is for one of them is for the first now that
/// goes by itself, as [`next_queued`] has it; the one it was for does. How many places that changed.
fn place_to_first(c: &Connection, task_id: i64, held_until: Option<i64>) -> Result<usize, String> {
    db::exec(
        c,
        "UPDATE turn_line SET queued = f.id FROM (SELECT q.id FROM queued q JOIN turn_line l ON l.task_id = q.task_id \
           WHERE q.task_id = ?1 AND (q.held = 0 OR q.now = 1) \
           AND (q.now = 1 OR q.rest = 1 OR q.id = l.queued OR ?2 IS NULL OR q.created_ts > ?2) \
           ORDER BY q.pos, q.id LIMIT 1) AS f \
         WHERE task_id = ?1 AND how = 'message' AND queued <> f.id",
        params![task_id, held_until],
    )
}

/// Take a waiting message out of the line, and give its row as it was then: `None` when it is not waiting any more.
/// What is sent is what this gives, so that a change the person made until it left the line is what goes.
pub(in crate::engine) fn take_queued(c: &Connection, id: i64) -> Result<Option<Value>, String> {
    db::one(
        c,
        "DELETE FROM queued WHERE id = ?1 RETURNING *",
        params![id],
    )
}

/// Put a message that [`take_queued`] took back in the line, as it was and where it was: what was to send it did not.
pub(in crate::engine) fn queued_back(c: &Connection, row: &Value) -> Result<(), String> {
    db::exec(
        c,
        "INSERT INTO queued (id, task_id, text, extra, now, created_ts, pos, rest, held, person_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            row["id"].as_i64(),
            row["task_id"].as_i64(),
            row["text"].as_str().unwrap_or(""),
            row["extra"].as_str().unwrap_or(""),
            row["now"].as_i64().unwrap_or(0),
            row["created_ts"].as_i64().unwrap_or(0),
            row["pos"].as_i64().unwrap_or(0),
            row["rest"].as_i64().unwrap_or(0),
            row["held"].as_i64().unwrap_or(0),
            people::of(row)
        ],
    )
    .map(|_| ())
}

/// The messages that wait in a task, oldest first, without their attachments' contents.
pub(in crate::engine) fn queued_in(c: &Connection, task_id: i64) -> Result<Vec<Value>, String> {
    let rows = db::rows(
        c,
        "SELECT id, text, extra, now, held, created_ts FROM queued WHERE task_id = ?1 ORDER BY pos, id",
        params![task_id],
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| {
            let extra = r["extra"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .map(|v| Extra::from_stored(&v))
                .unwrap_or_default();
            r["attachments"] = extra.shown();
            extra.show_marks(&mut r);
            if let Some(o) = r.as_object_mut() {
                o.remove("extra");
            }
            r
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn of the task began after the message was picked, whose place in the line for room had come: the message and
    /// the place stay. Any other refusal gives the message back, and the place with it.
    #[test]
    fn a_message_that_a_turn_came_before_keeps_its_place_in_the_line() {
        let dir = testdir::TestDir::new("wr", "turn-came-before");
        let e = composer::tests::engine_with_a_task(&dir);
        let id = e.db(|c| queue_message(c, 1, "m", "{}", false)).unwrap();
        e.db(|c| {
            c.execute_batch(
                "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal,
                   extra, again, chain, hop) VALUES (1, 1, 1, 1, 'message', 'claude', 0, '', '', '', 'person', '', '{}', '', 0, 0);",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let task = e.row("tasks", 1).unwrap();
        let goes = |session: &str| {
            let sql = "UPDATE sessions SET state = ?1";
            e.db(|c| db::exec(c, sql, params![session])).unwrap();
            if let Ok(next) = e.row("queued", id) {
                e.send_now(&task, &next, Some((id, "")));
            }
            (e.queued(1).unwrap().len(), e.in_line(1))
        };
        assert_eq!(goes("running"), (1, true));
        assert_eq!(goes("idle"), (0, false));
    }

    /// A page that is a few seconds old names a message that has gone by its number: no later one has it, also when the
    /// line was empty between the two, so the press is refused and the one that waits stays as it was.
    #[test]
    fn a_press_on_a_message_that_has_gone_reaches_no_other() {
        let dir = testdir::TestDir::new("wr", "gone-message");
        let e = composer::tests::engine_with_a_task(&dir);
        let add = |text: &str| e.db(|c| queue_message(c, 1, text, "{}", false)).unwrap();
        let sent = add("sent");
        e.db(|c| take_queued(c, sent)).unwrap().unwrap();
        let taken_back = add("taken back");
        e.queued_drop(1, taken_back).unwrap();
        let waits = add("waits");
        let before = e.row("queued", waits).unwrap();
        for gone in [sent, taken_back] {
            assert_ne!(gone, waits);
            for refused in [
                e.queued_now(1, gone),
                e.queued_move(1, gone, &json!({"to": 0})),
                e.queued_edit(1, gone, &json!({"text": "changed"})),
                e.queued_drop(1, gone),
            ] {
                let why = refused.unwrap_err();
                assert_eq!(
                    (why.status, why.text.as_str()),
                    (404, "that message is not waiting any more")
                );
            }
        }
        assert_eq!(e.row("queued", waits).unwrap(), before);
        assert_eq!(e.queued(1).unwrap().len(), 1);
    }

    /// However fast they come and go, and whatever number waits already.
    #[test]
    fn a_number_is_given_once_and_comes_back_with_its_message() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&c).unwrap();
        let add = |text: &str| queue_message(&c, 5, text, "{}", false).unwrap();
        let mut given = std::collections::HashSet::new();
        for _ in 0..200 {
            let id = add("comes and goes");
            assert!(given.insert(id), "{id} was given twice");
            take_queued(&c, id).unwrap().unwrap();
        }
        let (one, two) = (add("one"), add("two"));
        assert!(one < two);
        let row = take_queued(&c, one).unwrap().unwrap();
        let three = add("three");
        queued_back(&c, &row).unwrap();
        let line = || -> Vec<i64> {
            let rows = queued_in(&c, 5).unwrap();
            rows.iter().filter_map(|m| m["id"].as_i64()).collect()
        };
        assert_eq!(line(), [one, two, three]);
        // One that waits with a number later than the clock, as after the clock was set back.
        let later = three + 86_400_000;
        c.execute("UPDATE queued SET id = ?1 WHERE id = ?2", [later, three])
            .unwrap();
        let four = add("four");
        assert_eq!(line(), [one, two, later, four]);
        take_queued(&c, four).unwrap().unwrap();
        assert!(add("five") > four);
    }

    #[test]
    fn a_message_that_is_held_back_does_not_hold_one_that_goes_by_itself() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&c).unwrap();
        let add = |text: &str, rest: bool| queue_message(&c, 5, text, "", rest).unwrap();
        let next = |first: i64, well: bool| {
            next_queued(&c, 5, first, (!well).then_some(i64::MAX))
                .unwrap()
                .and_then(|r| r["id"].as_i64())
        };
        let held_back = add("written while the turn ran that failed", false);
        assert_eq!((next(0, false), next(0, true)), (None, Some(held_back)));
        let promised = add("written while a restart waited", true);
        let later = add("written while the next turn ran", false);
        assert_eq!(next(0, false), Some(promised));
        // After a turn that went well they go in their order.
        assert_eq!(next(0, true), Some(held_back));
        assert_eq!(next(later, true), Some(later));
        // The one that the place in the line is for goes, and once that is taken back, none that is held back.
        assert_eq!(next(held_back, false), Some(held_back));
        assert_eq!(next(99, false), Some(promised));
        // One taken out of the line for room waits for the person, whatever it waited for before.
        c.execute("UPDATE queued SET held = 1 WHERE id = ?1", [promised])
            .unwrap();
        assert_eq!(next(0, false), None);
        c.execute("UPDATE queued SET now = 1 WHERE id = ?1", [later])
            .unwrap();
        assert_eq!(next(0, false), Some(later));
        c.execute("DELETE FROM queued", []).unwrap();
        assert_eq!(next(held_back, true), None);
    }
}
