//! Which turn each call of a tool belongs to, and from when to when it ran: read from a task's events, for where one
//! task's time went (`engine/times_tools.rs`) and what the agents of many waited for ([`super::waits`]).

use std::collections::HashMap;

use agent::rules;
use rusqlite::{params, Connection};
use serde_json::Value;

use crate::db;

fn int(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or(0)
}

/// A turn as the list has it: it ends where its last line does.
pub struct Turn {
    pub id: i64,
    pub session: i64,
    pub from: i64,
    pub to: i64,
}

/// One use of a tool, no longer than its turn.
pub struct Call {
    pub from: i64,
    pub to: i64,
    pub back: bool,
    pub tool: String,
    /// The run of a check it waits for (Workroom's `wait_for`).
    pub waits: Option<i64>,
    /// The run its answer named (Workroom's `run_check`).
    pub gave: Option<i64>,
    /// The whole event, read only for the one that is told.
    pub data: String,
}

/// The name of a tool of Workroom's own, as every agent program has it; Antigravity CLI says "MCP Tool run_check".
pub fn own(tool: &str) -> Option<&str> {
    tool.strip_prefix(rules::WORKROOM_TOOLS)
        .or_else(|| tool.strip_prefix("MCP Tool "))
}

/// The calls of each of `turns`, None for one with no event at all. `events`: the task's calls and answers in their
/// order; `seen`: the seconds in which its sessions have events, and the turn where the event names it.
pub fn by_turn(turns: &[Turn], events: &[Value], seen: &[Value]) -> Vec<Option<Vec<Call>>> {
    let mut begun: HashMap<i64, i64> = HashMap::new();
    // The first of each: a message sent while the turn runs is a prompt of it too.
    for e in seen.iter().filter(|e| !e["turn"].is_null()) {
        let first = begun.entry(int(e, "turn")).or_insert(i64::MAX);
        *first = int(e, "id").min(*first);
    }
    // Of two turns that share a second, the later one has what comes after its prompt.
    let turn_of = |e: &Value| {
        let (id, ts, session) = (int(e, "id"), int(e, "ts"), int(e, "session_id"));
        let on = |t: &Turn| t.session == session && (t.from..=t.to).contains(&ts);
        let after = |t: &Turn| begun.get(&t.id).is_some_and(|b| *b < id);
        let later = turns.iter().rposition(|t| on(t) && after(t));
        later.or_else(|| turns.iter().position(on))
    };
    let mut out: Vec<Option<Vec<Call>>> = turns
        .iter()
        .map(|t| begun.contains_key(&t.id).then(Vec::new))
        .collect();
    let unnamed = seen.iter().filter(|e| e["turn"].is_null());
    for i in unnamed.filter_map(turn_of) {
        out[i].get_or_insert_with(Vec::new);
    }
    let mut open: HashMap<(i64, &str), (usize, usize)> = HashMap::new();
    for e in events {
        let key = (int(e, "session_id"), e["call"].as_str().unwrap_or(""));
        let text = |key: &str| e[key].as_str().unwrap_or("").to_string();
        if e["kind"] == "tool" {
            let Some(i) = turn_of(e) else { continue };
            let calls = out[i].get_or_insert_with(Vec::new);
            open.insert(key, (i, calls.len()));
            let tool = text("tool");
            calls.push(Call {
                from: int(e, "ts"),
                to: turns[i].to,
                back: false,
                waits: e["run"].as_i64().filter(|_| own(&tool) == Some("wait_for")),
                gave: None,
                tool,
                data: text("data"),
            });
        } else if let Some((i, n)) = open.remove(&key) {
            let call = &mut out[i].get_or_insert_with(Vec::new)[n];
            call.back = true;
            call.to = int(e, "ts").clamp(call.from, call.to);
            if own(&call.tool) == Some("run_check") {
                // "Run 16 is not over yet, ..." (`check_fix::run_words`).
                let said = text("said");
                let number = said.strip_prefix("Run ").and_then(|s| s.split(' ').next());
                call.gave = number.and_then(|n| n.parse().ok());
            }
        }
    }
    out
}

/// What [`by_turn`] takes of a task, in two reads for all its turns: its calls and answers, and the seconds in which its
/// sessions have events. `data`: the SQL for what is kept of a call's event, which can be long.
pub fn events_of(
    c: &Connection,
    task_id: i64,
    data: &str,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    let rows = |sql: &str| db::rows(c, sql, params![task_id]);
    let mut events = rows(&format!(
        "SELECT id, ts, session_id, kind, json_extract(data, '$.id') AS \"call\", json_extract(data, '$.name') AS tool, \
           json_extract(data, '$.input.run') AS run, CASE kind WHEN 'tool' THEN {data} END AS data, \
           CASE kind WHEN 'tool_result' THEN substr(json_extract(data, '$.text'), 1, 40) END AS said \
         FROM events INDEXED BY events_kind_task WHERE kind IN ('tool', 'tool_result') AND task_id = ?1",
    ))?;
    let seen = rows(
        "SELECT MIN(id) AS id, ts, session_id, CASE kind WHEN 'prompt' THEN json_extract(data, '$.turn') END AS turn \
         FROM events WHERE task_id = ?1 GROUP BY ts, session_id, 4",
    )?;
    events.sort_by_key(|e| int(e, "id"));
    Ok((events, seen))
}
