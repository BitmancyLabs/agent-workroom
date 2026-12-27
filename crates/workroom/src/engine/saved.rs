//! What happened is saved, however long the disk takes.
//!
//! A write to the database waits up to `store::giving_way::WAIT` for another one. On a slow or busy disk that may not be
//! enough, and most callers can then say so: a click is refused, and the person makes it again. What has happened already
//! has nobody to refuse. So the end of a turn is saved through [`Engine::save`], which tries again until it is saved:
//! passed over, the task would read as working until the next start, and what the turn cost and left would be lost. Only a
//! call refused as made inside another (`page_reads::REFUSED`) is given up and counted as not saved: it never succeeds.
//!
//! A line of a conversation that can't be saved is not tried again: every thread that says something waits behind it, and
//! on a full disk the page would stand still, also for the click that makes room. Nor is the end of a turn that never ran,
//! where a person waits for the answer ([`Engine::save_once`]). Both are counted here instead.
//!
//! `GET /api/health` says both (`work:saved`), and the log says each once.
//!
//! Area: Base.

use std::collections::BTreeMap;

use super::*;
use crate::checks::{check, Check, Status};

/// Between two tries.
const AGAIN: Duration = Duration::from_millis(500);
/// What is not saved after this long is a fault, not a busy moment.
const LATE_SECS: i64 = 60;

struct Late {
    what: String,
    since: i64,
    why: String,
}

/// What happened and is not saved.
#[derive(Default)]
pub(super) struct Unsaved {
    /// What is tried again now.
    late: Mutex<BTreeMap<u64, Late>>,
    next: AtomicU64,
    /// How many things were not saved since the start and are not tried again, and why the last one was not.
    lost: Mutex<(u64, String)>,
}

impl Unsaved {
    fn tried(&self, n: u64, what: &str, why: String) {
        let mut late = lock(&self.late);
        if let Some(known) = late.get_mut(&n) {
            known.why = why;
            return;
        }
        eprintln!("workroom: {what} cannot be saved now ({why}): it is tried again until it is");
        let since = now();
        late.insert(
            n,
            Late {
                what: what.into(),
                since,
                why,
            },
        );
    }

    fn done(&self, n: u64) {
        if let Some(was) = lock(&self.late).remove(&n) {
            let secs = now() - was.since;
            eprintln!("workroom: {} is saved, after {secs} s", was.what);
        }
    }

    /// `what` is not saved, and is not tried again.
    pub(super) fn lost(&self, what: &str, why: &str) {
        let mut lost = lock(&self.lost);
        lost.0 += 1;
        why.clone_into(&mut lost.1);
        eprintln!("workroom: {what} could not be saved: {why}");
    }

    /// The check, and how many things are not saved.
    pub(super) fn check(&self, now: i64) -> (Check, u64) {
        const NAME: &str = "work:saved";
        let late = lock(&self.late);
        let (lost, why_lost) = lock(&self.lost).clone();
        let count = late.len() as u64 + lost;
        let mut words = Vec::new();
        let mut status = Status::Pass;
        if let Some(first) = late.values().min_by_key(|l| l.since) {
            let secs = now - first.since;
            status = if secs >= LATE_SECS {
                Status::Fail
            } else {
                Status::Warn
            };
            let more = match late.len() - 1 {
                0 => String::new(),
                n => format!(", and {n} more"),
            };
            words.push(format!(
                "{} is not saved yet, after {secs} s{more}; Workroom tries again until it is: {}",
                first.what, first.why
            ));
        }
        if lost > 0 {
            status = status.max(Status::Warn);
            words.push(format!(
                "{lost} thing(s) that happened, such as a line of a conversation, could not be saved since Workroom \
                 started (its log names each): {why_lost}"
            ));
        }
        if words.is_empty() {
            words.push("everything that happened is saved".into());
        }
        (check(NAME, status, words.join(". "), vec![]), count)
    }
}

