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
//! A read of what waits to go on is tried again the same way ([`Engine::look`]): a failure taken for "nothing waits"
//! would leave all of it until the next start.
//!
//! `GET /api/health` says all of it (`work:saved`), and the log says each once.
//!
//! Area: Base.

use std::collections::BTreeMap;

use super::*;
use crate::checks::{check, Check, Status};

/// Between two tries.
const AGAIN: Duration = Duration::from_millis(500);
/// What is not saved after this long is a fault, not a busy moment.
const LATE_SECS: i64 = 60;

/// What a [`Late`] one waits for.
const SAVED: &str = "is not saved yet";
const READ: &str = "can't be read yet";

struct Late {
    what: String,
    not_yet: &'static str,
    since: i64,
    why: String,
}

/// What happened and is not saved, and what waits to go on and is not read.
#[derive(Default)]
pub(super) struct Unsaved {
    /// What is tried again now.
    late: Mutex<BTreeMap<u64, Late>>,
    next: AtomicU64,
    /// How many things were not saved since the start and are not tried again, and why the last one was not.
    lost: Mutex<(u64, String)>,
    /// The looks that a thread tries again now, and whether each was asked for anew meanwhile.
    looks: Mutex<BTreeMap<&'static str, bool>>,
}

impl Unsaved {
    fn tried(&self, n: u64, what: &str, not_yet: &'static str, why: String) {
        let mut late = lock(&self.late);
        if let Some(known) = late.get_mut(&n) {
            known.why = why;
            return;
        }
        eprintln!("workroom: {what} {not_yet} ({why}): it is tried again until that is done");
        let since = now();
        late.insert(
            n,
            Late {
                what: what.into(),
                not_yet,
                since,
                why,
            },
        );
    }

    fn done(&self, n: u64) {
        if let Some(was) = lock(&self.late).remove(&n) {
            let how = if was.not_yet == READ { "read" } else { "saved" };
            let secs = now() - was.since;
            eprintln!("workroom: {}: {how} after {secs} s", was.what);
        }
    }

    /// Whether something whose name begins so is tried again now.
    pub(super) fn waits(&self, what: &str) -> bool {
        let late = lock(&self.late);
        late.values().any(|l| l.what.starts_with(what))
    }

    /// `what` is not saved (or read), and is not tried again.
    pub(super) fn lost(&self, what: &str, why: &str) {
        let mut lost = lock(&self.lost);
        lost.0 += 1;
        why.clone_into(&mut lost.1);
        eprintln!("workroom: {what} could not be saved or read: {why}");
    }

    /// The check, and how many things are not saved or read.
    pub(super) fn check(&self, now: i64) -> (Check, u64) {
        const NAME: &str = "work:saved";
        let late = lock(&self.late);
        let (lost, why_lost) = lock(&self.lost).clone();
        let count = late.len() as u64 + lost;
        let mut words = Vec::new();
        let mut status = Status::Pass;
        for not_yet in [SAVED, READ] {
            let of_these = || late.values().filter(|l| l.not_yet == not_yet);
            let Some(first) = of_these().min_by_key(|l| l.since) else {
                continue;
            };
            let secs = now - first.since;
            status = status.max(if secs >= LATE_SECS {
                Status::Fail
            } else {
                Status::Warn
            });
            let more = match of_these().count() - 1 {
                0 => String::new(),
                n => format!(", and {n} more"),
            };
            words.push(format!(
                "{} {not_yet}, after {secs} s{more}; Workroom tries again until that is done: {}",
                first.what, first.why
            ));
        }
        if lost > 0 {
            status = status.max(Status::Warn);
            words.push(format!(
                "{lost} thing(s) that happened, such as a line of a conversation, could not be saved or read since Workroom \
                 started (its log names each): {why_lost}"
            ));
        }
        if words.is_empty() {
            words.push("everything that happened is saved".into());
        }
        (check(NAME, status, words.join(". "), vec![]), count)
    }
}

