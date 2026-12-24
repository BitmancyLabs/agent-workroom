//! Turns from a Workroom that did not keep who took them: filled in only where what is stored says it for certain.
//!
//! Mostly they are from before this was kept. But a person can go back to an earlier Workroom and update again, so each
//! start looks at the turns since the one before ([`begin`]); there are none then, nearly always, and nothing is read.
//! What is filled in ends where this start began: a turn that starts meanwhile is written down as it starts.
//!
//! - Whose turn it was: a task no step ever put another agent on ran as the agent its row names (or none). In one that
//!   had several, the event of the step's start names the agent and the turn; a turn that no such event names (it went on
//!   after a restart, or was asked for its outcome again) has who answers it with its prompt, by the name a person read:
//!   that of one agent, or of the login it ran on. Anything else stays null, "not known".
//! - Whether all of a turn's use was counted: since it is, Workroom asks Claude Code for its total before each turn's
//!   prompt, and that question is among the lines kept of the turn (`frames`). A turn without it, of any program, is
//!   from before, or nobody can say; its cost is never put beside newer ones.
//! - An agent's earlier versions and lives: the record has each change made on the page, with the whole file. It is read
//!   once, up to where it ended at the first start that kept versions: a change from then on is kept as it happens.
//!
//! It is done beside a start, a few rows at a time, and again from its beginning when Workroom stopped in the middle.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::{err, marks, said, Version, ADDED, LIFE_UNKNOWN, REMOVED, SEEN};
use crate::agent_files::NamedAgent;

/// In `upkeep`: up to which turn older ones are filled in, `done` or still `filling`. Not there before the first time.
const DONE: &str = "track_older";
/// In `upkeep`: that the name on a turn's prompt was looked at too. The first Workroom that filled turns in did not.
const NAMES: &str = "track_older_names";
/// In `upkeep`: how long the record was, in bytes, at the first start that kept versions.
const RECORD: &str = "track_record_then";
/// The rows of `upkeep` that say what of `agent_versions` and `meter` is filled in: they go where those go.
pub const FILLED_IN: [&str; 3] = [DONE, NAMES, RECORD];
/// How many turns are filled in at a time.
const BATCH: i64 = 500;
/// How many of the lines kept of agents' programs are looked at in one read.
const LINES: i64 = 20_000;

fn upkeep(c: &Connection, name: &str) -> Result<Option<(String, i64)>, String> {
    c.query_row(
        "SELECT stage, lines FROM upkeep WHERE name = ?1",
        params![name],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(err)
}

/// Whether nothing is left to fill in.
pub fn done(c: &Connection) -> Result<bool, String> {
    Ok(upkeep(c, DONE)?.is_some_and(|(stage, _)| stage == "done") && upkeep(c, NAMES)?.is_some())
}

fn set(c: &Connection, name: &str, stage: &str, lines: i64, now: i64) -> Result<(), String> {
    c.execute(
        "INSERT OR REPLACE INTO upkeep (name, stage, lines, ts) VALUES (?1, ?2, ?3, ?4)",
        params![name, stage, lines, now],
    )
    .map(|_| ())
    .map_err(err)
}

/// What a start has to fill in: the turns after `after`, up to `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Begun {
    pub after: i64,
    pub to: i64,
    /// The turns up to this one were looked at by an earlier start, though not for all that is looked at now.
    pub seen: i64,
    /// How much of the record is from before versions were kept, in bytes; none when its history was read already.
    pub record: Option<u64>,
}

/// At a start, before any turn begins and before any agent's file is looked at: what there is to fill in, if anything.
/// `record` is how long the record is now, in bytes.
pub fn begin(c: &Connection, record: u64, now: i64) -> Result<Option<Begun>, String> {
    let tx = crate::db::write_tx(c)?;
    let to: i64 = tx
        .query_row("SELECT COALESCE(MAX(id), 0) FROM turns", [], |r| r.get(0))
        .map_err(err)?;
    let before = upkeep(&tx, DONE)?;
    let first = before.is_none();
    let seen = before.as_ref().map_or(0, |(_, lines)| *lines);
    let names = upkeep(&tx, NAMES)?.is_some();
    let after = if names { seen } else { 0 };
    // A first time that was cut goes on with the length of then: what was changed since is kept already.
    let record = match upkeep(&tx, RECORD)? {
        Some((_, then)) => then.unsigned_abs(),
        None => {
            let then = i64::try_from(record).unwrap_or(i64::MAX);
            set(&tx, RECORD, "read", then, now)?;
            record
        }
    };
    let some = first
        || tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM turns t LEFT JOIN meter m ON m.turn_id = t.id \
                 WHERE t.id > ?1 AND t.id <= ?2 AND m.agent IS NULL)",
                params![after, to],
                |r| r.get(0),
            )
            .map_err(err)?;
    if !first {
        let (stage, upto) = if some {
            ("filling", seen)
        } else {
            ("done", to)
        };
        set(&tx, DONE, stage, upto, now)?;
        if !some && !names {
            set(&tx, NAMES, "done", to, now)?;
        }
    }
    tx.commit().map_err(err)?;
    Ok(some.then_some(Begun {
        after,
        to,
        seen,
        record: first.then_some(record),
    }))
}

