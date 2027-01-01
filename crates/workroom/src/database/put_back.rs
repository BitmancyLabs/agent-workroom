//! Putting a copy of the database back, with Workroom stopped.
//!
//! The copy itself stays where it is. A second file is made of it, made ready, read through, and only then takes the
//! database's place, in one rename; the database until then is kept beside the copies. So whatever moment this is
//! stopped at, there is a whole database under the database's name.
//!
//! Six things do not go back with the rest:
//! - **What the record is checked against.** The database holds the hash of every entry of the record (`ledger_index`,
//!   and `ledger_intent`), apart from the record's own file: an entry that was changed, added or cut shows because the two differ. The
//!   record goes on, so these rows are taken over as they are in the database that is put aside, every one, unread and
//!   unjudged, also when another part of that database is damaged. What was wrong with the record before is as wrong after. Where they cannot be read, there is
//!   nothing to take them from: the copy's own stay, and the check then says of every later entry that it is not
//!   confirmed, which is true. The record's file is not touched, nor the steps that wait to go into it.
//! - **Permissions and limits.** An "always allow" or a shared folder that the person took back since the copy was made
//!   does not come back, and neither does a task's or a coordinator's wider leave. What agents used since still counts
//!   against the budgets, and a webhook taken in since is not taken in again. A message an agent asked to pass to another
//!   project does not wait again once the person answered; where that cannot be known, none waits. Nor does it go unasked
//!   where the person stopped that since, or where that cannot be known (`directions`).
//! - **Agents.** Their files stay as they are, and with them which agent has a name now (`agent_versions`): one made
//!   again under an old name is not the one before, whose suggestions and numbers it would otherwise be given.
//! - **People.** Who is kept as a person now stays one, under the same id: the record names them by it. Also when another
//!   part of that database is damaged; where they cannot be read, the copy's own stay.
//!   So do the ids of the work (`uid.rs`): a task that is there now and in the copy is the same task. Where they cannot be
//!   read, a task, a project and the Workroom itself have the one the record names.
//! - **Numbers.** A task made since the copy leaves its working copy, its branch and its entries in the record under
//!   its number, so no number is given twice. That goes for a table the copy does not have yet, too.
//! - **A choice between attempts** at one piece of work (`db/tries.rs`): made since, it stays made, or a second attempt
//!   could be finished beside the first. Where the present database cannot be read, the copy's own stands.
//!
//! And nothing goes on by itself from a state that is over: what ran or waited then is stopped, and every project is
//! paused until the person resumes it. What was put aside until later is not any more, so no copy hides a task.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use super::copies::{self, Copy};
use crate::{db, uid};

const RUNNING: &str = "Workroom is still running on this data folder, or another program has its database open. Stop it first (`workroom service stop`, or Ctrl-C where it was started), then run this again. Nothing was changed.";

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

/// What the person loses: what the database has now and the copy has not.
#[derive(Default, Debug, PartialEq)]
pub struct Lost {
    /// Tasks made since, by number and title.
    pub tasks: Vec<(i64, String)>,
    /// Projects added since, by name.
    pub projects: Vec<String>,
    pub turns: i64,
    /// Tasks of both that stand elsewhere now.
    pub moved: i64,
}

/// Read what would be lost; None when the present database cannot be read.
pub fn lost(home: &Path, copy: &Copy) -> Option<Lost> {
    let now = Connection::open_with_flags(
        crate::paths::db_file(home),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    now.busy_timeout(Duration::from_secs(5)).ok()?;
    let file = copies::folder(home).join(&copy.name);
    now.execute("ATTACH ?1 AS then_", [file.to_string_lossy()])
        .ok()?;
    let rows = |sql: &str| db::rows(&now, sql, []).ok();
    let count = |sql: &str| now.query_row(sql, [], |r| r.get::<_, i64>(0)).ok();
    Some(Lost {
        tasks: rows("SELECT id, title FROM main.tasks WHERE id NOT IN (SELECT id FROM then_.tasks) ORDER BY id")?
            .iter()
            .map(|r| (r["id"].as_i64().unwrap_or(0), r["title"].as_str().unwrap_or("").to_string()))
            .collect(),
        projects: rows("SELECT name FROM main.projects WHERE id NOT IN (SELECT id FROM then_.projects) ORDER BY id")?
            .iter()
            .map(|r| r["name"].as_str().unwrap_or("").to_string())
            .collect(),
        turns: count("SELECT count(*) FROM main.turns WHERE id NOT IN (SELECT id FROM then_.turns)")?,
        moved: count("SELECT count(*) FROM main.tasks n JOIN then_.tasks t ON t.id = n.id WHERE n.state != t.state")?,
    })
}

/// What was done.
#[derive(Debug)]
pub struct Done {
    /// The database until then, by its name among the copies; none when there was none.
    pub aside: Option<String>,
    /// Why the present database could not be read as a whole; none when it could, and everything was taken over.
    pub unread: Option<String>,
    /// The record is checked against what it was checked against before.
    pub anchors: bool,
    /// The databases put aside earlier that went for this one.
    pub removed: Vec<String>,
}

/// Does this error say that the present database has a part that cannot be read, or that it never had the record's part?
fn damaged(why: &str) -> bool {
    [NO_ANCHORS, "malformed", "not a database"]
        .iter()
        .any(|w| why.contains(w))
}

const NO_ANCHORS: &str = "the database has no";

fn beside(file: &Path, more: &str) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(more);
    PathBuf::from(name)
}

