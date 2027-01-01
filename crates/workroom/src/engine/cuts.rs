//! How often the end of a Workroom has cut a turn, and which of those ends say something about the turn itself.
//!
//! A turn that a stop cut starts again by itself (`recover.rs`), as a new turn of its conversation. So a long piece of
//! work that is cut again and again is a row of turns that all ended `interrupted`. Two rules read that row:
//!
//! - **Only an end nobody asked for counts against the turn.** A crash, a kill or a power cut may be the turn's own
//!   doing, so the third in a row leaves it to the person ([`MOST_CUTS_IN_A_ROW`]). An end that Workroom knew of
//!   beforehand wrote its reason on each turn it cut (`turns.cut_why`): a restart that was asked for (`restart.rs`), or
//!   the system's word to stop (`stopping.rs`). It says nothing about the turn: it neither counts, nor begins the
//!   count again.
//! - **How often a turn was cut before is said** where a restart waits (`restart.rs`), so that a person who is about to
//!   cut it once more knows.

use super::*;

/// How many turns of one conversation in a row an end nobody asked for may cut before the last is left to the person.
pub const MOST_CUTS_IN_A_ROW: i64 = 3;

/// The cuts in a row that led up to a turn, or to the end of one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cuts {
    /// All of them.
    pub all: i64,
    /// Those with no reason written: nobody asked for that end.
    pub unasked: i64,
}

/// "once", "twice", "5 times".
pub fn times(n: i64) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// The unbroken row of cut turns of the session that ends with the turn `last` (that turn included, when it was cut).
fn row_of(c: &Connection, sid: i64, last: i64) -> Result<Cuts, String> {
    let row = db::one(
        c,
        // A turn that the pause of its agent stopped (`agent_stop.rs`) is passed over: it says nothing of the turn either.
        "SELECT COUNT(*) AS cut, COALESCE(SUM(cut_why = ''), 0) AS unasked FROM turns \
         WHERE session_id = ?1 AND id <= ?2 AND ended_kind != 'pause' AND id > COALESCE(\
           (SELECT MAX(id) FROM turns WHERE session_id = ?1 AND id <= ?2 AND state != 'interrupted' \
            AND ended_kind != 'pause'), 0)",
        params![sid, last],
    )?;
    Ok(row.map_or(Cuts::default(), |r| Cuts {
        all: r["cut"].as_i64().unwrap_or(0),
        unasked: r["unasked"].as_i64().unwrap_or(0),
    }))
}

impl Engine {
    /// The cuts in a row up to and with the turn `turn`, which was just cut.
    pub(super) fn cuts_with(&self, sid: i64, turn: i64) -> Cuts {
        self.db(|c| row_of(c, sid, turn)).unwrap_or_default()
    }

    /// The cuts in a row that led to the turn `turn`, which runs.
    pub(super) fn cuts_before(&self, sid: i64, turn: i64) -> Cuts {
        self.db(|c| row_of(c, sid, turn - 1)).unwrap_or_default()
    }

    /// The cuts in a row up to and with the task's last turn: what a turn that starts now goes on with.
    pub(super) fn cuts_of_task(&self, task_id: i64) -> Cuts {
        self.db(|c| {
            let last = db::one(
                c,
                "SELECT t.session_id, MAX(t.id) AS turn FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author'",
                params![task_id],
            )?;
            let last = last.unwrap_or(Value::Null);
            match (last["session_id"].as_i64(), last["turn"].as_i64()) {
                (Some(sid), Some(turn)) => row_of(c, sid, turn),
                _ => Ok(Cuts::default()),
            }
        })
        .unwrap_or_default()
    }

    /// Workroom is about to end and knows why: each turn that runs, and each command of a workflow,
    /// keeps the reason, unless it has one. For a stop, which nothing takes back: where the turns can't be read, they
    /// are not marked, and the rest is done. A restart reads them first and refuses ([`Engine::cut_for_restart`]).
    pub(super) fn cut_on_purpose(&self, why: &str) {
        let back = self.brought_back_now();
        let running = self.running_turns().unwrap_or_default();
        self.cut_these(why, running, &back);
    }

    /// The tasks whose work the end before this one cut, and which is still being brought back. Asked before
    /// [`Engine::running_turns`]: one that is back by then runs no more.
    pub(super) fn brought_back_now(&self) -> Vec<i64> {
        lock(&self.bringing).keys().copied().collect()
    }

    /// The turns that run, in rows: `id`, `session_id`, `task_id`.
    pub(super) fn running_turns(&self) -> R<Vec<Value>> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT t.id, t.session_id, s.task_id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running'",
                [],
            )
        })
    }

    /// Each of the turns `running`, and each command of a workflow, keeps why it is cut. Gives the turns that are cut:
    /// not one that has ended since it was read, and not one of the tasks `back`, which keeps the reason of the end
    /// before this one, or that there was none.
    pub(super) fn cut_these(&self, why: &str, mut running: Vec<Value>, back: &[i64]) -> Vec<Value> {
        running.retain(|r| !back.contains(&r["task_id"].as_i64().unwrap_or(0)));
        running.retain(|r| {
            let marked = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET cut_why = CASE cut_why WHEN '' THEN ?1 ELSE cut_why END WHERE id = ?2 AND state = 'running'",
                    params![why, r["id"].as_i64()],
                )
            });
            // One that can't be marked still runs, for all that is known.
            !matches!(marked, Ok(0))
        });
        self.commands_cut_on_purpose(why, back);
        running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session whose turns ended so, in order: `i` cut with no reason, `p` cut on purpose, `d` done, `a` stopped as its
    /// agent was paused.
    fn cuts(turns: &str) -> Cuts {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE turns (id INTEGER PRIMARY KEY, session_id INTEGER, state TEXT, cut_why TEXT, ended_kind TEXT);
             INSERT INTO turns VALUES (100, 2, 'done', '', '');",
        )
        .unwrap();
        for (i, t) in turns.chars().enumerate() {
            let state = match t {
                'd' => "done",
                'a' => "stopped",
                _ => "interrupted",
            };
            let why = if t == 'p' { "to update it" } else { "" };
            let kind = if t == 'a' { "pause" } else { "" };
            c.execute(
                "INSERT INTO turns VALUES (?1, 1, ?2, ?3, ?4)",
                params![i as i64 + 1, state, why, kind],
            )
            .unwrap();
        }
        row_of(&c, 1, turns.len() as i64).unwrap()
    }

    #[test]
    fn only_the_unbroken_row_counts_and_a_cut_on_purpose_neither_counts_nor_ends_it() {
        let of = |all, unasked| Cuts { all, unasked };
        assert_eq!(cuts(""), of(0, 0));
        assert_eq!(cuts("iiid"), of(0, 0));
        assert_eq!(cuts("iidi"), of(1, 1));
        assert_eq!(cuts("dpppp"), of(4, 0));
        assert_eq!(cuts("ipipi"), of(5, 3));
        // Nor does one that the pause of its agent stopped.
        assert_eq!(cuts("iai"), of(2, 2));
        assert_eq!(cuts("diiaa"), of(2, 2));
    }

    #[test]
    fn how_often_is_said_in_words() {
        assert_eq!([times(1), times(2), times(7)], ["once", "twice", "7 times"]);
    }
}