/// It is all filled in. What is not known by now stays so.
pub fn set_done(c: &Connection, begun: &Begun, now: i64) -> Result<(), String> {
    let tx = crate::db::write_tx(c)?;
    set(&tx, NAMES, "done", begun.to, now)?;
    set(&tx, DONE, "done", begun.to, now)?;
    tx.commit().map_err(err)
}

/// One change of an agent's file, as the record has it.
pub struct Change {
    org: String,
    agent: String,
    version: Version,
}

/// The changes made to agents on the page, from the first `upto` bytes of the record, oldest first, each in its agent's
/// life. The life that went on then is 1, as the first one seen from there on is; those before it count down from -1.
pub fn history(record: &Path, upto: u64) -> Result<Vec<Change>, String> {
    let file = match std::fs::File::open(record) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("the record cannot be read: {e}")),
    };
    let mut all: Vec<Change> = Vec::new();
    for line in std::io::BufReader::new(file.take(upto)).split(b'\n') {
        let line = line.map_err(|e| format!("the record cannot be read: {e}"))?;
        let line = String::from_utf8_lossy(&line);
        if !line.contains("\"named_agent.") {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let detail = &entry["detail"];
        let how = match entry["action"].as_str() {
            Some("named_agent.add") => ADDED,
            Some("named_agent.change") => SEEN,
            Some("named_agent.remove") => REMOVED,
            _ => continue,
        };
        let text = |k: &str| detail[k].as_str().unwrap_or("").to_string();
        let id = text("id");
        let a = if how == REMOVED {
            NamedAgent::parse(&id, &text("text"))
                .unwrap_or_else(|_| NamedAgent::from_json(&id, detail))
        } else {
            NamedAgent::from_json(&id, detail)
        };
        all.push(Change {
            org: Some(text("org"))
                .filter(|o| !o.is_empty())
                .unwrap_or_else(|| crate::names::DEFAULT_ORG.into()),
            version: Version {
                id: 0,
                life: 0,
                how: how.into(),
                said: said(&a).to_string(),
                name: a.name,
                ts: entry["ts"].as_i64().unwrap_or(0),
            },
            agent: id,
        });
    }
    // From the newest back: what is not removed yet is the life that goes on.
    let mut life: HashMap<(String, String), i64> = HashMap::new();
    let mut new_before: HashSet<(String, String)> = HashSet::new();
    for change in all.iter_mut().rev() {
        let key = (change.org.clone(), change.agent.clone());
        let ends = change.version.how == REMOVED;
        let now = match life.get(&key) {
            None if ends => -1,
            None => 1,
            Some(l) if ends || new_before.contains(&key) => (*l).min(0) - 1,
            Some(l) => *l,
        };
        // Whatever comes before an agent's making is another one's.
        if change.version.how == ADDED {
            new_before.insert(key.clone());
        } else {
            new_before.remove(&key);
        }
        life.insert(key, now);
        change.version.life = now;
    }
    let n = all.len() as i64;
    for (i, change) in all.iter_mut().enumerate() {
        change.version.id = i as i64 - n;
    }
    Ok(all)
}

pub fn keep_history(c: &Connection, all: &[Change]) -> Result<(), String> {
    let tx = crate::db::write_tx(c)?;
    // Begun anew when it was cut: nothing else writes below 0.
    tx.execute("DELETE FROM agent_versions WHERE id < 0", [])
        .map_err(err)?;
    for change in all {
        super::put(&tx, &change.org, &change.agent, &change.version)?;
    }
    tx.commit().map_err(err)
}