/// The present database for this program alone, all of it in its one file; None when it cannot be read as one. An error
/// when somebody else has it open: SQLite gives nobody a database out of its write-ahead mode while another program,
/// of any version, has it open.
fn alone(file: &Path) -> Result<Option<Connection>, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let taken = (|| -> rusqlite::Result<Connection> {
        let conn = Connection::open_with_flags(file, flags)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.query_row("PRAGMA locking_mode = EXCLUSIVE", [], |_| Ok(()))?;
        conn.query_row("PRAGMA journal_mode = DELETE", [], |r| {
            r.get::<_, String>(0)
        })?;
        conn.execute_batch("BEGIN EXCLUSIVE; COMMIT;")?;
        Ok(conn)
    })();
    match taken {
        Ok(conn) => Ok(Some(conn)),
        Err(e) => match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                Err(RUNNING.into())
            }
            // Whoever has a damaged one open holds a lock on it all the same.
            _ if locked_by_another(file) => Err(RUNNING.into()),
            Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase) => {
                Ok(None)
            }
            _ => Err(format!(
                "the database could not be opened: {e}. Nothing was changed."
            )),
        },
    }
}

fn locked_by_another(file: &Path) -> bool {
    use rustix::fs::{fcntl_lock, FlockOperation};
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(file)
        .is_ok_and(|f| {
            matches!(
                fcntl_lock(&f, FlockOperation::NonBlockingLockExclusive),
                Err(rustix::io::Errno::ACCESS | rustix::io::Errno::AGAIN)
            )
        })
}

/// How a table says that its rows are numbered, and that no number is given twice.
const ROW_NUMBER: &str = "(id INTEGER PRIMARY KEY,";
const NUMBERED_ONCE: &str = "(id INTEGER PRIMARY KEY AUTOINCREMENT,";

/// Have SQLite never give a number of a table twice (`AUTOINCREMENT`), for every table whose rows are numbered: the
/// highest number ever given is then kept apart from the rows. The rows are stored the same either way, so only the
/// table's own words change; SQLite's documentation gives this way for such a change ("Making Other Kinds Of Table Schema
/// Changes"), and the file is read through after it.
pub(super) fn number_once(file: &Path) -> Result<(), String> {
    let conn = Connection::open(file).map_err(err)?;
    let version: i64 = conn
        .query_row("PRAGMA schema_version", [], |r| r.get(0))
        .map_err(err)?;
    conn.execute_batch(&format!(
        "PRAGMA writable_schema = ON; BEGIN; \
         UPDATE sqlite_master SET sql = replace(sql, '{ROW_NUMBER}', '{NUMBERED_ONCE}') \
           WHERE type = 'table' AND sql LIKE '%{ROW_NUMBER}%'; \
         PRAGMA schema_version = {}; COMMIT; PRAGMA writable_schema = OFF;",
        version + 1
    ))
    .map_err(err)
}

fn numbered(conn: &Connection, schema: &str) -> Result<Vec<String>, String> {
    let rows = db::rows(
        conn,
        &format!("SELECT name FROM {schema}.sqlite_master WHERE type = 'table' AND sql LIKE '%{NUMBERED_ONCE}%'"),
        [],
    )?;
    Ok(rows
        .iter()
        .filter_map(|r| r["name"].as_str().map(str::to_string))
        .collect())
}

/// How far the numbers of the present database are skipped when they cannot be read.
const FAR: i64 = 1_000_000;

/// The highest task and project numbers the record names.
fn in_record(home: &Path, what: &str) -> i64 {
    let mark = format!("\"subject\":\"{what}/");
    let text = fs::read(crate::paths::record_file(home)).unwrap_or_default();
    String::from_utf8_lossy(&text)
        .lines()
        .filter_map(|l| l.split_once(&mark))
        .filter_map(|(_, rest)| rest.split('"').next()?.parse::<i64>().ok())
        .max()
        .unwrap_or(0)
}

/// The numbered tables that came after the copy was made: each is made in it now, empty, so that its numbers go on too.
/// The next start would make it without a word of what was given before, and a card that is still open in a page would
/// then mean another suggestion.
fn newer_tables(conn: &Connection, then: &str) -> Result<Vec<String>, String> {
    let mut made = Vec::new();
    for (table, sql) in db::made_when_missing()? {
        if !sql.contains(ROW_NUMBER) || !columns(conn, then, &table)?.is_empty() {
            continue;
        }
        let sql = sql
            .replacen("CREATE TABLE ", &format!("CREATE TABLE {then}."), 1)
            .replacen(ROW_NUMBER, NUMBERED_ONCE, 1);
        conn.execute_batch(&sql).map_err(err)?;
        made.push(table);
    }
    Ok(made)
}

/// Give the tasks and projects of the file made ready that have no id everywhere (`uid.rs`), and the Workroom itself, the
/// one the record names last: for where the present database cannot say it. One that another row has already is not given again.
fn uids_in_record(home: &Path, at: &Path) -> Result<(), String> {
    let text = fs::read(crate::paths::record_file(home)).unwrap_or_default();
    let mut named = BTreeMap::new();
    let mut own = None;
    for line in String::from_utf8_lossy(&text).lines() {
        let entry: Value = serde_json::from_str(line).unwrap_or_default();
        if let (Some(uid::WORKROOM), Some(id)) = (
            entry["subject"].as_str(),
            entry["detail"][uid::FIELD].as_str(),
        ) {
            own = Some(id.to_string());
        }
        let subject = entry["subject"].as_str().and_then(|s| s.split_once('/'));
        let (Some((kind, number)), Some(id)) = (subject, entry["detail"][uid::FIELD].as_str())
        else {
            continue;
        };
        if let (true, Ok(number)) = (["task", "project"].contains(&kind), number.parse::<i64>()) {
            named.insert((format!("{kind}s"), number), id.to_string());
        }
    }
    let conn = Connection::open(at).map_err(err)?;
    let tx = db::write_tx(&conn)?;
    if let Some(id) = own {
        uid::set_own(&tx, &id)?;
    }
    for ((table, number), id) in named {
        uid::set(&tx, &table, number, &id)?;
    }
    tx.commit().map_err(err)
}

