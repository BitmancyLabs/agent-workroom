//! What a turn uses, counted while it runs (`budgets::Count` works it out). Claude Code is asked for its running total
//! (`get_session_cost`, a control request that calls no model and asks the account's service nothing) as the turn
//! begins, and again as calls go by; an ACP agent says its cost by itself. Each time the turn's row of the meter is
//! brought up to date, so a turn that is cut, by a stop, a restart or a crash, has its use up to its last call but the
//! one that was under way.

use super::*;
use crate::budgets::Total;
use std::time::Instant;

/// How often a working program is asked at most, and how long after its last message it is asked once more: a message
/// comes just before the program adds up what it cost.
const ASK_EVERY: Duration = Duration::from_secs(1);

/// When a turn's program is asked for its total.
#[derive(Debug, Default)]
pub(in crate::engine) struct Asking {
    /// Messages went by at this time, the newest; none since the last ask that came well after them.
    heard: Option<Instant>,
    asked: Option<Instant>,
    /// Asked, and not answered yet.
    waits: bool,
    /// The program does not know the question.
    off: bool,
    /// It answered the question of the turn's start, if only that it does not know it.
    pub(super) answered: bool,
    /// What is read now a program kept ready said before it read this turn's messages: it is shown, but is no answer to
    /// this prompt and no use of this turn. So it is until the question of the turn's start, which goes ahead of the
    /// prompt, is answered, by a program that answered it the last time.
    pub(super) early: bool,
}

impl Asking {
    fn heard(&mut self, now: Instant) {
        self.heard = Some(now);
        self.asked.get_or_insert(now);
    }

    /// Whether to ask now; if so, it counts as asked.
    fn due(&mut self, now: Instant) -> bool {
        let (Some(heard), Some(asked)) = (self.heard, self.asked) else {
            return false;
        };
        if self.off || self.waits || now.duration_since(asked) < ASK_EVERY {
            return false;
        }
        if now.duration_since(heard) >= ASK_EVERY {
            self.heard = None;
        }
        self.asked = Some(now);
        self.waits = true;
        true
    }
}

/// The ids of the questions. They name their turn: in a program kept ready, a late answer to an earlier turn's is not
/// taken for this one's.
fn ask_id(turn_id: i64, start: bool) -> String {
    format!(
        "workroom-total-{turn_id}{}",
        if start { "-start" } else { "" }
    )
}

fn question(turn_id: i64, start: bool) -> Value {
    json!({"type": "control_request", "request_id": ask_id(turn_id, start), "request": {"subtype": "get_session_cost"}})
}

impl Engine {
    /// What was read until now is of before the turn's prompt ([`Asking::early`]): nothing of it is the turn's.
    pub(super) fn early_over(end: &mut TurnEnd) {
        end.parts = Parts::default();
        end.said.clear();
        end.limit = None;
    }

    /// The question that goes ahead of a turn's prompt.
    pub(super) fn total_first(ctx: &TurnCtx) -> Value {
        question(ctx.turn_id, true)
    }

    /// Ask Claude Code for its total, when messages went by since it was last asked.
    pub(super) fn total_again(&self, live: &Live, ctx: &TurnCtx, end: &mut TurnEnd) {
        if end.asking.due(Instant::now()) {
            // A program whose input is closed is ending: what it said last stands.
            let _ = self.send(live, ctx, &question(ctx.turn_id, false));
        }
    }

    /// Its answer. False when the message answers something else.
    pub(super) fn on_total(&self, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) -> bool {
        let answer = &v["response"];
        let id = answer["request_id"].as_str().unwrap_or("");
        if !id.starts_with("workroom-total-") {
            return false;
        }
        let start = id == ask_id(ctx.turn_id, true);
        if !start && id != ask_id(ctx.turn_id, false) {
            return true;
        }
        if start {
            end.asking.answered = true;
            if std::mem::take(&mut end.asking.early) {
                Self::early_over(end);
            }
        }
        let said = Total::of_words(answer["response"]["text"].as_str().unwrap_or(""));
        match said {
            Some(said) if start => end.count.starts_at(said),
            Some(said) => {
                end.asking.waits = false;
                end.count.stands_at_about(said);
                self.used_so_far(ctx, end);
            }
            // An older version, or words Workroom cannot read.
            None => end.asking.off = true,
        }
        true
    }

    /// A message of the model's, a helper agent's too.
    pub(super) fn call_went_by(&self, ctx: &TurnCtx, message: &Value, end: &mut TurnEnd) {
        // The program's total has it, which is counted from the last turn's end.
        if end.asking.early {
            return;
        }
        end.asking.heard(Instant::now());
        let id = message["id"].as_str().unwrap_or("");
        if end.count.call(id, &message["usage"]) {
            self.used_so_far(ctx, end);
        }
    }

    /// The turn's answer said its exact total: nothing more is asked until more goes by.
    pub(super) fn total_said(end: &mut TurnEnd) {
        end.asking.heard = None;
    }

    /// Bring the running turn's row of the meter up to date.
    pub(in crate::engine) fn used_so_far(&self, ctx: &TurnCtx, end: &TurnEnd) {
        let reported = super::super::budgets::reported_of(ctx, end);
        if reported.cost_usd.is_none() && reported.tokens.is_none() {
            return;
        }
        let kept = self.db(|c| {
            crate::budgets::meter_so_far(c, ctx.turn_id, ctx.sid, &reported)?;
            // Where the conversation's total stands, for its next turn, should this one be cut.
            if let Some(total) = end.count.to_keep() {
                db::exec(
                    c,
                    "UPDATE sessions SET agent_cost = ?1 WHERE id = ?2",
                    params![total.text(), ctx.sid],
                )?;
            }
            Ok(())
        });
        if let Err(e) = kept {
            eprintln!(
                "workroom: what turn {} used so far is not in the meter: {}",
                ctx.turn_id, e.text
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_asked_as_calls_go_by_and_once_more_after_the_last() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut a = Asking::default();
        assert!(!a.due(at(5000)), "nothing went by");
        a.heard(at(0));
        assert!(!a.due(at(500)), "a quick turn is not asked");
        a.heard(at(900));
        assert!(a.due(at(1000)));
        assert!(!a.due(at(2500)), "it has not answered yet");
        a.waits = false;
        // The last message came 0.1 s before it was asked: it may not have been counted, so once more.
        assert!(a.due(at(2600)));
        a.waits = false;
        assert!(!a.due(at(9000)), "and then not until more goes by");
        a.heard(at(9100));
        assert!(a.due(at(9200)));
        a.waits = false;
        a.off = true;
        assert!(!a.due(at(20_000)));
    }
}
