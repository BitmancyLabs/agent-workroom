//! The people of this Workroom, and who of them does what happens now.
//!
//! A person is a row of `people`: an id no other Workroom ever gives (`uid.rs`), and a name that may be empty. What is kept of a step
//! holds the id beside the word "person", never the name: a name changes, the record cannot. A row is never deleted, so an
//! old step still says who. What was kept before there were people has no id, and none is filled in: nobody knows it.
//! The row is the only place a name is kept ([`keep_name`]); the page asks for it once, and no agent is told it.
//!
//! There is one person so far, the one who runs this computer ([`own`]). Which person a request is from is answered in one
//! place, `api::person_of`: with a sign-in, whose account it is (`crates/signin`), which holds their id; the commands ask
//! [`own`].
//!
//! Who is at hand goes with the thread, as what set a workflow's run off does (`engine/acting.rs`): [`by`] says it for as
//! long as something runs, [`carried`] takes it along to a thread that goes on with what the person asked for, and whoever
//! writes a step or a row asks [`at_hand`]. What is done later keeps the id in its row and is done [`by`] that person.

use std::cell::RefCell;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::uid;

thread_local! {
    static AT_HAND: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The field of a record entry's detail that holds the person's id, and the column of the rows that keep one.
pub const FIELD: &str = "person_id";

/// The table. `computer` is 1 for the person who runs this computer: one row at most. `name_asked_ts` is when they said
/// their name, took it away, or put the page's question for it off (0: none of these yet, so the page asks).
pub const TABLE: &str = "
CREATE TABLE IF NOT EXISTS people (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', computer INTEGER NOT NULL DEFAULT 0,
  created_ts INTEGER NOT NULL, removed_ts INTEGER NOT NULL DEFAULT 0, name_asked_ts INTEGER NOT NULL DEFAULT 0);
CREATE UNIQUE INDEX IF NOT EXISTS people_computer ON people (computer) WHERE computer = 1;
";

/// Who is at hand on this thread; empty when nobody is, or nobody knows who.
pub fn at_hand() -> String {
    AT_HAND.with(|p| p.borrow().clone())
}

/// Puts back who was at hand, also when what ran meanwhile panics.
struct Back(String);

impl Drop for Back {
    fn drop(&mut self) {
        AT_HAND.with(|p| p.replace(std::mem::take(&mut self.0)));
    }
}

/// Run `f` as what this person does. An empty id: nobody knows who.
pub fn by<T>(id: &str, f: impl FnOnce() -> T) -> T {
    let _back = Back(AT_HAND.with(|p| p.replace(id.to_string())));
    f()
}

/// `f`, to be run on another thread as what the person at hand here does. For what goes on with the person's own request;
/// never for a thread that lives on to do other things.
pub fn carried<T>(f: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let id = at_hand();
    move || by(&id, f)
}

/// The person who runs this computer, made with a new id when there is none yet: the first start does it, or a command
/// that writes to the record before one. That is who uses the page on this computer without signing in, and whoever gives a
/// command in its terminal. The id is not the same for ever: a database that is put back or made anew may name another,
/// until the next start when the page's password is somebody's ([`at_start`]).
pub fn own(conn: &Connection) -> Result<String, String> {
    let find = || {
        conn.query_row("SELECT id FROM people WHERE computer = 1", [], |r| r.get(0))
            .optional()
            .map_err(err)
    };
    if let Some(id) = find()? {
        return Ok(id);
    }
    // Read again when it says no: another program may have made it in this very moment.
    make(conn, None, true).or_else(|why| find()?.ok_or(why))
}

/// [`own`], for a command that has no database open: the table is made when Workroom has not started yet.
pub fn own_in(file: &std::path::Path) -> Result<String, String> {
    let conn = Connection::open(file).map_err(err)?;
    conn.busy_timeout(store::giving_way::WAIT).map_err(err)?;
    conn.execute_batch(TABLE).map_err(err)?;
    own(&conn)
}

/// Who runs this computer from this start on. `named` is the id in the account of the page's sign-in
/// (`signin::account`), which outlives the database: one that is put back or made anew may not know them, and another was
/// just made in their place. There must never be two of one person, so they are made again with the id they had, and run
/// this computer; the one just made keeps their row, not that place. One who has a row stays as they are. And where the
/// person here has something already, the account is another data folder's ([`is_strange`]): nobody changes.
pub fn at_start(file: &std::path::Path, named: Option<&str>) -> Result<String, String> {
    let conn = Connection::open(file).map_err(err)?;
    conn.busy_timeout(store::giving_way::WAIT).map_err(err)?;
    if let Some(id) = named {
        // Takes the write lock when it begins: it reads first, then writes.
        let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate).map_err(err)?;
        if standing(&tx, id)? == Standing::Unknown && !is_strange(&tx, id)? {
            tx.execute("UPDATE people SET computer = 0 WHERE computer = 1", [])
                .map_err(err)?;
            make(&tx, Some(id), true)?;
        }
        tx.commit().map_err(err)?;
    }
    own(&conn)
}