/// Keep the numbers given until now in these tables from being given again. `then_` is the database being made ready,
/// `main` the present one, when that can be read.
fn keep_numbers(
    conn: &Connection,
    then: &str,
    tables: Vec<String>,
    home: &Path,
    present: bool,
) -> Result<(), String> {
    for table in tables {
        let highest = |schema: &str| -> i64 {
            let max = conn
                .query_row(
                    &format!("SELECT COALESCE(MAX(id), 0) FROM {schema}.\"{table}\""),
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let kept = conn
                .query_row(
                    &format!("SELECT seq FROM {schema}.sqlite_sequence WHERE name = ?1"),
                    [&table],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            i64::max(max, kept)
        };
        let own = highest(then);
        let upto = match (present, table.as_str()) {
            (true, _) => own.max(highest("main")),
            (false, "tasks") => own.max(in_record(home, "task")),
            (false, "projects") => own.max(in_record(home, "project")),
            (false, _) => own + FAR,
        };
        conn.execute(
            &format!("DELETE FROM {then}.sqlite_sequence WHERE name = ?1"),
            [&table],
        )
        .and_then(|_| {
            conn.execute(
                &format!("INSERT INTO {then}.sqlite_sequence (name, seq) VALUES (?1, ?2)"),
                (&table, upto),
            )
        })
        .map_err(err)?;
    }
    Ok(())
}

/// The columns a table has in one of the open databases: none when the table is not there. A copy may be of any age.
fn columns(conn: &Connection, schema: &str, table: &str) -> Result<Vec<String>, String> {
    Ok(
        db::rows(conn, &format!("PRAGMA {schema}.table_info({table})"), [])?
            .iter()
            .filter_map(|r| r["name"].as_str().map(str::to_string))
            .collect(),
    )
}

/// Those that both databases have.
fn shared(conn: &Connection, then: &str, table: &str) -> Result<Vec<String>, String> {
    let now = columns(conn, "main", table)?;
    let mut both = columns(conn, then, table)?;
    both.retain(|c| now.contains(c));
    Ok(both)
}

/// What lets an agent do something without asking, and what makes two rows of it the same.
const PERMISSIONS: &[(&str, &[&str])] = &[
    ("rules", &["task_id", "tool", "prefix"]),
    ("project_rules", &["project_id", "tool", "prefix"]),
    (
        "shares",
        &["project_id", "task_id", "scope", "folder", "state"],
    ),
    ("project_links", &["project_id", "also_id"]),
    // One that was stopped since, or that ended with a project's move, does not count again.
    (
        "directions",
        &["id", "from_project", "to_project", "org", "ended_ts"],
    ),
];

/// A column that says what may be done without asking, or that has something done by itself.
struct May {
    /// `projects` also for what is about a project's folder: which table holds it depends on the database's age
    /// ([`held_in`]).
    table: &'static str,
    column: &'static str,
    /// The value it gets, from the present row `n` of the same id (`{c}` is the copy's own value).
    now: &'static str,
    /// The present row counts only while this column still says the same.
    only_same: Option<&'static str>,
    /// The value where there is no present row to go by; None leaves the copy's.
    unknown: Option<&'static str>,
}

const MAY: &[May] = &[
    May {
        table: "tasks",
        column: "mode",
        now: "n.mode",
        only_same: None,
        unknown: Some("CASE {c} WHEN 'accept-edits' THEN 'ask' ELSE {c} END"),
    },
    May {
        table: "tasks",
        column: "agent_tools",
        now: "n.agent_tools",
        only_same: Some("named_agent"),
        unknown: None,
    },
    May {
        table: "tasks",
        column: "agent_messages",
        now: "n.agent_messages",
        only_same: Some("named_agent"),
        unknown: None,
    },
    // A side question only reads, and has no tools: one that is one in either stays one.
    May {
        table: "tasks",
        column: "side_of",
        now: "max(n.side_of, {c})",
        only_same: None,
        unknown: None,
    },
    // What was put aside then has waited since: no copy hides a task from the person.
    May {
        table: "tasks",
        column: "later",
        now: "''",
        only_same: None,
        unknown: Some("''"),
    },
    May {
        table: "projects",
        column: "lead_may",
        now: "n.lead_may",
        only_same: None,
        unknown: None,
    },
    // A coordinator that is off in either stays off.
    May {
        table: "projects",
        column: "lead_on",
        now: "min(n.lead_on, {c})",
        only_same: None,
        unknown: Some("0"),
    },
    May {
        table: "projects",
        column: "lead_wakes",
        now: "min(n.lead_wakes, {c})",
        only_same: None,
        unknown: None,
    },
    // It runs outside the sandbox.
    May {
        table: "projects",
        column: "after_finish",
        now: "n.after_finish",
        only_same: None,
        unknown: Some("''"),
    },
    May {
        table: "projects",
        column: "after_group",
        now: "n.after_group",
        only_same: None,
        unknown: Some("''"),
    },
    // Work goes in that nobody was shown.
    May {
        table: "projects",
        column: "after_combine",
        now: "n.after_combine",
        only_same: None,
        unknown: Some("''"),
    },
    // Work goes online, or into the project here at once.
    May {
        table: "projects",
        column: "finish_by",
        now: "n.finish_by",
        only_same: None,
        unknown: None,
    },
    // Which files a person merges all the same; before the next one, which holds only with these.
    May {
        table: "projects",
        column: "finish_hold",
        now: "n.finish_hold",
        only_same: None,
        unknown: None,
    },
    // The person's sign-in of git's is used for more than git.
    May {
        table: "projects",
        column: "finish_key",
        now: "n.finish_key",
        only_same: None,
        unknown: Some("''"),
    },
    // Work is merged online with nobody's press there. From a copy that knows no such files it does not come back.
    May {
        table: "projects",
        column: "finish_merge",
        now: "n.finish_merge",
        only_same: Some("finish_hold"),
        unknown: Some("''"),
    },
    // It runs by itself when the base branch moves; and how the last one went belongs to the build that is on the disk.
    May {
        table: "projects",
        column: "ready_build",
        now: "n.ready_build",
        only_same: None,
        unknown: Some("''"),
    },
    May {
        table: "projects",
        column: "ready_said",
        now: "n.ready_said",
        only_same: None,
        unknown: Some("''"),
    },
    // Each agent of a team chat reads the folder of the project it is about, but of none that is archived or gone: the
    // copy may bring that one back, and then nobody has said that they may.
    May {
        table: "rooms",
        column: "project",
        now: "CASE WHEN EXISTS (SELECT 1 FROM main.projects p WHERE p.id = n.project AND p.archived_ts = 0) \
              THEN n.project ELSE 0 END",
        only_same: None,
        unknown: Some("0"),
    },
];

/// Where the database `schema` holds a column of a [`May`]: the table, and what is the project's or task's number in it. From
/// the second version on, what is about a project's folder is in `folders` (`db/folders.rs`).
fn held_in(
    conn: &Connection,
    schema: &str,
    may: &May,
) -> Result<Option<(&'static str, String)>, String> {
    let has = |table: &str| -> Result<bool, String> {
        Ok(columns(conn, schema, table)?
            .iter()
            .any(|c| c == may.column))
    };
    // The folder first: `projects` may have an empty column of the same name that means nothing (`folders::whole_rows`).
    if may.table == "projects" && has("folders")? {
        let project = format!(
            "(SELECT p.id FROM {schema}.projects p WHERE p.main_folder = {schema}.folders.id)"
        );
        return Ok(Some(("folders", project)));
    }
    if has(may.table)? {
        return Ok(Some((may.table, format!("{schema}.{}.id", may.table))));
    }
    Ok(None)
}

/// Leave no permission in the copy that the person does not give now: one that was taken back since goes, and one that
/// was narrowed since is as it is now. Where that cannot be known, none stays.
fn permissions_as_now(conn: &Connection, then: &str, present: bool) -> Result<(), String> {
    let run = |sql: String| conn.execute(&sql, []).map(|_| ()).map_err(err);
    for (table, same) in PERMISSIONS {
        let there = columns(conn, then, table)?;
        if there.is_empty() {
            continue;
        }
        let both = if present {
            shared(conn, then, table)?
        } else {
            vec![]
        };
        if !same.iter().all(|c| both.iter().any(|b| b == c)) {
            run(format!("DELETE FROM {then}.{table}"))?;
            continue;
        }
        let on = same
            .iter()
            .map(|c| format!("n.{c} = {then}.{table}.{c}"))
            .collect::<Vec<_>>()
            .join(" AND ");
        run(format!(
            "DELETE FROM {then}.{table} WHERE NOT EXISTS (SELECT 1 FROM main.{table} n WHERE {on})"
        ))?;
        // When it lapses. One that does now, where the copy has no place for that, would be there for good.
        let lapses = columns(conn, "main", table)?
            .iter()
            .any(|c| c == "until_ts");
        if lapses && !both.iter().any(|c| c == "until_ts") {
            run(format!(
                "DELETE FROM {then}.{table} WHERE EXISTS (SELECT 1 FROM main.{table} n WHERE {on} AND n.until_ts > 0)"
            ))?;
        }
        if both.iter().any(|c| c == "until_ts") {
            run(format!("UPDATE {then}.{table} SET until_ts = (SELECT n.until_ts FROM main.{table} n WHERE {on} LIMIT 1)"))?;
        }
    }
    for may in MAY {
        let c = may.column;
        let Some((table, id)) = held_in(conn, then, may)? else {
            continue;
        };
        let own = format!("{then}.{table}.{c}");
        // The present row, whole: a project's with what is about its folder.
        let now = match may.table {
            "projects" if !columns(conn, "main", "project_rows")?.is_empty() => "project_rows",
            other => other,
        };
        let (now_has, then_has) = match present {
            true => (columns(conn, "main", now)?, columns(conn, then, table)?),
            false => (vec![], vec![]),
        };
        let has = |c: &str| {
            [&now_has, &then_has]
                .iter()
                .all(|t| t.iter().any(|b| b == c))
        };
        let known = has(c) && may.only_same.is_none_or(has);
        let same = match may.only_same {
            _ if !known => "0".to_string(),
            Some(a) => format!("n.id = {id} AND n.{a} = {then}.{table}.{a}"),
            None => format!("n.id = {id}"),
        };
        if known {
            // First what is known, so that the strict value below is not taken for the copy's own.
            let value = may.now.replace("{c}", &own);
            run(format!(
                "UPDATE {then}.{table} SET {c} = (SELECT {value} FROM main.{now} n WHERE {same}) \
                 WHERE EXISTS (SELECT 1 FROM main.{now} n WHERE {same})"
            ))?;
        }
        if let Some(strict) = may.unknown {
            let rest = match known {
                true => format!(" WHERE NOT EXISTS (SELECT 1 FROM main.{now} n WHERE {same})"),
                false => String::new(),
            };
            run(format!(
                "UPDATE {then}.{table} SET {c} = {}{rest}",
                strict.replace("{c}", c)
            ))?;
        }
    }
    // A service's tool goes ahead only by what the person chooses now, which is put in after this (`COUNTS`).
    if !columns(conn, then, "service_tools")?.is_empty() {
        run(format!(
            "UPDATE {then}.service_tools SET choice = 'ask' WHERE choice = 'allow'"
        ))?;
    }
    if !columns(conn, then, "budget_allowed")?.is_empty() {
        run(format!("DELETE FROM {then}.budget_allowed"))?;
    }
    Ok(())
}

/// What Workroom counts or remembers so that a limit holds, which going back does not undo: what agents used
/// (`meter` and `searches`, for budgets; the next start ends a search that was under way in a copy), which budgets were
/// told of, the webhooks taken in (one is not taken twice), and when a tool server was changed (an answer given for the
/// tool before it does not hold for the one after); and what each service says of its tools now, with what the person chooses for them now. And what the person said to agents' suggestions,
/// with each change of an agent's notes: the notes are files, which stay as they are, so a suggestion that was dismissed
/// or approved since does not wait for them again. The same goes for the messages they were asked to let pass to another
/// project (`crossings`).
const COUNTS: &[&str] = &[
    "meter",
    SEARCHES,
    "budget_marks",
    "hook_seen",
    "mcp_changes",
    "suggestions",
    "note_changes",
    "service_tools",
    "crossings",
];
const SEARCHES: &str = "searches";

/// What is not about the work but about the projects' own folders, which going back does not touch: there it says what
/// is so now. What a finish that was cut half way left in one; and the agents' files, each time one was seen to say
/// something else or to be another agent's: what counts a turn (`meter`) or a suggestion as an agent's goes by that.
const OF_THE_DISK: &[&str] = &["finish_half", VERSIONS];
const VERSIONS: &str = "agent_versions";

/// Which agent of its name an agent is now, and how much of that was read out of the record: all of it as it is in the
/// present database, or the next start would read the record's history in once more. Where the present one cannot say,
/// a suggestion that waits in the copy could be for the agent before: none stays, as with a permission.
fn agents_as_now(conn: &Connection, then: &str, present: bool) -> Result<(), String> {
    let run = |sql: String| conn.execute(&sql, []).map(|_| ()).map_err(err);
    if !present || shared(conn, then, VERSIONS)?.is_empty() {
        if !columns(conn, then, "suggestions")?.is_empty() {
            run(format!(
                "DELETE FROM {then}.suggestions WHERE state = 'open'"
            ))?;
        }
        return Ok(());
    }
    let both = shared(conn, then, "upkeep")?.join(", ");
    if !both.is_empty() {
        let names = crate::track::older::FILLED_IN
            .map(|n| format!("'{n}'"))
            .join(", ");
        run(format!("DELETE FROM {then}.upkeep WHERE name IN ({names})"))?;
        run(format!(
            "INSERT INTO {then}.upkeep ({both}) SELECT {both} FROM main.upkeep WHERE name IN ({names})"
        ))?;
    }
    Ok(())
}

/// The row of `upkeep` with what the "always allow" answers were given for (`engine/taken_up.rs`).
pub const GIVEN_FOR: &str = "answers_given_for";

/// The answers that stay are those of the present database, so what they were given for is as it is there. Where that one
/// cannot say, no answer stays, and the next start begins with its settings.
fn given_for_as_now(conn: &Connection, then: &str, present: bool) -> Result<(), String> {
    let both = shared(conn, then, "upkeep")?.join(", ");
    if both.is_empty() {
        return Ok(());
    }
    let mut sql = format!("DELETE FROM {then}.upkeep WHERE name = '{GIVEN_FOR}';");
    if present {
        sql += &format!("INSERT INTO {then}.upkeep ({both}) SELECT {both} FROM main.upkeep WHERE name = '{GIVEN_FOR}'");
    }
    conn.execute_batch(&sql).map_err(err)
}

/// Which messages still wait for the person's yes to go to another project: those that wait in the present database, taken
/// over with [`COUNTS`], of the tasks the copy has. Where the present one cannot say it, none does.
fn asks_as_now(conn: &Connection, then: &str, present: bool) -> Result<(), String> {
    if columns(conn, then, "crossings")?.is_empty() {
        return Ok(());
    }
    let known = present && !columns(conn, "main", "crossings")?.is_empty();
    let which = if known {
        format!(" AND from_task NOT IN (SELECT id FROM {then}.tasks)")
    } else {
        String::new()
    };
    conn.execute(
        &format!(
            "UPDATE {then}.crossings SET state = 'closed' WHERE state IN ('open', 'going'){which}"
        ),
        [],
    )
    .map(|_| ())
    .map_err(err)
}

/// Forget the changes of agents' notes that were under way when the copy was made: the files did not go back, so there is
/// nothing of them to go on with. One that is under way in the present database is taken over with the others after this
/// (`keep_counts`), where the copy has the table. A copy from before the table existed takes over none of its rows, that
/// one neither: it gets an empty table, whose numbers go on ([`newer_tables`]).
fn no_cut_changes(conn: &Connection, then: &str) -> Result<(), String> {
    if columns(conn, then, "note_changes")?
        .iter()
        .any(|c| c == "done")
    {
        conn.execute(
            &format!("DELETE FROM {then}.note_changes WHERE done = 0"),
            [],
        )
        .map_err(err)?;
    }
    Ok(())
}

fn keep_counts(conn: &Connection, then: &str) -> Result<(), String> {
    for table in OF_THE_DISK {
        if !shared(conn, then, table)?.is_empty() {
            conn.execute(&format!("DELETE FROM {then}.{table}"), [])
                .map_err(err)?;
        }
    }
    // A copy from before agents had skills has no column for which changes are of one: without it they would all be of notes.
    let has = |of: &str| columns(conn, of, "note_changes");
    let kind = "kind".to_string();
    let there = has(then)?;
    if !there.is_empty() && !there.contains(&kind) && has("main")?.contains(&kind) {
        conn.execute_batch(&format!(
            "ALTER TABLE {then}.note_changes ADD COLUMN kind TEXT NOT NULL DEFAULT ''"
        ))
        .map_err(err)?;
    }
    // A copy from before searches were counted: what they used since still counts.
    make_in(conn, then, SEARCHES)?;
    for table in OF_THE_DISK.iter().chain(COUNTS) {
        let both = shared(conn, then, table)?.join(", ");
        if !both.is_empty() {
            conn.execute(
                &format!("INSERT OR REPLACE INTO {then}.{table} ({both}) SELECT {both} FROM main.{table}"),
                [],
            )
            .map_err(err)?;
        }
    }
    people_as_now(conn, then)?;
    pauses_as_now(conn, then)?;
    for of in uid::TABLES.iter().chain([&uid::WORKROOM]) {
        uid::as_now(conn, then, of)?;
    }
    db::tries::as_now(conn, then)?;
    sent_online(conn, then)?;
    cut_finishes(conn, then)
}

/// What was sent online stays there, whatever age the copy is of: the pull requests are those of now, of the tasks that
/// are open in the copy, or Workroom would open a second one for the same work, and miss that the first was merged.
fn sent_online(conn: &Connection, then: &str) -> Result<(), String> {
    if columns(conn, "main", "pull_requests")?.is_empty()
        || columns(conn, then, "pull_requests")?.is_empty()
    {
        return Ok(());
    }
    let all = shared(conn, then, "pull_requests")?.join(", ");
    conn.execute_batch(&format!(
        "DELETE FROM {then}.pull_requests; \
         INSERT INTO {then}.pull_requests ({all}) SELECT {all} FROM main.pull_requests WHERE task_id IN \
         (SELECT id FROM {then}.tasks WHERE state NOT IN ('merged', 'done', 'discarded'));"
    ))
    .map_err(err)
}

/// The people are who they are now, whatever age the copy is of: the record that goes on names them by their ids, and the
/// one who runs this computer stays the same one.
fn people_as_now(conn: &Connection, then: &str) -> Result<(), String> {
    if columns(conn, "main", "people")?.is_empty() {
        return Ok(());
    }
    let table = crate::people::TABLE.replace("EXISTS people", &format!("EXISTS {then}.people"));
    conn.execute_batch(&table).map_err(err)?;
    let all = shared(conn, then, "people")?.join(", ");
    conn.execute_batch(&format!(
        "UPDATE {then}.people SET computer = 0 WHERE EXISTS (SELECT 1 FROM main.people WHERE computer = 1); \
         INSERT OR REPLACE INTO {then}.people ({all}) SELECT {all} FROM main.people;"
    ))
    .map_err(err)
}

/// Make this table in a copy from before it was there, so that it can take over what the present database has in it.
fn make_in(conn: &Connection, then: &str, table: &str) -> Result<(), String> {
    if columns(conn, then, table)?.is_empty() {
        for (_, sql) in db::made_when_missing()?.iter().filter(|(t, _)| t == table) {
            let sql = sql.replacen("CREATE TABLE ", &format!("CREATE TABLE {then}."), 1);
            conn.execute_batch(&sql).map_err(err)?;
        }
    }
    Ok(())
}

/// An agent the person paused stays paused: one that is paused now, and one that is in the copy, or going back would start
/// what they had held.
fn pauses_as_now(conn: &Connection, then: &str) -> Result<(), String> {
    const TABLE: &str = "agent_pauses";
    if columns(conn, "main", TABLE)?.is_empty() {
        return Ok(());
    }
    // A copy from before agents could be paused.
    make_in(conn, then, TABLE)?;
    let all = shared(conn, then, TABLE)?.join(", ");
    conn.execute_batch(&format!(
        "INSERT OR REPLACE INTO {then}.{TABLE} ({all}) SELECT {all} FROM main.{TABLE};"
    ))
    .map_err(err)
}

/// A finish that was going in when Workroom stopped, with no start since to look at what it left staged in the project:
/// only its row in the line knows of that. It is kept with the project, as a start does (`Engine::finish_recover`), or the
/// next finish would be refused over a change that nobody can name. Where nothing was left, the next look says so. One with
/// something `still` to be done has its work in: it left nothing staged.
fn cut_finishes(conn: &Connection, then: &str) -> Result<(), String> {
    let there = columns(conn, "main", "finish_line")?;
    if there.is_empty() || columns(conn, then, "finish_half")?.is_empty() {
        return Ok(());
    }
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO {then}.finish_half (project_id, task_id, seen, was, tip) \
             SELECT f.project_id, f.task_id, f.seen, t.base_sha, f.tip FROM main.finish_line f \
             JOIN main.tasks t ON t.id = f.task_id WHERE f.state = 'going' AND f.tip != '' AND f.still = ''"
        ),
        [],
    )
    .map(|_| ())
    .map_err(err)
}

