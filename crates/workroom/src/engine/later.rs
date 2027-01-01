//! Put aside until later: a task that waits for the person, who has seen it and can't decide now, leaves Needs you, its
//! number and the bell, and comes back by itself. Nothing else changes: its agent works or waits as it did, and where the
//! task stands is said as before (`standing.rs`), with "put aside until" beside it.
//!
//! `whose_move.rs` says whose move a task is, and asks here first whether the person has put aside what it waits for
//! ([`Engine::say_later`]). `tasks.later` keeps it, as JSON: `since` when, `until` when (0: until something happens),
//! and `seen`, a name for each thing that waited then ([`waiting_here`]).
//!
//! **It comes back** at its time, or earlier when something waits for the person that is not among what they had seen: a
//! new question, a turn that ended or failed, a check that failed, being sent back, being given to them. What they had
//! seen does not bring it back. At its time the bell tells it, once.
//!
//! **It is over** when the person does something on the task that is an answer to it: a message, an answer to a request,
//! a Finish, the archive. A closed task has nothing put aside.
//!
//! **What can't be put aside** ([`not_later`]): what others wait for, and one of several attempts at the same work. A side
//! question is no task of its own, and never waits for the person.
//!
//! It is for the whole Workroom, as the archive is: the record says who put a task aside.
//!
//! Area: Turns.

use super::at_once::AtOnce;
use super::notices::Notice;
use super::*;
use crate::clock::clock;

/// The furthest ahead a task can be put aside, in days.
const FURTHEST_DAYS: i64 = 366;
const DAY: i64 = 86_400;
/// How long before a task goes on without the person it comes back to them, at the most.
const BEFORE_IT_GOES_ON: i64 = 3600;

/// Why a piece of work given to several agents is not put aside, nor one of its attempts.
pub(super) const ATTEMPTS: &str =
    "It is one of several attempts at the same work, which are looked at together";

/// Each thing that waits for the person on the task, by a name that no later one has. `why` is where it stands
/// (`whose_move.rs`).
fn waiting_here(task: &Value, why: &str, rows: &AtOnce) -> Vec<String> {
    let id = task["id"].as_i64().unwrap_or(0);
    let mut names = rows.asks(id).to_vec();
    let turn = rows.last_turn(id)["id"].as_i64().unwrap_or(0);
    let row = |of: Option<&Value>| of.and_then(|r| r["id"].as_i64()).unwrap_or(0);
    let more = match why {
        "check_failed" | "check_unsure" => format!("check {}", row(rows.checks.get(&id))),
        "quick_check_found" => format!("quick check {}", row(rows.quick.get(&id))),
        // Without a place in the line, by the commit that did not go in (`kept_out` in `finish_line.rs`).
        "sent_back" if rows.finish(id).is_null() => {
            let mark = task["kept_out"].as_str().unwrap_or("");
            let mark: Value = serde_json::from_str(mark).unwrap_or_default();
            format!("sent back {}", mark["head"])
        }
        "sent_back" => format!("sent back {}", rows.finish(id)["since"]),
        "online_back" => {
            let pull = rows.pull(id);
            format!(
                "online {} {} {}",
                pull["number"], pull["state"], pull["way"]
            )
        }
        "held" | "decide" => format!("step {} {}", task["step"], task["step_ts"]),
        // Asked with no turn, it is news on a task that was put aside after its last one.
        "choice" => "choice".to_string(),
        // However its last turn left it, that is one thing to look at.
        _ => String::new(),
    };
    if why != "asks" {
        names.push(format!("turn {turn} {more}").trim_end().to_string());
    }
    let given: Value =
        serde_json::from_str(task["handed"].as_str().unwrap_or("")).unwrap_or_default();
    if let Some(ts) = given["ts"].as_i64() {
        names.push(format!("given {ts}"));
    }
    names
}

/// Why the task can't be put aside, for one that can't.
fn not_later(task_id: i64, why: &str, rows: &AtOnce) -> Option<&'static str> {
    if rows
        .attempt(task_id)
        .is_some_and(|a| a["try_state"] == "open")
    {
        return Some(ATTEMPTS);
    }
    match why {
        "line_stands" if rows.merged_online(task_id) => {
            Some("Its work is merged online, and comes into the project once you have looked")
        }
        "line_stands" => Some("Other finished work waits behind it"),
        "before_you_start" => Some("Every task waits until you have accepted it"),
        _ => None,
    }
}

fn kept(task: &Value) -> Option<Value> {
    serde_json::from_str(task["later"].as_str().filter(|l| !l.is_empty())?).ok()
}

