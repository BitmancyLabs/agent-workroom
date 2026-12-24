//! An index of the words in what was said, so that a search of all conversations need not read every text.
//!
//! **It is a sieve only.** It names the events that may hold the words ([`Care::named`]); the search reads those and
//! decides as it does without it: which texts these are, who may see them, in what order (`engine/find_said.rs`). One
//! text too many costs a read; one too few would be a place not found. So whenever it cannot answer for certain it
//! says nothing, and the search reads every text.
//!
//! **What it holds**: of each event of [`KINDS`], which three characters stand together somewhere in its words, after
//! sign-in tokens were blanked and in lower case (`engine/event_words.rs`): not the texts themselves, nor where in a text
//! something stands. It is SQLite's own full-text index (FTS5, `trigram`). The lower case is made here on both sides, by
//! the same function as the search's, and SQLite is told to take letters as they are: so where the two would differ
//! about a letter never matters.
//!
//! **How it is never wrong without knowing it.** Triggers of the database put the number of every event of these kinds that
//! is written, changed or deleted on a list (`said_due`), whichever program does it; what puts its words into the index
//! takes it off, in the same transaction ([`write`]). An older Workroom, which knows no index, leaves the number on the
//! list. A search takes what is on the list for texts that may hold the words, and [`tend`] works the list off.
//!
//! **It is no part of what is kept.** Everything in it can be made again from the events. So it is not made when the
//! database is opened, which would copy the whole database first and keep a start waiting, but in the background after
//! ([`tend`]); a copy that is put back is put back without it ([`leave_out`]); and no fault in it stops a start, a write or
//! a search. An older Workroom does not see it.

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use rusqlite::{
    params, Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior,
};

/// The kinds of events it holds: every kind that a search looks through, whoever searches.
pub const KINDS: &[&str] = &[
    "prompt", "say", "ask", "answer", "note", "result", "workflow",
];

/// The same for a query.
macro_rules! kinds {
    () => {
        "('prompt', 'say', 'ask', 'answer', 'note', 'result', 'workflow')"
    };
}

/// Each write of an event adds a small part of its own to the index. Left to itself, FTS5 merges the parts there are in
/// the middle of some write, which then takes a tenth of a second. So that is switched off (`automerge`), and [`tend`]
/// merges them; only where it did not get to it for 64 parts of one size does a write do so (`crisismerge`).
///
/// `said_fill` has one row: by which rules the index was made ([`RULES`]), up to which event the older ones are still to
/// be added (0: none is), and whether words of deleted events are still to be cleared out of it.
const MAKE: &str = concat!(
    "CREATE TABLE said_fill (one INTEGER PRIMARY KEY CHECK (one = 1), rules INTEGER NOT NULL, upto INTEGER NOT NULL,
  gone INTEGER NOT NULL DEFAULT 0);
CREATE TABLE said_due (id INTEGER PRIMARY KEY);
CREATE VIRTUAL TABLE said_words USING fts5(words, content='', contentless_delete=1, detail='none',
  tokenize='trigram case_sensitive 1');
INSERT INTO said_words (said_words, rank) VALUES ('automerge', 0), ('crisismerge', 64);
CREATE TRIGGER said_new AFTER INSERT ON events WHEN NEW.kind IN ",
    kinds!(),
    " BEGIN INSERT OR IGNORE INTO said_due (id) VALUES (NEW.id); END;
CREATE TRIGGER said_changed AFTER UPDATE OF id, kind, data ON events WHEN OLD.kind IN ",
    kinds!(),
    " OR NEW.kind IN ",
    kinds!(),
    " BEGIN INSERT OR IGNORE INTO said_due (id) VALUES (OLD.id), (NEW.id); END;
CREATE TRIGGER said_gone AFTER DELETE ON events WHEN OLD.kind IN ",
    kinds!(),
    " BEGIN INSERT OR IGNORE INTO said_due (id) VALUES (OLD.id); END;"
);