/// Stop what the copy says ran or waited to run: the table, the columns this needs, what is done to it.
const STOPPED: &[(&str, &[&str], &str)] = &[
    ("resume_after_limit", &[], "DELETE FROM {t}"),
    ("turn_line", &[], "DELETE FROM {t}"),
    ("turn_behind", &[], "DELETE FROM {t}"),
    // What an account had used of its plan then says nothing of now: it is asked again.
    ("account_use", &[], "DELETE FROM {t}"),
    // Finished work goes in when the person presses Finish again. One that was sent back waits for them already.
    (
        "finish_line",
        &["state"],
        "DELETE FROM {t} WHERE state != 'left'",
    ),
    // No command after Finish of then is waited for.
    ("finish_command", &[], "DELETE FROM {t}"),
    ("queued", &["held"], "UPDATE {t} SET held = 1"),
    ("messages", &["state"], "UPDATE {t} SET state = 'held' WHERE state = 'waiting'"),
    (
        "permissions",
        &["answered_ts"],
        "UPDATE {t} SET state = 'cancelled', answered_ts = {now} WHERE state = 'pending'",
    ),
    (
        "turns",
        &["outcome"],
        "UPDATE {t} SET state = 'interrupted', ended_ts = {now}, \
         outcome = 'a copy of the database from while this turn ran was put back' WHERE state = 'running'",
    ),
    // A turn that a restart had cut, and that was to start again (`engine/rest.rs` has these words).
    (
        "turns",
        &["outcome"],
        "UPDATE {t} SET outcome = replace(outcome, '; it goes on by itself', '; it did not go on by itself') \
         WHERE state = 'interrupted' AND id IN (SELECT MAX(id) FROM {t} GROUP BY session_id)",
    ),
    (
        "sessions",
        &["role"],
        "UPDATE {t} SET state = CASE role WHEN 'author' THEN 'idle' ELSE 'ended' END WHERE state = 'running'",
    ),
    (
        "tasks",
        &["note"],
        "UPDATE {t} SET state = 'idle', note = 'a copy of the database was put back' WHERE state = 'working'",
    ),
    (
        "tasks",
        &["update_after"],
        "UPDATE {t} SET update_after = '' WHERE update_after != ''",
    ),
    // A team chat: whose turn it is, and who is next.
    (
        "rooms",
        &["queue", "current", "turn"],
        "UPDATE {t} SET queue = '[]', current = 0, turn = 0",
    ),
    (
        "meter",
        &["state"],
        "UPDATE {t} SET state = 'interrupted', ended_ts = {now} WHERE state = 'running'",
    ),
    (
        "projects",
        &["paused_ts", "kind"],
        "UPDATE {t} SET paused_ts = {now} WHERE paused_ts = 0 AND kind = ''",
    ),
];