impl Engine {
    /// `said` is that the task waits for the person ([`Engine::whose_move`]): put on it what being put aside makes of that.
    ///
    /// - `later`: it is put aside, `since` when and `until` when (0: until something happens), and so it is nobody's
    ///   move now. Its `why` stays: that is where the task stands.
    /// - `put_aside`: when the person had put it aside. Its time has come, and it waits for what it waited for then.
    /// - `not_later`: why it can't be put aside.
    /// - `goes_on`: when it goes on by itself, whatever the person does.
    /// - `waits_for`: a name for each thing that waits now. Whoever puts it aside sends back those they were shown.
    pub(super) fn say_later(&self, said: &mut Value, task: &Value, rows: &AtOnce) {
        let id = task["id"].as_i64().unwrap_or(0);
        let why = said["why"].as_str().unwrap_or("").to_string();
        if let Some(words) = not_later(id, &why, rows) {
            said["not_later"] = json!(words);
            return;
        }
        if let Some(at) = self.moves_on_at(task, rows) {
            said["goes_on"] = json!(at);
        }
        let waits = waiting_here(task, &why, rows);
        said["waits_for"] = json!(waits);
        let Some(kept) = kept(task) else {
            return;
        };
        if !all_in(&waits, &kept["seen"]) {
            return;
        }
        if is_over(&kept, said["goes_on"].as_i64()) {
            said["put_aside"] = kept["since"].clone();
            return;
        }
        said["who"] = json!("");
        said["level"] = json!("");
        said["later"] = json!({"since": kept["since"], "until": kept["until"]});
    }

