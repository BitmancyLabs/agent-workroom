//! Area: Workflow.
//!
//! The turns that wait behind a task's first in the line of turns (`turn_line.rs`), whole, in `turn_behind`. A task has one
//! place in that line, and what comes to it meanwhile takes the place over. Where that would lose work, as while its agent
//! is paused (`agent_pause.rs`), three things can stand one after the other for one task, and no more of each than one:
//!
//! - **a turn that was under way**: the pause stopped it (`turn_line.stopped`), or a usage limit or a restart had cut it
//!   (`turn_line.again`). It goes on before anything new begins, but for one that no step made, such as the person's own:
//!   the start of a step goes before that (`Engine::own_behind`);
//! - **what Workroom asks for itself** (`writer.rs`), which goes before both, as another agent may take it;
//! - **the start of a step's agent**. A newer one of these takes the place of an older one that never began, as in the line.
//!   Where it waits behind the request to combine two versions and could start now, it does so in that one's place, and
//!   its agent is told of them on the way (`Engine::start_instead`).
//!
//! The next one comes up when the one before it has ended for good, or leaves the line with no turn (`Engine::come_up`).
//!
//! A turn in the line belongs to the step its item was in when it was made, and to that visit of it (`turn_line.step`).
//! Once the item has left it, or runs it again, the turn never starts (`Engine::line_held`) and goes nowhere else, and of
//! one that was under way the task says so. What the person said in it goes back to the item (`cut_before::TOLD`). A message,
//! a turn that was under way and that no step made, and what Workroom asks for itself, are of no step; the first two end
//! with the item. The same holds for a turn that a limit or a restart cut and that is to start again (`resume_after_limit`), by its step alone:
//! [`Engine::drop_cut`].

use super::*;

/// The columns of `turn_line` that are kept of a turn that waits behind another: all but whose it is.
const KEPT: &str = "session_id, pos, since, how, account, read_only, tries, now, still_told, queued, prompt, preface, request, by, \
                    principal, extra, again, chain, hop, person_id, stopped, step, anew";

/// The `pos` that puts a turn in front of all that wait in the line: 0 or less, which is how the line knows what was put
/// there (`turn_line.rs`).
pub(super) const FRONT: &str = "(SELECT COALESCE(MIN(MIN(pos), 1) - 1, 0) FROM turn_line)";
/// The `pos` of any other turn that comes: behind all, and 1 or more.
pub(super) const BACK: &str = "(SELECT COALESCE(MAX(MAX(pos), 0) + 1, 1) FROM turn_line)";

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

/// Whether a row of the line is a turn that was under way, to go on with.
pub(super) fn goes_on(row: &Value) -> bool {
    int(row, "stopped") != 0 || !row["again"].as_str().unwrap_or("").is_empty()
}

pub(super) fn by_step(row: &Value) -> bool {
    row["by"].as_str().unwrap_or("").starts_with("workflow:")
}

/// Whether it is a turn that was under way and that no step made: the person's own, or one for another agent's message.
pub(super) fn is_own_cut(row: &Value) -> bool {
    row["how"] == "turn" && goes_on(row) && !by_step(row) && !is_ask(row)
}

/// Whether it is a turn that ends with its step, where the item goes into the step `to`: the person's own that was cut does
/// so where that one ends the item.
pub(super) fn is_of_step(row: &Value, to: &Value) -> bool {
    row["how"] == "turn" && !is_ask(row) && (to["final"] == json!(true) || !is_own_cut(row))
}

/// Whether it is such a turn of another visit of a step than `now` ([`Engine::step_of_turn`]).
pub(super) fn is_left(row: &Value, now: &str, to: &Value) -> bool {
    let step = row["step"].as_str().unwrap_or("");
    is_of_step(row, to) && !step.is_empty() && step != now
}