fn nothing_goes_on(conn: &Connection, then: &str, now: i64) -> Result<(), String> {
    for (table, needs, sql) in STOPPED {
        let there = columns(conn, then, table)?;
        if there.is_empty() || !needs.iter().all(|c| there.iter().any(|t| t == c)) {
            continue;
        }
        let sql = sql
            .replace("{t}", &format!("{then}.{table}"))
            .replace("{now}", &now.to_string());
        conn.execute(&sql, []).map_err(err)?;
    }
    db::commands::stop_in_copy(conn, then)
}

/// Take over what the record is checked against, row for row.
fn take_anchors(conn: &Connection, then: &str) -> Result<(), String> {
    for (table, all) in [
        ("ledger_index", "seq, hash"),
        ("ledger_intent", "one, seq, hash, line"),
    ] {
        if columns(conn, "main", table)?.is_empty() {
            return Err(format!("{NO_ANCHORS} {table}"));
        }
        conn.execute_batch(&format!(
            "DELETE FROM {then}.{table}; INSERT INTO {then}.{table} ({all}) SELECT {all} FROM main.{table};"
        ))
        .map_err(err)?;
    }
    Ok(())
}

/// Can what the record is checked against be read, every row? A database damaged elsewhere still has it.
fn anchors_read(conn: &Connection) -> bool {
    [
        "SELECT count(seq + length(hash)) FROM ledger_index NOT INDEXED",
        "SELECT count(seq + length(hash) + length(line)) FROM ledger_intent",
    ]
    .iter()
    .all(|sql| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).is_ok())
}

