//! How agents have done over time: which agent took each turn, with which version of its file, what came back, and the
//! one place that counts it (docs/agents.md, "Track record").
//!
//! What is kept, and by whom (the tables are made in `db::migrate`):
//!
//! - `meter` (one row a turn, `crate::budgets`) also names the turn's agent, written when the turn starts: a step of a
//!   workflow can put another agent on the task later, and the task's row then says something else. `agent` is null
//!   where nobody knows, and empty for work with no named agent. `whole` is 1 where all of the turn's use was counted;
//!   costs from before that are too low ([`older`]).
//! - `agent_versions` (here): what an agent's file said each time it was seen to say something else, and in which of
//!   its lives. An id can be used again once its agent is removed; the agent that then gets it begins a new life, and
//!   inherits nothing.
//! - `work_marks` ([`marks`]): work that came back, and the person's later messages, each with the turn it is about.
//!   They are read out of the events a task has anyway, so older tasks and new ones are counted by the same rules, and
//!   nothing is written on the way of a turn.
//!
//! [`count`] adds these up, by agent, by workflow or by step. Nothing here changes what an agent may do.

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::agent_files::NamedAgent;

pub mod calls;
mod command_names;
pub mod count;
pub mod marks;
pub mod older;
pub mod patterns;
pub mod turn_times;
mod waits;

/// The life of an agent nobody can tell apart from a later one of the same id.
pub const LIFE_UNKNOWN: i64 = 0;

/// How a version came to be kept: its agent was made, or its file was seen to say this; or its life ended, by a
/// person's Remove or because its file was gone.
const ADDED: &str = "add";
const SEEN: &str = "seen";
const REMOVED: &str = "remove";
const GONE: &str = "gone";

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

/// What of an agent's file can change how its work goes, as JSON; not whom it may message. Its instructions are kept by
/// their digest: the record has them in full. So are its notes and its skills, where it has any: a version from before
/// there were such says the same as one of today without them.
fn said(a: &NamedAgent) -> Value {
    let mut v = json!({
        "kind": a.kind, "account": a.account, "model": a.model, "effort": a.effort, "mode": a.mode, "tools": a.tools.join(", "),
        "instructions": digest(&a.instructions),
    });
    if !a.learned.is_empty() {
        v["notes"] = json!(digest(&a.learned));
    }
    // All that its skills say: the agent opens each as it is at the time.
    if !a.skills.is_empty() {
        v["skills"] = json!(digest(&json!(a.skills).to_string()));
    }
    v
}

/// What a version says of the agent's own file, without its notes and skills.
fn own_file(said: &str) -> Value {
    let mut v: Value = serde_json::from_str(said).unwrap_or_default();
    if let Some(v) = v.as_object_mut() {
        v.remove("notes");
        v.remove("skills");
    }
    v
}

fn digest(instructions: &str) -> String {
    ledger::hex::sha256_hex(instructions.trim())
}

/// A row of `agent_versions`.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    pub id: i64,
    pub life: i64,
    pub how: String,
    pub said: String,
    pub name: String,
    pub ts: i64,
}

impl Version {
    pub fn ended(&self) -> bool {
        self.how == REMOVED || self.how == GONE
    }
}

/// All versions of an agent, oldest first.
pub fn versions(c: &Connection, org: &str, agent: &str) -> Result<Vec<Version>, String> {
    let mut st = c
        .prepare_cached(
            "SELECT id, life, how, said, name, ts FROM agent_versions WHERE org = ?1 AND agent = ?2 ORDER BY id",
        )
        .map_err(err)?;
    let found = st
        .query_map(params![org, agent], |r| {
            Ok(Version {
                id: r.get(0)?,
                life: r.get(1)?,
                how: r.get(2)?,
                said: r.get(3)?,
                name: r.get(4)?,
                ts: r.get(5)?,
            })
        })
        .map_err(err)?;
    found.collect::<Result<_, _>>().map_err(err)
}

fn put(c: &Connection, org: &str, agent: &str, v: &Version) -> Result<i64, String> {
    // 0 is no version: the next id.
    c.execute(
        "INSERT INTO agent_versions (id, org, agent, life, how, said, name, ts) \
         VALUES (COALESCE(?1, (SELECT MAX(0, MAX(id)) FROM agent_versions) + 1, 1), ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            Some(v.id).filter(|id| *id != 0),
            org,
            agent,
            v.life,
            v.how,
            v.said,
            v.name,
            v.ts
        ],
    )
    .map_err(err)?;
    Ok(c.last_insert_rowid())
}