/// Whether it is something Workroom asks for itself.
pub(super) fn is_ask(row: &Value) -> bool {
    row["how"] == "turn" && composer::Extra::stored_in(row).ask != writer::Ask::Nothing
}

/// Whether it is a start that never began, and none that Workroom asks for itself.
pub(super) fn is_steps_start(row: &Value) -> bool {
    row["how"] == "turn" && !goes_on(row) && !is_ask(row)
}

/// Whether a start of the step that never began waits behind the task's first turn. One in front is the turn that begins,
/// or goes with its place.
pub(super) fn start_waits_in(c: &Connection, task_id: i64) -> Result<bool, String> {
    let rows = db::rows(
        c,
        "SELECT turn FROM turn_behind WHERE task_id = ?1",
        params![task_id],
    )?;
    Ok(rows.iter().any(|r| {
        serde_json::from_str(r["turn"].as_str().unwrap_or("")).is_ok_and(|t| is_steps_start(&t))
    }))
}

/// Whether it is Workroom's request to combine two versions: not the one to see to a command that failed, which goes out
/// the same way and is about something else.
pub(super) fn asks_to_combine(row: &Value) -> bool {
    row["how"] == "turn"
        && composer::Extra::stored_in(row).ask == writer::Ask::Combine
        && !made::asks_about_made(row["prompt"].as_str().unwrap_or(""))
}

/// Take the turns out that wait behind the task's first and that `which` says. Says how many.
pub(super) fn drop_in(
    c: &Connection,
    task_id: i64,
    which: impl Fn(&Value) -> bool,
) -> Result<usize, String> {
    let rows = db::rows(
        c,
        "SELECT id, turn FROM turn_behind WHERE task_id = ?1",
        params![task_id],
    )?;
    let mut gone = 0;
    for r in rows {
        let turn: Value =
            serde_json::from_str(r["turn"].as_str().unwrap_or("")).unwrap_or_default();
        if turn.is_null() || which(&turn) {
            actions::said_goes_back(c, task_id, &turn)?;
            gone += db::exec(
                c,
                "DELETE FROM turn_behind WHERE id = ?1",
                params![int(&r, "id")],
            )?;
        }
    }
    Ok(gone)
}

/// Put a turn, as a row of the line, behind what the task waits with. A step's start that never began takes the place of
/// an older one. What is of no step and nothing Workroom asks for, as the person's own, has less than nothing in `stopped`:
/// it comes up last.
pub(super) fn put_behind_in(c: &Connection, task_id: i64, row: &Value) -> Result<(), String> {
    let own = !by_step(row) && !is_ask(row);
    if is_steps_start(row) {
        drop_in(c, task_id, is_steps_start)?;
    }
    db::exec(
        c,
        "INSERT INTO turn_behind (task_id, stopped, step, turn) VALUES (?1, ?2, ?3, ?4)",
        params![
            task_id,
            if own { -1 } else { int(row, "stopped") },
            row["step"].as_str().unwrap_or(""),
            row.to_string()
        ],
    )
    .map(|_| ())
}

/// Put the task's turn in front of all that wait in the line.
pub(super) fn to_the_front_in(c: &Connection, task_id: i64) -> Result<(), String> {
    db::exec(
        c,
        &format!("UPDATE turn_line SET pos = {FRONT} WHERE task_id = ?1"),
        params![task_id],
    )
    .map(|_| ())
}

