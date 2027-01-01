//! What searches through an account used (`searches` in `HOME/workroom.db`): one row a search, beside the meter.
//!
//! A search that an account runs for an agent of another one uses that account's plan and is no turn of any agent. Its
//! row names the task that asked and the account that searched. A budget in money or tokens and the usage count it with
//! the turns ([`USED`]); what counts turns does not. Nothing writes a row yet: the search itself is still to come.

use super::*;

/// The turns of the meter and the searches as one table, for what adds up both: `search` is 1 for a search, and `n` the
/// number of the turn or of the search.
pub(super) const USED: &str = "(SELECT 0 AS search, turn_id AS n, started_ts, state, task_id, project_id, org, \
       account, workflow, model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, no_cost, \
       no_tokens FROM meter \
     UNION ALL SELECT 1, id, started_ts, state, task_id, project_id, org, account, workflow, model, input_tokens, \
       output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, no_cost, no_tokens FROM searches)";

/// Why a search that was cut has no number.
pub const SEARCH_CUT: &str =
    "the search was cut off (Workroom was stopped) before its program had said what it used";

/// Why a search that ended has no number, where nothing else was said of it.
const NOT_SAID: &str = "its program did not say what the search used";

/// A search starts: its row, with nothing reported yet, and its number. `of` is the turn that asks, with the account
/// that searches in place of its own.
#[cfg_attr(not(test), expect(dead_code, reason = "the search comes next"))]
pub fn search_start(
    conn: &Connection,
    of: &Turn,
    project_id: i64,
    now: i64,
) -> Result<i64, String> {
    db::exec(
        conn,
        "INSERT INTO searches (started_ts, task_id, project_id, org, account, workflow) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![now, of.task_id, project_id, of.org, of.account, of.workflow],
    )?;
    Ok(conn.last_insert_rowid())
}

/// What a search that still runs has used until now, so that one cut at any moment has it.
#[cfg_attr(not(test), expect(dead_code, reason = "the search comes next"))]
pub fn search_so_far(conn: &Connection, id: i64, r: &Reported) -> Result<(), String> {
    write(conn, id, "running", r, 0)
}

/// A search has ended: what its program reported, and why it did not where it did not. One whose program never started
/// ends as [`NOT_STARTED`], and used nothing.
#[cfg_attr(not(test), expect(dead_code, reason = "the search comes next"))]
pub fn search_end(
    conn: &Connection,
    id: i64,
    state: &str,
    r: &Reported,
    now: i64,
) -> Result<(), String> {
    write(conn, id, state, r, now)
}

#[cfg_attr(not(test), expect(dead_code, reason = "the search comes next"))]
fn write(conn: &Connection, id: i64, state: &str, r: &Reported, now: i64) -> Result<(), String> {
    let t = r.tokens.map(Tokens::held);
    // A number that is there needs no reason, and one that is missing at the end is never without.
    let why = |known: bool, said: &str| match (known, said) {
        (true, _) => String::new(),
        (false, "") if state != "running" => NOT_SAID.to_string(),
        (false, said) => said.to_string(),
    };
    db::exec(
        conn,
        "UPDATE searches SET state = ?1, ended_ts = ?2, model = ?3, input_tokens = ?4, output_tokens = ?5, \
           cache_read_tokens = ?6, cache_write_tokens = ?7, cost_usd = ?8, no_cost = ?9, no_tokens = ?10 \
         WHERE id = ?11 AND state = 'running'",
        params![
            state,
            now,
            r.model,
            t.map(|t| t.input),
            t.map(|t| t.output),
            t.map(|t| t.cache_read),
            t.map(|t| t.cache_write),
            r.cost_usd,
            why(r.cost_usd.is_some(), &r.no_cost),
            why(t.is_some(), &r.no_tokens),
            id
        ],
    )
    .map(|_| ())
}

/// The searches that were running when the last Workroom ended: each keeps what was counted until then, and says of what
/// was not why. No search goes on after a start.
pub(super) fn searches_cut(conn: &Connection, now: i64) -> Result<(), String> {
    db::exec(
        conn,
        "UPDATE searches SET state = 'interrupted', ended_ts = ?1, \
           no_cost = CASE WHEN cost_usd IS NOT NULL THEN '' WHEN no_cost != '' THEN no_cost ELSE ?2 END, \
           no_tokens = CASE WHEN input_tokens IS NOT NULL THEN '' WHEN no_tokens != '' THEN no_tokens ELSE ?2 END \
         WHERE state = 'running'",
        params![now, SEARCH_CUT],
    )
    .map(|_| ())
}