/// After which line kept of agents' programs those of the turns to fill in come: a few turns do not have all lines read.
pub fn lines_before(c: &Connection, begun: &Begun) -> Result<Option<i64>, String> {
    c.query_row(
        // A turn's first lines are of about the second its row of the meter is.
        "SELECT MIN(f.id) - 1 FROM frames f WHERE f.ts >= (SELECT MIN(started_ts) - 60 FROM meter \
         WHERE agent IS NULL AND turn_id > ?1 AND turn_id <= ?2)",
        params![begun.after, begun.to],
        |r| r.get(0),
    )
    .map_err(err)
}

/// The turns whose use was counted whole, as the lines kept of them show, from line `after` on, and the last line
/// looked at; none when there are no more.
pub fn whole_turns(c: &Connection, after: i64) -> Result<Option<(Vec<i64>, i64)>, String> {
    let end: Option<i64> = c
        .query_row("SELECT MAX(id) FROM frames", [], |r| r.get(0))
        .map_err(err)?;
    if end.is_none_or(|end| end <= after) {
        return Ok(None);
    }
    let to = after + LINES;
    let mut st = c
        .prepare_cached(
            "SELECT turn_id, body FROM frames WHERE id > ?1 AND id <= ?2 AND dir = 'out' \
             AND body LIKE '%\"workroom-total-%-start\"%'",
        )
        .map_err(err)?;
    let mut found = st.query(params![after, to]).map_err(err)?;
    let mut turns = Vec::new();
    while let Some(r) = found.next().map_err(err)? {
        let (turn, body): (i64, String) = (r.get(0).map_err(err)?, r.get(1).map_err(err)?);
        // The question itself, not a prompt that speaks of it.
        let asked = serde_json::from_str::<Value>(&body).is_ok_and(|v| {
            v["type"] == "control_request"
                && v["request_id"].as_str() == Some(&format!("workroom-total-{turn}-start"))
        });
        if asked {
            turns.push(turn);
        }
    }
    Ok(Some((turns, to)))
}

/// What is known of an older turn.
pub struct Filled {
    turn: i64,
    org: String,
    /// The agent, its name and when the task got its file; none: not known.
    agent: Option<(String, String, i64)>,
    whole: bool,
}

/// The next turns nobody is named for, after turn `after` and up to `to`: what is stored of them. An empty list: there
/// are no more. `login` gives what a person reads for a login's id.
pub fn next(
    c: &Connection,
    after: i64,
    to: i64,
    whole: &HashSet<i64>,
    login: &dyn Fn(&str) -> String,
) -> Result<Vec<Filled>, String> {
    let mut st = c
        .prepare_cached(
            "SELECT m.turn_id, m.task_id, m.started_ts, CASE m.org WHEN '' THEN ?3 ELSE m.org END, \
               COALESCE(t.named_agent, ''), COALESCE(t.agent_name, ''), COALESCE(t.own_agent, ''), t.created_ts, m.account \
             FROM meter m LEFT JOIN tasks t ON t.id = m.task_id WHERE m.agent IS NULL AND m.turn_id > ?1 \
             AND m.turn_id <= ?4 ORDER BY m.turn_id LIMIT ?2",
        )
        .map_err(err)?;
    let mut found = st
        .query(params![after, BATCH, crate::names::DEFAULT_ORG, to])
        .map_err(err)?;
    let mut started: HashMap<i64, HashMap<i64, String>> = HashMap::new();
    let mut answered: HashMap<i64, HashMap<i64, String>> = HashMap::new();
    let mut out = Vec::new();
    while let Some(r) = found.next().map_err(err)? {
        let turn: i64 = r.get(0).map_err(err)?;
        let task: i64 = r.get(1).map_err(err)?;
        let ts: i64 = r.get(2).map_err(err)?;
        let named: String = r.get(4).map_err(err)?;
        let own: String = r.get(6).map_err(err)?;
        let made: Option<i64> = r.get(7).map_err(err)?;
        let org: String = r.get(3).map_err(err)?;
        let account: String = r.get(8).map_err(err)?;
        let agent = match made {
            // The task is not there: nothing says who it was.
            None => None,
            // No step ever put another agent on it.
            Some(made) if own.is_empty() => Some((named, r.get(5).map_err(err)?, made)),
            Some(_) => {
                if let Entry::Vacant(e) = started.entry(task) {
                    e.insert(started_by_steps(c, task)?);
                    answered.insert(task, answered_by(c, task)?);
                }
                match (started[&task].get(&turn), answered[&task].get(&turn)) {
                    (Some(agent), _) => Some(agent.clone()),
                    (None, Some(name)) => of_that_name(c, &org, name, &login(&account))?,
                    (None, None) => None,
                }
                .map(|agent| (agent, String::new(), ts))
            }
        };
        out.push(Filled {
            turn,
            org,
            agent,
            whole: whole.contains(&turn),
        });
    }
    Ok(out)
}

