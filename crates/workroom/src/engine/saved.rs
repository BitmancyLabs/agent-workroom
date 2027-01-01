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
        self.save_then(what, || {}, f);
    }

    /// Like [`Self::save`], calling `on_late` once (with no lock held) after the first failed try, if not refused.
    #[track_caller]
    pub(super) fn save_then(
        &self,
        what: &str,
        on_late: impl FnOnce(),
        f: impl Fn(&Connection) -> Result<(), String>,
    ) {
        let mut on_late = Some(on_late);
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        while let Err(why) = self.try_to_save(&f) {
            if why.contains(page_reads::REFUSED) {
                // It would be refused each time.
                lock(&self.unsaved.late).remove(&n);
                return self.unsaved.lost(what, &why);
            }
            self.unsaved.tried(n, what, why);
            if let Some(late) = on_late.take() {
                late();
            }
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

    /// Where losing the write only costs a second look or repeats a note: one try, one log line, not counted in the
    /// health check.
    #[track_caller]
    pub(super) fn save_may_lose(&self, what: &str, f: impl Fn(&Connection) -> Result<(), String>) {
        if let Err(why) = self.try_to_save(&f) {
            eprintln!("workroom: {what} could not be saved (may be lost): {why}");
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

    #[test]
    fn the_end_of_a_check_is_saved_before_it_is_told_and_recorded() {
        let dir = testdir::TestDir::new("wr", "saved-check-end");
        let worktree = dir.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        let eng = engine_in(&dir, "");
        let task = eng
            .db(|c| {
                let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
                db::exec(
                    c,
                    &project_folder::set("check_command = 'true'", 1),
                    params![project],
                )?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, worktree, kind, created_ts) \
                     VALUES (?1, 't', 'p', 'idle', ?2, 'no-such-agent', 1)",
                    params![project, worktree.to_string_lossy()],
                )
            })
            .unwrap();
        let row_state = || {
            eng.db(|c| {
                db::one(
                    c,
                    "SELECT state FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
                    params![task],
                )
            })
            .unwrap()
            .and_then(|r| r["state"].as_str().map(str::to_string))
        };
        let end_event = || {
            eng.db(|c| {
                db::one(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'check' \
                     AND json_extract(data, '$.state') != 'running' ORDER BY id DESC LIMIT 1",
                    params![task],
                )
            })
            .unwrap()
            .and_then(|r| serde_json::from_str::<Value>(r["data"].as_str().unwrap_or("")).ok())
            .and_then(|v| v["state"].as_str().map(str::to_string))
        };
        let record_state = || {
            eng.record_entries(Some(task), Some("check.run"), 9)
                .unwrap()["entries"]
                .as_array()
                .and_then(|a| a.last())
                .and_then(|e| e["detail"]["state"].as_str().map(str::to_string))
        };
        let saved = || eng.health()["checks"]["work:saved"][0].clone();

        locked(&eng, "no_check_end", "UPDATE OF state ON checks");
        let done = {
            let eng = Arc::clone(&eng);
            std::thread::spawn(move || eng.check_once(task, "workroom"))
        };
        let by = std::time::Instant::now() + Duration::from_secs(60);
        while saved()["status"] == "pass" && !done.is_finished() {
            assert!(std::time::Instant::now() < by, "never tried to save");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Before the row can be written, neither the record nor the closing event claims the check ended.
        assert_eq!(record_state(), None, "record must wait for the row");
        assert_eq!(end_event(), None, "closing event must wait for the row");
        assert_eq!(row_state().as_deref(), Some("running"));
        let said = saved();
        assert_eq!(said["status"], "warn", "{said}");
        assert!(
            said["words"]
                .as_str()
                .unwrap_or("")
                .contains(&format!("the result of a check of task {task}")),
            "{said}"
        );

        eng.db(|c| db::exec(c, "DROP TRIGGER no_check_end", []))
            .unwrap();
        done.join().unwrap();
        assert_eq!(row_state().as_deref(), Some("error"));
        assert_eq!(end_event().as_deref(), Some("error"));
        assert_eq!(record_state().as_deref(), Some("error"));
        assert_eq!(saved()["status"], "pass", "{}", saved());
    }

    #[test]
    fn the_end_of_a_quick_check_is_saved_before_it_is_told_and_recorded() {
        let dir = testdir::TestDir::new("wr", "saved-quick-end");
        let worktree = dir.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        let eng = engine_in(&dir, "");
        let (task, project, row) = eng
            .db(|c| {
                let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
                db::exec(
                    c,
                    &project_folder::set("quick_check = 'true'", 1),
                    params![project],
                )?;
                let task = db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, worktree, created_ts) \
                     VALUES (?1, 't', 'p', 'idle', ?2, 1)",
                    params![project, worktree.to_string_lossy()],
                )?;
                let row = db::insert(
                    c,
                    "INSERT INTO quick_checks (task_id, head, command, run, state, started_ts) \
                     VALUES (?1, 'abc', 'true', 1, 'running', 1)",
                    params![task],
                )?;
                Ok((task, project, row))
            })
            .unwrap();
        let n = eng.join_run(task, "true", true).unwrap();
        let run = quick_after::Runs { n, row };
        lock(&eng.quick_after).insert(task, run);
        let task_row = eng.row("tasks", task).unwrap();
        let project_row = eng.row("projects", project).unwrap();
        let quick_row = || {
            eng.db(|c| {
                db::one(
                    c,
                    "SELECT state, why FROM quick_checks WHERE id = ?1",
                    params![row],
                )
            })
            .unwrap()
            .map(|r| {
                (
                    r["state"].as_str().unwrap_or("").to_string(),
                    r["why"].as_str().unwrap_or("").to_string(),
                )
            })
        };
        let end_note = || {
            eng.db(|c| {
                db::one(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' \
                     AND json_extract(data, '$.check_quick') NOT IN ('running', 'room', 'waiting', 'dropped') \
                     ORDER BY id DESC LIMIT 1",
                    params![task],
                )
            })
            .unwrap()
            .and_then(|r| serde_json::from_str::<Value>(r["data"].as_str().unwrap_or("")).ok())
            .map(|v| {
                (
                    v["check_quick"].as_str().unwrap_or("").to_string(),
                    v["why"].as_str().unwrap_or("").to_string(),
                )
            })
        };
        let record_end = || {
            eng.record_entries(Some(task), Some("check.quick"), 9)
                .unwrap()["entries"]
                .as_array()
                .and_then(|a| a.last())
                .map(|e| {
                    (
                        e["detail"]["state"].as_str().unwrap_or("").to_string(),
                        e["detail"]["why"].as_str().unwrap_or("").to_string(),
                    )
                })
        };
        let saved = || eng.health()["checks"]["work:saved"][0].clone();

        locked(&eng, "no_quick_end", "UPDATE OF state ON quick_checks");
        let done = {
            let eng = Arc::clone(&eng);
            let wt = worktree.clone();
            std::thread::spawn(move || {
                // `fence_bin` is `/bin/true`, so `quick_check_call` finishes without a sandbox and reaches
                // `quick_after_save` (which calls `check_line.end` on the first failed try) -> `note` -> `emit`.
                let place = eng.heavy_place(task, "test", &|| false, &|| {}).unwrap();
                let stop = AtomicBool::new(false);
                let limit = check::Limits::of_an_agent(&stop, Duration::from_secs(5));
                eng.quick_check_call(
                    (&task_row, &project_row, Some(row)),
                    (0, n, place, false),
                    "true",
                    (&wt, &wt, "abc"),
                    limit,
                    None,
                )
            })
        };
        let by = std::time::Instant::now() + Duration::from_secs(60);
        while saved()["status"] == "pass" && !done.is_finished() {
            assert!(std::time::Instant::now() < by, "never tried to save");
            std::thread::sleep(Duration::from_millis(5));
        }
        // `on_late` runs right after the health check turns to warn, so wait for `Seen::Ended` itself.
        let end = loop {
            match eng.check_line.seen(task, n) {
                check_line::Seen::Ended(end) => break end,
                other => {
                    assert!(
                        std::time::Instant::now() < by,
                        "task line was not released when save was late, got {other:?}"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        };
        assert!(
            !end.text.is_empty(),
            "early check_line::end must carry the result text"
        );
        // Before the row can be written, neither the record nor the end note claims the quick check ended.
        assert_eq!(record_end(), None, "record must wait for the row");
        assert_eq!(end_note(), None, "end note must wait for the row");
        assert_eq!(quick_row().map(|(s, _)| s).as_deref(), Some("running"));
        let said = saved();
        assert_eq!(said["status"], "warn", "{said}");
        assert!(
            said["words"]
                .as_str()
                .unwrap_or("")
                .contains(&format!("the result of quick check {row}")),
            "{said}"
        );

        eng.db(|c| db::exec(c, "DROP TRIGGER no_quick_end", []))
            .unwrap();
        let returned = done.join().unwrap().unwrap();
        match eng.check_line.seen(task, n) {
            check_line::Seen::Ended(end) => assert_eq!(end.text, returned.text),
            other => panic!("expected Ended, got {other:?}"),
        }
        // `quick_after_ended`'s fallback ("it could not be made") must not overwrite the saved end.
        eng.quick_after_ended(task, run);
        let got = quick_row().expect("quick check row exists");
        assert_ne!(got.0, "running");
        assert_ne!(got.1, "it could not be made");
        assert_eq!(end_note(), Some(got.clone()));
        assert_eq!(record_end(), Some(got));
        assert_eq!(saved()["status"], "pass", "{}", saved());

        // When the first save works, the line stays held until `make_in_line` ends it after the note.
        let n2 = eng.join_run(task, "true", true).unwrap();
        let row2 = eng
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO quick_checks (task_id, head, command, run, state, started_ts) \
                     VALUES (?1, 'abc', 'true', ?2, 'running', 2)",
                    params![task, n2],
                )
            })
            .unwrap();
        let task_row = eng.row("tasks", task).unwrap();
        let project_row = eng.row("projects", project).unwrap();
        let place = eng.heavy_place(task, "test", &|| false, &|| {}).unwrap();
        let stop = AtomicBool::new(false);
        let limit = check::Limits::of_an_agent(&stop, Duration::from_secs(5));
        let ok_end = eng
            .quick_check_call(
                (&task_row, &project_row, Some(row2)),
                (0, n2, place, false),
                "true",
                (&worktree, &worktree, "abc"),
                limit,
                None,
            )
            .unwrap();
        assert!(!ok_end.text.is_empty());
        assert!(
            !matches!(eng.check_line.seen(task, n2), check_line::Seen::Ended(_)),
            "line must stay held when the save succeeds on the first try"
        );
    }

    #[test]
    fn a_save_once_place_is_counted_in_health() {
        let dir = testdir::TestDir::new("wr", "saved-check-stop");
        let eng = engine_in(&dir, "");
        eng.db(|c| {
            let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
            let task = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                params![project],
            )?;
            db::insert(
                c,
                "INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) \
                 VALUES (?1, ?2, 'abc', 'true', 'workroom', 'running', 1)",
                params![task, project],
            )
        })
        .unwrap();
        locked(&eng, "no_check_stop", "UPDATE OF state ON checks");
        eng.forget_running_checks(&[]);
        eng.db(|c| db::exec(c, "DROP TRIGGER no_check_stop", []))
            .unwrap();
        let said = eng.health()["checks"]["work:saved"][0].clone();
        assert_eq!(
            (&said["status"], &said["observedValue"]),
            (&json!("warn"), &json!(1)),
            "{said}"
        );
    }

    #[test]
    fn cut_turns_recovers_running_meter_rows_without_nested_tx() {
        let dir = testdir::TestDir::new("wr", "saved-meter-recover");
        let eng = engine_in(&dir, "");
        eng.db(|c| {
            let project = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
            let task = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'working', 1)",
                params![project],
            )?;
            let sid = db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'a', 'running', 1)",
                params![task],
            )?;
            let turn = db::insert(
                c,
                "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, 'p', 'running', 1)",
                params![sid],
            )?;
            db::exec(
                c,
                "INSERT INTO meter (turn_id, task_id, project_id, org, state, started_ts) VALUES (?1, ?2, ?3, 'default', 'running', 1)",
                params![turn, task, project],
            )
            .map(|_| ())
        })
        .unwrap();
        eng.cut_turns(&eng.left_by_stop().unwrap());
        let state = eng
            .db(|c| db::one(c, "SELECT state FROM meter LIMIT 1", []))
            .unwrap()
            .unwrap()["state"]
            .clone();
        assert_eq!(state, "interrupted");
        assert_eq!(eng.health()["checks"]["work:saved"][0]["status"], "pass");
    }

    #[test]
    fn a_write_that_may_be_lost_is_not_counted_in_health() {
        let dir = testdir::TestDir::new("wr", "saved-may-lose");
        let eng = engine_in(&dir, "");
        eng.save_may_lose("a note already told", |_| Err("database is locked".into()));
        let said = eng.health()["checks"]["work:saved"][0].clone();
        assert_eq!(
            (&said["status"], &said["observedValue"]),
            (&json!("pass"), &json!(0)),
            "{said}"
        );
    }

    /// `text` without its `//` comments, so prose does not count.
    fn code_only(text: &str) -> String {
        text.lines()
            .map(|l| format!("{}\n", l.split("//").next().unwrap_or("")))
            .collect()
    }

    /// Count the `self.db(…)` calls in `text`, its tests left out, that take a failed read for nothing. The brackets in
    /// a query count as the code's do: they are even.
    fn count_silent_read(text: &str) -> usize {
        let text = text.split("mod tests {").next().unwrap_or("");
        let code: String = code_only(text).split_whitespace().collect();
        let call = ["self", ".db("].concat();
        let nothing = [".unwrap_or", "_default()"].concat();
        code.match_indices(&call)
            .filter(|(at, _)| {
                let mut open = 1;
                let after = code[at + call.len()..].trim_start_matches(|c| {
                    let inside = open > 0;
                    open += i32::from(c == '(') - i32::from(c == ')');
                    inside
                });
                after.starts_with(&nothing)
            })
            .count()
    }

    /// Count ignored `self.db(` and `self.db_on_its_way(` calls in `text`, also when the call stands on the next line.
    fn count_silent_db(text: &str) -> usize {
        let code = code_only(text).replace("db_on_its_way(", "db(");
        let needle = ["self", ".db("].concat();
        let needle = needle.as_bytes();
        let bytes = code.as_bytes();
        let mut n = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"let")
                && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_')
            {
                let mut j = i + 3;
                let skip_ws = |k: &mut usize| {
                    while *k < bytes.len() && bytes[*k].is_ascii_whitespace() {
                        *k += 1;
                    }
                };
                if j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    skip_ws(&mut j);
                    if bytes.get(j) == Some(&b'_')
                        && bytes
                            .get(j + 1)
                            .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_')
                    {
                        j += 1;
                        skip_ws(&mut j);
                        if bytes.get(j) == Some(&b'=') {
                            j += 1;
                            skip_ws(&mut j);
                            if bytes[j..].starts_with(needle) {
                                n += 1;
                                i = j + needle.len();
                                continue;
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        n
    }

    #[test]
    fn no_new_silent_db_write_in_engine() {
        // Sorted by path. A number may only fall; a file with none left loses its line.
        // `session.rs`, `session/before.rs` and `turn/spawn.rs` stay here because a person merges those files.
        const LEFT: &[(&str, usize)] = &[
            ("acp.rs", 3),
            ("actions/closing.rs", 1),
            ("actions/combined.rs", 1),
            ("actions/command_wait.rs", 5),
            ("actions/mod.rs", 2),
            ("actions/room.rs", 1),
            ("actions/told_first.rs", 1),
            ("asking.rs", 1),
            ("composer/item_files.rs", 2),
            ("cut_runs.rs", 1),
            ("finish_command.rs", 1),
            ("finish_parts.rs", 1),
            ("goals.rs", 1),
            ("intake.rs", 3),
            ("kept_for_me.rs", 1),
            ("kept_places.rs", 2),
            ("lapses.rs", 1),
            ("later.rs", 1),
            ("leads.rs", 4),
            ("links.rs", 2),
            ("made.rs", 3),
            ("maker.rs", 1),
            ("messages/always.rs", 3),
            ("messages/crossing.rs", 1),
            ("messages/send.rs", 1),
            ("new_task.rs", 1),
            ("news.rs", 1),
            ("notices.rs", 2),
            ("opening.rs", 1),
            ("probe.rs", 2),
            ("proposals.rs", 1),
            ("pull_failed.rs", 1),
            ("ready.rs", 2),
            ("rest.rs", 8),
            ("same_files.rs", 1),
            ("services/table.rs", 1),
            ("session.rs", 1),
            ("session/before.rs", 1),
            ("space.rs", 1),
            ("tidy.rs", 1),
            ("turn/spawn.rs", 2),
            ("turn/stream.rs", 1),
            ("unkeep.rs", 1),
            ("update_waits.rs", 1),
            ("versions.rs", 1),
            ("who_runs.rs", 1),
            ("whose_move.rs", 1),
            ("workflows.rs", 1),
            ("writer.rs", 1),
        ];
        // Sanity check: catches multi-line too, ignores comments.
        assert_eq!(
            count_silent_db("let _ =\n    self.db(|c| Ok(()));\n// let _ = self.db(x)"),
            1
        );
        assert_eq!(count_silent_db("let _ =\nself.db_on_its_way(f);"), 1);
        only_falls(
            LEFT,
            count_silent_db,
            "silent db write(s). Use engine/saved.rs instead:\n\
             - Engine::save: end of something on a thread nobody waits for, holding no lock\n\
             - Engine::save_once: end or handoff where somebody waits or a lock is held (counted in work:saved)\n\
             - Engine::save_may_lose: nice-to-have mark/note that may be lost (one log line, not in work:saved)",
        );
    }

    #[test]
    fn no_new_read_in_engine_takes_a_failure_for_nothing() {
        // Sorted by path. A number may only fall; a file with none left loses its entry.
        #[rustfmt::skip]
        const LEFT: &[(&str, usize)] = &[
            ("actions/between.rs", 1), ("actions/blocked.rs", 3), ("actions/children.rs", 1),
            ("actions/command_wait.rs", 1), ("actions/mod.rs", 1), ("actions/project_check.rs", 2),
            ("actions/room.rs", 3), ("actions/stall.rs", 1), ("actions/status.rs", 4), ("agent_pause.rs", 1),
            ("agent_stop.rs", 1), ("attempts.rs", 1), ("cut_runs.rs", 2), ("cuts.rs", 3), ("disk_room.rs", 2),
            ("finish_command.rs", 1), ("finish_line.rs", 3), ("gate.rs", 1), ("intake.rs", 1),
            ("lapses.rs", 1), ("leads.rs", 2), ("links.rs", 1), ("messages/crossing.rs", 1),
            ("messages/crossing_person.rs", 2), ("messages/deliver.rs", 1), ("messages/person.rs", 1),
            ("news.rs", 1), ("notices.rs", 2), ("opening.rs", 1), ("own_words/mend.rs", 1), ("probe.rs", 1),
            ("project_controls.rs", 1), ("project_files.rs", 1), ("proposals.rs", 1), ("pull_follow.rs", 1),
            ("quick_after.rs", 1), ("reading.rs", 1), ("ready.rs", 2), ("recover.rs", 1), ("requests.rs", 2),
            ("rest.rs", 1), ("rooms.rs", 3), ("same_files.rs", 2), ("services/mod.rs", 1),
            ("services/table.rs", 1), ("serving.rs", 1), ("shares.rs", 2), ("starts_after.rs", 1),
            ("suggestions.rs", 1), ("task_agent.rs", 3), ("task_parts.rs", 1), ("tasks.rs", 1), ("tidy.rs", 1),
            ("trials_view.rs", 1), ("tries.rs", 1), ("turn/mod.rs", 1), ("turn/spawn.rs", 1),
            ("turn_behind.rs", 1), ("workflows.rs", 2),
        ];
        let read = "self\n .db(|c| f(c, (1, 2))) // )\n .unwrap_or_default()";
        let handed_on = "self.db(|c| f(c).unwrap_or_default())?";
        assert_eq!(
            [read, handed_on, &format!("mod tests {{ {read}")].map(count_silent_read),
            [1, 0, 0]
        );
        only_falls(
            LEFT,
            count_silent_read,
            "read(s) of the database that take a failure for nothing. Hand the failure on (`?`). Where nothing is \
             lost by it, keep `unwrap_or_default`, say why in a comment, and raise the number here in the same change",
        );
    }

    /// Each file of the engine has as many of what `count` counts as `left` says, and a file not in it none.
    /// `instead`: what a count over its number is told, after the count.
    fn only_falls(left: &[(&str, usize)], count: fn(&str) -> usize, instead: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/engine");
        let mut found = BTreeMap::new();
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    let n = count(&std::fs::read_to_string(&p).unwrap());
                    if n > 0 {
                        let rel = p
                            .strip_prefix(&root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/");
                        found.insert(rel, n);
                    }
                }
            }
        }
        let allowed: BTreeMap<String, usize> =
            left.iter().map(|(f, n)| (f.to_string(), *n)).collect();
        assert!(
            left.windows(2).all(|w| w[0].0 < w[1].0),
            "LEFT in saved.rs must be sorted"
        );
        let mut bad = Vec::new();
        for (file, &n) in &found {
            let was = allowed.get(file).copied().unwrap_or(0);
            if n > was {
                bad.push(format!("{file}: {n} (allowed {was}) {instead}"));
            }
        }
        for (file, &was) in &allowed {
            let n = found.get(file).copied().unwrap_or(0);
            if n < was {
                bad.push(format!(
                    "{file}: now {n}, listed as {was} in LEFT (lower it, or drop the line at 0)"
                ));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }
}