/// Take over this alone, into the file made ready without the rest of the present database.
fn alone_into(
    conn: &Connection,
    at: &Path,
    take: impl Fn(&Connection, &str) -> Result<(), String>,
) -> Result<(), String> {
    conn.execute("ATTACH ?1 AS then_", [at.to_string_lossy()])
        .map_err(err)?;
    let taken = (|| {
        conn.execute_batch("BEGIN IMMEDIATE").map_err(err)?;
        take(conn, "then_")?;
        conn.execute_batch("COMMIT").map_err(err)
    })();
    if taken.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    conn.execute_batch("DETACH then_").map_err(err)?;
    taken
}

/// Make the file `at`, a copy of the copy, ready to be the database. With `present` it takes over what does not go back.
fn make_ready(
    at: &Path,
    present: Option<&Connection>,
    home: &Path,
    now: i64,
    detail: &Value,
) -> Result<(), String> {
    // The index of what was said is made anew from the events that are put back, by the next start's upkeep.
    let copy = Connection::open(at).map_err(err)?;
    crate::said_index::leave_out(&copy)?;
    // Broken pages of it may be left in the file, which belong to nothing: only a file written anew is without them.
    if !matches!(copies::quick_check(&copy, "(1)"), Ok(said) if said == "ok") {
        copy.execute_batch("VACUUM").map_err(err)?;
    }
    drop(copy);
    // The record's tables, for a copy from before it had both.
    drop(store::Store::open(at)?);
    number_once(at)?;
    match present {
        Some(conn) => {
            conn.execute("ATTACH ?1 AS then_", [at.to_string_lossy()])
                .map_err(err)?;
            let made = fill(conn, "then_", home, now, detail);
            conn.execute_batch("DETACH then_").map_err(err)?;
            made?;
        }
        None => fill(
            &Connection::open(at).map_err(err)?,
            "main",
            home,
            now,
            detail,
        )?,
    }
    // All of it in the one file that is renamed, with nothing in a write-ahead log beside it.
    Connection::open(at)
        .and_then(|c| c.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(())))
        .map_err(err)
}