    /// `POST /api/tasks/N/later` with `{"until": SECONDS}`, or without it until something happens: put aside what the
    /// task waits for. With `waits_for`, the names its move had when the person looked, it is refused when something came
    /// since. `{"later": false}` brings it back now.
    pub fn put_later(&self, task_id: i64, body: &Value) -> R<Value> {
        match &body["later"] {
            Value::Null | Value::Bool(true) => {}
            Value::Bool(false) => {
                self.row("tasks", task_id)?;
                self.later_is_over(task_id, "asked");
                return Ok(json!({"ok": true, "later": Value::Null}));
            }
            _ => return Err(no(400, "later is true or false")),
        }
        let at = clock();
        let mut until = match &body["until"] {
            Value::Null => 0,
            v => v
                .as_i64()
                .ok_or_else(|| no(400, "until is a time, in seconds since 1970"))?,
        };
        if !body["until"].is_null() && until <= at {
            return Err(no(400, "That time is over already. Pick a later one."));
        }
        if until > at + FURTHEST_DAYS * DAY {
            return Err(no(
                400,
                "That is more than a year ahead. Pick an earlier time, or archive the task.",
            ));
        }
        // Read before what waits is: a notice that comes meanwhile is news.
        let last_notice = self
            .db(|c| db::one(c, "SELECT MAX(id) AS id FROM notices", []))?
            .and_then(|r| r["id"].as_i64())
            .unwrap_or(0);
        let (mut task, word, rows) = self.standing(task_id, &waits::HoldsAll::default())?;
        if TaskState::is_closed(&task) {
            return Err(no(409, "This task is closed: nothing on it waits for you."));
        }
        let was = std::mem::take(&mut task["later"]);
        let said = self.whose_move(&task, word, &self.choice_waits(&task), &rows);
        if let Some(why) = said["not_later"].as_str() {
            return Err(no(409, format!("This can't be put aside. {why}.")));
        }
        if said["who"] != "you" {
            return Err(no(
                409,
                "This task doesn't need you now, so there is nothing to put aside.",
            ));
        }
        // It would go on without the person having seen it again: a little before that it is back.
        let goes_on = said["goes_on"].as_i64().filter(|on| *on > at);
        if let Some(on) = goes_on {
            let before = back_before(on, at);
            if until == 0 || until > before {
                until = before.max(at + 1);
            }
        }
        let seen = waiting_here(&task, said["why"].as_str().unwrap_or(""), &rows);
        // What came while the menu was open they have not seen: it would leave with the rest, and nothing would tell of it.
        if !body["waits_for"].is_null() && !all_in(&seen, &body["waits_for"]) {
            return Err(no(
                409,
                "Something new came on this task just now. Look at it again.",
            ));
        }
        let kept = json!({"since": at, "until": until, "seen": seen}).to_string();
        // Of two that ask at once the second finds the task otherwise than it read it.
        let changed = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET later = ?1 WHERE id = ?2 AND later = ?3 \
                 AND state NOT IN ('merged', 'done', 'discarded')",
                params![kept, task_id, was.as_str().unwrap_or("")],
            )
        })?;
        if changed == 0 {
            return Err(no(409, "The task has changed meanwhile. Look at it again."));
        }
        self.happened(
            "person",
            "task.later",
            &subject(task_id),
            json!({"until": until, "why": said["why"]}),
        );
        self.read_what_is_put_aside(task_id, last_notice);
        self.emit(0, 0, "state", json!({"later": task_id}));
        Ok(json!({"ok": true, "later": {"since": at, "until": until}}))
    }

    /// The bell does not count what the person has put aside: its notices up to `last` are read.
    fn read_what_is_put_aside(&self, task_id: i64, last: i64) {
        let marked = self.db(|c| {
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE task_id = ?2 AND id <= ?3 AND read_ts = 0 \
                 AND kind IN ('asks', 'ready', 'failed', 'interrupted', 'made')",
                params![now(), task_id, last],
            )
        });
        if marked.is_ok_and(|n| n > 0) {
            self.emit(
                0,
                0,
                "notice",
                json!({"marked": "settled", "task_id": task_id}),
            );
        }
    }

    /// The person has taken the task up again, or put it away: nothing of it is put aside any more. `because`: what
    /// they did, for the record. Nothing happens to a task that was not put aside.
    pub(super) fn later_is_over(&self, task_id: i64, because: &str) {
        if self.forget_later(task_id, None) {
            self.happened(
                "person",
                "task.later_over",
                &subject(task_id),
                json!({"because": because}),
            );
            self.emit(0, 0, "state", json!({"later": task_id}));
        }
    }

    /// Whether anything was kept: all that is, or only what `was`.
    fn forget_later(&self, task_id: i64, was: Option<&Value>) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET later = '' WHERE id = ?1 AND later != '' AND (?2 IS NULL OR later = ?2)",
                params![task_id, was.and_then(Value::as_str)],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// The tasks that are put aside, looked at with every look at whose move tasks are ([`Engine::moves_tick`]). One whose
    /// time has come is told in the bell. One that something new brought back is put aside no more: once that is
    /// answered, what the person had seen before would hide the task again.
    pub(super) fn look_at_later(&self, tasks: &[Value], all: &waits::HoldsAll, rows: &AtOnce) {
        for task in tasks {
            let id = task["id"].as_i64().unwrap_or(0);
            let Some(mut kept) = kept(task) else {
                self.forget_later(id, Some(&task["later"]));
                continue;
            };
            // The person has finished it since: also when it leaves the line again, it is theirs.
            if ["waits", "going"].contains(&rows.finish(id)["state"].as_str().unwrap_or("")) {
                self.forget_later(id, Some(&task["later"]));
                continue;
            }
            let said = self.move_of(task, all, Some(rows));
            // What was in its way online is over, and has the same name when it comes again.
            if said["why"] == "online" {
                self.forget_later(id, Some(&task["later"]));
                continue;
            }
            let over = is_over(&kept, said["goes_on"].as_i64());
            if !said["later"].is_null() || !over && said["who"] != "you" {
                continue;
            }
            if said["put_aside"].is_null() {
                self.forget_later(id, Some(&task["later"]));
                continue;
            }
            if kept["told"] == true {
                continue;
            }
            // Written before it is noted: a stop between the two tells nothing twice, for the key is the same.
            self.write_notice(Notice {
                key: format!("later-{id}-{}", kept["since"]),
                kind: "ready",
                task_id: id,
                room_id: 0,
                title: format!("{} is back", task["title"].as_str().unwrap_or("A task")),
                body: "You had put it aside until now.".into(),
            });
            kept["told"] = json!(true);
            self.save_may_lose("that a task was said to be back (looked at again)", |c| {
                db::exec(
                    c,
                    "UPDATE tasks SET later = ?1 WHERE id = ?2 AND later = ?3",
                    params![kept.to_string(), id, task["later"].as_str()],
                )
                .map(|_| ())
            });
            self.emit(0, 0, "state", json!({"later": id}));
        }
    }
}

fn all_in(names: &[String], seen: &Value) -> bool {
    let seen = seen.as_array().map_or(&[][..], Vec::as_slice);
    names.iter().all(|n| seen.contains(&json!(n)))
}

/// When a task is back that goes on by itself at `on` and was put aside at `since`.
fn back_before(on: i64, since: i64) -> i64 {
    on - BEFORE_IT_GOES_ON.min((on - since) / 2)
}

/// Whether the time a task was put aside for has come. `goes_on`: when it goes on by itself, which may have begun to
/// count only since, as after a pause of its project. One that was told to be back stays back.
fn is_over(kept: &Value, goes_on: Option<i64>) -> bool {
    let at = clock();
    let until = kept["until"].as_i64().unwrap_or(0);
    kept["told"] == true
        || until > 0 && until <= at
        || goes_on.is_some_and(|on| back_before(on, kept["since"].as_i64().unwrap_or(0)) <= at)
}

#[cfg(test)]
#[path = "later_tests.rs"]
mod tests;
