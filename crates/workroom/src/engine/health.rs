//! `GET /api/health`: whether this Workroom can do its work, for a person, a deploy script or a monitor on the
//! machine. It is answered to the same callers as the rest of `/api/` (this user here, or a browser signed in with the
//! page password), never to anyone who can reach the port: what it says (free space, how many turns run) is no one
//! else's business.
//!
//! The answer has the shape of the IETF draft "Health Check Response Format for HTTP APIs" (draft-inadarei-api-health-
//! check), which Gitea, Kubernetes operators' tools and uptime monitors read: a `status` of `pass`, `warn` or `fail`,
//! and `checks`, each with its own status, what was seen and, where it is not `pass`, why (`output`). Each check is
//! also the item every list of checks gives (`checks.rs`: `name`, `status`, `words`, `fix`), so a reader of
//! `workroom doctor --json` reads it the same way. The HTTP status is 200 for
//! `pass` and `warn` and 503 for `fail`, so a monitor that reads only that gets the one thing it needs.
//!
//! Each check is quick and changes nothing: the database answers a question, the record checks out (the same check as
//! the page's, which goes on from the last one), the data folder has room to write, the thread that looks at the
//! clock (schedules, usage-limit resets, the daily look at merged work) has looked lately, no part of the engine that
//! new work needs has been stuck for a minute (`work:starting`: a hang the pages do not show), what happened is saved
//! (`work:saved`, `saved.rs`), and "Before you start" is
//! accepted (no agent starts until it is), a backup was made in the last two days (`backup.rs`), and how many tasks'
//! work the last stop cut is still being brought back (`recover.rs`; it holds up nothing else). It says nothing of the agents' sign-ins: the Agents page asks the programs.

use super::*;
use crate::checks::{check, Check, Status};

/// Below this much free space where Workroom keeps its data, the answer is `fail`: the record and the database are
/// written there, and a write that cannot be made stops the work.
pub const FAIL_SPACE: u64 = 512 << 20;
/// The clock thread looks every few seconds; one that has not looked for this long is stuck.
pub const CLOCK_LATE_SECS: i64 = 120;
/// While a look is under way, a part of it may take long (the daily tidy of many merged worktrees): one that has
/// not got on for this long is stuck.
pub const CLOCK_BUSY_SECS: i64 = 30 * 60;
/// This many failed looks in a row (a part of a look stopped with an error each time) is a thread that does not do
/// its work: `fail`. Fewer is `warn`: the next look may go through.
pub const CLOCK_FAILED_LOOKS: i64 = 3;

/// What the thread that looks at the clock (`clock.rs`) has done lately, for `clock:looked`.
#[derive(Default)]
pub(super) struct ClockSeen {
    /// When it last got on: the thread was started, or a look began, or a part of one ended, or a look went through.
    /// 0 before any of these.
    stamped: AtomicI64,
    /// When the look under way began; 0 between looks.
    look_began: AtomicI64,
    /// How many looks in a row stopped with an error.
    failed: AtomicI64,
}

impl ClockSeen {
    pub(super) fn stamp(&self, now: i64) {
        self.stamped.store(now, Ordering::Relaxed);
    }

    pub(super) fn begin(&self, now: i64) {
        self.look_began.store(now, Ordering::Relaxed);
        self.stamp(now);
    }