impl Engine {
    /// Save what has happened, all of it or nothing at each try, and try again until it is saved, or refused as a call
    /// inside another (`page_reads::REFUSED`): then it counts as not saved. `what` names it, for the log and the health
    /// check. Only for a thread that nobody waits for and that holds no lock.
    #[track_caller]
    pub(super) fn save(&self, what: &str, f: impl Fn(&Connection) -> Result<(), String>) {
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        while let Err(why) = self.try_to_save(&f) {
            if why.contains(page_reads::REFUSED) {
                // It would be refused each time.
                lock(&self.unsaved.late).remove(&n);
                return self.unsaved.lost(what, &why);
            }
            self.unsaved.tried(n, what, why);
            std::thread::sleep(AGAIN);
        }
        self.unsaved.done(n);
    }

    /// The same where somebody waits: one try, all of it or nothing.
    #[track_caller]
    pub(super) fn save_once(&self, what: &str, f: impl Fn(&Connection) -> Result<(), String>) {
        if let Err(why) = self.try_to_save(&f) {
            self.unsaved.lost(what, &why);
        }
    }

    #[track_caller]
    fn try_to_save(&self, f: &impl Fn(&Connection) -> Result<(), String>) -> Result<(), String> {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            f(&tx)?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })
        .map_err(|e| e.text)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::engine_in;
    use super::*;

    /// A write to `table` fails as it does while another program holds the database.
    fn locked(eng: &Engine, name: &str, on: &str) {
        let trigger = format!(
            "CREATE TRIGGER {name} BEFORE {on} BEGIN SELECT RAISE(ABORT, 'database is locked'); END"
        );
        eng.db(|c| db::exec(c, &trigger, [])).unwrap();
    }

    #[test]
    fn the_end_of_a_turn_is_tried_again_until_it_is_saved() {
        let dir = testdir::TestDir::new("wr", "saved-end");
        let eng = engine_in(&dir, "");
        let task = eng
            .db(|c| {
                let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'working', 1)",
                    params![project],
                )
            })
            .unwrap();
        let state = || eng.row("tasks", task).unwrap()["state"].clone();
        let saved = || eng.health()["checks"]["work:saved"][0].clone();
        assert_eq!(saved()["status"], "pass", "{}", saved());

        locked(&eng, "no_end", "UPDATE OF state ON tasks");
        let ends = {
            let eng = Arc::clone(&eng);
            std::thread::spawn(move || eng.set_task_for_sure(task, TaskState::Idle, "did it"))
        };
        let by = std::time::Instant::now() + Duration::from_secs(60);
        while saved()["status"] == "pass" {
            assert!(std::time::Instant::now() < by, "the check never said it");
            std::thread::sleep(Duration::from_millis(5));
        }
        let said = saved();
        assert_eq!(
            (&said["status"], &said["observedValue"]),
            (&json!("warn"), &json!(1))
        );
        let words = said["words"].as_str().unwrap();
        assert!(
            words.contains(&format!(
                "the end of a turn of task {task} is not saved yet"
            )) && words.contains("database is locked"),
            "{words}"
        );
        assert_eq!(state(), "working");
        let (later, _) = eng.unsaved.check(now() + LATE_SECS);
        assert_eq!(later.status, Status::Fail, "a minute of it is a fault");

        eng.db(|c| db::exec(c, "DROP TRIGGER no_end", [])).unwrap();
        ends.join().unwrap();
        assert_eq!(state(), "idle");
        assert_eq!(saved()["status"], "pass", "{}", saved());
    }

    #[test]
    fn what_a_person_did_before_the_end_of_a_turn_was_saved_stands() {
        // Meanwhile the task was discarded, or its next turn began.
        for meanwhile in [
            "UPDATE tasks SET state = 'discarded'",
            "INSERT INTO turns (session_id, prompt, state, started_ts) SELECT MAX(id), 'next', 'running', 2 FROM sessions",
        ] {
            let dir = testdir::TestDir::new("wr", "saved-late");
            let eng = engine_in(&dir, "");
            let task = eng
                .db(|c| {
                    let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
                    let task = db::insert(
                        c,
                        "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'working', 1)",
                        params![project],
                    )?;
                    db::insert(
                        c,
                        "INSERT INTO sessions (task_id, agent, role, state, created_ts) VALUES (?1, 'a', 'author', 'idle', 1)",
                        params![task],
                    )?;
                    Ok(task)
                })
                .unwrap();
            locked(&eng, "no_end", "UPDATE OF state ON tasks WHEN NEW.state = 'idle'");
            let ends = {
                let eng = Arc::clone(&eng);
                std::thread::spawn(move || eng.set_task_for_sure(task, TaskState::Idle, "did it"))
            };
            let by = std::time::Instant::now() + Duration::from_secs(60);
            while lock(&eng.unsaved.late).is_empty() {
                assert!(std::time::Instant::now() < by, "it was never tried");
                std::thread::sleep(Duration::from_millis(5));
            }
            eng.db(|c| db::exec(c, meanwhile, [])).unwrap();
            let was = eng.row("tasks", task).unwrap()["state"].clone();
            eng.db(|c| db::exec(c, "DROP TRIGGER no_end", [])).unwrap();
            ends.join().unwrap();
            assert_eq!(eng.row("tasks", task).unwrap()["state"], was, "{meanwhile}");
            // Also where the task was not waited for: it was so already.
            eng.set_task_for_sure(task, TaskState::Idle, "did it");
            assert_eq!(eng.row("tasks", task).unwrap()["state"], was, "{meanwhile}");
        }
    }

    #[test]
    fn where_somebody_waits_it_is_tried_once() {
        let dir = testdir::TestDir::new("wr", "saved-waited");
        let eng = engine_in(&dir, "");
        let tries = AtomicU64::new(0);
        eng.save_once("a test's step", |_| {
            tries.fetch_add(1, Ordering::SeqCst);
            Err("database is locked".into())
        });
        assert_eq!(tries.load(Ordering::SeqCst), 1);
        let said = eng.health()["checks"]["work:saved"][0].clone();
        assert_eq!(said["status"], "warn", "{said}");
    }

    #[test]
    fn nothing_of_a_step_is_saved_twice_when_its_last_write_fails() {
        let dir = testdir::TestDir::new("wr", "saved-once");
        let eng = engine_in(&dir, "");
        eng.db(|c| {
            db::exec(c, "CREATE TABLE one (n INTEGER)", [])?;
            db::exec(c, "CREATE TABLE two (n INTEGER)", [])
        })
        .unwrap();
        locked(&eng, "no_two", "INSERT ON two");
        let tries = AtomicU64::new(0);
        eng.save("a test's step", |c| {
            // The fault is over at the third try.
            if tries.fetch_add(1, Ordering::SeqCst) == 2 {
                db::exec(c, "DROP TRIGGER no_two", [])?;
            }
            db::exec(c, "INSERT INTO one VALUES (1)", [])?;
            db::exec(c, "INSERT INTO two VALUES (1)", []).map(|_| ())
        });
        let count = |table: &str| {
            let sql = format!("SELECT COUNT(*) AS n FROM {table}");
            eng.db(|c| db::one(c, &sql, [])).unwrap().unwrap()["n"].clone()
        };
        assert_eq!((count("one"), count("two")), (json!(1), json!(1)));
    }

    #[test]
    fn a_line_that_could_not_be_saved_is_said() {
        let dir = testdir::TestDir::new("wr", "saved-line");
        let eng = engine_in(&dir, "");
        locked(&eng, "no_line", "INSERT ON events");
        eng.tell(7, 0, "hello");
        eng.db(|c| db::exec(c, "DROP TRIGGER no_line", [])).unwrap();
        let said = eng.health()["checks"]["work:saved"][0].clone();
        assert_eq!(
            (&said["status"], &said["observedValue"]),
            (&json!("warn"), &json!(1))
        );
        assert!(
            said["words"].as_str().unwrap().contains(
                "1 thing(s) that happened, such as a line of a conversation, could not be saved"
            ),
            "{said}"
        );
    }
}