/// [`make_ready`] in the database named `then`: beside the present one, or alone (`main`) where there is none to read.
fn fill(
    conn: &Connection,
    then: &str,
    home: &Path,
    now: i64,
    detail: &Value,
) -> Result<(), String> {
    let present = then != "main";
    let made = (|| {
        conn.execute_batch("BEGIN IMMEDIATE").map_err(err)?;
        if present {
            take_anchors(conn, then)?;
        }
        keep_numbers(conn, then, numbered(conn, then)?, home, present)?;
        permissions_as_now(conn, then, present)?;
        no_cut_changes(conn, then)?;
        if present {
            keep_counts(conn, then)?;
        }
        agents_as_now(conn, then, present)?;
        given_for_as_now(conn, then, present)?;
        asks_as_now(conn, then, present)?;
        // After all that is taken over by what the copy has a place for.
        keep_numbers(conn, then, newer_tables(conn, then)?, home, present)?;
        nothing_goes_on(conn, then, now)?;
        // Written with the data itself, so that whichever Workroom opens this database next can say it in the record.
        conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {then}.database_log (id INTEGER PRIMARY KEY, actor TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL); \
             DELETE FROM {then}.database_log;"
        ))
        .map_err(err)?;
        // What the record does not have yet of the present database's own.
        if present && !columns(conn, "main", "database_log")?.is_empty() {
            conn.execute_batch(&format!(
                "INSERT INTO {then}.database_log (actor, action, detail) SELECT actor, action, detail FROM main.database_log ORDER BY id;"
            ))
            .map_err(err)?;
        }
        conn.execute(
            &format!("INSERT INTO {then}.database_log (actor, action, detail) VALUES ('person', 'database.put_back', ?1)"),
            [detail.to_string()],
        )
        .map_err(err)?;
        conn.execute_batch("COMMIT").map_err(err)
    })();
    if made.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    made
}

