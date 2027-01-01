//! The meter: one row a turn, with what its program reported.

use super::*;

// ---------------------------------------------------------------------------------------------- the meter

/// What a program said one turn used. Each is none when it did not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reported {
    pub model: String,
    pub tokens: Option<Tokens>,
    pub cost_usd: Option<f64>,
    /// Why there is no cost, and why there are no tokens, in words; empty when there are.
    pub no_cost: String,
    pub no_tokens: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

/// More tokens than any turn has. A larger number is taken for this one: what a program says is only a number in a line,
/// and one that no sum can hold would stop every turn its budget counts.
const MOST_TOKENS: i64 = 1_000_000_000_000;

/// A count of tokens as a program said it; 0 when it said none.
pub fn count_of(v: &Value) -> i64 {
    match (v.as_i64(), v.is_u64()) {
        (Some(n), _) => n.clamp(0, MOST_TOKENS),
        (None, true) => MOST_TOKENS,
        (None, false) => 0,
    }
}

impl Tokens {
    /// From the `usage` of a result message of Claude Code. None when it has no `input_tokens`.
    pub fn of_claude(usage: &Value) -> Option<Tokens> {
        let n = |key: &str| count_of(&usage[key]);
        usage["input_tokens"].is_number().then(|| Tokens {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        })
    }

    /// From the `usage` of an ACP agent's answer to a prompt. Its field names say nothing of whether the tokens read
    /// from a cache are part of `inputTokens` (Copilot, Hermes) or stand beside it, nor whether the thinking is part
    /// of `outputTokens`; `totalTokens` tells. All 0 is a program that was told nothing by its model's service.
    pub fn of_acp(usage: &Value) -> Option<Tokens> {
        let n = |key: &str| count_of(&usage[key]);
        let (input, output) = (n("inputTokens"), n("outputTokens"));
        let (cache_read, cache_write) = (n("cachedReadTokens"), n("cachedWriteTokens"));
        let (cached, thought) = (cache_read + cache_write, n("thoughtTokens"));
        let beyond = n("totalTokens") - input - output;
        let beside = cached > input || (cached > 0 && [cached, cached + thought].contains(&beyond));
        let thought_beside = thought > 0 && beyond == thought + if beside { cached } else { 0 };
        let t = Tokens {
            input: if beside { input } else { input - cached },
            output: output + if thought_beside { thought } else { 0 },
            cache_read,
            cache_write,
        };
        (t.sum() > 0).then_some(t)
    }

    pub fn plus(self, more: Tokens) -> Tokens {
        Tokens {
            input: self.input.saturating_add(more.input),
            output: self.output.saturating_add(more.output),
            cache_read: self.cache_read.saturating_add(more.cache_read),
            cache_write: self.cache_write.saturating_add(more.cache_write),
        }
    }

    /// As a turn's row holds them: each no more than [`MOST_TOKENS`], so that the rows add up.
    pub fn held(self) -> Tokens {
        let most = MOST_TOKENS;
        Tokens {
            input: self.input.min(most),
            output: self.output.min(most),
            cache_read: self.cache_read.min(most),
            cache_write: self.cache_write.min(most),
        }
    }

    /// What is in these beyond `less`, which they cover ([`Tokens::covers`]).
    pub fn less(self, less: Tokens) -> Tokens {
        Tokens {
            input: self.input - less.input,
            output: self.output - less.output,
            cache_read: self.cache_read - less.cache_read,
            cache_write: self.cache_write - less.cache_write,
        }
    }

    /// Each count is at least that of `other`.
    pub fn covers(self, other: Tokens) -> bool {
        self.input >= other.input
            && self.output >= other.output
            && self.cache_read >= other.cache_read
            && self.cache_write >= other.cache_write
    }

    /// The larger of each count.
    pub fn most(self, other: Tokens) -> Tokens {
        Tokens {
            input: self.input.max(other.input),
            output: self.output.max(other.output),
            cache_read: self.cache_read.max(other.cache_read),
            cache_write: self.cache_write.max(other.cache_write),
        }
    }

    pub fn sum(self) -> i64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }
}