/// The turns the steps of a task's workflow started, each with its named agent (empty: the task's own, which had none).
fn started_by_steps(c: &Connection, task: i64) -> Result<HashMap<i64, String>, String> {
    let mut st = c
        .prepare_cached("SELECT data FROM events WHERE kind = 'workflow' AND task_id = ?1")
        .map_err(err)?;
    let mut found = st.query(params![task]).map_err(err)?;
    let mut out = HashMap::new();
    while let Some(r) = found.next().map_err(err)? {
        let data: String = r.get(0).map_err(err)?;
        let v: Value = serde_json::from_str(&data).unwrap_or_default();
        if let (Some("start_agent"), Some(turn), Some(agent)) = (
            v["action"].as_str(),
            v["turn"].as_i64().filter(|t| *t > 0),
            v["agent"].as_str(),
        ) {
            out.insert(turn, agent.to_string());
        }
    }
    Ok(out)
}

/// Who answers each of a task's turns, by the name that stands with its prompt.
fn answered_by(c: &Connection, task: i64) -> Result<HashMap<i64, String>, String> {
    let mut st = c
        .prepare_cached(
            "SELECT json_extract(data, '$.turn'), json_extract(data, '$.agent') FROM events \
             WHERE kind = 'prompt' AND task_id = ?1 AND json_valid(data) \
             AND json_type(data, '$.turn') = 'integer' AND json_type(data, '$.agent') = 'text'",
        )
        .map_err(err)?;
    let found = st
        .query_map(params![task], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    found.collect::<Result<_, _>>().map_err(err)
}

/// Whom a name a person read belongs to: one agent's id, or empty for `login`, the one the turn ran on. None where it
/// is neither's (somebody has another name since) or where more than one has had it.
fn of_that_name(
    c: &Connection,
    org: &str,
    name: &str,
    login: &str,
) -> Result<Option<String>, String> {
    let mut st = c
        .prepare_cached(
            "SELECT DISTINCT agent FROM agent_versions WHERE org = ?1 AND trim(name) = ?2",
        )
        .map_err(err)?;
    let mut all: Vec<String> = st
        .query_map(params![org, name], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    if name == login {
        all.push(String::new());
    }
    Ok(all.pop().filter(|_| all.is_empty() && !name.is_empty()))
}

/// Write down what [`next`] found. The last turn of it.
pub fn keep(c: &Connection, filled: &[Filled], now: i64) -> Result<i64, String> {
    let tx = crate::db::write_tx(c)?;
    for f in filled {
        let life = match &f.agent {
            Some((agent, name, ts)) if !agent.is_empty() => {
                super::life_then(&tx, &f.org, agent, name, *ts, now)?
            }
            _ => LIFE_UNKNOWN,
        };
        tx.execute(
            "UPDATE meter SET agent = ?1, agent_life = ?2, whole = ?3 WHERE turn_id = ?4 AND agent IS NULL",
            params![f.agent.as_ref().map(|a| &a.0), life, f.whole, f.turn],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(filled.last().map_or(0, |f| f.turn))
}

/// Mark the tasks that have turns the meter never had: what those cost is in no row of it. Only turns from before this
/// start: one that starts now is written first, and gets its row a moment later. One whose start was cut in that moment
/// ran no program and cost nothing: its prompt was never said, which comes after the row.
pub fn unmetered(c: &Connection, begun: &Begun) -> Result<(), String> {
    c.execute(
        "INSERT OR IGNORE INTO work_marks (id, task_id, turn_id, ts, kind) \
         SELECT -s.task_id, s.task_id, 0, 0, ?1 FROM turns t JOIN sessions s ON s.id = t.session_id \
         WHERE t.id > ?2 AND t.id <= ?3 AND NOT EXISTS (SELECT 1 FROM meter m WHERE m.turn_id = t.id) \
         AND (t.id < (SELECT COALESCE(MIN(turn_id), t.id + 1) FROM meter) OR EXISTS (SELECT 1 FROM events e \
           WHERE e.kind = 'prompt' AND e.task_id = s.task_id AND json_extract(e.data, '$.turn') = t.id)) \
         GROUP BY s.task_id",
        params![marks::UNMETERED, begun.after, begun.to],
    )
    .map(|_| ())
    .map_err(err)
}
