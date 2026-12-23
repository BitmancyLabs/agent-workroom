//! Why a task whose next turn starts by itself does not work now, for the page (`waits` of a task) and `workroom task`
//! (`standing.rs`): both say this one answer.
//!
//! `resume_after_limit` holds turns of three kinds (cut by the account's usage limit, cut by a restart, held back for
//! one), and a message can wait for the same things. So a row there does not say why: the first of these that fits does.
//!
//! 1. `limit`: the account rests now, and no other can take over. Whatever cut the turn, this is what it waits for.
//! 2. `consent`: "Before you start" is not accepted. Only a person can change that.
//! 3. `restart`: Workroom waits to restart.
//! 4. `refused`: a start was tried and refused (a budget, a paused project), and is tried again.
//! 5. `restart` or `limit`: what cut the turn or held it back, over now.
//!
//! A task in the line for room has its reason from there (`turn_line.rs`), but for the second and the third
//! ([`Engine::say_line`]).

use std::cell::OnceCell;

use super::*;

/// What of an open task that is not at work may start by itself, one row a task (`?1`: that task alone, 0 for all): the
/// turn kept in `resume_after_limit`, the one message of the person's that `send_waiting` would take, picked as it does
/// (those behind it start nothing), and whether another agent's waits.
const TO_START: &str = "SELECT t.id AS task_id, r.at, r.held, r.restart, r.tries, r.since, r.cut_turn, \
     q.now AS message_now, q.rest AS message_rest, q.created_ts AS message_since, \
     t.id IN (SELECT to_task FROM messages WHERE state = 'waiting') AS told \
   FROM tasks t \
   LEFT JOIN (SELECT task_id, MAX(at) AS at, MAX(held) AS held, MAX(why = 'restart') AS restart, MAX(tries) AS tries, \
     MAX(since) AS since, MAX(cut_turn) AS cut_turn FROM resume_after_limit GROUP BY task_id) r ON r.task_id = t.id \
   LEFT JOIN queued q ON q.id = (SELECT w.id FROM queued w WHERE w.task_id = t.id AND (w.held = 0 OR w.now = 1) \
     ORDER BY w.now DESC, w.pos, w.id LIMIT 1) \
   WHERE t.state IN ('new', 'idle') AND (?1 = 0 OR t.id = ?1) \
     AND (r.at IS NOT NULL OR q.id IS NOT NULL OR t.id IN (SELECT to_task FROM messages WHERE state = 'waiting'))";

pub(super) fn to_start(c: &Connection, task_id: i64) -> Result<Vec<Value>, String> {
    db::rows(c, TO_START, params![task_id])
}

/// What holds every task's turns now, each asked once for one reading, and only when a task waits.
#[derive(Default)]
pub(super) struct HoldsAll {
    /// A restart waits: whether it is an update.
    restart: OnceCell<Option<bool>>,
    consent: OnceCell<bool>,
    /// The whole line for room, as `line_view` tells it.
    line: OnceCell<HashMap<i64, Value>>,
}

impl HoldsAll {
    fn restart(&self, e: &Engine) -> Option<bool> {
        *self.restart.get_or_init(|| {
            e.starts_no_turns()
                .then(|| e.restart_view()["waiting"]["update"] == json!(true))
        })
    }

    fn consent(&self, e: &Engine) -> bool {
        *self.consent.get_or_init(|| e.require_consent().is_err())
    }

    /// The task's place in the line for room, or null.
    pub(super) fn line_of(&self, e: &Engine, task_id: i64) -> Value {
        let line = self.line.get_or_init(|| e.line_view());
        line.get(&task_id).cloned().unwrap_or(Value::Null)
    }
}

/// `words` is short, for a mark on the page; `why` is whole sentences; `at` is when the turn is to start, if that is
/// known.
fn waits(what: &str, words: &str, why: String, at: Option<i64>) -> Value {
    json!({"for": what, "words": words, "why": why, "at": at})
}

fn limit(at: i64) -> Value {
    let when = rest::when(at);
    waits(
        "limit",
        &format!("resting until {when}"),
        format!("Its account reached its usage limit. Its next turn starts by itself at {when}."),
        Some(at),
    )
}

fn restarting(update: bool) -> Value {
    let what = if update { " for an update" } else { "" };
    waits(
        "restart",
        "goes on after the restart",
        format!("Workroom is restarting{what}. This task goes on by itself afterwards."),
        None,
    )
}

fn restarted(update: bool) -> Value {
    let what = if update { " for an update" } else { "" };
    waits(
        "restart",
        "goes on after the restart",
        format!("Workroom was restarted{what}. This task goes on by itself."),
        None,
    )
}

/// `again`: when a start that was refused is tried the next time, which is when a yes is seen.
fn consent(again: Option<i64>) -> Value {
    let then = match again {
        Some(at) => format!("This task then goes on by itself, at {}.", rest::when(at)),
        None => "This task then goes on by itself.".into(),
    };
    waits(
        "consent",
        "waits for “Before you start”",
        format!(
            "“Before you start” waits for you to read and accept it on Workroom's page. {then}"
        ),
        again,
    )
}

fn refused(reason: &str, at: i64) -> Value {
    let when = rest::when(at);
    let why = if reason == crate::consent::REFUSAL {
        "“Before you start” is accepted now. It was not yet when this task last tried to start."
            .into()
    } else if reason.is_empty() {
        "Its next turn could not start at the last try.".into()
    } else {
        format!(
            "Its next turn could not start: {}.",
            reason.trim_end_matches('.')
        )
    };
    waits(
        "refused",
        &format!("tries again at {when}"),
        format!("{why} Workroom tries again by itself at {when}."),
        Some(at),
    )
}

