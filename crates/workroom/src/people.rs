//! The people of this Workroom, and who of them does what happens now.
//!
//! A person is a row of `people`: an id no other Workroom ever gives, and a name that may be empty. What is kept of a step
//! holds the id beside the word "person", never the name: a name changes, the record cannot. A row is never deleted, so an
//! old step still says who. What was kept before there were people has no id, and none is filled in: nobody knows it.
//!
//! There is one person so far, the one who runs this computer ([`own`]), and every request and every command is theirs.
//! Which person a request is from is answered in one place, `api::person_of`; the commands ask [`own`].
//!
//! Who is at hand goes with the thread, as what set a workflow's run off does (`engine/acting.rs`): [`by`] says it for as
//! long as something runs, [`carried`] takes it along to a thread that goes on with what the person asked for, and whoever
//! writes a step or a row asks [`at_hand`]. What is done later keeps the id in its row and is done [`by`] that person.

use std::cell::RefCell;

use rusqlite::{params, Connection, OptionalExtension};

thread_local! {
    static AT_HAND: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The field of a record entry's detail that holds the person's id, and the column of the rows that keep one.
pub const FIELD: &str = "person_id";

/// The table. `computer` is 1 for the person who runs this computer: one row at most.
pub const TABLE: &str = "
CREATE TABLE IF NOT EXISTS people (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', computer INTEGER NOT NULL DEFAULT 0,
  created_ts INTEGER NOT NULL, removed_ts INTEGER NOT NULL DEFAULT 0);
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
/// command in its terminal. The id is not the same for ever: a database that is put back or made anew may name another.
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
        None => new_id()?,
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

/// A UUID of version 7 (RFC 9562): the time in milliseconds, then 74 random bits.
fn new_id() -> Result<String, String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let mut b = crate::password::random::<16>()?;
    b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    b[6] = 0x70 | (b[6] & 0x0f);
    b[8] = 0x80 | (b[8] & 0x3f);
    let h = ledger::hex::hex(&b);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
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
    fn an_id_is_a_uuid_of_version_7_and_a_later_one_sorts_after() {
        let ids: Vec<String> = (0..3)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(2));
                new_id().unwrap()
            })
            .collect();
        for id in &ids {
            let parts: Vec<&str> = id.split('-').collect();
            assert_eq!(
                parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
                [8, 4, 4, 4, 12]
            );
            assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
            assert!(parts[2].starts_with('7'), "the version: {id}");
            assert!("89ab".contains(&parts[3][..1]), "the variant: {id}");
        }
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
        let ms = u64::from_str_radix(&ids[0].replace('-', "")[..12], 16).unwrap();
        assert!(ledger::record::now_ts().abs_diff(ms / 1000) < 60);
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