/// The answer where the record refused a change, for the reason `e`: `undone`, whether the change is taken back already
/// ([`Engine::save_soon`]). The record's table is in the same database, written on a connection of its own, so its entry
/// can't be one transaction with the change.
pub(super) fn not_in_the_record(e: String, undone: bool) -> Refusal {
    if undone {
        return no(500, e);
    }
    no(
        500,
        format!(
            "{e}. The change could not be taken back yet either, so it still stands: Workroom goes on trying to take it \
             back. If Workroom is stopped before that, the change stays, with no entry in the record."
        ),
    )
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
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        self.keep_trying(n, what, on_late, &f);
    }

    /// The same where somebody waits or a lock is held, and it must come true all the same: one try, and after one that
    /// failed the next ones on a thread of its own. `then` tells of it once it is saved. Whether it is saved now: where
    /// it is not, the answer says what stands. By then others may have written too: `f` looks for that where it matters.
    /// What is still not saved when Workroom stops is lost.
    #[track_caller]
    pub(super) fn save_soon<T>(
        &self,
        what: &str,
        f: impl Fn(&Connection) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&Engine) + Send + 'static,
    ) -> bool {
        let Err(why) = self.try_to_save(&f) else {
            then(self);
            return true;
        };
        let me = self.me.get().and_then(std::sync::Weak::upgrade);
        let Some(me) = me.filter(|_| !why.contains(page_reads::REFUSED)) else {
            self.unsaved.lost(what, &why);
            return false;
        };
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        // Known as late before this answers: whoever asks next sees it (`Unsaved::waits`).
        self.unsaved.tried(n, what, SAVED, why);
        let what = what.to_string();
        std::thread::spawn(move || {
            std::thread::sleep(AGAIN);
            if me.keep_trying(n, &what, || {}, &f) {
                then(&me);
            }
        });
        false
    }

    /// Try until it is saved; false where it is refused each time.
    #[track_caller]
    fn keep_trying<T>(
        &self,
        n: u64,
        what: &str,
        on_late: impl FnOnce(),
        f: &impl Fn(&Connection) -> Result<T, String>,
    ) -> bool {
        let mut on_late = Some(on_late);
        while let Err(why) = self.try_to_save(f) {
            if why.contains(page_reads::REFUSED) {
                // It would be refused each time.
                lock(&self.unsaved.late).remove(&n);
                self.unsaved.lost(what, &why);
                return false;
            }
            self.unsaved.tried(n, what, SAVED, why);
            if let Some(late) = on_late.take() {
                late();
            }
            std::thread::sleep(AGAIN);
        }
        self.unsaved.done(n);
        true
    }

    /// The same where somebody waits: one try, all of it or nothing.
    #[track_caller]
    pub(super) fn save_once(&self, what: &str, f: impl Fn(&Connection) -> Result<(), String>) {
        if let Err(why) = self.try_to_save(&f) {
            self.unsaved.lost(what, &why);
        }
    }

    /// Like [`Self::save`], checking `while_ok` anew on each try; holds no lock from it during the sleep.
    /// Returns `false` if `while_ok` stops running `f`.
    #[track_caller]
    pub(super) fn save_while(
        &self,
        what: &str,
        while_ok: impl Fn(&dyn Fn()) -> Option<()>,
        f: impl Fn(&Connection) -> Result<(), String>,
    ) -> bool {
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        let err = std::cell::RefCell::new(None);
        loop {
            if while_ok(&|| *err.borrow_mut() = self.try_to_save(&f).err()).is_none() {
                self.unsaved.done(n);
                return false;
            }
            let Some(why) = err.borrow_mut().take() else {
                self.unsaved.done(n);
                return true;
            };
            if why.contains(page_reads::REFUSED) {
                lock(&self.unsaved.late).remove(&n);
                self.unsaved.lost(what, &why);
                return true;
            }
            self.unsaved.tried(n, what, SAVED, why);
            std::thread::sleep(AGAIN);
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

    /// Read, and try again until it succeeds. None where the call is refused as made inside another, which is counted.
    /// Only for a thread that nobody waits for and that holds no lock.
    pub(super) fn read_for_sure<T>(
        &self,
        what: &str,
        read: impl Fn(&Connection) -> Result<T, String>,
    ) -> Option<T> {
        let n = self.unsaved.next.fetch_add(1, Ordering::Relaxed);
        loop {
            match self.db(&read) {
                Ok(rows) => {
                    self.unsaved.done(n);
                    return Some(rows);
                }
                Err(e) if e.text.contains(page_reads::REFUSED) => {
                    lock(&self.unsaved.late).remove(&n);
                    self.unsaved.lost(what, &e.text);
                    return None;
                }
                Err(e) => self.unsaved.tried(n, what, READ, e.text),
            }
            std::thread::sleep(AGAIN);
        }
    }

    /// The rows of what waits, for a [`Self::look`]. With `sure` never None; else None where the read failed.
    pub(super) fn waiting(&self, sure: bool, what: &str, sql: &str) -> Option<Vec<Value>> {
        let read = |c: &Connection| db::rows(c, sql, []);
        if !sure {
            match self.db(read) {
                Ok(rows) => return Some(rows),
                Err(e) if !e.text.contains(page_reads::REFUSED) => return None,
                Err(_) => {} // Refused again below, and counted.
            }
        }
        Some(self.read_for_sure(what, read).unwrap_or_default())
    }

    /// Take up what waits. `part` does it, in its order, its reads by [`Self::waiting`]. Where one fails it is done anew
    /// with `sure` on a thread of its own, so it must bear to be done twice. Asked for again meanwhile, that thread does
    /// it once more, and no second one is started. With `here` this thread itself does it with `sure`.
    pub(super) fn look(
        &self,
        name: &'static str,
        here: bool,
        mut part: impl FnMut(&Arc<Engine>, bool) -> Option<()> + Send + 'static,
    ) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let tried_already = |begins: bool| {
            let mut looks = lock(&self.unsaved.looks);
            if let Some(anew) = looks.get_mut(name) {
                *anew = true;
                return true;
            }
            if begins {
                looks.insert(name, false);
            }
            false
        };
        if here {
            part(&me, true);
            return;
        }
        if tried_already(false) || part(&me, false).is_some() || tried_already(true) {
            return;
        }
        let goes_on = move || loop {
            part(&me, true);
            let mut looks = lock(&me.unsaved.looks);
            if looks.insert(name, false) != Some(true) {
                looks.remove(name);
                return;
            }
        };
        let thread = std::thread::Builder::new().name(format!("look-{name}"));
        if let Err(e) = thread.spawn(goes_on) {
            lock(&self.unsaved.looks).remove(name);
            self.unsaved.lost(name, &e.to_string());
        }
    }

    #[track_caller]
    fn try_to_save<T>(&self, f: &impl Fn(&Connection) -> Result<T, String>) -> Result<(), String> {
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
    use super::super::maker::Driver;
    use super::super::tests::{engine_in, hide_flows, sql, wait};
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

    /// 1 and 2 wait for 3 and 4, 5 is blocked by 3, which has a message; 6 waits for a check, 7 for its command's place.
    /// The check of 8 failed at Finish, and that of 9 is to.
    const WAITING: &str = r#"
        INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', '{"steps":[{"id":"go",
          "on":{"children_done":[{"wait_for_person":"x"}],"unblocked":[{"wait_for_person":"x"}]}},{"id":"by"}]}', 1);
        INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, parent_id, flow)
          SELECT column1, 1, 't', 'p', column2, 1, 'w', 'w1', 'go', column3, column4 FROM (VALUES
          (1, 'idle', 0, '{"kids":"waiting"}'), (2, 'idle', 0, '{"kids":"waiting"}'), (3, 'done', 1, ''), (4, 'done', 2, ''),
          (5, 'idle', 0, '{}'), (6, 'idle', 0, '{"running":{"action":"run_check","step":"go"}}'),
          (7, 'idle', 0, '{"running":{"action":"run_command","step":"go","waits":true,"n":1}}'),
          (8, 'idle', 0, '{}'), (9, 'idle', 0, '{}'));
        INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, why)
          VALUES (8, 1, 8, 1, 1, 'left', 'abc', 'its check did not pass'), (9, 1, 9, 1, 1, 'left', 'abc', 'its check did not pass');
        INSERT INTO checks (id, task_id, head, command, state, started_ts) VALUES (8, 8, 'abc', 'x', 'failed', 1);
        INSERT INTO links (from_task, to_task, kind, by, ts) VALUES (3, 5, 'blocks', 'person', 1);
        INSERT INTO messages (id, from_task, from_turn, from_actor, from_name, to_task, text, state, created_ts)
          VALUES (1, 1, 0, 'a', 'a', 3, 'hi', 'waiting', 1);
        INSERT INTO rooms (id, name, org, created_ts, queue) VALUES (1, 'r', '', 1, '[1]');"#;

    /// How many lines of the task's conversation hold `text`.
    fn lines(e: &Engine, task: i64, text: &str) -> usize {
        let sql = "SELECT 1 FROM events WHERE task_id = ?1 AND instr(data, ?2) > 0";
        let rows = e.db(|c| db::rows(c, sql, params![task, text]));
        rows.unwrap().len()
    }

    /// Each has a quick check that was cut. While that can't be read, a newer one looks at the second's work, and a turn
    /// of the third begins.
    #[test]
    fn a_cut_quick_check_is_told_once_it_can_be_read_and_runs_again_where_nothing_else_looks() {
        let p = finish_line::tests::place("unread-quick", false);
        let tasks @ [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|f| p.task(f, "2\n"));
        let set = "quick_check = 'true', check_command = 'true', check_when = 'finish'";
        p.set(&project_folder::set(set, 1), p.project);
        let quick = "(task_id, head, command, state, started_ts)";
        sql(&p.e, &format!("INSERT INTO quick_checks {quick} SELECT id, 'old', 'q', 'cut', 1 FROM tasks; ALTER TABLE quick_checks RENAME TO away"));
        p.e.quick_checks_after_restart(None);
        wait("it is tried", &|| lock(&p.e.unsaved.late).len() == 1);
        sql(&p.e, &format!("INSERT INTO away {quick} VALUES ({b}, 'old', 'q', 'found', 1); ALTER TABLE away RENAME TO quick_checks;
            INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES ({c}, 'author', 'claude', 'running', 1)"));
        wait("it is read", &|| lock(&p.e.unsaved.looks).is_empty());
        let told = |t| lines(&p.e, t, "before the quick check had ended");
        assert_eq!(tasks.map(told), [1, 1, 1]);
        let count = "SELECT 1 FROM quick_checks WHERE task_id = ?1";
        let count = |t| p.e.db(|c| db::rows(c, count, [t])).unwrap().len();
        wait("the first runs again", &|| count(a) == 2);
        assert_eq!([count(b), count(c)], [2, 1], "nothing else does");
    }

    #[test]
    fn what_cannot_be_read_at_first_is_taken_up_once_it_can() {
        let dir = testdir::TestDir::new("wr", "unread-waits");
        let e = engine_in(&dir, "");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        e.db(|c| project_folder::for_a_test(c, "one", "/tmp/no-such-one"))
            .unwrap();
        sql(&e, WAITING);
        let view = hide_flows(&e);
        sql(&e, "ALTER TABLE rooms RENAME TO away");
        sql(&e, "ALTER TABLE checks RENAME TO gone");
        e.flow_recover_waiting(None);
        e.rooms_in_line();
        e.finish_failures_again(None, 8);
        wait("three are tried", &|| lock(&e.unsaved.late).len() == 3);
        e.check_waits_again(None);
        assert_eq!(lock(&e.unsaved.looks).len(), 3, "no second thread");
        let said = format!("{:?}", e.unsaved.check(now()).0);
        assert!(said.contains("can't be read yet"), "{said}");
        // Meanwhile 2 is moved, and the check of 9 fails.
        let moved = "INSERT INTO gone (id, task_id, head, command, state, started_ts) VALUES (9, 9, 'abc', 'x', 'failed', 1);
            ALTER TABLE gone RENAME TO checks; ALTER TABLE away RENAME TO rooms; UPDATE tasks SET step = 'by' WHERE id = 2;";
        sql(&e, &format!("{moved} {view}"));
        let flow = |id| e.row("tasks", id).unwrap()["flow"].to_string();
        wait("the items", &|| flow(1).contains("done"));
        wait("the blocker", &|| flow(5).contains("unblocked"));
        let message = || e.row("messages", 1).unwrap()["state"].clone();
        wait("the message", &|| message() != "waiting");
        // Neither can run: the project has no check, and nothing was kept of the command's list.
        wait("the check", &|| flow(6).contains("flagged"));
        wait("the command", &|| flow(7).contains("flagged"));
        let line = || e.row("rooms", 1).unwrap()["queue"].clone();
        wait("the chat", &|| line() == "[]");
        wait("the failure", &|| lines(&e, 8, "check_held") == 1);
        wait("all is read", &|| lock(&e.unsaved.looks).is_empty());
        assert_eq!([8, 9].map(|t| lines(&e, t, "check_held")), [1, 0]);
        assert!(flow(2).contains("waiting"), "{}", flow(2));
        sql(&e, "UPDATE tasks SET state = 'discarded'");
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

    /// An engine with a hook `post`, a project and a task `t` in it.
    fn with_a_task(dir: &Path) -> (Arc<Engine>, i64, i64) {
        let folder = dir.join("p").to_string_lossy().into_owned();
        std::fs::create_dir(&folder).unwrap();
        let eng = engine_in(dir, &format!("[hooks.post]\nproject = \"{folder}\"\n"));
        let (project, task) = eng
            .db(|c| {
                let project = project_folder::for_a_test(c, "one", &folder)?;
                let sql = "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)";
                Ok((project, db::insert(c, sql, params![project])?))
            })
            .unwrap();
        (eng, project, task)
    }

    fn count(eng: &Engine, from: &str) -> i64 {
        let sql = format!("SELECT COUNT(*) AS n FROM {from}");
        let row = eng.db(|c| db::one(c, &sql, [])).unwrap().unwrap();
        row["n"].as_i64().unwrap()
    }

    /// The database takes writes again, and what waited for that comes true.
    fn mended(eng: &Engine, triggers: &[&str], true_now: impl Fn() -> bool) {
        for t in triggers {
            let sql = format!("DROP TRIGGER {t}");
            eng.db(|c| db::exec(c, &sql, [])).unwrap();
        }
        let by = std::time::Instant::now() + Duration::from_secs(60);
        while !true_now() || !lock(&eng.unsaved.late).is_empty() {
            assert!(std::time::Instant::now() < by, "it was never put right");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn an_idea_and_its_task_are_taken_back_later_when_they_cannot_be_now() {
        let dir = testdir::TestDir::new("wr", "saved-idea");
        let (eng, project, from) = with_a_task(&dir);
        let sql = "INSERT INTO proposals (from_task, from_turn, project_id, project_named, title, prompt, ts) \
                   VALUES (?1, 0, ?2, '', 'Idea', 'do it', 1)";
        let id = eng.db(|c| db::insert(c, sql, params![from, project]));
        let id = id.unwrap();
        locked(&eng, "no_record", "INSERT ON ledger_intent");
        locked(&eng, "no_task_gone", "DELETE ON tasks");
        let opens = "UPDATE OF state ON proposals WHEN NEW.state = 'open'";
        locked(&eng, "no_idea", opens);
        let start = || eng.accept_proposal(id, &json!({"start": false}));
        let why = start().unwrap_err().text;
        assert!(
            why.contains("it still stands in the list") && why.contains("could not be given back"),
            "{why}"
        );
        assert_eq!(count(&eng, "tasks"), 2);
        let open = || count(&eng, "proposals WHERE state = 'open'") == 1;
        mended(&eng, &["no_record", "no_task_gone", "no_idea"], || {
            open() && count(&eng, "tasks") == 1
        });
        start().unwrap();
        assert_eq!(count(&eng, "tasks"), 2);
    }

    /// The request `m1` to the hook `post`, signed with the key that holds now.
    fn sent(eng: &Engine) -> (u16, Value) {
        sent_with(eng, &[crate::hooks::read_key(&eng.home, "post").unwrap()])
    }

    fn sent_with(eng: &Engine, keys: &[Vec<u8>]) -> (u16, Value) {
        let at = now();
        let sign = |key: &Vec<u8>| crate::hooks::sign(key, "m1", at, b"{}");
        let signed = keys.iter().map(sign).collect::<Vec<_>>().join(" ");
        let at = at.to_string();
        eng.hook_receive("post", Some("m1"), Some(&at), Some(&signed), b"{}")
    }

    /// The answer to a request that was let in at the door, and waited for its turn while `meanwhile` happened.
    fn sent_before(eng: &Engine, keys: &[Vec<u8>], meanwhile: impl FnOnce()) -> u16 {
        let asked = || lock(&eng.intake).counters.asked("post");
        let (turn, before) = (lock(&eng.firing), asked());
        std::thread::scope(|s| {
            let request = s.spawn(|| sent_with(eng, keys).0);
            while asked() == before {
                assert!(!request.is_finished(), "it was refused at the door");
            }
            drop((meanwhile(), turn)); // In this order.
            request.join().unwrap()
        })
    }

    #[test]
    fn a_request_is_checked_against_the_key_that_holds_when_its_turn_comes() {
        for (signatures, answer, made, refused) in [(1, 401, 0, 1), (2, 200, 1, 0)] {
            let dir = testdir::TestDir::new("wr", "saved-hook-turn");
            let (eng, ..) = with_a_task(&dir);
            let [old, new] = [(); 2].map(|_| crate::hooks::new_key().unwrap());
            let write = |key| crate::hooks::write_key(&eng.home, "post", key).unwrap();
            write(&old);
            let keys = [&old, &new].map(|key| crate::hooks::key_bytes(key).unwrap());
            let got = sent_before(&eng, &keys[..signatures], || write(&new));
            let rows = ["tasks", "hook_seen"].map(|table| count(&eng, table));
            assert_eq!((got, rows), (answer, [1 + made, made]));
            assert_eq!(lock(&eng.intake).counters.of("post").refused, refused);
            assert_eq!((sent(&eng).0, count(&eng, "tasks")), (200, 2));
        }
    }

    #[test]
    fn a_hook_keeps_its_key_until_it_is_removed() {
        let Some(file) = crate::paths::folder_var("WORKROOM_CONFIG") else {
            let dir = testdir::TestDir::new("wr", "saved-hook-twice"); // For a process of its own.
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("a_hook_keeps_its_key_until_it_is_removed")
                .env("WORKROOM_CONFIG", dir.join("settings.toml"))
                .output();
            return assert!(format!("{ran:?}").contains("ok. 1 passed"), "{ran:?}");
        };
        let (eng, project, _) = with_a_task(file.parent().unwrap());
        eng.new_hook_key("post").unwrap();
        let key = || crate::hooks::read_key(&eng.home, "post").unwrap();
        let (old, hook) = (key(), eng.agents().hooks["post"].clone());
        let body = json!({"id": "post", "project_id": project});
        let add = eng.add_hook(&body);
        let save = eng.hook_save("post", Some(&hook), "hook.add"); // As two adds at once meet.
        let refused = [add.unwrap_err().status, save.unwrap_err().status];
        assert_eq!(
            (refused, key() == old, sent(&eng).0),
            ([409, 409], true, 200)
        );
        let answer = sent_before(&eng, &[old], || drop(eng.remove_hook("post").unwrap()));
        let unknown = lock(&eng.intake).counters.of(crate::hooks::UNKNOWN);
        assert_eq!((answer, count(&eng, "tasks"), unknown.refused), (401, 2, 1));
        // A key left over is not the new hook's.
        crate::hooks::write_key(&eng.home, "post", &crate::hooks::new_key().unwrap()).unwrap();
        eng.add_hook(&body).unwrap();
        assert_eq!(crate::hooks::read_key(&eng.home, "post"), None);
    }

    #[test]
    fn a_new_key_that_could_not_be_written_forgets_no_request() {
        let dir = testdir::TestDir::new("wr", "saved-hook-key");
        let (eng, ..) = with_a_task(&dir);
        eng.new_hook_key("post").unwrap();
        assert_eq!((sent(&eng).0, count(&eng, "tasks")), (200, 2));
        let old = crate::hooks::read_key(&eng.home, "post");
        // A folder stands where the key is written before it is moved into place: that stops root too.
        let file = crate::hooks::key_file(&eng.home, "post");
        let new = file.with_file_name(format!(".post.secret.{}.new", std::process::id()));
        std::fs::create_dir(&new).unwrap();
        let why = eng.new_hook_key("post").unwrap_err().text;
        assert_eq!(crate::hooks::read_key(&eng.home, "post"), old);
        assert_eq!(sent(&eng).1["duplicate"], true);
        assert_eq!(count(&eng, "tasks"), 2);
        assert!(why.contains("one there was still holds"), "{why}");
        std::fs::remove_dir(&new).unwrap();

        // The key is written, and only the end of the transaction fails: the new key is given, and nothing forgotten.
        let sql = "PRAGMA foreign_keys = ON; CREATE TABLE none (id INTEGER PRIMARY KEY); \
                   CREATE TABLE bad (id INTEGER REFERENCES none (id) DEFERRABLE INITIALLY DEFERRED); \
                   CREATE TRIGGER no_end AFTER DELETE ON hook_seen BEGIN INSERT INTO bad VALUES (1); END";
        eng.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
            .unwrap();
        eng.new_hook_key("post").unwrap();
        assert_ne!(crate::hooks::read_key(&eng.home, "post"), old);
        assert_eq!(sent(&eng).1["duplicate"], true);
        assert_eq!(count(&eng, "tasks"), 2);
    }

    #[test]
    fn a_request_from_outside_makes_one_task_and_a_new_key_forgets_the_old_ids() {
        let dir = testdir::TestDir::new("wr", "saved-hook");
        let (eng, ..) = with_a_task(&dir);
        let send = || sent(&eng);
        eng.new_hook_key("post").unwrap();
        locked(&eng, "no_seen", "INSERT ON hook_seen");
        assert_eq!((send().0, count(&eng, "tasks")), (500, 1));
        mended(&eng, &["no_seen"], || true);
        // The task can't be recorded, nor taken away again: the same request waits for that, and is not lost with it.
        locked(&eng, "no_record", "INSERT ON ledger_intent");
        locked(&eng, "no_task_gone", "DELETE ON tasks");
        assert_eq!((send().0, send().0, count(&eng, "tasks")), (500, 500, 2));
        let gone = || count(&eng, "tasks") == 1;
        mended(&eng, &["no_record", "no_task_gone"], gone);
        assert_eq!((send().0, count(&eng, "tasks")), (200, 2));
        assert_eq!(send().1["duplicate"], true);

        locked(&eng, "no_forget", "DELETE ON hook_seen");
        let key = crate::hooks::read_key(&eng.home, "post");
        let why = eng.new_hook_key("post").unwrap_err().text;
        assert!(why.contains("one there was still holds"), "{why}");
        assert_eq!(crate::hooks::read_key(&eng.home, "post"), key);
        mended(&eng, &["no_forget"], || true);
        eng.new_hook_key("post").unwrap();
        assert_eq!((send().0, count(&eng, "tasks")), (200, 3));
    }

    #[test]
    fn a_command_after_finish_that_ended_is_not_said_to_run_for_good() {
        let dir = testdir::TestDir::new("wr", "saved-command");
        let (eng, project, task) = with_a_task(&dir);
        // Its folder can't say it either: the disk is full.
        let run = dir.join("run");
        std::fs::create_dir_all(run.join("result")).unwrap();
        eng.finish_waits_for(project, false, &[task], &run).unwrap();
        locked(&eng, "no_end", "UPDATE OF state ON finish_command");
        eng.finish_command_ended(&run, "failed");
        let ended = || eng.finish_command(project).unwrap().unwrap().ended;
        assert_eq!(ended(), None);
        mended(&eng, &["no_end"], || ended().as_deref() == Some("failed"));
    }

    #[test]
    fn a_link_the_record_refused_is_as_it_was_in_the_end() {
        let dir = testdir::TestDir::new("wr", "saved-link");
        let (eng, project, one) = with_a_task(&dir);
        let sql = "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 'u', 'p', 'idle', 1)";
        let two = eng.db(|c| db::insert(c, sql, params![project])).unwrap();
        let link = || eng.add_link(one, &json!({"task": two, "as": "relates"}), "person");
        locked(&eng, "no_record", "INSERT ON ledger_intent");
        locked(&eng, "no_undo", "DELETE ON links");
        let why = link().unwrap_err().text;
        assert!(why.contains("it still stands"), "{why}");
        assert_eq!(count(&eng, "links"), 1);
        let gone = || count(&eng, "links") == 0;
        mended(&eng, &["no_record", "no_undo"], gone);
        let id = link().unwrap()["id"].as_i64().unwrap();
        locked(&eng, "no_record", "INSERT ON ledger_intent");
        locked(&eng, "no_undo", "INSERT ON links");
        let why = eng.remove_link(id, "person").unwrap_err().text;
        assert!(why.contains("it still stands"), "{why}");
        assert_eq!(count(&eng, "links"), 0);
        mended(&eng, &["no_record", "no_undo"], || {
            count(&eng, &format!("links WHERE id = {id}")) == 1
        });
    }

    #[test]
    fn a_driver_that_was_not_saved_never_comes_over_a_newer_one() {
        let dir = testdir::TestDir::new("wr", "saved-driver");
        let (eng, _, task) = with_a_task(&dir);
        locked(&eng, "no_driver", "UPDATE OF driver ON tasks");
        eng.driven_by(task, &Driver::Script);
        let hand = || eng.hand_over(task, &Driver::Script, "look");
        assert!(hand().unwrap_err().text.contains("not handed over"));
        // Neither is tried again: the older one could come last.
        assert!(lock(&eng.unsaved.late).is_empty());
        mended(&eng, &["no_driver"], || true);
        hand().unwrap();
        assert_eq!(eng.row("tasks", task).unwrap()["driver"], "person");
    }

    #[test]
    fn a_question_whose_answer_did_not_go_waits_again() {
        let dir = testdir::TestDir::new("wr", "saved-question");
        let (eng, _, task) = with_a_task(&dir);
        let id = eng.db(|c| {
            let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (1, 'p', 'running', 1)";
            let turn = db::insert(c, turn, [])?;
            let sql = "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, answer, asked_ts) \
                       VALUES (1, ?1, ?2, 'r', 'Bash', '{}', 'allowed', 'yes', 1)";
            db::insert(c, sql, params![task, turn])
        });
        let id = id.unwrap();
        locked(&eng, "no_again", "UPDATE OF state ON permissions");
        let why = eng.asks_again(id, task, "broken pipe").text;
        assert!(why.contains("shows it again"), "{why}");
        mended(&eng, &["no_again"], || {
            eng.row("permissions", id).unwrap()["state"] == "pending"
        });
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
        // `turn/spawn.rs` stays here because a person merges that file.
        const LEFT: &[(&str, usize)] = &[
            ("actions/closing.rs", 1),
            ("actions/combined.rs", 1),
            ("actions/command_wait.rs", 5),
            ("actions/mod.rs", 2),
            ("actions/room.rs", 1),
            ("actions/told_first.rs", 1),
            ("composer/item_files.rs", 2),
            ("cut_runs.rs", 1),
            ("lapses.rs", 1),
            ("leads.rs", 4),
            ("made.rs", 3),
            ("messages/always.rs", 3),
            ("messages/crossing.rs", 1),
            ("messages/send.rs", 1),
            ("notices.rs", 2),
            ("opening.rs", 1),
            ("probe.rs", 2),
            ("pull_failed.rs", 1),
            ("ready.rs", 2),
            ("rest.rs", 7),
            ("services/table.rs", 1),
            ("tidy.rs", 1),
            ("turn/spawn.rs", 2),
            ("turn/stream.rs", 1),
            ("unkeep.rs", 1),
            ("update_waits.rs", 1),
            ("versions.rs", 1),
            ("who_runs.rs", 1),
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
             - Engine::save_soon: what must come true where somebody waits or a lock is held (tried again on its own)\n\
             - Engine::save_once: end or handoff where somebody waits or a lock is held (counted in work:saved)\n\
             - Engine::save_may_lose: nice-to-have mark/note that may be lost (one log line, not in work:saved)",
        );
    }

    #[test]
    fn no_new_read_in_engine_takes_a_failure_for_nothing() {
        // Sorted by path. A number may only fall; a file with none left loses its entry.
        #[rustfmt::skip]
        const LEFT: &[(&str, usize)] = &[
            ("actions/blocked.rs", 2), ("actions/children.rs", 1), ("actions/mod.rs", 1),
            ("actions/room.rs", 3), ("actions/stall.rs", 1), ("agent_pause.rs", 1),
            ("agent_stop.rs", 1), ("attempts.rs", 1), ("cut_runs.rs", 2), ("cuts.rs", 3), ("disk_room.rs", 2),
            ("finish_command.rs", 1), ("finish_line.rs", 4), ("gate.rs", 1), ("intake.rs", 1),
            ("lapses.rs", 1), ("leads.rs", 2), ("links.rs", 1), ("messages/crossing.rs", 1),
            ("messages/crossing_person.rs", 2), ("messages/deliver.rs", 1), ("messages/person.rs", 1),
            ("news.rs", 1), ("notices.rs", 2), ("opening.rs", 1), ("own_words/mend.rs", 1), ("probe.rs", 1),
            ("project_controls.rs", 1), ("project_files.rs", 1), ("proposals.rs", 1), ("pull_follow.rs", 1),
            ("reading.rs", 1), ("ready.rs", 2), ("recover.rs", 1), ("requests.rs", 2),
            ("rest.rs", 1), ("rooms.rs", 1), ("same_files.rs", 2), ("services/mod.rs", 1),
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