impl Reported {
    pub fn json(&self) -> Value {
        let t = self.tokens;
        json!({
            "model": self.model,
            "input_tokens": t.map(|t| t.input), "output_tokens": t.map(|t| t.output),
            "cache_read_tokens": t.map(|t| t.cache_read), "cache_write_tokens": t.map(|t| t.cache_write),
            "cost_usd": self.cost_usd, "no_cost": self.no_cost, "no_tokens": self.no_tokens,
        })
    }
}

/// A turn has started: its row, with nothing reported yet. `missing`: why no cost, and why no tokens, are expected of its
/// program, each empty when they are: what the row says if the turn is cut.
#[allow(clippy::too_many_arguments)]
pub fn meter_start(
    conn: &Connection,
    turn_id: i64,
    turn: &Turn,
    project_id: i64,
    kind: &str,
    step: &str,
    by: &str,
    missing: [&str; 2],
    now: i64,
) -> Result<(), String> {
    db::exec(
        conn,
        "INSERT OR REPLACE INTO meter (turn_id, started_ts, state, task_id, project_id, org, account, kind, workflow, step, by, \
           no_cost, no_tokens) VALUES (?1, ?2, 'running', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![turn_id, now, turn.task_id, project_id, turn.org, turn.account, kind, turn.workflow, step, by, missing[0], missing[1]],
    )
    .map(|_| ())
}

