//! What was allowed past a budget's limit, and which of its limits warned. Both belong to what the budget counted then,
//! and a budget can be made to count something else, on the page or in the settings file by hand: turns allowed past a
//! budget of one account in turns are none past the same budget once it counts an organization in tokens. So each says
//! what it was for, in `budget_marks`; made to count the first thing again, the budget has both again.

use super::*;

/// The turns allowed past budget ?1 in the period from ?2, for item ?3 (0: for no one item), that were allowed for what
/// it counts now (?4). One that does not say for what is from an earlier version, and holds until `keep_for` says it.
const ALLOWED: &str =
    "FROM budget_allowed a WHERE a.budget = ?1 AND a.period_start = ?2 AND a.item = ?3 \
     AND NOT EXISTS (SELECT 1 FROM budget_marks m WHERE m.budget = a.budget AND m.period_start = a.period_start \
                     AND m.kind = 'allowed-' || a.id AND m.key != ?4)";

/// What a budget counts, without its limit: a turn allowed past a limit is still allowed when that alone is changed.
fn counted(b: &Budget) -> String {
    format!(
        "{} {} {}",
        b.measure.word(),
        b.period.word(),
        b.scope.text()
    )
}

/// What a warning is kept under, `of` being what it was told for (an item, or nothing): once for each limit.
pub fn warned_key(b: &Budget, of: &str) -> String {
    format!("{of}/{} {}", b.limit, counted(b))
}

/// Turns allowed past the limit that are not used yet.
pub fn allowed_left(conn: &Connection, b: &Budget, start: i64, item: i64) -> Result<i64, String> {
    let row = db::one(
        conn,
        &format!("SELECT COALESCE(SUM(turns - used), 0) AS n {ALLOWED}"),
        params![b.id, start, item, counted(b)],
    )?;
    Ok(row.and_then(|r| r["n"].as_i64()).unwrap_or(0))
}

/// The row of `budget_allowed` that the next turn past the limit uses.
pub fn allowed_next(
    conn: &Connection,
    b: &Budget,
    start: i64,
    item: i64,
) -> Result<Option<i64>, String> {
    let row = db::one(
        conn,
        &format!("SELECT a.id {ALLOWED} AND a.used < a.turns ORDER BY a.id LIMIT 1"),
        params![b.id, start, item, counted(b)],
    )?;
    Ok(row.and_then(|r| r["id"].as_i64()))
}

/// Let so many more turns start past the limit in the period from `start`.
pub fn allow(
    conn: &Connection,
    b: &Budget,
    start: i64,
    item: i64,
    turns: i64,
    now: i64,
) -> Result<(), String> {
    db::exec(
        conn,
        "INSERT INTO budget_allowed (budget, period_start, item, turns, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![b.id, start, item, turns, now],
    )?;
    // A copy of the database that was put back has the marks and not the allowances, whose numbers then come again.
    db::exec(
        conn,
        "DELETE FROM budget_marks WHERE budget = ?1 AND kind = 'allowed-' || ?2",
        params![b.id, conn.last_insert_rowid()],
    )?;
    keep_for(conn, b)
}

/// What an earlier version kept of this budget does not say what it was for: it was for what the budget counts as it is
/// now. Asked before each turn it counts, and before the budget is changed.
pub fn keep_for(conn: &Connection, b: &Budget) -> Result<(), String> {
    db::exec(
        conn,
        "INSERT OR IGNORE INTO budget_marks (budget, period_start, kind, key, ts) \
         SELECT a.budget, a.period_start, 'allowed-' || a.id, ?2, a.ts FROM budget_allowed a WHERE a.budget = ?1 \
         AND NOT EXISTS (SELECT 1 FROM budget_marks m WHERE m.budget = a.budget AND m.period_start = a.period_start \
                         AND m.kind = 'allowed-' || a.id)",
        params![b.id, counted(b)],
    )?;
    db::exec(
        conn,
        "UPDATE OR REPLACE budget_marks SET key = key || ?2 WHERE budget = ?1 AND kind = 'warn' AND key NOT LIKE '%/%'",
        params![b.id, warned_key(b, "")],
    )?;
    Ok(())
}