/// What decides which words of an event the index holds: this file's tables, what the words of an event are, what a token
/// is, and which letters have a lower case. An index made by other rules is made anew. A comment changed in one of
/// these files does so too, once, which costs some seconds in the background and nothing else.
const RULES: i64 = {
    let unicode = char::UNICODE_VERSION;
    let mut sum = digest(0xcbf2_9ce4_8422_2325, MAKE.as_bytes());
    sum = digest(sum, include_bytes!("engine/event_words.rs"));
    sum = digest(sum, include_bytes!("../../agent/src/guards.rs"));
    digest(sum, &[unicode.0, unicode.1, unicode.2]) as i64
};

/// FNV-1a, which a constant can be worked out with.
const fn digest(mut sum: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        sum = (sum ^ bytes[i] as u64).wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    sum
}

/// The most groups of three characters a search asks for; more of a long text would name hardly fewer events.
const MOST_ASKED: usize = 48;
/// The most one transaction adds, in texts and in bytes of them: some milliseconds of the write lock.
const BATCH: usize = 64;
const BATCH_BYTES: usize = 64 << 10;
/// How many pages of the index one transaction writes anew, while parts are merged or deleted words cleared out.
const MERGE_PAGES: i64 = 32;
/// After how many new parts they are merged.
const PARTS: usize = 16;

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

/// A transaction that takes the write lock as it begins (`db::write_tx`), with SQLite's own error.
fn write_tx(conn: &Connection) -> rusqlite::Result<Transaction<'_>> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
}

/// One short transaction of the upkeep.
fn step<T>(
    conn: &Connection,
    work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    #[cfg(test)]
    STEPS.set(STEPS.get() + 1);
    let tx = write_tx(conn)?;
    let done = work(&tx)?;
    tx.commit()?;
    Ok(done)
}

/// Is this no fault of the index: the database is in use, the disk is full or stalls, or somebody stopped it?
fn passing(e: &rusqlite::Error) -> bool {
    in_use(e)
        || matches!(
            e.sqlite_error_code(),
            Some(
                ErrorCode::OperationInterrupted
                    | ErrorCode::SystemIoFailure
                    | ErrorCode::DiskFull
                    | ErrorCode::OutOfMemory
                    | ErrorCode::CannotOpen
            )
        )
}