/// What a turn that still runs has used until now, so that a turn cut at any moment has it: its row of the meter,
/// and its cost on the turn and in its conversation's sum. A budget counts it from here on.
pub fn meter_so_far(
    conn: &Connection,
    turn_id: i64,
    session_id: i64,
    r: &Reported,
) -> Result<(), String> {
    let t = r.tokens;
    let tx = db::write_tx(conn)?;
    let n = db::exec(
        &tx,
        "UPDATE meter SET model = ?1, input_tokens = ?2, output_tokens = ?3, cache_read_tokens = ?4, \
           cache_write_tokens = ?5, cost_usd = ?6 WHERE turn_id = ?7 AND state = 'running'",
        params![
            r.model,
            t.map(|t| t.input),
            t.map(|t| t.output),
            t.map(|t| t.cache_read),
            t.map(|t| t.cache_write),
            r.cost_usd,
            turn_id
        ],
    )?;
    if n > 0 {
        turn_costs(&tx, turn_id, session_id, r.cost_usd)?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// A turn's cost as it is known now, on the turn and in its conversation's sum: what the turn had put there before is
/// taken back first, so it may be said any number of times.
pub fn turn_costs(
    conn: &Connection,
    turn_id: i64,
    session_id: i64,
    cost: Option<f64>,
) -> Result<(), String> {
    let cost = cost.unwrap_or(0.0);
    db::exec(
        conn,
        "UPDATE sessions SET cost_usd = MAX(0, cost_usd + ?1 - COALESCE((SELECT cost_usd FROM turns WHERE id = ?2), 0)) \
         WHERE id = ?3",
        params![cost, turn_id, session_id],
    )?;
    db::exec(
        conn,
        "UPDATE turns SET cost_usd = ?1 WHERE id = ?2",
        params![cost, turn_id],
    )
    .map(|_| ())
}

/// A turn has ended: what its program reported.
pub fn meter_end(
    conn: &Connection,
    turn_id: i64,
    state: &str,
    r: &Reported,
    now: i64,
) -> Result<(), String> {
    let t = r.tokens;
    db::exec(
        conn,
        "UPDATE meter SET state = ?1, ended_ts = ?2, model = ?3, input_tokens = ?4, output_tokens = ?5, \
           cache_read_tokens = ?6, cache_write_tokens = ?7, cost_usd = ?8, no_cost = ?9, no_tokens = ?10 WHERE turn_id = ?11",
        params![
            state,
            now,
            r.model,
            t.map(|t| t.input),
            t.map(|t| t.output),
            t.map(|t| t.cache_read),
            t.map(|t| t.cache_write),
            r.cost_usd,
            r.no_cost,
            r.no_tokens,
            turn_id
        ],
    )
    .map(|_| ())
}

/// Why a turn that was cut has no number: it was cut before its program had said any.
pub const NEVER_ENDED: &str =
    "the turn was cut off (Workroom was stopped, or the turn was given up) before its program had said what it used";

/// A turn that did not come to its end: its row keeps what was counted as it ran ([`meter_so_far`]), and says of what
/// was not counted why. So do the turn and its conversation, of its cost.
pub fn meter_cut(conn: &Connection, turn_id: i64, state: &str, now: i64) -> Result<(), String> {
    let tx = db::write_tx(conn)?;
    meter_cut_in(&tx, turn_id, state, now)?;
    tx.commit().map_err(|e| e.to_string())
}

/// The same, inside a transaction of the caller.
pub fn meter_cut_in(tx: &Connection, turn_id: i64, state: &str, now: i64) -> Result<(), String> {
    db::exec(
        tx,
        "UPDATE meter SET state = ?1, ended_ts = ?2, \
           no_cost = CASE WHEN cost_usd IS NOT NULL THEN '' WHEN no_cost != '' THEN no_cost ELSE ?3 END, \
           no_tokens = CASE WHEN input_tokens IS NOT NULL THEN '' WHEN no_tokens != '' THEN no_tokens ELSE ?3 END \
         WHERE turn_id = ?4 AND state = 'running'",
        params![state, now, NEVER_ENDED, turn_id],
    )?;
    let why = db::one(
        tx,
        "SELECT no_cost FROM meter WHERE turn_id = ?1",
        params![turn_id],
    )?
    .and_then(|r| r["no_cost"].as_str().map(str::to_string))
    .unwrap_or_default();
    if !why.is_empty() {
        db::exec(
            tx,
            "UPDATE turns SET no_cost = ?1 WHERE id = ?2",
            params![why, turn_id],
        )?;
        db::exec(
            tx,
            "UPDATE sessions SET no_cost = ?1 WHERE id = (SELECT session_id FROM turns WHERE id = ?2)",
            params![why, turn_id],
        )?;
    }
    Ok(())
}

/// The turns that were running when the last Workroom ended, and the searches.
pub fn meter_recover(conn: &Connection, now: i64) -> Result<(), String> {
    searches_cut(conn, now)?;
    for row in db::rows(
        conn,
        "SELECT turn_id FROM meter WHERE state = 'running'",
        [],
    )? {
        meter_cut(
            conn,
            row["turn_id"].as_i64().unwrap_or(0),
            "interrupted",
            now,
        )?;
    }
    Ok(())
}

/// What a turn's row holds, as the record's `usage` says it.
pub fn meter_of(conn: &Connection, turn_id: i64) -> Result<Reported, String> {
    let row = db::one(
        conn,
        "SELECT * FROM meter WHERE turn_id = ?1",
        params![turn_id],
    )?
    .unwrap_or_default();
    let text = |k: &str| row[k].as_str().unwrap_or("").to_string();
    let n = |k: &str| row[k].as_i64().unwrap_or(0);
    Ok(Reported {
        model: text("model"),
        tokens: row["input_tokens"].as_i64().map(|input| Tokens {
            input,
            output: n("output_tokens"),
            cache_read: n("cache_read_tokens"),
            cache_write: n("cache_write_tokens"),
        }),
        cost_usd: row["cost_usd"].as_f64(),
        no_cost: text("no_cost"),
        no_tokens: text("no_tokens"),
    })
}

/// What an account's last ended turn reported of a measure: `Ok(true)` it reported one, `Err(why)` it did not,
/// `Ok(false)` the account has no ended turn yet.
pub fn account_reported(
    conn: &Connection,
    account: &str,
    measure: Measure,
) -> Result<Result<bool, String>, String> {
    let Some(why) = why_column(measure) else {
        return Ok(Ok(true));
    };
    let last = db::one(
        conn,
        &format!(
            "SELECT {why} AS why FROM meter WHERE account = ?1 AND state NOT IN ('running', 'interrupted', '{NOT_STARTED}') \
             ORDER BY turn_id DESC LIMIT 1"
        ),
        params![account],
    )?;
    Ok(match last {
        None => Ok(false),
        Some(row) => match row["why"].as_str().unwrap_or("") {
            "" => Ok(true),
            why => Err(why.to_string()),
        },
    })
}