/// The last version kept of an agent's file, where the file still says the same: nothing is to be kept then.
pub fn kept_version(c: &Connection, org: &str, a: &NamedAgent) -> Result<Option<i64>, String> {
    let said = said(a).to_string();
    let last = versions(c, org, &a.id)?.pop();
    Ok(last.filter(|v| !v.ended() && v.said == said).map(|v| v.id))
}

/// The version of its file an agent runs with now, kept when it is not the last one kept. `added`: the agent was just
/// made, so it is a new one whatever had its id before.
pub fn note_version(
    c: &Connection,
    org: &str,
    a: &NamedAgent,
    added: bool,
    now: i64,
) -> Result<i64, String> {
    let all = versions(c, org, &a.id)?;
    let said = said(a).to_string();
    let life = match all.last() {
        Some(last) if !added && !last.ended() => {
            if last.said == said {
                return Ok(last.id);
            }
            last.life
        }
        // The file was away for a while (a folder not there, a checkout) and is back as it was: the same agent. Its
        // notes are files of their own, and one may have been written just before, with no version kept of that yet.
        Some(last) if !added && last.how == GONE && own_file(&last.said) == own_file(&said) => {
            last.life
        }
        _ => next_life(&all),
    };
    let v = Version {
        id: 0,
        life,
        how: if added { ADDED } else { SEEN }.into(),
        said,
        name: a.name.clone(),
        ts: now,
    };
    put(c, org, &a.id, &v)
}

/// A person removed the agent: this life of its id is over.
pub fn note_removed(c: &Connection, org: &str, agent: &str, now: i64) -> Result<(), String> {
    end(c, org, agent, REMOVED, now)
}

fn end(c: &Connection, org: &str, agent: &str, how: &str, now: i64) -> Result<(), String> {
    let Some(last) = versions(c, org, agent)?.pop().filter(|v| !v.ended()) else {
        return Ok(());
    };
    let v = Version {
        id: 0,
        how: how.into(),
        ts: now,
        ..last
    };
    put(c, org, agent, &v).map(|_| ())
}

/// A person removed the organization: the life of every agent it had is over, as with [`note_removed`]. One whose file
/// was gone before keeps the time of that, and does not go on either when the same file is there again.
pub fn note_org_removed(c: &Connection, org: &str, now: i64) -> Result<(), String> {
    for agent in known(c, org)? {
        let Some(last) = versions(c, org, &agent)?.pop() else {
            continue;
        };
        if last.how == REMOVED {
            continue;
        }
        let v = Version {
            id: 0,
            how: REMOVED.into(),
            ts: if last.ended() { last.ts } else { now },
            ..last
        };
        put(c, org, &agent, &v)?;
    }
    Ok(())
}

/// Every organization that ever had an agent.
pub fn orgs(c: &Connection) -> Result<Vec<String>, String> {
    let mut st = c
        .prepare_cached("SELECT DISTINCT org FROM agent_versions ORDER BY org")
        .map_err(err)?;
    let orgs = st
        .query_map([], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err);
    orgs
}

/// The ids an organization's agents ever had.
fn known(c: &Connection, org: &str) -> Result<Vec<String>, String> {
    let mut st = c
        .prepare_cached("SELECT DISTINCT agent FROM agent_versions WHERE org = ?1")
        .map_err(err)?;
    let known = st
        .query_map(params![org], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err);
    known
}

/// The agents of an organization as its folder has them now: each that says something else than when it was last seen
/// (its file was changed by hand), and each whose file is gone.
pub fn note_folder(
    c: &Connection,
    org: &str,
    files: &[crate::agent_files::Listed],
    now: i64,
) -> Result<(), String> {
    for a in files.iter().filter_map(|l| l.agent.as_ref().ok()) {
        note_version(c, org, a, false, now)?;
    }
    for id in known(c, org)? {
        if !files.iter().any(|l| l.id == id) {
            end(c, org, &id, GONE, now)?;
        }
    }
    Ok(())
}

/// The life of the agent an id names now; none when there never was one. `unread`: there is a file of that id which
/// cannot be read. It is an agent all the same, with nothing done yet: a new one where nobody ever saw the id, or where
/// a person had removed the one before.
pub fn life_now(all: &[Version], unread: bool) -> Option<i64> {
    match all.last() {
        Some(last) if !(unread && last.how == REMOVED) => Some(last.life),
        _ => unread.then(|| next_life(all)),
    }
}