    /// A look ended: through, or stopped with an error. One that failed does not count as getting on.
    pub(super) fn end(&self, now: i64, ok: bool) {
        self.look_began.store(0, Ordering::Relaxed);
        if ok {
            self.failed.store(0, Ordering::Relaxed);
            self.stamp(now);
        } else {
            self.failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The check, and how many seconds since the thread last got on. `started` stands in for a thread that has not
    /// been started yet.
    pub(super) fn check(&self, now: i64, started: i64) -> (Check, i64) {
        const CLOCK: &str = "clock:looked";
        const WHO: &str = "the thread that starts schedules and resumes work after a usage limit";
        let stamped = self.stamped.load(Ordering::Relaxed);
        let late = now - if stamped == 0 { started } else { stamped };
        let failed = self.failed.load(Ordering::Relaxed);
        let began = self.look_began.load(Ordering::Relaxed);
        let c = if failed > 0 {
            check(
                CLOCK,
                if failed >= CLOCK_FAILED_LOOKS { Status::Fail } else { Status::Warn },
                format!(
                    "{WHO} failed its last {failed} look(s): a part of each stopped with an error (Workroom's log says which)"
                ),
                vec![],
            )
        } else if began != 0 && late <= CLOCK_BUSY_SECS {
            check(
                CLOCK,
                Status::Pass,
                format!(
                    "{WHO} is in a look that began {} s ago, and got on {late} s ago",
                    now - began
                ),
                vec![],
            )
        } else if late > CLOCK_LATE_SECS {
            check(
                CLOCK,
                Status::Fail,
                format!("{WHO} has not looked for {late} s"),
                vec![],
            )
        } else {
            check(
                CLOCK,
                Status::Pass,
                format!("{WHO} looked {late} s ago"),
                vec![],
            )
        };
        (c, late)
    }
}
/// How often the parts that are held for a moment only are looked at (`HeldSeen`).
pub const HELD_LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
/// A part that could not be had at this many looks in a row, a minute of them, is not busy: it is stuck.
pub const STUCK_LOOKS: u32 = 12;

/// The parts of the engine that a thread holds for a moment only, as a thread of its own found them at each of its
/// looks, for `work:starting`. One that a thread took and never gives back (it asked for it a second time while it
/// held it, say) stops whatever needs it next: a new task, a start, the clock at its next schedule. The pages
/// still open, so nobody sees it, and nothing in the program can free it: this check is how it is noticed.
#[derive(Default)]
pub(super) struct HeldSeen {
    /// Each part that could not be had at the last look: since when, and at how many looks in a row.
    held: Mutex<std::collections::BTreeMap<&'static str, (i64, u32)>>,
}

impl HeldSeen {
    /// What a look found: each part by its name, and whether it could be had.
    pub(super) fn looked(&self, now: i64, found: &[(&'static str, bool)]) {
        let mut held = lock(&self.held);
        for (name, free) in found {
            if *free {
                held.remove(name);
            } else {
                held.entry(name).or_insert((now, 0)).1 += 1;
            }
        }
    }

    /// At how many looks in a row a part could not be had.
    #[cfg(test)]
    pub(super) fn looks(&self, name: &str) -> u32 {
        lock(&self.held).get(name).map_or(0, |(_, looks)| *looks)
    }

    /// The check, and for how many seconds the part that is stuck longest has been held; 0 when none is.
    pub(super) fn check(&self, now: i64) -> (Check, i64) {
        const NAME: &str = "work:starting";
        let held = lock(&self.held);
        let stuck: Vec<(&str, i64)> = held
            .iter()
            .filter(|(_, (_, looks))| *looks >= STUCK_LOOKS)
            .map(|(name, (since, _))| (*name, now - since))
            .collect();
        let Some(longest) = stuck.iter().map(|(_, secs)| *secs).max() else {
            let words = "none of the parts of Workroom that are watched for it is stuck";
            return (check(NAME, Status::Pass, words, vec![]), 0);
        };
        let names: Vec<&str> = stuck.iter().map(|(name, _)| *name).collect();
        let words = format!(
            "a part of Workroom has been stuck for {longest} s and will not get on by itself: new tasks, starts or \
             schedules that need it wait for ever, though the page still opens (for a report of this fault: {})",
            names.join(", ")
        );
        // Not the restart that waits for running work: it asks the engine what runs, and that may be what is stuck.
        let fix = "restart Workroom without waiting for running work: `workroom service restart --now` (with \
                   `--name NAME` for a service of another name). Turns that this cuts go on by themselves afterwards.";
        (check(NAME, Status::Fail, words, vec![fix.into()]), longest)
    }
}

impl Engine {
    /// One look at the parts that are held for a moment only (`HeldSeen`). It takes none of them for longer than
    /// it takes to see that it could, and never waits for one.
    ///
    /// A part belongs in this list only when every use of it, everywhere, holds it for a moment: no guard kept
    /// under a name across a call, and no statement that reads the database, a file or another lock while it
    /// holds it. One that is held for a minute in ordinary work would be called stuck.
    pub(super) fn held_look(&self, now: i64) {
        /// A moment's use by another thread is no hold, so it is asked a few times.
        fn free<T>(m: &Mutex<T>) -> bool {
            (0..20).any(|n| {
                if n > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                !matches!(m.try_lock(), Err(std::sync::TryLockError::WouldBlock))
            })
        }
        self.held_seen.looked(
            now,
            &[
                ("after_looking", free(&self.after_looking)),
                ("changed_files", free(&self.changed_files)),
                ("commands", free(&self.commands)),
                ("lead_settling", free(&self.lead_settling)),
                ("making", free(&self.making)),
                ("refusal_told", free(&self.refusal_told)),
                ("retried", free(&self.retried)),
            ],
        );
    }

    /// Start the thread that looks at those parts every `every`, for as long as the engine lives. It is not the
    /// clock's thread: that one can be slow, or wait behind the very part that is stuck.
    pub(super) fn start_held_watch(self: &Arc<Self>, every: std::time::Duration) {
        let me = Arc::downgrade(self);
        let _ = std::thread::Builder::new()
            .name("held".into())
            .spawn(move || loop {
                std::thread::sleep(every);
                let Some(engine) = me.upgrade() else {
                    return;
                };
                engine.held_look(now());
            });
    }
}

/// Backups are made daily; when the newest is older than two days, one was missed.
pub const BACKUP_LATE_SECS: i64 = 2 * 24 * 3600;

/// One check of the answer: the same item as every list of checks gives (`checks.rs`), with what the draft adds:
/// what was seen as a value and its unit, when, and, where it is not `pass`, the words again as `output`, which is
/// where a monitor that follows the draft looks.
fn entry(c: &Check, value: Value, unit: &str, now: i64) -> Value {
    let mut v = c.json();
    v["observedValue"] = value;
    if !unit.is_empty() {
        v["observedUnit"] = json!(unit);
    }
    v["time"] = json!(now);
    if c.status != Status::Pass {
        v["output"] = json!(c.words);
    }
    json!([v])
}

/// The record's check, from the answer of `Engine::verify` or the reason it could not be given. `GET /api/health`
/// and `GET /api/record/verify` both say it in these words.
pub(crate) fn record_check(verified: Result<&Value, &str>) -> Check {
    const NAME: &str = "record:intact";
    match verified {
        Ok(v) if v["ok"] == true && v["waiting"].is_object() => check(
            NAME,
            // Steps that are on the disk go in by themselves; those that are not are lost by a stop.
            match v["waiting"]["only_in_memory"].as_str() {
                Some("") => Status::Warn,
                _ => Status::Fail,
            },
            format!(
                "the record checks out as far as it goes: {}",
                v["waiting"]["words"].as_str().unwrap_or("")
            ),
            vec![],
        ),
        Ok(v) if v["ok"] == true => check(
            NAME,
            Status::Pass,
            format!(
                "the record checks out: {} entries, each chained to the one before, {} matched against the second copy",
                v["entries"], v["anchored"]
            ),
            vec![],
        ),
        Ok(v) => check(
            NAME,
            Status::Fail,
            format!(
                "the record does not check out: {} problem(s); `workroom record verify` names them",
                v["problems"].as_array().map_or(0, Vec::len)
            ),
            v["command"].as_str().map(|c| vec![c.to_string()]).unwrap_or_default(),
        ),
        Err(why) => check(NAME, Status::Fail, format!("the record could not be checked: {why}"), vec![]),
    }
}

impl Engine {
    /// The steps that wait to go into the record, for the page; null when none does.
    pub(super) fn record_waiting(&self) -> Value {
        self.recorder.waiting().json()
    }

    /// [`Engine::verify`], and under `waiting` the steps that happened and are not in the record yet, as they are now
    /// (a check of an earlier moment may be given again; this never is).
    pub fn verify_and_waiting(&self, fresh: bool) -> R<Value> {
        let mut answer = self.verify(fresh)?;
        answer["waiting"] = self.record_waiting();
        if answer["waiting"].is_object() {
            answer["check"] = record_check(Ok(&answer)).json();
        }
        Ok(answer)
    }

    /// How this Workroom is, and whether it can go on with its work.
    pub fn health(&self) -> Value {
        let now = now();
        let started = self.started_ts;
        // Held for all that is read of the record here, so that a step on its way into it is waited for once.
        let _record = ledger::record::read_lock(&crate::paths::record_file(&self.home));
        let mut checks = serde_json::Map::new();
        let mut add = |c: Check, value: Value, unit: &str| {
            checks.insert(c.name.into(), entry(&c, value, unit, now));
        };

        let db = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM turns WHERE state = 'running'",
                [],
            )
        });
        let running = match &db {
            Ok(r) => r.as_ref().and_then(|r| r["n"].as_i64()).unwrap_or(0),
            Err(_) => 0,
        };
        const DB: &str = "database:responsive";
        match db {
            Ok(_) => add(
                check(DB, Status::Pass, "the database can be read", vec![]),
                json!(true),
                "",
            ),
            Err(e) => add(
                check(
                    DB,
                    Status::Fail,
                    format!("the database does not answer: {}", e.text),
                    vec![],
                ),
                json!(false),
                "",
            ),
        }

        let verified = self.verify_and_waiting(false);
        let entries = verified
            .as_ref()
            .map_or(Value::Null, |v| v["entries"].clone());
        let unit = if entries.is_null() { "" } else { "entries" };
        add(
            record_check(verified.as_ref().map_err(|e| e.text.as_str())),
            entries,
            unit,
        );

        const DISK: &str = "disk:free";
        let free = crate::disk::free_bytes(&self.home);
        let disk = match free {
            Some(n) if n < FAIL_SPACE => check(
                DISK,
                Status::Fail,
                format!(
                    "only {} MB free where Workroom keeps its data: writes will fail",
                    n >> 20
                ),
                vec![],
            ),
            Some(n) if n < crate::disk::LOW_SPACE => check(
                DISK,
                Status::Warn,
                format!(
                    "only {} MB free where Workroom keeps its data: a task's copy may not fit",
                    n >> 20
                ),
                vec![],
            ),
            Some(n) => check(
                DISK,
                Status::Pass,
                format!("{} MB free where Workroom keeps its data", n >> 20),
                vec![],
            ),
            None => check(
                DISK,
                Status::Warn,
                "the free space could not be read",
                vec![],
            ),
        };
        add(disk, free.map_or(Value::Null, |n| json!(n)), "bytes");

        let (clock, late) = self.clock_seen.check(now, started);
        add(clock, json!(late), "s");

        let (starting, held) = self.held_seen.check(now);
        add(starting, json!(held), "s");

        let (saved, unsaved) = self.unsaved.check(now);
        add(saved, json!(unsaved), "steps");

        let left = self.bringing_back_count();
        let words = match left {
            0 => "no task waits for work a stop of Workroom cut".to_string(),
            1 => "the work of 1 task that the last stop cut is being brought back".to_string(),
            n => format!("the work of {n} tasks that the last stop cut is being brought back"),
        };
        add(
            check("cut-work:left", Status::Pass, words, vec![]),
            json!(left),
            "tasks",
        );

        const BACKUP: &str = "backup:recent";
        let keep = self.agents().backup_keep;
        // One dated later than now (the clock was wrong when it was made) is not recent.
        let newest = crate::backup::newest_by(&self.home, now);
        let age = newest.map_or(Value::Null, |t| json!(now - t));
        let backup = match newest {
            _ if keep == 0 => check(
                BACKUP,
                Status::Pass,
                "backups are off (backup.keep is 0)",
                vec![],
            ),
            Some(t) if now - t <= BACKUP_LATE_SECS => check(
                BACKUP,
                Status::Pass,
                format!("the newest backup is {} hours old", (now - t) / 3600),
                vec![],
            ),
            None if now - started <= BACKUP_LATE_SECS => {
                check(BACKUP, Status::Pass, "no backup has been made yet", vec![])
            }
            Some(t) => check(
                BACKUP,
                Status::Warn,
                format!(
                    "the newest backup is {} hours old; the record says why the last one failed",
                    (now - t) / 3600
                ),
                vec![],
            ),
            None => check(
                BACKUP,
                Status::Warn,
                "no backup has been made; the record says why",
                vec![],
            ),
        };
        add(backup, if keep == 0 { Value::Null } else { age }, "s");

        const CONSENT: &str = "consent:accepted";
        let accepted = self.consent_view().is_ok_and(|v| v["accepted"] == true);
        let consent = if accepted {
            check(
                CONSENT,
                Status::Pass,
                "\"Before you start\" is accepted",
                vec![],
            )
        } else {
            check(
                CONSENT,
                Status::Warn,
                "\"Before you start\" is not accepted: no agent starts until it is",
                vec![],
            )
        };
        add(consent, json!(accepted), "");

        let worst = checks
            .values()
            .filter_map(|c| c[0]["status"].as_str())
            .map(|s| match s {
                "fail" => 2,
                "warn" => 1,
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        let status = ["pass", "warn", "fail"][worst];
        json!({
            "status": status,
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Workroom",
            "uptime_s": now - started,
            "running_turns": running,
            "checks": checks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A look that stops with an error every time is not a thread that looks: whatever it stamped before the error,
    /// the check says so, `warn` at first and `fail` once it keeps failing; a look that goes through clears it.
    #[test]
    fn a_look_that_keeps_failing_is_not_a_pass() {
        let seen = ClockSeen::default();
        seen.stamp(1000);
        for i in 0..CLOCK_FAILED_LOOKS {
            let t = 1001 + i;
            seen.begin(t);
            seen.stamp(t);
            seen.end(t, false);
            let (c, late) = seen.check(t, 900);
            assert_eq!(late, 0);
            let want = if i + 1 >= CLOCK_FAILED_LOOKS {
                Status::Fail
            } else {
                Status::Warn
            };
            assert_eq!(c.status, want, "{}", c.words);
            assert!(c.words.contains("failed its last"), "{}", c.words);
        }
        seen.begin(2000);
        seen.end(2001, true);
        assert_eq!(seen.check(2002, 900).0.status, Status::Pass);
    }

    /// A part that could not be had at some looks is busy; one that could not at `STUCK_LOOKS` looks in a row is
    /// stuck, however long ago the first of them was, and stays so until a look finds it free.
    #[test]
    fn a_part_held_at_every_look_is_stuck_and_one_that_came_free_between_is_not() {
        let seen = HeldSeen::default();
        assert_eq!(seen.check(1000).0.status, Status::Pass);
        for look in 0..STUCK_LOOKS as i64 - 1 {
            // "b" is held like "a", but for the third look, which finds it free.
            seen.looked(1000 + 5 * look, &[("a", false), ("b", look == 2)]);
        }
        // One look short, however much time has passed: a slow computer's looks are further apart.
        let (c, held) = seen.check(9000);
        assert_eq!((c.status, held), (Status::Pass, 0), "{}", c.words);
        seen.looked(1055, &[("a", false), ("b", false)]);
        let (c, held) = seen.check(1060);
        assert_eq!((c.status, held), (Status::Fail, 60), "{}", c.words);
        assert!(c.words.contains("stuck for 60 s"), "{}", c.words);
        assert!(
            c.words.ends_with("(for a report of this fault: a)"),
            "{}",
            c.words
        );
        assert!(
            c.fix[0].contains("workroom service restart --now"),
            "{:?}",
            c.fix
        );
        // No look since, as when the thread is gone: it is still said, with the time going on.
        assert_eq!(seen.check(1100).1, 100);
        seen.looked(1105, &[("a", true), ("b", false)]);
        assert_eq!(seen.check(1105).0.status, Status::Pass, "given back");
    }

    /// A look that is slow but gets on (each part stamps when it ends) passes past `CLOCK_LATE_SECS`, up to
    /// `CLOCK_BUSY_SECS` since it last got on; between looks the short limit holds.
    #[test]
    fn a_slow_look_that_gets_on_is_not_stuck() {
        let seen = ClockSeen::default();
        seen.begin(1000);
        let (c, late) = seen.check(1000 + CLOCK_LATE_SECS + 60, 0);
        assert_eq!(
            (c.status, late),
            (Status::Pass, CLOCK_LATE_SECS + 60),
            "{}",
            c.words
        );
        assert!(c.words.contains("is in a look that began"), "{}", c.words);
        seen.stamp(1500);
        assert_eq!(seen.check(1500 + CLOCK_BUSY_SECS, 0).0.status, Status::Pass);
        assert_eq!(seen.check(1501 + CLOCK_BUSY_SECS, 0).0.status, Status::Fail);
        seen.end(5000, true);
        assert_eq!(seen.check(5000 + CLOCK_LATE_SECS, 0).0.status, Status::Pass);
        assert_eq!(seen.check(5001 + CLOCK_LATE_SECS, 0).0.status, Status::Fail);
    }

    /// The time until the first look counts from the thread's start, which a slow start of the engine (recovering
    /// turns, workflows, rooms) comes before.
    #[test]
    fn a_slow_start_is_not_a_late_clock() {
        let seen = ClockSeen::default();
        let engine_began = 1000;
        assert_eq!(
            seen.check(engine_began + CLOCK_LATE_SECS + 30, engine_began)
                .0
                .status,
            Status::Fail
        );
        seen.stamp(engine_began + CLOCK_LATE_SECS + 20);
        assert_eq!(
            seen.check(engine_began + CLOCK_LATE_SECS + 30, engine_began)
                .0
                .status,
            Status::Pass
        );
    }
}