/// What this database knows of a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Here,
    Removed,
    /// They have no row: a person of another data folder, or of a database that was there before.
    Unknown,
}

/// What this database knows of the person with this id.
pub fn standing(conn: &Connection, id: &str) -> Result<Standing, String> {
    let ts = conn
        .query_row("SELECT removed_ts FROM people WHERE id = ?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .optional()
        .map_err(err)?;
    Ok(match ts {
        None => Standing::Unknown,
        Some(0) => Standing::Here,
        Some(_) => Standing::Removed,
    })
}

/// Why nobody signs in with an account of somebody this database does not know.
pub const STRANGE: &str = "nobody can sign in: this page password belongs to a person this data folder does not know \
     (page-account, beside the settings file, names them). Another data folder may have been started with the same settings. \
     If this is your data folder, delete page-account on the machine that runs Workroom: the password is then yours";

/// Is the account's person (`named`) somebody else than the one whose data this is? So when they have no row here, and
/// the person who runs the computer has something: a name, or anything kept with their id. One who was only just made has
/// nothing, and gives the account's person their place ([`at_start`]).
pub fn is_strange(conn: &Connection, named: &str) -> Result<bool, String> {
    // A database from before there were people, which `workroom password` may find: the next start makes the first one.
    let people = conn
        .prepare("SELECT 1 FROM sqlite_master WHERE name = 'people'")
        .and_then(|mut ask| ask.exists([]))
        .map_err(err)?;
    if !people || standing(conn, named)? != Standing::Unknown {
        return Ok(false);
    }
    let own: Option<(String, String)> = conn
        .query_row("SELECT id, name FROM people WHERE computer = 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .map_err(err)?;
    let Some((id, name)) = own else {
        return Ok(false);
    };
    if !name.is_empty() {
        return Ok(true);
    }
    for (table, column) in kept_with(conn)? {
        let ask = format!("SELECT EXISTS (SELECT 1 FROM \"{table}\" WHERE \"{column}\" = ?1)");
        if conn.query_row(&ask, [&id], |r| r.get(0)).map_err(err)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every column of the database that holds a person's id, by its name ([`FIELD`], or one that ends like it, and who made
/// a task), so that one added later counts too. Not of a virtual table: SQLite would have to open it to say its columns,
/// and a damaged index of what was said (`crate::said_index`) must stop no start.
fn kept_with(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut ask = conn
        .prepare(
            "SELECT m.name, c.name FROM sqlite_master m JOIN pragma_table_info(m.name) c \
             WHERE m.type = 'table' AND m.sql NOT LIKE 'CREATE VIRTUAL%' AND (c.name GLOB '*person_id' OR c.name = 'made_by_id')",
        )
        .map_err(err)?;
    let found = ask
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    found.collect::<Result<_, _>>().map_err(err)
}

/// The person a database row was kept with: empty for one from before people were kept. A read that forgot to ask for
/// the column would say the same, so the tests stop there.
pub fn of(row: &serde_json::Value) -> &str {
    debug_assert!(
        row.get(FIELD).is_some(),
        "{FIELD} was not read with the row"
    );
    row[FIELD].as_str().unwrap_or("")
}

/// Make a person. `id` is for Workroom's own code alone, never from a request: it makes a person again whose row an older
/// backup did not have. One who is there stays as they are, and one computer has one person who runs it (`computer`): where
/// somebody already does, nobody is made.
pub fn make(conn: &Connection, id: Option<&str>, computer: bool) -> Result<String, String> {
    let id = match id {
        Some(id) => id.to_string(),
        None => uid::new(conn)?,
    };
    conn.execute(
        "INSERT OR IGNORE INTO people (id, computer, created_ts) VALUES (?1, ?2, ?3)",
        params![id, computer, ledger::record::now_ts() as i64],
    )
    .map_err(err)?;
    let there = conn
        .query_row("SELECT 1 FROM people WHERE id = ?1", [&id], |_| Ok(()))
        .optional()
        .map_err(err)?;
    there
        .map(|()| id)
        .ok_or_else(|| "database: somebody else already runs this computer".to_string())
}

/// The most characters of a name, each as Unicode counts them.
pub const MAX_NAME: usize = 80;

/// A name as it is kept: plain text in any script, on one line, with no spaces at its ends; empty is "not said". The signs
/// that turn the direction of the text around are taken out without a word, since nobody sees them: a name copied from
/// another program may bring some along. What joins letters or emoji (U+200C, U+200D) belongs to the name and stays.
pub fn as_name(text: &str) -> Result<String, String> {
    let turns = |c: char| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name: String = text.chars().filter(|c| !turns(*c)).collect();
    let name = name.trim();
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("a name is one line of plain text".into());
    }
    let long = name.chars().count();
    if long > MAX_NAME {
        return Err(format!(
            "a name has at most {MAX_NAME} characters, and this one has {long}"
        ));
    }
    // Nothing in it that anybody would see.
    let unseen = |c: char| {
        c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
    };
    Ok(match name.chars().all(unseen) {
        true => String::new(),
        false => name.to_string(),
    })
}

/// A person's name, empty when they have not said it, and whether the page is to ask for it. `None`: they have no row.
pub fn name_of(conn: &Connection, id: &str) -> Result<Option<(String, bool)>, String> {
    conn.query_row(
        "SELECT name, name = '' AND name_asked_ts = 0 FROM people WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(err)
}

/// Everybody but this person who has said a name: their id and it.
pub fn others(conn: &Connection, id: &str) -> Result<Vec<(String, String)>, String> {
    let mut ask = conn
        .prepare("SELECT id, name FROM people WHERE name != '' AND id != ?1")
        .map_err(err)?;
    let found = ask
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    found.collect::<Result<_, _>>().map_err(err)
}

/// Keep a person's name ([`as_name`]), or with `None` only that they put the question off. Either way they are not asked
/// again. False: they have no row.
pub fn keep_name(conn: &Connection, id: &str, name: Option<&str>) -> Result<bool, String> {
    conn.execute(
        "UPDATE people SET name = coalesce(?2, name), name_asked_ts = ?3 WHERE id = ?1",
        params![id, name, ledger::record::now_ts() as i64],
    )
    .map(|rows| rows == 1)
    .map_err(err)
}

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(TABLE).unwrap();
        conn
    }

    #[test]
    fn the_computers_person_is_made_once() {
        let conn = people();
        let id = own(&conn).unwrap();
        assert_eq!(own(&conn).unwrap(), id);
        let n: i64 = conn
            .query_row("SELECT count(*) FROM people", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn a_person_is_made_again_with_the_id_they_had() {
        let conn = people();
        let own_id = own(&conn).unwrap();
        let other = make(&conn, None, false).unwrap();
        conn.execute("UPDATE people SET name = 'Ada' WHERE id = ?1", [&other])
            .unwrap();
        // One who is there stays as they are.
        assert_eq!(make(&conn, Some(&other), false).unwrap(), other);
        let name = |id: &str| -> Option<String> {
            conn.query_row("SELECT name FROM people WHERE id = ?1", [id], |r| r.get(0))
                .optional()
                .unwrap()
        };
        assert_eq!(name(&other).as_deref(), Some("Ada"));
        conn.execute("DELETE FROM people WHERE id = ?1", [&other])
            .unwrap();
        make(&conn, Some(&other), false).unwrap();
        assert_eq!(name(&other).as_deref(), Some(""));
        assert_eq!(own(&conn).unwrap(), own_id);
        // Nobody becomes who runs the computer beside the one who does.
        assert!(make(&conn, Some("another"), true).is_err());
        assert_eq!(name("another"), None);
        assert_eq!(own(&conn).unwrap(), own_id);
    }

    #[test]
    fn the_accounts_person_is_made_again_in_the_place_of_one_just_made_and_only_then() {
        let dir = testdir::TestDir::new("wr", "people-at-start");
        let file = dir.join("workroom.db");
        let just_made = own_in(&file).unwrap();
        assert_eq!(at_start(&file, None).unwrap(), just_made, "no account yet");
        for _ in 0..2 {
            assert_eq!(at_start(&file, Some("ada")).unwrap(), "ada");
        }
        let conn = Connection::open(&file).unwrap();
        let mut ask = conn
            .prepare("SELECT id, name, computer FROM people ORDER BY computer")
            .unwrap();
        let rows: Vec<(String, String, i64)> = ask
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let row = |id: &str, computer| (id.to_string(), String::new(), computer);
        assert_eq!(rows, [row(&just_made, 0), row("ada", 1)]);
        // Somebody who has a row stays as they are, also one who was removed.
        conn.execute(
            "UPDATE people SET removed_ts = 5 WHERE id = ?1",
            [&just_made],
        )
        .unwrap();
        assert_eq!(at_start(&file, Some(&just_made)).unwrap(), "ada");
        let is = |id: &str| standing(&conn, id).unwrap();
        assert_eq!(
            (is(&just_made), is("ada"), is("no row")),
            (Standing::Removed, Standing::Here, Standing::Unknown)
        );
    }

    #[test]
    fn a_name_or_anything_kept_with_their_id_keeps_the_computers_person_in_their_place() {
        for way in ["a name", "tasks.person_id", "tasks.made_by_id", "nothing"] {
            let dir = testdir::TestDir::new("wr", "people-strange");
            let file = dir.join("workroom.db");
            let own_id = own_in(&file).unwrap();
            let conn = Connection::open(&file).unwrap();
            conn.execute_batch(
                "CREATE TABLE tasks (id INTEGER PRIMARY KEY, person_id TEXT NOT NULL, made_by_id TEXT NOT NULL);
                 INSERT INTO tasks (person_id, made_by_id) VALUES ('', ''), ('somebody else', '')",
            )
            .unwrap();
            match way.split_once('.') {
                Some((_, column)) => {
                    let (person, made_by) = match column {
                        "person_id" => (own_id.as_str(), ""),
                        _ => ("", own_id.as_str()),
                    };
                    conn.execute(
                        "INSERT INTO tasks (person_id, made_by_id) VALUES (?1, ?2)",
                        [person, made_by],
                    )
                    .unwrap();
                }
                None if way == "a name" => {
                    conn.execute("UPDATE people SET name = 'Ada'", []).unwrap();
                }
                None => {}
            }
            let strange = way != "nothing";
            assert_eq!(is_strange(&conn, "ben").unwrap(), strange, "{way}");
            assert!(!is_strange(&conn, &own_id).unwrap(), "{way}");
            let (now, known) = match strange {
                true => (own_id.as_str(), Standing::Unknown),
                false => ("ben", Standing::Here),
            };
            assert_eq!(at_start(&file, Some("ben")).unwrap(), now, "{way}");
            assert_eq!(standing(&conn, "ben").unwrap(), known, "{way}");
        }
    }

    #[test]
    fn others_are_those_with_a_name_but_not_who_asks() {
        let conn = people();
        let [me, ada, _unnamed] = [true, false, false].map(|c| make(&conn, None, c).unwrap());
        for (id, name) in [(&me, "Sam"), (&ada, "Ada")] {
            assert!(keep_name(&conn, id, Some(name)).unwrap());
        }
        assert_eq!(others(&conn, &me).unwrap(), [(ada, "Ada".to_string())]);
    }

    #[test]
    fn a_name_is_kept_as_it_was_typed_and_nothing_that_turns_the_text_around() {
        for name in [
            "José",
            "Jose\u{301}",
            "李小龍",
            "محمد",
            "می\u{200c}خواهم",
            "Zoë 👩\u{200d}💻",
            "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
            "O'Neil <b>\"x\"</b>",
        ] {
            assert_eq!(as_name(name).as_deref(), Ok(name));
        }
        for (typed, kept) in [
            ("  Ada Lovelace \u{3000}", "Ada Lovelace"),
            ("\u{202e} Ada\u{202c}\u{2067}\u{200f}\u{61c} ", "Ada"),
            ("", ""),
            (" \u{200e} ", ""),
            ("\u{200b}\u{200d}", ""),
        ] {
            assert_eq!(as_name(typed).as_deref(), Ok(kept), "{typed:?}");
        }
        for wrong in ["Ada\nLovelace", "a\tb", "a\u{0}b", "a\u{2028}b"] {
            assert!(as_name(wrong).is_err(), "{wrong:?}");
        }
        assert!(as_name(&"李".repeat(MAX_NAME)).is_ok());
        assert!(as_name(&format!("  {}  ", "a".repeat(MAX_NAME))).is_ok());
        assert!(as_name(&"a".repeat(MAX_NAME + 1)).is_err());
    }

    #[test]
    fn a_person_is_asked_for_their_name_until_they_answer_or_put_it_off() {
        let conn = people();
        let (ada, ben) = (own(&conn).unwrap(), make(&conn, None, false).unwrap());
        let is = |id: &str| name_of(&conn, id).unwrap();
        assert_eq!(is(&ada), Some((String::new(), true)));
        assert!(keep_name(&conn, &ada, None).unwrap());
        assert_eq!(is(&ada), Some((String::new(), false)));
        assert_eq!(is(&ben), Some((String::new(), true)), "each for themselves");
        // Two may have the same name.
        for id in [&ada, &ben] {
            assert!(keep_name(&conn, id, Some("Sam")).unwrap());
            assert_eq!(is(id), Some(("Sam".into(), false)));
        }
        assert!(keep_name(&conn, &ada, None).unwrap());
        assert_eq!(is(&ada), Some(("Sam".into(), false)), "the name stays");
        // One who took their name away has answered too.
        assert!(keep_name(&conn, &ben, Some("")).unwrap());
        assert_eq!(is(&ben), Some((String::new(), false)));
        assert!(!keep_name(&conn, "nobody", Some("x")).unwrap());
        assert_eq!(is("nobody"), None);
    }

    #[test]
    fn who_is_at_hand_goes_with_what_runs_and_no_further() {
        assert_eq!(at_hand(), "");
        by("a", || {
            assert_eq!(at_hand(), "a");
            let elsewhere = std::thread::spawn(at_hand).join().unwrap();
            assert_eq!(elsewhere, "", "a thread of its own starts with nobody");
            let along = std::thread::spawn(carried(at_hand)).join().unwrap();
            assert_eq!(along, "a");
            by("b", || assert_eq!(at_hand(), "b"));
            let cut = std::panic::catch_unwind(|| by("c", || panic!("cut")));
            assert!(cut.is_err());
            assert_eq!(at_hand(), "a", "also after a panic");
        });
        assert_eq!(at_hand(), "");
    }
}