fn next_life(all: &[Version]) -> i64 {
    all.iter().map(|v| v.life).max().unwrap_or(0).max(0) + 1
}

/// Which life of the id `agent` was under way at `ts`. [`LIFE_UNKNOWN`] when the first agent known by that id was made
/// later: the one of then was another.
fn life_at(all: &[Version], ts: i64) -> i64 {
    match all.iter().rev().find(|v| v.ts <= ts).or(all.first()) {
        Some(v) if v.ts <= ts || v.how != ADDED => v.life,
        _ => LIFE_UNKNOWN,
    }
}

/// Whether [`life_at`] cannot tell which life was under way at `ts`: `life` began in that very second, after another.
/// The numbers take it as the later one; what must not reach the wrong agent asks here first.
pub fn life_unsure(all: &[Version], life: i64, ts: i64) -> bool {
    all.iter()
        .position(|v| v.life == life)
        .is_some_and(|at| at > 0 && all[at].ts == ts)
}

/// [`life_at`] of an agent. One nobody has seen a file of is kept as gone, so a later agent of that id is another.
fn life_then(
    c: &Connection,
    org: &str,
    agent: &str,
    name: &str,
    ts: i64,
    now: i64,
) -> Result<i64, String> {
    let all = versions(c, org, agent)?;
    if all.is_empty() {
        let v = Version {
            id: 0,
            life: 1,
            how: GONE.into(),
            said: "{}".into(),
            name: name.into(),
            ts: now,
        };
        put(c, org, agent, &v)?;
        return Ok(1);
    }
    Ok(life_at(&all, ts))
}

/// The version of its agent's file a task runs with, as its row names it. None where the row does not hold what that
/// version says: an earlier Workroom, which knows nothing of versions, put the agent on it since. Its instructions,
/// notes and tools change with the agent alone; its model, level and mode a person may have picked for the task, so those speak
/// against the version only where they are a later one's.
pub fn version_of(
    c: &Connection,
    org: &str,
    agent: &str,
    task: &Value,
) -> Result<Option<Version>, String> {
    let text = |k: &str| task[k].as_str().unwrap_or("");
    let id: i64 = text("agent_file").parse().unwrap_or(0);
    if id == 0 {
        return Ok(None);
    }
    let all = versions(c, org, agent)?;
    let Some(at) = all.iter().position(|v| v.id == id) else {
        return Ok(None);
    };
    let (instructions, tools) = (
        digest(text("agent_notes")),
        text("agent_tools").replace(',', ", "),
    );
    let notes = Some(text("agent_learned"))
        .filter(|n| !n.is_empty())
        .map(digest);
    let read = |v: &Version| serde_json::from_str::<Value>(&v.said).unwrap_or_default();
    let agents = |v: &Value| {
        v["instructions"] == instructions.as_str()
            && v["tools"] == tools.as_str()
            && v["notes"].as_str() == notes.as_deref()
    };
    let picked = |v: &Value| ["model", "effort", "mode"].iter().all(|k| v[k] == text(k));
    let named = read(&all[at]);
    let later = |v: &Version| {
        let v = read(v);
        agents(&v) && picked(&v)
    };
    let holds = agents(&named) && (picked(&named) || !all[at + 1..].iter().any(later));
    Ok(all.into_iter().nth(at).filter(|_| holds))
}

/// A turn begins: its row of the meter gets who takes it, from the task as it is at that moment. `task` is the task's
/// row with the step's agent on it.
pub fn turn_begins(c: &Connection, turn_id: i64, task: &Value, now: i64) -> Result<(), String> {
    let text = |k: &str| task[k].as_str().unwrap_or("");
    let (agent, org) = (text("named_agent"), crate::budgets::org_of(task));
    let (version, life) = if agent.is_empty() {
        (0, LIFE_UNKNOWN)
    } else {
        match version_of(c, &org, agent, task)? {
            Some(v) => (v.id, v.life),
            // A task from before versions were kept runs on what it copied when it was made.
            None => (
                0,
                life_then(
                    c,
                    &org,
                    agent,
                    text("agent_name"),
                    task["created_ts"].as_i64().unwrap_or(now),
                    now,
                )?,
            ),
        }
    };
    c.execute(
        "UPDATE meter SET agent = ?1, agent_life = ?2, agent_version = ?3, whole = 1 WHERE turn_id = ?4",
        params![agent, life, version, turn_id],
    )
    .map_err(err)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
