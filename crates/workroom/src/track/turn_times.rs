//! Shared timing helpers for turns and checks: finding Workroom restarts in the record, stopping cut runs at the
//! stop time instead of the next start, clipping waits for a person's answer, and summing covered spans.

use std::path::Path;

use rusqlite::{params, Connection};
use serde_json::Value;

use super::err;

/// An end of Workroom and the start after it. No turn or check goes through one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Down {
    pub stop: i64,
    pub start: i64,
}

/// Pair up restarts from `(action, ts)` entries in record order. `workroom.restart_off` cancels a pending restart;
/// a start with no preceding `workroom.restart` keeps `stop: 0`, resolved via [`last_event_before`].
pub fn downs_of<'a>(events: impl IntoIterator<Item = (&'a str, i64)>) -> Vec<Down> {
    let (mut asked, mut downs) = (None, Vec::new());
    for (action, ts) in events {
        match action {
            "workroom.restart" => asked = Some(ts),
            "workroom.restart_off" => asked = None,
            "workroom.start" => downs.push(Down {
                stop: asked.take().unwrap_or(0),
                start: ts,
            }),
            _ => {}
        }
    }
    downs
}

/// Read the restarts from the record file line by line under its shared lock.
pub fn record_downs(record: &Path) -> Result<Vec<Down>, String> {
    if !record.exists() {
        return Ok(Vec::new());
    }
    let _lock = ledger::record::read_lock(record);
    let mut events: Vec<(&'static str, i64)> = Vec::new();
    ledger::record::each_line(record, &mut |line| {
        if !line.contains("\"workroom.") {
            return;
        }
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let ts = e["ts"].as_i64().unwrap_or(0);
        let action = match e["action"].as_str() {
            Some("workroom.restart") => "workroom.restart",
            Some("workroom.restart_off") => "workroom.restart_off",
            Some("workroom.start") => "workroom.start",
            _ => return,
        };
        events.push((action, ts));
    })
    .map_err(|e| format!("the record cannot be read: {e}"))?;
    Ok(downs_of(events))
}

/// The last event recorded for `task_id` strictly before `before_ts`, or 0 when there is none.
pub fn last_event_before(c: &Connection, task_id: i64, before_ts: i64) -> Result<i64, String> {
    c.prepare_cached("SELECT COALESCE(MAX(ts), 0) FROM events WHERE task_id = ?1 AND ts < ?2")
        .and_then(|mut st| st.query_row(params![task_id, before_ts], |r| r.get(0)))
        .map_err(err)
}

/// The end of Workroom that cut a turn or check: it began before `start` and had not ended before `start`.
pub fn cut_by(started: i64, ended: i64, downs: &[Down]) -> Option<Down> {
    downs
        .iter()
        .copied()
        .find(|d| started < d.start && (ended == 0 || ended >= d.start))
}

/// Start and end of a turn or check, clamped to `now`. Running with no end goes until `now`; stopped with no end is 0 s.
pub fn bounds(started: i64, ended: i64, running: bool, now: i64) -> (i64, i64) {
    let from = started.min(now);
    let to = match ended {
        0 if running => now,
        0 => from,
        e => e,
    };
    (from, to.clamp(from, now))
}

/// Start and end of a turn or check, clamped to `now`, stopping at the end of Workroom that cut it when known.
pub fn turn_bounds(
    started: i64,
    ended: i64,
    running: bool,
    now: i64,
    downs: &[Down],
    last_event: impl FnOnce(i64) -> Result<i64, String>,
) -> Result<(i64, i64), String> {
    match cut_by(started, ended, downs) {
        Some(d) => {
            let from = started.min(now);
            let stop = if d.stop > 0 {
                d.stop
            } else {
                last_event(d.start)?
            };
            Ok((from, stop.clamp(from, now)))
        }
        None => Ok(bounds(started, ended, running, now)),
    }
}

/// Waits of a turn or check, ended at `to` when still open (`answered_ts == 0`) or past `to`.
pub fn clip_still(to: i64, still: &[(i64, i64)]) -> Vec<(i64, i64)> {
    still
        .iter()
        .map(|&(a, b)| (a, if b == 0 { to } else { b.min(to) }))
        .collect()
}

/// Total length covered by possibly overlapping half-open `[from, to)` spans.
pub fn covered(mut spans: Vec<(i64, i64)>) -> i64 {
    spans.sort_unstable();
    let (mut sum, mut until) = (0, i64::MIN);
    for (from, to) in spans {
        sum += (to - from.max(until)).max(0);
        until = until.max(to);
    }
    sum
}

/// Seconds a turn worked in `[from, to)`, leaving out the times it stood waiting for a person's answer (`still`).
pub fn working_seconds(from: i64, to: i64, still: &[(i64, i64)]) -> i64 {
    if to <= from {
        return 0;
    }
    let busy: Vec<(i64, i64)> = clip_still(to, still)
        .into_iter()
        .map(|(a, b)| (a.max(from), b.min(to)))
        .filter(|&(a, b)| b > a)
        .collect();
    (to - from - covered(busy)).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn record_downs_handles_restart_cancel_and_crash() {
        let dir = std::env::temp_dir().join(format!("wr-tt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rec = dir.join("record.jsonl");
        let lines = [
            r#"{"ts":100,"action":"workroom.restart"}"#,
            r#"{"ts":120,"action":"workroom.start"}"#,
            r#"{"ts":200,"action":"workroom.restart"}"#,
            r#"{"ts":210,"action":"workroom.restart_off"}"#,
            r#"{"ts":300,"action":"workroom.start"}"#,
        ]
        .join("\n");
        std::fs::write(&rec, format!("{lines}\n")).unwrap();
        let downs = record_downs(&rec).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            downs,
            vec![
                Down {
                    stop: 100,
                    start: 120
                },
                Down {
                    stop: 0,
                    start: 300
                }
            ]
        );
    }

    #[test]
    fn turn_bounds_falls_back_to_last_event_and_working_seconds_excludes_waits() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        c.execute(
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (240, 1, 1, 'note', '{}')",
            [],
        )
        .unwrap();
        let downs = [Down {
            stop: 0,
            start: 300,
        }];
        assert_eq!(
            turn_bounds(200, 300, false, 400, &downs, |s| last_event_before(
                &c, 1, s
            ))
            .unwrap(),
            (200, 240)
        );
        assert_eq!(
            working_seconds(10, 110, &[(20, 40), (30, 50), (100, 0)]),
            60
        );
        assert_eq!(working_seconds(10, 110, &[(0, 15), (105, 130)]), 90);
        assert_eq!(covered(vec![(1, 5), (3, 8), (10, 12)]), 9);
        assert_eq!(bounds(10, 0, true, 50), (10, 50));
        assert_eq!(bounds(10, 0, false, 50), (10, 10));
    }
}