fn in_use(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

/// What this program knows of the index beside what the database says.
#[derive(Default)]
pub struct Care {
    /// Something of it could not be read or written: it is asked no more until it is made anew.
    wrong: AtomicBool,
    /// It was looked through since the start, and since a backup that a damaged database failed.
    pub looked: AtomicBool,
    /// It is being tended now.
    pub busy: AtomicBool,
    /// Not tended again before this time.
    pub next: AtomicI64,
    /// How many events were written into it since its parts were merged.
    fresh: AtomicUsize,
}

impl Care {
    /// Say once that something is wrong with it.
    pub fn is_wrong(&self, why: &str) {
        if !self.wrong.swap(true, Ordering::Relaxed) {
            eprintln!(
                "workroom: the index of what was said is damaged ({why}); a search reads the texts themselves until it is built again"
            );
        }
    }

    /// Have the searches do without it, or not, to compare the two.
    #[cfg(test)]
    pub fn set_aside(&self, on: bool) {
        self.wrong.store(on, Ordering::Relaxed);
    }

    /// The events that may hold `lower`, the words in lower case, and no others of these kinds; None where the index
    /// cannot say it for certain. `conn` must show one moment all through the call and the search's own list of events.
    pub fn named(&self, conn: &Connection, kinds: &[&str], lower: &str) -> Option<HashSet<i64>> {
        if self.wrong.load(Ordering::Relaxed) || !kinds.iter().all(|k| KINDS.contains(k)) {
            return None;
        }
        let asked = question(lower)?;
        match whole(conn).and_then(|whole| whole.then(|| ids(conn, &asked)).transpose()) {
            Ok(ids) => ids,
            Err(e) if passing(&e) => None,
            Err(e) => {
                self.is_wrong(&e.to_string());
                None
            }
        }
    }
}

/// The words as FTS5 is asked for them: every three characters that stand together in them, in any place. None for
/// fewer than three, and for a character that ends a text for SQLite.
fn question(lower: &str) -> Option<String> {
    let chars: Vec<char> = lower.chars().collect();
    if chars.len() < 3 || chars.contains(&'\0') {
        return None;
    }
    let all: BTreeSet<String> = chars.windows(3).map(|w| w.iter().collect()).collect();
    let step = all.len().div_ceil(MOST_ASKED);
    let asked: Vec<String> = all
        .iter()
        .step_by(step)
        .map(|three| format!("\"{}\"", three.replace('"', "\"\"")))
        .collect();
    Some(asked.join(" AND "))
}

fn is_there(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    conn.prepare_cached("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)")?
        .query_row([table], |r| r.get(0))
}

/// Up to which event the older ones are still to be added, and whether words are to be cleared out; None where there is no
/// index, or one by other rules.
fn fill(conn: &Connection) -> rusqlite::Result<Option<(i64, bool)>> {
    if !is_there(conn, "said_fill")? {
        return Ok(None);
    }
    conn.prepare_cached("SELECT upto, gone FROM said_fill WHERE rules = ?1")?
        .query_row([RULES], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
}

/// Whether every event is in it or on the list.
fn whole(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(fill(conn)?.is_some_and(|(upto, _)| upto == 0))
}

fn ids(conn: &Connection, asked: &str) -> rusqlite::Result<HashSet<i64>> {
    let mut named = HashSet::new();
    let mut st = conn.prepare_cached("SELECT rowid FROM said_words WHERE said_words MATCH ?1")?;
    for id in st.query_map([asked], |r| r.get(0))? {
        named.insert(id?);
    }
    for id in conn
        .prepare_cached("SELECT id FROM said_due")?
        .query_map([], |r| r.get(0))?
    {
        named.insert(id?);
    }
    Ok(named)
}

/// Put an event's words in, and take it off the list.
fn put(conn: &Connection, id: i64, words: &str) -> rusqlite::Result<()> {
    conn.prepare_cached("INSERT INTO said_words (rowid, words) VALUES (?1, ?2)")?
        .execute(params![id, words])?;
    conn.prepare_cached("DELETE FROM said_due WHERE id = ?1")?
        .execute([id])
        .map(|_| ())
}

/// Write an event with `insert`, which gives its number, and its words into the index in the same transaction; no `words`
/// for one of another kind. The event is what matters: where the index does not take the words, the event is written
/// without them, and `care` is told what is wrong with the index.
pub fn write(
    care: &Care,
    conn: &Connection,
    words: Option<&str>,
    insert: impl Fn(&Connection) -> rusqlite::Result<i64>,
) -> Result<i64, String> {
    let Some(words) = words else {
        return insert(conn).map_err(err);
    };
    let both = || -> rusqlite::Result<i64> {
        let tx = write_tx(conn)?;
        let id = insert(&tx)?;
        if fill(&tx)?.is_some() {
            put(&tx, id, words)?;
        }
        // The index writes what it holds in memory only now, so a fault in it may show no earlier than here.
        tx.commit()?;
        Ok(id)
    };
    let why = match both() {
        Ok(id) => {
            care.fresh.fetch_add(1, Ordering::Relaxed);
            return Ok(id);
        }
        // It has waited for the database as long as anything does.
        Err(e) if in_use(&e) => return Err(err(e)),
        Err(e) => e,
    };
    let id = insert(conn).or_else(|e| {
        if passing(&e) {
            return Err(e);
        }
        // The list itself is gone or damaged, and the triggers cannot write to it. Without them the index would miss
        // events, so it goes with them.
        let tx = write_tx(conn)?;
        drop_triggers(&tx)?;
        tx.execute_batch("DROP TABLE IF EXISTS said_fill")?;
        let id = insert(&tx)?;
        tx.commit()?;
        Ok(id)
    });
    if id.is_ok() && !passing(&why) {
        care.is_wrong(&why.to_string());
    }
    id.map_err(err)
}

fn drop_triggers(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DROP TRIGGER IF EXISTS said_new; DROP TRIGGER IF EXISTS said_changed; DROP TRIGGER IF EXISTS said_gone;",
    )
}

/// How it is taken out of the database, the next one where one fails.
#[derive(Clone, Copy)]
enum Out {
    /// As any table is.
    Dropped,
    /// SQLite cannot open the index any more, and so not drop it either: its name is taken out of the list of tables, and
    /// the tables it kept its words in are then dropped like any other.
    NameStruck,
    /// Their pages are broken too: all their names are taken out of the list. The pages stay in the file, unused, until it is
    /// next written anew.
    AllStruck,
}

/// The tables FTS5 keeps the index in, and the two beside it.
const TABLES: [&str; 6] = [
    "said_words_data",
    "said_words_idx",
    "said_words_docsize",
    "said_words_config",
    "said_due",
    "said_fill",
];

fn take_out(tx: &Connection, how: Out) -> rusqlite::Result<()> {
    drop_triggers(tx)?;
    match how {
        Out::Dropped => tx.execute_batch("DROP TABLE IF EXISTS said_words")?,
        Out::NameStruck => strike(tx, &["said_words"])?,
        Out::AllStruck => {
            strike(tx, &["said_words"])?;
            return strike(tx, &TABLES);
        }
    }
    for table in TABLES {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS {table}"))?;
    }
    Ok(())
}

/// Take these names out of the database's list of tables.
fn strike(tx: &Connection, tables: &[&str]) -> rusqlite::Result<()> {
    tx.execute_batch("PRAGMA writable_schema = ON")?;
    for table in tables {
        tx.execute("DELETE FROM sqlite_master WHERE tbl_name = ?1", [table])?;
    }
    let version: i64 = tx.query_row("PRAGMA schema_version", [], |r| r.get(0))?;
    // This has the list read again, here and by every other connection.
    tx.execute_batch(&format!(
        "PRAGMA schema_version = {}; PRAGMA writable_schema = RESET",
        version + 1
    ))
}

/// Take all of it out of the database, whatever state it is in, and do `then` in the same transaction. Each way to do so
/// has a transaction of its own: after one met a broken page, SQLite does nothing more in it.
fn without(
    conn: &Connection,
    then: impl Fn(&Connection) -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    let by = |how: Out| {
        let tx = write_tx(conn)?;
        take_out(&tx, how)?;
        then(&tx)?;
        tx.commit()
    };
    let again = |e: rusqlite::Error| {
        if passing(&e) {
            return Err(e);
        }
        conn.execute_batch("PRAGMA writable_schema = RESET")
    };
    by(Out::Dropped)
        .or_else(|e| again(e).and_then(|()| by(Out::NameStruck)))
        .or_else(|e| again(e).and_then(|()| by(Out::AllStruck)))
}

/// Take all of it out, for a copy of the database that is made ready to take its place.
pub fn leave_out(conn: &Connection) -> Result<(), String> {
    without(conn, |_| Ok(())).map_err(err)
}

/// Make it anew, empty: from here on every new event goes in or on the list, and [`tend`] adds the ones there are.
pub(crate) fn make(conn: &Connection) -> rusqlite::Result<()> {
    without(conn, |tx| {
        tx.execute_batch(MAKE)?;
        tx.execute(
            "INSERT INTO said_fill (one, rules, upto) SELECT 1, ?1, COALESCE(MAX(id), 0) FROM events",
            [RULES],
        )
        .map(|_| ())
    })
}

/// Read it through: what is wrong with it, if anything. It is read only, so no write waits.
pub fn look_through(conn: &Connection) -> Result<Option<String>, String> {
    let read = || -> rusqlite::Result<Option<String>> {
        if !whole(conn)? {
            return Ok(None);
        }
        let said: String = conn.query_row("PRAGMA quick_check('said_words')", [], |r| r.get(0))?;
        if said != "ok" {
            return Ok(Some(said));
        }
        // Each event is in it, and nothing else is, but for what is on the list.
        let differ: bool = conn.query_row(
            concat!(
                "SELECT EXISTS (SELECT 1 FROM events WHERE kind IN ",
                kinds!(),
                " AND id NOT IN (SELECT id FROM said_words_docsize) AND id NOT IN (SELECT id FROM said_due)) \
                 OR EXISTS (SELECT 1 FROM said_words_docsize WHERE id NOT IN (SELECT id FROM events WHERE kind IN ",
                kinds!(),
                ") AND id NOT IN (SELECT id FROM said_due))"
            ),
            [],
            |r| r.get(0),
        )?;
        Ok(differ.then(|| "it does not hold the events there are".into()))
    };
    match read() {
        Err(e) if passing(&e) => Err(err(e)),
        Err(e) => Ok(Some(e.to_string())),
        Ok(found) => Ok(found),
    }
}

/// Is there anything to do for [`tend`]?
pub fn waits(care: &Care, conn: &Connection) -> Result<bool, String> {
    let ask = || -> rusqlite::Result<bool> {
        Ok(match fill(conn)? {
            Some((0, false)) => {
                conn.query_row("SELECT EXISTS (SELECT 1 FROM said_due)", [], |r| r.get(0))?
            }
            _ => true,
        })
    };
    match ask() {
        _ if care.wrong.load(Ordering::Relaxed) || care.fresh.load(Ordering::Relaxed) >= PARTS => {
            Ok(true)
        }
        Err(e) if passing(&e) => Err(err(e)),
        Err(e) => {
            care.is_wrong(&e.to_string());
            Ok(true)
        }
        Ok(waits) => Ok(waits),
    }
}

/// How a [`tend`] ended.
#[derive(Debug, PartialEq)]
pub enum Tended {
    /// Nothing is left to do. `added`: how many texts it put in.
    Whole { added: usize },
    /// `go_on` stopped it; the next one goes on from there.
    Stopped,
}

/// Bring the index up to date: made anew where there is none or it is wrong, the older events added newest first, the list
/// worked off, the words of deleted events cleared out. All of it in short transactions, each leaving a state that is
/// right, so a stop at any moment loses nothing. Last, the parts it was written in are merged. `words` gives what the index
/// holds of an event, `go_on` is called between two steps, to rest in; false stops there.
pub fn tend(
    care: &Care,
    conn: &Connection,
    words: &dyn Fn(&str, &str) -> String,
    go_on: &dyn Fn() -> bool,
) -> Result<Tended, String> {
    tend_it(care, conn, words, go_on).map_err(|e| {
        if !passing(&e) {
            care.is_wrong(&e.to_string());
        }
        err(e)
    })
}

fn tend_it(
    care: &Care,
    conn: &Connection,
    words: &dyn Fn(&str, &str) -> String,
    go_on: &dyn Fn() -> bool,
) -> rusqlite::Result<Tended> {
    let wrong = care.wrong.load(Ordering::Relaxed);
    if wrong || fill(conn)?.is_none() {
        if !wrong {
            println!("Workroom builds its index of what was said, in the background. Until it is there, a search reads every text.");
        }
        make(conn)?;
        care.wrong.store(false, Ordering::Relaxed);
        if !go_on() {
            return Ok(Tended::Stopped);
        }
    }
    let Some(older) = add_older(conn, words, go_on)? else {
        return Ok(Tended::Stopped);
    };
    let behind: i64 = conn.query_row("SELECT count(*) FROM said_due", [], |r| r.get(0))?;
    if behind > 0 {
        println!("Workroom's index of what was said is behind: {behind} texts were written, changed or deleted without it. A search reads those themselves until they are brought in.");
    }
    let Some(listed) = work_off(conn, words, go_on)? else {
        return Ok(Tended::Stopped);
    };
    care.fresh.store(0, Ordering::Relaxed);
    if !clear_out(conn, go_on)? || !merge(conn, go_on)? {
        return Ok(Tended::Stopped);
    }
    Ok(Tended::Whole {
        added: older + listed,
    })
}

/// Add the events from before the index was made, newest first. Gives how many; None when it was stopped.
fn add_older(
    conn: &Connection,
    words: &dyn Fn(&str, &str) -> String,
    go_on: &dyn Fn() -> bool,
) -> rusqlite::Result<Option<usize>> {
    let upto = fill(conn)?.map_or(0, |(upto, _)| upto);
    if upto == 0 {
        return Ok(Some(0));
    }
    // Their numbers come from an index of the events, so that the output of tools is not read.
    let mut left: Vec<i64> = conn
        .prepare(concat!(
            "SELECT id FROM events WHERE id <= ?1 AND kind IN ",
            kinds!()
        ))
        .and_then(|mut st| st.query_map([upto], |r| r.get(0))?.collect())?;
    left.sort_unstable();
    let (mut added, mut steps) = (0, 0);
    while !left.is_empty() {
        let (mut texts, mut bytes) = (Vec::new(), 0);
        while texts.len() < BATCH && bytes < BATCH_BYTES {
            let Some(id) = left.pop() else { break };
            // One that was deleted meanwhile is on the list, and so is one that is changed after it is read here.
            if let Some(text) = event(conn, id, words)? {
                bytes += text.len();
                texts.push((id, text));
            }
        }
        step(conn, |tx| {
            for (id, text) in &texts {
                tx.prepare_cached("INSERT INTO said_words (rowid, words) VALUES (?1, ?2)")?
                    .execute(params![id, text])?;
            }
            tx.execute(
                "UPDATE said_fill SET upto = ?1",
                [left.last().copied().unwrap_or(0)],
            )
        })?;
        steps += 1;
        if steps % PARTS == 0 && !merge(conn, go_on)? {
            return Ok(None);
        }
        added += texts.len();
        if !go_on() {
            return Ok(None);
        }
    }
    conn.execute("UPDATE said_fill SET upto = 0", [])?;
    Ok(Some(added))
}

/// What the index holds of an event; None when there is none of these kinds under the number.
fn event(
    conn: &Connection,
    id: i64,
    words: &dyn Fn(&str, &str) -> String,
) -> rusqlite::Result<Option<String>> {
    conn.prepare_cached(concat!(
        "SELECT kind, data FROM events WHERE id = ?1 AND kind IN ",
        kinds!()
    ))?
    .query_row([id], |r| {
        Ok(words(r.get_ref(0)?.as_str()?, r.get_ref(1)?.as_str()?))
    })
    .optional()
}

/// Bring in what is on the list: events an older Workroom wrote, or that were changed or deleted. Gives how many it put
/// in; None when it was stopped.
fn work_off(
    conn: &Connection,
    words: &dyn Fn(&str, &str) -> String,
    go_on: &dyn Fn() -> bool,
) -> rusqlite::Result<Option<usize>> {
    let mut added = 0;
    loop {
        let listed = step(conn, |tx| {
            let ids: Vec<i64> = tx
                .prepare_cached("SELECT id FROM said_due ORDER BY id LIMIT ?1")?
                .query_map([BATCH as i64], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut bytes = 0;
            for id in &ids {
                if tx.execute("DELETE FROM said_words WHERE rowid = ?1", [id])? > 0 {
                    tx.execute("UPDATE said_fill SET gone = 1", [])?;
                }
                if let Some(text) = event(tx, *id, words)? {
                    put(tx, *id, &text)?;
                    bytes += text.len();
                    added += 1;
                } else {
                    tx.execute("DELETE FROM said_due WHERE id = ?1", [id])?;
                }
                if bytes >= BATCH_BYTES {
                    break;
                }
            }
            Ok(ids.len())
        })?;
        if listed == 0 {
            return Ok(Some(added));
        }
        if !go_on() {
            return Ok(None);
        }
    }
}

/// Clear the words of deleted events out. FTS5 only marks a deleted entry as such, and drops it when it next writes that
/// part of the index anew; here all of it is written anew, in steps, as its documentation says to. False when it was
/// stopped.
fn clear_out(conn: &Connection, go_on: &dyn Fn() -> bool) -> rusqlite::Result<bool> {
    if !fill(conn)?.is_some_and(|(_, gone)| gone) {
        return Ok(true);
    }
    // The first step, with a number below 0, takes up all parts there are; the others go on with it.
    if merge_step(conn, -MERGE_PAGES)? && (!go_on() || !merge(conn, go_on)?) {
        return Ok(false);
    }
    conn.execute("UPDATE said_fill SET gone = 0", [])?;
    Ok(true)
}

/// Merge the parts of the index, in steps, until there are only a few. False when it was stopped.
fn merge(conn: &Connection, go_on: &dyn Fn() -> bool) -> rusqlite::Result<bool> {
    while merge_step(conn, MERGE_PAGES)? {
        if !go_on() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// One step of FTS5's own merging. False when there was nothing left to do, which shows by fewer than two changes.
fn merge_step(conn: &Connection, pages: i64) -> rusqlite::Result<bool> {
    let before = conn.total_changes();
    step(conn, |tx| {
        tx.execute(
            "INSERT INTO said_words (said_words, rank) VALUES ('merge', ?1)",
            [pages],
        )
    })?;
    Ok(conn.total_changes() - before >= 2)
}

#[cfg(test)]
thread_local! {
    /// How many texts the searches of this thread read.
    pub static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many steps the upkeep made on this thread.
    pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
