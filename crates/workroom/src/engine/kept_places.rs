//! Area: Checks.
//!
//! The places tasks have in the line for heavy commands, kept across a restart that was asked for.
//!
//! The line is in memory (`check_line.rs`), so a restart ended it: the turn that had waited longest asked again after
//! the start and stood behind whoever asked a moment sooner, with its wait to do once more. Seen on a busy install: four
//! of five turns a restart cut had stood in that line for 12 to 32 minutes, and lost their places.
//!
//! When the restart is made, the order of the line is written down ([`Engine::keep_places`]): one row of `upkeep`.
//! The next start reads it once and takes the row away ([`Engine::places_kept`]), and marks the places in the line
//! again, each for some minutes ([`check_line::KEPT_FOR`]): the task's next command of the same kind stands where
//! that one stood. A mark holds nobody back (`check_line.rs` says why). A row older than [`FRESH`] is of a restart that
//! did not come to a start in its time, and is not used. A stop nobody asked for writes nothing, so nothing is kept
//! after it.
//!
//! The commands that restart cut are written beside it, in a row of their own ([`Engine::keep_cut`]), each with how
//! long it had run, and read the same way ([`check_line::Lines::cut_before`]): the restart after waits longer for
//! one of them (`restart.rs`; `check_line.rs` says when one is forgotten).

use super::*;

/// How old the written order may be at a start: a restart takes seconds, one that also brings the database up to a
/// new version a little longer.
const FRESH: i64 = 10 * 60;
/// The rows of `upkeep`: the order of the line, and the commands the restart cut.
const PLACES: &str = "kept_places";
const CUT: &str = "cut_before";

impl Engine {
    /// The last moment before a restart: the order of the line for heavy commands is written down for the next start.
    /// Not being able to write it costs the places and nothing else.
    pub(super) fn keep_places(&self) {
        let order = self.check_line.order();
        let text = serde_json::to_string(&order).unwrap_or_default();
        self.write_for_start(PLACES, &text, order.len());
    }

    /// With it: the commands this restart cuts (`cut`, [`check_line::Lines::cut_now`]), so that the restart after it
    /// knows them. Not being able to write them costs that restart's longer wait and nothing else.
    pub(super) fn keep_cut(&self, cut: &[check_line::Cut]) {
        let text = serde_json::to_string(cut).unwrap_or_default();
        self.write_for_start(CUT, &text, cut.len());
    }

    fn write_for_start(&self, name: &str, text: &str, count: usize) {
        self.save_may_lose("the line for heavy commands over a restart", |c| {
            db::exec(
                c,
                "INSERT INTO upkeep (name, stage, lines, ts) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT(name) DO UPDATE SET stage = excluded.stage, lines = excluded.lines, ts = excluded.ts",
                params![name, text, count as i64, now()],
            )
            .map(|_| ())
        });
    }

    /// No restart is made after all: what was written for it is of no use to a later start. What this run knows of
    /// commands cut before it stays as it is in the line.
    pub(super) fn drop_kept_places(&self) {
        self.save_may_lose("that no restart is made after all", |c| {
            db::exec(
                c,
                "DELETE FROM upkeep WHERE name IN (?1, ?2)",
                params![PLACES, CUT],
            )
            .map(|_| ())
        });
    }

    /// The row written for this start under `name`, taken away as it is read.
    fn read_for_start(&self, name: &str) -> Option<Value> {
        let read = |c: &Connection| {
            let row = db::one(
                c,
                "SELECT stage, ts FROM upkeep WHERE name = ?1",
                params![name],
            )?;
            db::exec(c, "DELETE FROM upkeep WHERE name = ?1", params![name])?;
            Ok(row)
        };
        self.db(read).ok().flatten()
    }

    /// At a start, before anything asks for a place: the places written down by the restart that led here are put
    /// back into the line. Read once: the row is taken away, so a later start does not find it again.
    pub(super) fn places_kept(&self) {
        let at = now();
        if let Some(row) = self.read_for_start(CUT) {
            self.check_line.cut_before(written(&row, at));
        }
        let Some(row) = self.read_for_start(PLACES) else {
            return;
        };
        let places: Vec<check_line::Kept> = written(&row, at);
        if !places.is_empty() {
            self.check_line.keep(&places, check_line::KEPT_FOR);
        }
    }
}

/// What a row holds, in its order; nothing when it is too old at `now`, or cannot be read.
fn written<T: serde::de::DeserializeOwned>(row: &Value, now: i64) -> Vec<T> {
    let fresh = row["ts"]
        .as_i64()
        .is_some_and(|ts| (0..=FRESH).contains(&(now - ts)));
    row["stage"]
        .as_str()
        .filter(|_| fresh)
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_order_is_used_while_it_is_fresh_and_never_when_it_cannot_be_read() {
        let row = |stage: &str, ts: i64| json!({"stage": stage, "ts": ts});
        let places_of = |row: &Value, now: i64| written::<check_line::Kept>(row, now);
        let (check, setup) = ("The agent's check", "The project's setup");
        let two = r#"[[7,100,"The agent's check"],[3,140,"The project's setup"]]"#;
        let kept = vec![(7, 100, check.to_string()), (3, 140, setup.to_string())];
        assert_eq!(places_of(&row(two, 1000), 1005), kept);
        assert_eq!(places_of(&row(two, 1000), 1000 + FRESH), kept);
        // As it is written.
        assert_eq!(serde_json::to_string(&kept).unwrap(), two);
        // Of a restart that did not come to a start in its time, or written by a clock that was ahead.
        assert_eq!(places_of(&row(two, 1000), 1001 + FRESH), vec![]);
        assert_eq!(places_of(&row(two, 1000), 990), vec![]);
        assert_eq!(places_of(&row("not a list", 1000), 1005), vec![]);
        assert_eq!(places_of(&row("[[7,100]]", 1000), 1005), vec![]);
        assert_eq!(places_of(&row("[]", 1000), 1005), vec![]);
        assert_eq!(places_of(&json!({"ts": 1000}), 1005), vec![]);
        // The commands a restart cut are written and read the same way: the task, whose command, when, and for how
        // many seconds it had run.
        let cut: Vec<check_line::Cut> = vec![(7, check.to_string(), 990, 720)];
        let one = r#"[[7,"The agent's check",990,720]]"#;
        assert_eq!(serde_json::to_string(&cut).unwrap(), one);
        assert_eq!(written::<check_line::Cut>(&row(one, 1000), 1005), cut);
        assert!(written::<check_line::Cut>(&row(one, 1000), 1001 + FRESH).is_empty());
        assert!(written::<check_line::Cut>(&row(two, 1000), 1005).is_empty());
    }
}
