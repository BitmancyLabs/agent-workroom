//! Area: Base.
//!
//! The lines an agent writes on its way (what it says, its tool calls and what they gave) are committed without waiting
//! for the disk.
//!
//! Workroom's database waits for the disk at every commit (`synchronous = FULL`), one commit at a time. Six agents write
//! some seventy lines a second between them, and on a disk that needs 5 ms for each, a press on Save, a start and a
//! Finish stood behind them. Such a line is in the database at once, and read at once. The disk has it with the next
//! commit that waits, and every state, question, answer, note and end of a turn is one.
//!
//! What that costs: Workroom ending, however hard, loses nothing. If the computer itself loses its power, the last of
//! these lines may be gone, those since the last commit that waited. The database stays whole. All that decides
//! something, and the record, waits for the disk as before.
//!
//! The numbers of lines lost that way would be given to new ones, and a page that was open had seen them: it asks for
//! what came after the last it has, and would leave the new ones out. So after a start of the computer the numbers go on
//! further up ([`number_further_on`]).

use super::*;

/// The kinds of a conversation's lines that change nothing of where its task stands.
pub(super) const KINDS: &[&str] = &["tool", "tool_result", "say", "think", "status", "raw"];

/// How many numbers are left out after a start of the computer: more than could be lost.
const LEFT_OUT: i64 = 1_000_000;

/// While this is there, a commit on the connection does not wait for the disk.
struct NotAwaited<'a>(&'a Connection);

impl<'a> NotAwaited<'a> {
    fn on(c: &'a Connection) -> Result<NotAwaited<'a>, String> {
        let set = c.execute_batch("PRAGMA synchronous = NORMAL");
        set.map_err(|e| e.to_string())?;
        Ok(NotAwaited(c))
    }
}

impl Drop for NotAwaited<'_> {
    /// Also after an error or a panic. It is refused inside a transaction, which no line leaves open: one that did
    /// would keep everything after it from being saved, so it is undone first.
    fn drop(&mut self) {
        if !self.0.is_autocommit() {
            let _ = self.0.execute_batch("ROLLBACK");
        }
        let awaited = || self.0.execute_batch("PRAGMA synchronous = FULL");
        if let Err(e) = awaited().or_else(|_| awaited()) {
            eprintln!("workroom: what is saved now does not wait for the disk, until an agent writes its next line: {e}");
        }
    }
}

impl Engine {
    /// [`Engine::db`] for a line an agent writes on its way, and for nothing that decides something.
    #[track_caller]
    pub(super) fn db_on_its_way<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, String>,
    ) -> R<T> {
        self.db(|c| {
            let _not_awaited = NotAwaited::on(c)?;
            f(c)
        })
    }
}

/// Which start of the computer this is; empty where the system does not say.
fn this_boot() -> String {
    let said = std::fs::read_to_string("/proc/sys/kernel/random/boot_id");
    said.unwrap_or_default().trim().to_string()
}

/// Leave numbers out if the computer was started since the last time (module notes), once for each of its starts.
pub(super) fn number_further_on(c: &Connection) -> Result<(), String> {
    further_on(c, &this_boot())
}

fn further_on(c: &Connection, boot: &str) -> Result<(), String> {
    let known = "SELECT 1 FROM upkeep WHERE name = 'computer_start' AND stage = ?1 AND stage != ''";
    if db::one(c, known, params![boot])?.is_some() {
        return Ok(());
    }
    let both = c.unchecked_transaction().map_err(|e| e.to_string())?;
    let further = "UPDATE sqlite_sequence SET seq = seq + ?1 WHERE name = 'events'";
    db::exec(&both, further, params![LEFT_OUT])?;
    db::exec(
        &both,
        "INSERT INTO upkeep (name, stage, ts) VALUES ('computer_start', ?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET stage = excluded.stage, ts = excluded.ts",
        params![boot, now()],
    )?;
    both.commit().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: i64 = 2;
    const NORMAL: i64 = 1;

    fn awaits(c: &Connection) -> i64 {
        c.query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn only_a_line_written_on_the_way_does_not_wait_for_the_disk() {
        let dir = testdir::TestDir::new("wr", "on-its-way");
        let e = crate::engine::tests::engine_in(&dir, "");
        let now = || e.db(|c| Ok(awaits(c))).unwrap();
        assert_eq!(now(), FULL);
        assert_eq!(e.db_on_its_way(|c| Ok(awaits(c))).unwrap(), NORMAL);
        assert_eq!(now(), FULL, "after one");
        assert!(e.db_on_its_way(|_| Err::<(), _>("no".into())).is_err());
        assert_eq!(now(), FULL, "after one that failed");
        let left_open = e.db_on_its_way(|c| c.execute_batch("BEGIN").map_err(|e| e.to_string()));
        left_open.unwrap();
        assert_eq!(now(), FULL, "after one that left a transaction open");
        let me = e.clone();
        let fell = std::thread::spawn(move || {
            me.db_on_its_way(|_| -> Result<(), String> { panic!("here") })
        });
        assert!(fell.join().is_err());
        assert_eq!(now(), FULL, "after one that panicked");

        // What each kind of line is committed with, as a trigger sees it in the middle of its write.
        e.db(|c| {
            c.execute_batch(
                "CREATE TEMP TABLE seen (kind, synchronous); \
                 CREATE TEMP TRIGGER sees AFTER INSERT ON main.events \
                 BEGIN INSERT INTO seen SELECT new.kind, synchronous FROM pragma_synchronous; END",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let waits = [
            "state", "ask", "answer", "note", "result", "prompt", "check",
        ];
        for kind in waits.iter().chain(KINDS) {
            assert!(e.emit(1, 1, kind, json!({"text": "x"})) > 0, "{kind}");
        }
        let seen = e.db(|c| db::rows(c, "SELECT * FROM seen", [])).unwrap();
        let of = |n: i64| -> Vec<&str> {
            let those = seen.iter().filter(|r| r["synchronous"] == n);
            those.filter_map(|r| r["kind"].as_str()).collect()
        };
        assert_eq!((of(FULL), of(NORMAL)), (waits.to_vec(), KINDS.to_vec()));
    }

    #[test]
    fn numbers_go_on_further_up_once_for_each_start_of_the_computer() {
        let dir = testdir::TestDir::new("wr", "on-its-way-numbers");
        let e = crate::engine::tests::engine_in(&dir, "");
        let say = || e.emit(1, 1, "say", json!({"text": "x"}));
        let start = |boot: &str| e.db(|c| further_on(c, boot)).unwrap();
        start("one");
        let first = say();
        start("one");
        assert_eq!(say(), first + 1, "the same start of the computer");
        start("two");
        assert_eq!(say(), first + 2 + LEFT_OUT);
        start("two");
        assert_eq!(say(), first + 3 + LEFT_OUT);
        // Where the system does not say, every start of Workroom counts.
        start("");
        start("");
        let last = say();
        assert_eq!(last, first + 4 + 3 * LEFT_OUT);
        // Workroom itself does it as it starts, before its first line.
        drop(e);
        let e = crate::engine::tests::engine_in(&dir, "");
        assert!(e.emit(1, 1, "say", json!({"text": "x"})) > last + LEFT_OUT);
    }
}