/// Put `copy` back as the database of `home`.
pub fn put_back(home: &Path, copy: &Copy, now: i64) -> Result<Done, String> {
    if copy.version > db::VERSION {
        return Err(format!(
            "this copy was made by a newer Workroom (it is version {}, this one knows {}): put it back with that one. Nothing was changed.",
            copy.version,
            db::VERSION
        ));
    }
    let from = copies::folder(home).join(&copy.name);
    let version = copies::check(&from).map_err(|e| {
        format!(
            "the copy {} is no good: {e}. Nothing was changed.",
            copy.name
        )
    })?;
    let _held = copies::hold(home, true)?.ok_or(RUNNING)?;
    let named = crate::paths::db_file(home);
    let there = fs::symlink_metadata(&named).is_ok();
    // Where a link stands for it, the file it leads to is the database, and the link stays.
    let file = match there {
        true => fs::canonicalize(&named)
            .map_err(|e| format!("the database could not be found: {e}. Nothing was changed."))?,
        false => named,
    };
    let present = if there { alone(&file)? } else { None };
    let dir = copies::ready_folder(home)?;
    let free = copies::free(&dir);
    crate::backup::room_for(copy.bytes, free).map_err(|e| format!("{e}. Nothing was changed."))?;

    // Which version is put aside, for its name. One that cannot be read is named as the copy is.
    let was = present.as_ref().and_then(|c| db::version(c).ok());
    let (_, aside) = copies::free_name(home, now, was.unwrap_or(version), true);
    let at = copies::partial(&dir, &copy.name)?;
    let fresh = || -> Result<(), String> {
        fs::copy(&from, &at)
            .map(|_| ())
            .map_err(|e| format!("the copy could not be copied: {e}"))
    };
    let detail = |anchors: bool| {
        json!({"copy": copy.name, "made": copy.ts, "version": version, "kept": there.then_some(&aside),
            "record_checked_as_before": anchors})
    };
    let ready = (|| -> Result<(Option<String>, bool), String> {
        fresh()?;
        let unread = match &present {
            Some(conn) => match make_ready(&at, Some(conn), home, now, &detail(true)) {
                Ok(()) => None,
                Err(why) if damaged(&why) => Some(why),
                // Anything else, such as a full disk, is no reason to go back with less.
                Err(why) => return Err(why),
            },
            None if there => Some("the database cannot be read".into()),
            None => Some("there was no database".into()),
        };
        let mut anchors = unread.is_none();
        if unread.is_some() {
            let whole = present.as_ref().filter(|c| anchors_read(c));
            anchors = whole.is_some();
            fresh()?;
            make_ready(&at, None, home, now, &detail(anchors))?;
            if let Some(conn) = whole {
                alone_into(conn, &at, take_anchors)?;
            }
            // Nor is a person made anew who can still be read, nor given work another id: the record goes on naming them.
            if let Some(conn) = &present {
                let where_read = |taken: Result<(), String>| match taken {
                    Err(why) if !damaged(&why) => Err(why),
                    _ => Ok(()),
                };
                where_read(alone_into(conn, &at, people_as_now))?;
                where_read(alone_into(conn, &at, pauses_as_now))?;
                for of in uid::TABLES.iter().chain([&uid::WORKROOM]) {
                    where_read(alone_into(conn, &at, |c, then| uid::as_now(c, then, of)))?;
                }
            }
            uids_in_record(home, &at)?;
        }
        if copies::check(&at)? != version {
            return Err("the file made of the copy has another version".into());
        }
        copies::sync(&at)?;
        Ok((unread, anchors))
    })();
    let (unread, anchors) = match ready {
        Ok(taken) => taken,
        Err(e) => {
            let _ = fs::remove_file(&at);
            return Err(format!("{e}. The database is as it was."));
        }
    };
    let swapped = (|| -> Result<(), String> {
        if there {
            put_aside(&file, &dir.join(&aside))?;
        }
        take_place(&at, &file)
            .map_err(|e| format!("the copy could not take the database's place: {e}"))?;
        copies::sync(&dir)?;
        copies::sync(file.parent().unwrap_or(home))
    })();
    if let Err(e) = swapped {
        let _ = fs::remove_file(&at);
        return Err(e);
    }
    // Only now is the old file let go: until here it kept a Workroom that starts from opening it.
    drop(present);
    let aside = there.then_some(aside);
    let removed = copies::going(home, aside.as_deref());
    removed.iter().for_each(|name| copies::forget(home, name));
    Ok(Done {
        aside,
        unread,
        anchors,
        removed,
    })
}

/// Rename the file that was made ready over the database: on another disk, where a link led to, after a copy to there.
fn take_place(at: &Path, file: &Path) -> std::io::Result<()> {
    match fs::rename(at, file) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            let near = beside(file, ".partial");
            let _ = fs::remove_file(&near);
            let done = fs::copy(at, &near)
                .and_then(|_| fs::File::open(&near)?.sync_all())
                .and_then(|()| fs::rename(&near, file));
            if done.is_err() {
                let _ = fs::remove_file(&near);
            }
            done?;
            // The place is taken by now, whatever becomes of this file.
            let _ = fs::remove_file(at);
            Ok(())
        }
        other => other,
    }
}

/// Give the database a second name among the copies; its first one is then taken over by the rename. What a damaged one
/// still has beside it moves along: it is that file's, and SQLite would read it into the next one.
fn put_aside(file: &Path, aside: &Path) -> Result<(), String> {
    let said =
        |e: std::io::Error| format!("the database could not be put aside, and is as it was: {e}");
    // Without a second name for one file (another disk, a filesystem that has none), a copy of it.
    if fs::hard_link(file, aside).is_err() {
        if let Err(e) = fs::copy(file, aside) {
            let _ = fs::remove_file(aside);
            return Err(said(e));
        }
        copies::sync(aside)?;
    }
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(aside, fs::Permissions::from_mode(0o600)).map_err(said)?;
    let wal = beside(file, "-wal");
    if wal.exists() {
        let to = beside(aside, "-wal");
        fs::copy(&wal, &to).map_err(said)?;
        copies::sync(&to)?;
        fs::remove_file(&wal).map_err(said)?;
    }
    let _ = fs::remove_file(beside(file, "-shm"));
    Ok(())
}