/// Put a turn, a row of the line as JSON, into the line, where the task has no place there.
pub(super) fn put_in_line(c: &Connection, task_id: i64, turn: &str) -> Result<(), String> {
    let from = KEPT
        .split(", ")
        .map(|k| format!("json_extract(?2, '$.{}')", k.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    db::exec(
        c,
        &format!("INSERT INTO turn_line (task_id, {KEPT}) SELECT ?1, {from}"),
        params![task_id, turn],
    )
    .map(|_| ())
}

/// Take the task's turn out of the line, to put it somewhere else in the same step.
fn take_out(c: &Connection, task_id: i64) -> Result<Option<Value>, String> {
    let row = db::one(
        c,
        "SELECT * FROM turn_line WHERE task_id = ?1",
        params![task_id],
    )?;
    db::exec(
        c,
        "DELETE FROM turn_line WHERE task_id = ?1",
        params![task_id],
    )?;
    Ok(row)
}

/// The task's turn in the line goes behind, and its place there is free.
pub(super) fn move_behind_in(c: &Connection, task_id: i64) -> Result<(), String> {
    match take_out(c, task_id)? {
        Some(row) => put_behind_in(c, task_id, &row),
        None => Ok(()),
    }
}

/// Write a turn of the task with `write`, which puts it in the line, behind the one that has the task's place there.
pub(super) fn write_behind_in(
    c: &Connection,
    task_id: i64,
    write: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    let first = take_out(c, task_id)?;
    write(c)?;
    move_behind_in(c, task_id)?;
    match first {
        Some(first) => put_in_line(c, task_id, &first.to_string()),
        None => Ok(()),
    }
}

/// The visit of a step that a turn which is to start again by itself, a row of `resume_after_limit`, was of
/// ([`Engine::with_the_steps_behind`] keeps it there), or the one the item was in as another turn that was under way was cut:
/// the person's, or one for another agent's message. Empty for one of these that never began. So it is for one kept whole
/// that would take words of the person along, as an older Workroom did not keep them apart (`Extra::said`).
pub(super) fn step_of_cut(row: &Value) -> String {
    let kept: Value = serde_json::from_str(row["extra"].as_str().unwrap_or("")).unwrap_or_default();
    let old = kept["whole"] == json!(true) && kept.get("said").is_none();
    if by_step(row) && old || !by_step(row) && !cut_began(row) {
        return String::new();
    }
    kept["step"].as_str().unwrap_or("").to_string()
}

/// One that a restart held back never began.
fn cut_began(row: &Value) -> bool {
    int(row, "held") == 0 || int(row, "chain") != 0
}

/// A turn that a limit or a restart cut, and that was to start again by itself, waits in the line from here on, as the
/// task's first: it began before what comes now, which the pause of its agent holds too. What Workroom asked for itself
/// has its own order there and stays (`writer.rs`). `prompt` is what its agent is told, by its row.
pub(super) fn cut_into_line_in(
    c: &Connection,
    task_id: i64,
    account: &str,
    prompt: impl FnOnce(&Value) -> String,
) -> Result<bool, String> {
    let row = db::one(
        c,
        "SELECT r.*, COALESCE(t.read_only, 0) AS read_only, COALESCE(t.tries, 0) AS tried, t.cut_why FROM resume_after_limit r \
         LEFT JOIN turns t ON t.id = r.cut_turn AND t.session_id = r.session_id WHERE r.task_id = ?1",
        params![task_id],
    )?;
    let Some(row) = row.filter(|r| composer::Extra::stored_in(r).ask == writer::Ask::Nothing)
    else {
        return Ok(false);
    };
    // One that a restart held back never began.
    let held = int(&row, "held") == 1;
    let text = |k: &str| row[k].as_str().unwrap_or("");
    let again = match (held && int(&row, "chain") == 0, text("why")) {
        (true, _) => "",
        (_, "restart") => "restart",
        _ => "limit",
    };
    let extra = match text("extra") {
        "" => "{}",
        extra => extra,
    };
    let preface = composer::Extra::whole_in(&row).preface;
    let turn = json!({"session_id": row["session_id"], "pos": 0, "since": now(), "how": "turn", "account": account,
        "read_only": row["read_only"], "tries": row["tried"], "now": 0, "still_told": 0, "queued": 0,
        "prompt": prompt(&row), "preface": preface, "request": text("request"),
        "by": if text("by").is_empty() { "workroom" } else { text("by") },
        "principal": text("principal"), "extra": extra, "again": again, "chain": row["chain"], "hop": row["hop"],
        people::FIELD: people::of(&row), "stopped": if held { json!(0) } else { row["cut_turn"].clone() },
        "step": step_of_cut(&row), "anew": 0});
    move_behind_in(c, task_id)?;
    put_in_line(c, task_id, &turn.to_string())?;
    to_the_front_in(c, task_id)?;
    db::exec(
        c,
        "DELETE FROM resume_after_limit WHERE task_id = ?1",
        params![task_id],
    )?;
    Ok(true)
}

/// The next of the turns behind takes the task's place in the line, where that is free and no cut turn of the task is to
/// start again: one that was under way goes in front of the line, and any other to where it was. It takes its agent anew,
/// as another may have had the task in between. Says whether one did.
pub(super) fn come_up_in(c: &Connection, task_id: i64) -> Result<bool, String> {
    let next = db::one(
        c,
        "SELECT id, stopped, turn FROM turn_behind WHERE task_id = ?1 \
         AND NOT EXISTS (SELECT 1 FROM turn_line WHERE task_id = ?1) \
         AND NOT EXISTS (SELECT 1 FROM resume_after_limit WHERE task_id = ?1) \
         ORDER BY stopped < 0, stopped = 0, json_extract(turn, '$.again') = '', id LIMIT 1",
        params![task_id],
    )?;
    let Some(next) = next else {
        return Ok(false);
    };
    put_in_line(c, task_id, next["turn"].as_str().unwrap_or(""))?;
    db::exec(
        c,
        &format!(
            "UPDATE turn_line SET anew = 1, pos = CASE WHEN stopped = 0 THEN pos ELSE {FRONT} END WHERE task_id = ?1"
        ),
        params![task_id],
    )?;
    db::exec(
        c,
        "DELETE FROM turn_behind WHERE id = ?1",
        params![int(&next, "id")],
    )?;
    Ok(true)
}

impl Engine {
    /// The step a turn of the task that is made now belongs to: empty on the built-in workflow, whose steps
    /// a person moves with no turn of theirs lost.
    pub(super) fn step_of_turn(task: &Value) -> String {
        if Self::on_own_workflow(task) {
            writer::visit_of(task)
        } else {
            String::new()
        }
    }

    /// The turns that wait behind the task's first, as rows of the line, in the order they come up.
    pub(super) fn turns_behind(&self, task_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT turn FROM turn_behind WHERE task_id = ?1 \
                 ORDER BY stopped < 0, stopped = 0, json_extract(turn, '$.again') = '', id",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| serde_json::from_str(r["turn"].as_str()?).ok())
        .collect()
    }

    /// Whether a turn of the item's step waits behind the one that runs or is first in line: the step is under way still,
    /// and nothing of it follows the end of that one.
    pub(super) fn step_waits_behind(&self, task_id: i64) -> bool {
        self.turns_behind(task_id)
            .iter()
            .any(|t| is_of_step(t, &Value::Null))
    }

    /// Something Workroom asks for itself is about to start: a turn that is to go on, and one that its agent's pause holds,
    /// let it go first and wait behind it.
    pub(super) fn makes_way(&self, task_id: i64) -> R<()> {
        let Some(row) = self.first_in_line(task_id).filter(|r| !is_ask(r)) else {
            return Ok(());
        };
        let held = || {
            let task = self.row("tasks", task_id).ok()?;
            self.paused_next(&task, &composer::Extra::stored_in(&row), anew_in(&row))
        };
        if !goes_on(&row) && held().is_none() {
            return Ok(());
        }
        self.db(|c| {
            let tx = db::write_tx(c)?;
            move_behind_in(&tx, task_id)?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        self.line_changed();
        Ok(())
    }

    /// The turns of a step the item has left, or runs again, leave the line and what waits behind it. A start that never
    /// began keeps its place while the workflow is about to start the agent of the step the item is in now, whose turn
    /// takes that place over (`Engine::line_up`): until then it is held.
    pub(super) fn drop_left(&self, task_id: i64) {
        self.drop_left_where(task_id, lock(&self.flowing).contains(&task_id));
    }

    /// `acts`: the workflow may be about to start that agent. Not where a start looks at what the last stop cut.
    pub(super) fn drop_left_where(&self, task_id: i64, acts: bool) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let (now, step) = (Self::step_of_turn(&task), self.step_now(&task));
        let left = |t: &Value| is_left(t, &now, &step);
        let first = self.first_in_line(task_id).filter(left);
        let starts = step["on"]["enter"][0] == "start_agent" && acts;
        let mut lost = self.turns_behind(task_id);
        lost.retain(left);
        if let Some(first) = first.filter(|t| goes_on(t) || !starts) {
            if self.turn_gives_place(task_id, &step).is_ok() {
                lost.push(first);
            }
        }
        self.drop_behind(task_id, left);
        self.say_left(task_id, &lost, &step);
        self.drop_cut(task_id, false);
    }

    /// The cut turn of a step does not start again once the item has left that step (`resume_after_limit`), and the item
    /// says so. `visit`: nor once the step was run again, for a turn that goes into the line, and for one that is to be told
    /// what the person said in it. Else that one goes on where the new start was refused, as a turn that begins takes its
    /// place anyway. Says whether there was one.
    pub(super) fn drop_cut(&self, task_id: i64, visit: bool) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        let (now, to) = (Self::step_of_turn(&task), self.step_now(&task));
        let id = |step: &str| step.rsplit_once('/').map_or("", |s| s.0).to_string();
        let gone = self.db(|c| {
            let tx = db::write_tx(c)?;
            let sql = "SELECT * FROM resume_after_limit WHERE task_id = ?1";
            let row = db::one(&tx, sql, params![task_id])?.unwrap_or_default();
            // It may wait behind something Workroom asks for, which goes on.
            let (ask, behind) = writer::ask_and_behind(&row);
            let mut its = if ask { behind } else { row };
            let step = step_of_cut(&its);
            its["again"] = json!(if cut_began(&its) { "limit" } else { "" });
            its["how"] = json!("turn");
            its["step"] = json!(step);
            if !is_left(&its, &now, &to) || !visit && id(&step) == id(&now) {
                return Ok(None);
            }
            let sql = if ask {
                "UPDATE resume_after_limit SET extra = json_remove(extra, '$.behind') WHERE task_id = ?1"
            } else {
                // Nor does the item's own line say any more that it starts again.
                let sql = "UPDATE tasks SET note = '' WHERE id = ?1";
                db::exec(&tx, sql, params![task_id])?;
                "DELETE FROM resume_after_limit WHERE task_id = ?1"
            };
            db::exec(&tx, sql, params![task_id])?;
            actions::said_goes_back(&tx, task_id, &its)?;
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(Some(its))
        });
        let Ok(Some(gone)) = gone else {
            return false;
        };
        self.does_not_go_on(task_id);
        self.say_left(task_id, &[gone], &to);
        true
    }

    /// The same for every task whose turn in the line is of a step it has left and has no other to take its place, as
    /// where the new step's agent could not be started, or Workroom ended before it was. And for every cut turn, before one
    /// starts again: a Workroom from before moves dropped them may have left one.
    pub(super) fn left_go(self: &Arc<Self>) {
        let of_steps = self.db(|c| {
            db::rows(
                c,
                "SELECT task_id FROM turn_line WHERE how = 'turn' AND step != '' UNION SELECT task_id FROM resume_after_limit",
                [],
            )
        });
        for row in of_steps.unwrap_or_default() {
            let task_id = int(&row, "task_id");
            if !lock(&self.flowing).contains(&task_id) {
                if self.drop_cut(task_id, false) {
                    self.messages_after_turn(task_id);
                }
                self.drop_left(task_id);
            }
        }
    }

    /// The person moves the item by hand into the step `to`: no turn of the step it leaves goes on, neither one that was
    /// under way nor one that waits behind another. Says whether the first in line was under way, whose place is the
    /// caller's to see to.
    pub(super) fn behind_stays_behind(&self, task_id: i64, to: &Value) -> bool {
        let of_step = |t: &Value| is_of_step(t, to);
        let first = self
            .first_in_line(task_id)
            .filter(|t| of_step(t) && goes_on(t));
        let mut lost = self.turns_behind(task_id);
        lost.retain(of_step);
        lost.extend(first.clone());
        self.drop_behind(task_id, of_step);
        self.say_left(task_id, &lost, to);
        first.is_some()
    }

    /// The person stopped the task's turn: what waits behind it does not start a moment later. Where that turn was
    /// something Workroom asked for itself, what a pause holds stays.
    pub(super) fn stop_takes_behind(&self, task_id: i64, turn_id: i64) {
        let asked = self.asked_in(task_id, turn_id)["stays"] == json!(true);
        let held = |t: &Value| {
            self.row("tasks", task_id).is_ok_and(|task| {
                let extra = composer::Extra::stored_in(t);
                self.paused_next(&task, &extra, anew_in(t)).is_some()
            })
        };
        if self.drop_stopped(task_id, |t| !(asked && held(t)))
            && asked
            && self.flow_starts(task_id)
            && !self.step_waits_behind(task_id)
        {
            self.flow_stuck(
                task_id,
                "you stopped the turn that its agent's turn waited behind",
            );
        }
    }

    /// The same as [`Engine::drop_behind`], where the person stopped the turn before them or took it out of the line: of a cut
    /// turn on a message of theirs, which they did not see waiting, the task says that it goes too.
    pub(super) fn drop_stopped(&self, task_id: i64, which: impl Fn(&Value) -> bool) -> bool {
        let own = |t: &Value| which(t) && is_own_cut(t) && t["by"] == "person";
        if self.turns_behind(task_id).iter().any(own) {
            self.tell(task_id, 0, "The turn on your earlier message, which was cut and waited behind this one, does not go on either. Send that message again if you still want it.");
        }
        self.drop_behind(task_id, which)
    }

    fn first_in_line(&self, task_id: i64) -> Option<Value> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM turn_line WHERE task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
    }

    /// Of these turns, which go nowhere any more now that the item is in the step `to`, the task says what became of one that
    /// was under way, and of the person's words that it gives back.
    fn say_left(&self, task_id: i64, lost: &[Value], to: &Value) {
        if lost.is_empty() {
            return;
        }
        let how = if lost.iter().any(|t| t["again"] == agent_pause::PAUSE) {
            "stopped as you paused its agent"
        } else {
            "cut"
        };
        let went = |which: &dyn Fn(&Value) -> bool| lost.iter().any(|t| goes_on(t) && which(t));
        let visit = format!("{}/", to["id"].as_str().unwrap_or(""));
        let why = if went(&is_own_cut) {
            "the item has ended"
        } else if went(&|t| t["step"].as_str().unwrap_or("").starts_with(&visit)) {
            "its step runs again from its beginning"
        } else {
            "the item has left the step it was of"
        };
        let said = went(&|t| {
            let kept = composer::Extra::stored_in(t);
            kept.said.flatten().is_some() || by_step(t) && !kept.heard.is_empty()
        });
        let said = said && to["final"] != json!(true);
        let words = said.then(|| format!(" {}.", actions::GOES_ALONG));
        let words = words.unwrap_or_default();
        if lost.iter().any(goes_on) {
            self.tell(
                task_id,
                0,
                &format!(
                    "The turn that was {how} does not go on: {why}. What it had written is kept.{words}"
                ),
            );
        }
        self.line_changed();
    }

    /// Take the turns out that wait behind the task's first and that `which` says. Whether there were any.
    pub(super) fn drop_behind(&self, task_id: i64, which: impl Fn(&Value) -> bool) -> bool {
        self.db(|c| drop_in(c, task_id, &which)).unwrap_or(0) > 0
    }
}

/// Whether the start of a turn of the line puts its agent on the task again ([`writer::put_anew`]).
pub(super) fn anew_in(row: &Value) -> bool {
    let cut = !row["again"].as_str().unwrap_or("").is_empty() || row["anew"] == json!(1);
    writer::put_anew(row["by"].as_str().unwrap_or(""), cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&c).unwrap();
        c
    }

    fn turn(prompt: &str, stopped: i64, again: &str) -> Value {
        json!({"session_id": 1, "pos": 5, "since": 1, "how": "turn", "account": "claude", "read_only": 0, "tries": 0, "now": 0,
            "still_told": 0, "queued": 0, "prompt": prompt, "preface": "", "request": "", "by": "workflow:x", "principal": "",
            "extra": "{\"images\":[]}", "again": again, "chain": 0, "hop": 0, "person_id": "", "stopped": stopped,
            "step": "work/1", "anew": 0})
    }

    fn first(c: &Connection) -> Value {
        db::one(c, "SELECT * FROM turn_line WHERE task_id = 1", [])
            .unwrap()
            .unwrap_or(Value::Null)
    }

    /// The person's own turn that was cut is of no step until the item ends, and goes on after what a step waits with.
    #[test]
    fn the_persons_cut_turn_comes_up_after_the_steps_and_ends_with_the_item() {
        let c = base();
        let mut own = turn("the person's", 7, "limit");
        own["by"] = json!("person");
        put_behind_in(&c, 1, &own).unwrap();
        put_behind_in(&c, 1, &turn("the step's", 0, "")).unwrap();
        put_behind_in(&c, 1, &turn("the step's, cut", 8, "pause")).unwrap();
        for next in ["the step's, cut", "the step's", "the person's"] {
            assert!(come_up_in(&c, 1).unwrap());
            assert_eq!(first(&c)["prompt"], next);
            db::exec(&c, "DELETE FROM turn_line", []).unwrap();
        }
        let ends = json!({"final": true});
        assert!(!is_left(&own, "end/1", &Value::Null) && is_left(&own, "end/1", &ends));
        assert!(is_left(&turn("a", 0, ""), "next/1", &Value::Null));
        // One that never began goes with no step, as before.
        let held = json!({"by": "person", "held": 1, "chain": 0, "extra": "{\"step\":\"work/1\"}"});
        assert_eq!(step_of_cut(&held), "");
    }

    #[test]
    fn a_stopped_turn_comes_up_first_and_each_whole_and_once() {
        let c = base();
        put_behind_in(&c, 1, &turn("the step's", 0, "")).unwrap();
        put_behind_in(&c, 1, &turn("stopped", 7, "pause")).unwrap();
        assert!(come_up_in(&c, 1).unwrap());
        let row = first(&c);
        assert_eq!(
            (&row["prompt"], &row["stopped"], &row["anew"]),
            (&json!("stopped"), &json!(7), &json!(1))
        );
        // Its place is taken: the other waits on.
        assert!(!come_up_in(&c, 1).unwrap());
        db::exec(&c, "DELETE FROM turn_line", []).unwrap();
        assert!(come_up_in(&c, 1).unwrap());
        assert_eq!(first(&c)["prompt"], "the step's");
        assert_eq!(first(&c)["pos"], 5);
        db::exec(&c, "DELETE FROM turn_line", []).unwrap();
        assert!(!come_up_in(&c, 1).unwrap(), "each once");
    }

    #[test]
    fn a_newer_start_of_the_step_takes_the_place_of_one_that_never_began_and_of_no_other() {
        let c = base();
        let mut ask = turn("combine", 0, "");
        ask["extra"] = json!(r#"{"ask":"combine"}"#);
        put_behind_in(&c, 1, &turn("stopped", 7, "pause")).unwrap();
        put_behind_in(&c, 1, &ask).unwrap();
        put_behind_in(&c, 1, &turn("old", 0, "")).unwrap();
        put_behind_in(&c, 2, &turn("another task's", 0, "")).unwrap();
        put_behind_in(&c, 1, &turn("new", 0, "")).unwrap();
        let left = db::rows(
            &c,
            "SELECT json_extract(turn, '$.prompt') AS p FROM turn_behind ORDER BY id",
            [],
        )
        .unwrap();
        let left: Vec<&str> = left.iter().filter_map(|r| r["p"].as_str()).collect();
        assert_eq!(left, ["stopped", "combine", "another task's", "new"]);
    }

    /// The item is in its step `work` for the second time.
    #[test]
    fn a_cut_turn_is_dropped_only_where_a_step_made_it_that_the_item_is_not_in() {
        let dir = testdir::TestDir::new("wr", "drop-cut");
        let e = crate::engine::tests::engine_in(&dir, "");
        let do_it = |sql: &str, with: &[&str]| {
            e.db(|c| db::exec(c, sql, rusqlite::params_from_iter(with)))
                .unwrap()
        };
        do_it("INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, workflow, step, visits, note) \
               VALUES (1, 1, 'a', 'p', 'idle', 1, 'mine', 'work', '{\"work\":2}', 'goes on')", &[]);
        let row = |by: &str, extra: &str| {
            do_it("DELETE FROM resume_after_limit", &[]);
            do_it("INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, by, extra) \
                   VALUES (1, 1, 99, 1, 'p', ?1, ?2)", &[by, extra]);
        };
        let left = || {
            e.db(|c| db::one(c, "SELECT extra FROM resume_after_limit", []))
                .unwrap()
                .map(|r| r["extra"].as_str().unwrap_or("").to_string())
        };
        let flow = "workflow:default/mine";
        for (by, extra) in [
            (flow, r#"{"step":"work/2"}"#),
            (flow, r#"{"step":"work/1"}"#),
            (flow, "{}"),
            (flow, ""),
            ("person", r#"{"step":"plan/1"}"#),
            ("workroom", r#"{"step":"plan/1"}"#),
            ("workroom", r#"{"ask":"combine"}"#),
            // An older Workroom kept it whole, with what the person said in it.
            (flow, r#"{"step":"plan/1","whole":true}"#),
        ] {
            row(by, extra);
            assert!(!e.drop_cut(1, false), "{by} {extra}");
            assert_eq!(left().as_deref(), Some(extra));
        }
        assert_eq!(e.row("tasks", 1).unwrap()["note"], "goes on");
        for extra in [
            r#"{"step":"plan/1"}"#,
            r#"{"step":"plan/1","whole":true,"said":null}"#,
        ] {
            row(flow, extra);
            assert!(e.drop_cut(1, false), "{extra}");
            assert_eq!(left(), None);
        }
        assert_eq!(e.row("tasks", 1).unwrap()["note"], "");
        // For the line, one of an earlier visit goes too.
        row(flow, r#"{"step":"work/1"}"#);
        assert!(e.drop_cut(1, true));
        // Behind something Workroom asks for, it alone goes; and the person's words that it carried are the item's again.
        let behind = json!({"by": flow, "extra": r#"{"step":"plan/1","whole":true,"said":["be quick",{}]}"#});
        row(
            "workroom",
            &json!({"ask": "combine", "behind": behind}).to_string(),
        );
        assert!(e.drop_cut(1, false));
        assert_eq!(left().as_deref(), Some(r#"{"ask":"combine"}"#));
        let said = e.db(|c| actions::take_said_before(c, 1)).unwrap();
        assert_eq!(said.map(|s| s.0).as_deref(), Some("be quick"));
    }
}
