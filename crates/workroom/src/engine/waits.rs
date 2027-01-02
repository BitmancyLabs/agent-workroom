//! Why a task whose next turn starts by itself does not work now, for the page (`waits` of a task) and `workroom task`
//! (`standing.rs`): both say this one answer.
//!
//! `resume_after_limit` holds turns of three kinds (cut by the account's usage limit, cut by a restart, held back for
//! one), and a message can wait for the same things. So a row there does not say why: the first of these that fits does.
//!
//! 1. `paused`: the person paused its agent (`agent_pause.rs`), and starts it again. A paused project is said before that.
//! 2. `limit`: the account rests now, and no other can take over. Whatever cut the turn, this is what it waits for.
//! 3. `consent`: "Before you start" is not accepted. Only a person can change that.
//! 4. `restart`: Workroom waits to restart.
//! 5. `refused`: a start was tried and refused (a budget, a paused project, a folder git can't read), and is tried again.
//! 6. `restart` or `limit`: what cut the turn or held it back, over now.
//!
//! A task in the line for room has its reason from there (`turn_line.rs`), but for the third and the fourth
//! ([`Engine::say_line`]), and for one that stands there until its account's reset: that is `limit` here.

use std::cell::OnceCell;

use super::*;

/// What holds every task's turns now, each asked once for one reading, and only when a task waits.
#[derive(Default)]
pub(super) struct HoldsAll {
    /// A restart waits: whether it is an update.
    restart: OnceCell<Option<bool>>,
    consent: OnceCell<bool>,
    /// Whether any agent is paused.
    pauses: OnceCell<bool>,
    /// The whole line for room, as `line_as_shown` tells it.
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

    fn pauses(&self, e: &Engine) -> bool {
        *self.pauses.get_or_init(|| !e.agents_paused().is_empty())
    }

    /// The line for room, as a task of it shows it.
    fn line(&self, e: &Engine) -> &HashMap<i64, Value> {
        self.line.get_or_init(|| e.line_as_shown())
    }

    /// The task's place in the line for room, or null.
    pub(super) fn line_of(&self, e: &Engine, task_id: i64) -> Value {
        self.line(e).get(&task_id).cloned().unwrap_or(Value::Null)
    }
}

/// `words` is short, for a mark on the page; `why` is whole sentences; `at` is when the turn is to start, if that is
/// known.
fn waits(what: &str, words: &str, why: String, at: Option<i64>) -> Value {
    json!({"for": what, "words": words, "why": why, "at": at})
}