impl Engine {
    /// What the task's next turn waits for, from its row of [`to_start`]; null when none starts by itself, or the task
    /// is in the line for room.
    pub(super) fn waits_for(&self, task: &Value, row: Option<&Value>, all: &HoldsAll) -> Value {
        let id = task["id"].as_i64().unwrap_or(0);
        let Some(row) = row.filter(|_| !self.in_line(id)) else {
            return Value::Null;
        };
        let turn_at = row["at"].as_i64();
        if turn_at.is_none() && !self.message_starts_turn(task, row, all) {
            return Value::Null;
        }
        if let Some(until) = self.rests_until(id) {
            let until = until + rest::AFTER_RESET_SECS;
            return limit(turn_at.map_or(until, |at| at.max(until)));
        }
        let tried = row["tries"].as_i64().unwrap_or(0) > 0;
        if all.consent(self) {
            return consent(turn_at.filter(|_| tried));
        }
        if let Some(update) = all.restart(self) {
            return restarting(update);
        }
        let Some(at) = turn_at else {
            // The start sends what waited since before it; an account's messages go a moment after its reset.
            if row["message_since"].as_i64().unwrap_or(0) <= self.started_ts {
                return restarted(false);
            }
            let reset = self.just_reset(&self.agent_id(id), now());
            return if reset { limit(now()) } else { Value::Null };
        };
        if tried {
            return refused(&self.start_refused(id, row["since"].as_i64()), at);
        }
        if row["restart"] != 1 {
            return limit(at);
        }
        if row["held"] != 1 {
            return restarted(cut_for_update(
                &self.cut_why(row["cut_turn"].as_i64().unwrap_or(0)),
            ));
        }
        if row["since"].as_i64().unwrap_or(0) <= self.started_ts {
            return restarted(false);
        }
        waits(
            "restart",
            "goes on now",
            "The restart of Workroom was called off. This task goes on by itself.".into(),
            None,
        )
    }

    /// The same, for one task, its row read now.
    pub(super) fn waits_now(&self, task: &Value, all: &HoldsAll) -> R<Value> {
        let id = task["id"].as_i64().unwrap_or(0);
        let rows = self.db(|c| to_start(c, id))?;
        Ok(self.waits_for(task, rows.first(), all))
    }

    /// A task's place in the line as it is told (`line_view`'s, or null). Nothing of the line starts while "Before you
    /// start" is not accepted or a restart waits, whatever room there is; what holds this task alone is said first.
    pub(super) fn say_line(&self, task_id: i64, line: Value, all: &HoldsAll) -> Value {
        if line.is_null() {
            return line;
        }
        let restart = all.restart(self);
        // The line's own word for a restart is `held` too: it is told from the rest by what is asked here.
        let its_own = line["for"] == "held"
            && (restart.is_none()
                || self.task_held(task_id).is_some()
                || self.rests_until(task_id).is_some());
        let (words, over) = if its_own {
            return line;
        } else if all.consent(self) {
            (
                "Waiting for you to accept “Before you start”",
                consent(None),
            )
        } else if let Some(update) = restart {
            ("Waiting in line", restarting(update))
        } else {
            return line;
        };
        json!({"for": over["for"], "ahead": 0, "words": words, "why": over["why"], "since": line["since"]})
    }

    /// Until when the task's account rests, when no other account can take the task over.
    fn rests_until(&self, task_id: i64) -> Option<i64> {
        let (until, _) = self.resting(&self.agent_id(task_id))?;
        self.fallback_to(task_id).is_none().then_some(until)
    }

    /// Whether a message starts the task's next turn by itself, as `send_waiting` decides it; one from another agent
    /// (`wake`) only counts while a restart is what keeps it.
    fn message_starts_turn(&self, task: &Value, row: &Value, all: &HoldsAll) -> bool {
        let id = task["id"].as_i64().unwrap_or(0);
        if task["state"] != TaskState::Idle || self.task_held(id).is_some() {
            return false;
        }
        if row["message_now"] == 1 {
            return true;
        }
        if !actions::Flow::of(task).waiting_for_person().is_empty() {
            return false;
        }
        let done = || {
            let last = self.last_author_turn(id).unwrap_or(Value::Null);
            last.is_null() || last["state"] == "done"
        };
        if row["message_since"].is_i64() && (row["message_rest"] == 1 || done()) {
            return true;
        }
        row["told"] == 1 && all.restart(self).is_some() && self.message_wakes(id)
    }

    /// Why the last start of the task's kept turn was refused: `resume_tick` leaves it in the note that says so.
    pub(super) fn start_refused(&self, task_id: i64, since: Option<i64>) -> String {
        self.db(|c| {
            db::one(
                c,
                "SELECT json_extract(data, '$.start_refused') AS why FROM events WHERE task_id = ?1 AND kind = 'note' \
                 AND ts >= ?2 AND json_valid(data) AND json_extract(data, '$.start_refused') IS NOT NULL \
                 ORDER BY id DESC LIMIT 1",
                params![task_id, since.unwrap_or(0)],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["why"].as_str().map(str::to_string))
        .unwrap_or_default()
    }
}

/// Whether a cut turn's reason (`restart::cut_words`) says that the restart was an update.
fn cut_for_update(why: &str) -> bool {
    why.contains("to update it")
}

#[cfg(test)]
mod tests;
