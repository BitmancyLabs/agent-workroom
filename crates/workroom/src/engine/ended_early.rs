//! A turn that its step has no need of any more: the project's check beside it (`actions/beside.rs`) said a word that
//! settles where the item goes (`stop_rest_on`), so Workroom ends the turn and the item goes on.
//!
//! The end is the one a person's Stop makes, and the turn's row says "stopped" as after that; its outcome says why
//! ([`ENDED_EARLY`]), and what follows the turn is the check's word. A person who presses Stop meanwhile goes first: the
//! turn is then theirs to have stopped, and the item stays.
//!
//! Area: Turns.

use super::actions::ENDED_EARLY;
use super::*;

/// Was this turn, a row of `turns`, ended because its step had no need of it?
pub(super) fn is_so(turn: &Value) -> bool {
    turn["outcome"]
        .as_str()
        .is_some_and(|o| o.starts_with(ENDED_EARLY))
}

impl Engine {
    /// The check of an item has ended: where its word settles the step the item is in, the agent at work beside it is
    /// stopped. Then the item is looked at, which may wait for that check, or stand in the line of finished work with it.
    pub(super) fn check_has_ended(self: &Arc<Self>, task_id: i64) {
        if self.settled_by_check(task_id).is_some() {
            // A start that is under way comes to its end first: then there is a turn to end, or one that waits in line.
            drop(self.starting.of(task_id));
            if let Some(claim) = self.flow_claim_wait(task_id) {
                if let Some(said) = self.settled_by_check(task_id) {
                    self.end_early(task_id, &said);
                }
                self.flow_done(claim);
            }
        }
        self.flow_check_look(task_id);
        self.check_failed_at_finish(task_id);
    }

    /// End the turn of the step's agent, or take it out of the line it waits in. The caller holds the item, so what
    /// follows the turn's end comes after this. A turn that is somewhere else (it waits for its account's limit, or for
    /// Workroom to restart) is left, and the item then goes on once it has ended, as with no such word. `said`: which
    /// check, and how it ended.
    fn end_early(&self, task_id: i64, said: &str) {
        let running = {
            let _no_start = self.starting.of(task_id);
            let Ok(running) = self.running_session(task_id) else {
                return;
            };
            running
        };
        let Some(session) = running else {
            return self.leaves_line_early(task_id, said);
        };
        let sid = session["id"].as_i64().unwrap_or(0);
        let Some(live) = lock(&self.live).get(&sid).cloned() else {
            return;
        };
        // One that Workroom asked for itself is no turn of the step's.
        if self.asked_in(task_id, self.newest_turn(sid))["stays"] == json!(true) {
            if self.drop_behind(task_id, |t| t["how"] == "turn" && !turn_behind::is_ask(t)) {
                self.beside_never_began(task_id);
            }
            return;
        }
        self.end_turn(
            (task_id, sid, &live),
            Some(format!("{ENDED_EARLY}the {said}")),
            (
                &format!("The {said}, so the agent's turn was ended: this step does not wait for it then."),
                &format!("The {said}, so the agent is not started: this step does not wait for it then."),
            ),
        );
    }

    fn leaves_line_early(&self, task_id: i64, said: &str) {
        // Of two that wait, what Workroom asks for itself stays, and the step's own behind it goes.
        let behind = self.drop_behind(task_id, |t| t["how"] == "turn" && !turn_behind::is_ask(t));
        let stays = self.in_line_for_a_message(task_id) || behind && self.asks_now(task_id);
        if !behind && stays || !stays && !self.leave_line(task_id) && !behind {
            return;
        }
        let text =
            format!("The {said}, so the agent's turn, which waited in line, is not started.");
        let text = self.with_goes_along(task_id, text);
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text, "ended_early": true}),
        );
        self.beside_never_began(task_id);
        self.line_soon();
    }

    fn newest_turn(&self, sid: i64) -> i64 {
        self.db(|c| {
            db::one(
                c,
                "SELECT MAX(id) AS id FROM turns WHERE session_id = ?1",
                params![sid],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["id"].as_i64())
        .unwrap_or(0)
    }
}