fn paused(pause: &agent_pause::Pause) -> Value {
    waits(
        "paused",
        "waits for its agent",
        format!(
            "{}. This task goes on once you start that agent again.",
            pause.why()
        ),
        None,
    )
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
    let why = if reason.is_empty() {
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
    /// The line for room as one reading has it: looked along once, whoever of it asks ([`Engine::line_as_shown`]).
    pub(super) fn line_view<'a>(&self, all: &'a HoldsAll) -> &'a HashMap<i64, Value> {
        all.line(self)
    }

    /// What the task's next turn waits for, from its row of [`reading::to_start`]; null when none starts by itself, or
    /// the task is in the line for room.
    pub(super) fn waits_for(&self, task: &Value, row: Option<&Value>, all: &HoldsAll) -> Value {
        let id = task["id"].as_i64().unwrap_or(0);
        let line = all.line_of(self, id);
        if let Some(at) = line["at"].as_i64() {
            return if line["for"] == "refused" {
                refused(line["why"].as_str().unwrap_or(""), at)
            } else {
                limit(at)
            };
        }
        let Some(row) = row.filter(|_| !self.in_line(id)) else {
            return Value::Null;
        };
        let turn_at = row["at"].as_i64();
        if turn_at.is_none() && !self.message_starts_turn(task, row, all) {
            return Value::Null;
        }
        // A paused project is named by what refused the start, below.
        if let Some(pause) = all.pauses(self).then(|| self.pause_on_next(task)).flatten() {
            if self.task_held(id).is_none() {
                return paused(&pause);
            }
        }
        if let Some(until) = self.rests_until(id) {
            let until = until + rest::AFTER_RESET_SECS;
            return limit(turn_at.map_or(until, |at| at.max(until)));
        }
        let tried = row["tries"].as_i64().unwrap_or(0) > 0;
        if all.consent(self) {
            return consent(turn_at.filter(|at| tried && *at > crate::clock::clock()));
        }
        if let Some(update) = all.restart(self) {
            return restarting(update);
        }
        // Git could not read the task's folder at the last look (`copy_unread.rs`).
        let (unread, new_copy) = self.unread_told(id);
        if !unread.is_empty() {
            let press = "\"Go on in a new copy\", in its conversation, lets it go on";
            let why = match new_copy {
                true => format!("{unread}. {press}, and so does git being able to read it again."),
                false => format!("{unread}. This task goes on by itself once git can read it."),
            };
            return waits("refused", "waits for its folder", why, None);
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

    /// Say of the turns that `resume_tick` did not start: of each given up, to whoever waits for it, and in the
    /// conversation which are put off until a later reset. Where the agent is paused too, the reset alone starts nothing:
    /// both are named, since nothing is said when one of them is over.
    pub(super) fn say_not_started(&self, turns: rest::NotStarted) {
        for turn in &turns.given_up {
            self.say_given_up(turn);
        }
        for (id, sid, at) in turns.later {
            let task = self.row("tasks", id).unwrap_or_default();
            let why = match self.pause_on_next(&task) {
                Some(pause) => format!(
                    "{}, and its account reached its usage limit. This task goes on once you start that agent again, but not before {}.",
                    pause.why(),
                    rest::when(at)
                ),
                None => limit(at)["why"].as_str().unwrap_or("").to_string(),
            };
            self.tell(id, sid, &why);
        }
    }

    fn say_given_up(&self, turn: &rest::GivenUp) {
        let (id, sid, since, why) = (turn.task_id, turn.sid, turn.since, &turn.why);
        let of_step = format!(
            "its agent's turn was cut, and could not be started again in {} tries: {why}",
            rest::MOST_TRIES
        );
        if !self.step_is_stuck(id, sid, &of_step) {
            self.tell_failed(id, sid, &format!("{since}, but the cut turn could not start again: {why}. Workroom has stopped trying: send a message to go on."));
        }
        self.notice_not_again(id, turn.cut_turn, why);
    }

    /// Say in the conversation what `resume_tick` stops at before it reads the kept turns: "Before you start", or a
    /// restart that waits. Once each, for a turn that should have started more than a minute ago. The other waits are
    /// said where they begin; so is the restart that a turn is held back for (`hold_turn`), and what Workroom asked for
    /// in between stands in the conversation itself.
    pub(super) fn say_put_off(&self, now: i64) {
        let all = HoldsAll::default();
        let over = if all.consent(self) {
            consent(None)
        } else if let Some(update) = all.restart(self) {
            restarting(update)
        } else {
            return;
        };
        let [what, why] = ["for", "why"].map(|k| over[k].as_str().unwrap_or(""));
        let due = self.db(|c| {
            db::rows(
                c,
                "SELECT session_id, task_id, held, since FROM resume_after_limit \
                 WHERE at + ?1 < ?2 AND (held = 0 OR ?3 = 'consent')",
                params![rest::WORTH_SAYING_SECS, now, what],
            )
        });
        for r in due.unwrap_or_default() {
            let id = r["task_id"].as_i64().unwrap_or(0);
            let Ok(task) = self.row("tasks", id) else {
                continue;
            };
            let waits = task["state"] == TaskState::Idle
                || r["held"] == 1 && task["state"] == TaskState::New;
            if !waits
                || self.in_line(id)
                || self.asks_now(id)
                || self.bringing_back(id)
                || self.last_noted(id, r["since"].as_i64(), "$.put_off") == what
            {
                continue;
            }
            // Where its account rests or its agent is paused too, it does not go on right after this.
            let more = self.rests_until(id).is_some() || self.pause_on_next(&task).is_some();
            let said = match why.split_once(" This task") {
                Some((first, _)) if more => first,
                _ => why,
            };
            let sid = r["session_id"].as_i64().unwrap_or(0);
            self.emit(id, sid, "note", json!({"text": said, "put_off": what}));
        }
    }

    /// A task's place in the line as it is told (`line_as_shown`'s, or null). Nothing of the line starts while "Before you
    /// start" is not accepted or a restart waits, whatever room there is; what holds this task alone is said first.
    ///
    /// One that waits for room in its workflow (`actions/room.rs`) says that, but where a turn of it is asked for already
    /// and has a reason of its own (`waits`): that turn comes first, and one reason is said at a time.
    pub(super) fn say_line(
        &self,
        task_id: i64,
        line: Value,
        waits: &Value,
        all: &HoldsAll,
    ) -> Value {
        if line["for"] == "step" || line["for"] == "start" {
            return if waits.is_null() { line } else { Value::Null };
        }
        // One that waits for other tasks says so (`starts_after.rs`), with what holds it once they are finished.
        if line.is_null() || line["for"] == "after" {
            return line;
        }
        // Its account rests: that is what it `waits` for, as a cut turn does.
        if line["for"] == "limit" {
            return Value::Null;
        }
        let restart = all.restart(self);
        // The line's own word for a restart is `held` too: it is told from the rest by what is asked here.
        let its_own = line["for"] == "paused"
            || ["held", "server", "kept"].contains(&line["for"].as_str().unwrap_or(""))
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
        } else if line["for"] == "refused" && waits["for"] == "refused" {
            let mut shown = line;
            (shown["words"], shown["why"]) = (waits["words"].clone(), waits["why"].clone());
            return shown;
        } else {
            return line;
        };
        json!({"for": over["for"], "ahead": 0, "words": words, "why": over["why"], "since": line["since"]})
    }

    /// Until when the account rests that the task's next turn would run on, when no other can take the task over. A turn
    /// kept to start by itself says who takes it: what Workroom asks about a finished item's work goes to the agent that
    /// wrote it (`writer.rs`), which may run on another account than the one on the item now.
    fn rests_until(&self, task_id: i64) -> Option<i64> {
        let (_, until) = self.would_rest(task_id, &self.kept_extra(task_id))?;
        Some(until)
    }

    /// The pause of the agent that takes the task's kept turn (`agent_pause.rs`).
    fn pause_on_next(&self, task: &Value) -> Option<agent_pause::Pause> {
        self.paused_next(
            task,
            &self.kept_extra(task["id"].as_i64().unwrap_or(0)),
            true,
        )
    }

    /// What is kept beside the task's turn that is to start by itself.
    fn kept_extra(&self, task_id: i64) -> composer::Extra {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT COALESCE((SELECT extra FROM turn_line WHERE task_id = ?1), \
                 (SELECT extra FROM resume_after_limit WHERE task_id = ?1 ORDER BY since DESC LIMIT 1), '') AS extra",
                [task_id],
            )
        });
        composer::Extra::stored_in(&row.ok().flatten().unwrap_or(Value::Null))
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
        let flow = actions::Flow::of(task);
        let for_person = !flow.waiting_for_person().is_empty();
        let goes = || matches!(self.next_message(id, 0, for_person), Ok(Some(_)));
        if row["message_since"].is_i64() && (row["message_rest"] == 1 || goes()) {
            return flow.waiting_for_person() != "held";
        }
        !for_person
            && row["told"] == 1
            && all.restart(self).is_some()
            && !task_facts::waits_for_room(task)
            && self.message_wakes(id)
    }
}

/// Whether a cut turn's reason (`restart::cut_words`) says that the restart was an update.
fn cut_for_update(why: &str) -> bool {
    why.contains("to update it")
}

#[cfg(test)]
mod tests;
