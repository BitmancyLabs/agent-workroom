//! The gate that turns start through, and that everything that ends, moves or merges a task goes through too.
//!
//! A start has two short parts that must exclude every other start (its checks; its budgets and its row in the
//! database), and between them a long one that is about its own task alone: making the sandbox, which copies the
//! work copy in. The gate is held for the short parts and let go for the long one ([`Starting::apart`]), and the task
//! stays marked meanwhile:
//!
//! - whoever comes for the same task ([`Gate::of`]: a second start, Finish, Discard, a move) waits until its start is
//!   done, as if the gate had been held all along;
//! - a restart ([`Gate::all`]) waits until no sandbox is half made, and no new start gets in front of it;
//! - other tasks go on.
//!
//! Until the turn is written, the mark is all that says it is there. So whoever asks what runs reads the marks too,
//! without waiting at the gate: a Stop is kept in the mark, and the turn ends as soon as it is there
//! ([`Gate::ask_stop`]); a restart that waits for running work counts it ([`Gate::under_way`], `restart.rs`).

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};

use super::recover::AT_ONCE;
use super::{lock, no, now, subject, Engine, R};

#[derive(Default)]
pub(super) struct Gate {
    held: Mutex<Closing>,
    /// The tasks whose turn is starting. One is marked, and its mark goes, only while the gate is held. A lock of its
    /// own, held for no longer than a look, so that the marks are read while someone has the gate.
    marks: Mutex<HashMap<i64, Mark>>,
    /// Told whenever a task's mark goes, and when a restart that held the others back is through.
    changed: Condvar,
}

/// What holding the gate gives: whether a restart waits for the starts under way, and nobody else gets in.
#[derive(Default)]
pub struct Closing(bool);

/// A start that is under way.
struct Mark {
    since: i64,
    /// A person has asked to stop it.
    stop: bool,
}

/// A task's start, from when it is let through: the gate held, but for [`Starting::apart`], and the task marked.
/// However the start ends, the mark goes and the gate is let go once this is dropped.
pub(super) struct Starting<'a> {
    gate: &'a Gate,
    task_id: i64,
    /// None only while the sandbox is made.
    held: Option<MutexGuard<'a, Closing>>,
}

impl Starting<'_> {
    /// Do `work`, which is about this task alone, with the gate let go; then take the gate again. What may have
    /// changed meanwhile for other reasons than this task's (a budget, a pause) is the caller's to look at again.
    pub(super) fn apart<T>(&mut self, work: impl FnOnce() -> T) -> T {
        self.held = None;
        let done = work();
        self.held = Some(lock(&self.gate.held));
        done
    }

    /// The turn is written, so [`Engine::stop`] finds it as one that runs, and the mark goes. Whether a stop was asked
    /// for before that.
    pub(super) fn written(&self) -> bool {
        lock(&self.gate.marks)
            .remove(&self.task_id)
            .is_some_and(|m| m.stop)
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        // Making the sandbox panicked: the mark goes also then, or the task would never start again.
        if self.held.is_none() {
            self.held = Some(lock(&self.gate.held));
        }
        lock(&self.gate.marks).remove(&self.task_id);
        self.gate.changed.notify_all();
    }
}

impl Gate {
    /// The gate, for something about this task: once no start of it is under way.
    pub(super) fn of(&self, task_id: i64) -> MutexGuard<'_, Closing> {
        self.when(|c| c.0 || lock(&self.marks).contains_key(&task_id))
    }

    /// A turn of the task starts now, let through with the gate `held` ([`Gate::of`]).
    pub(super) fn start<'a>(&'a self, task_id: i64, held: MutexGuard<'a, Closing>) -> Starting<'a> {
        let mark = Mark {
            since: now(),
            stop: false,
        };
        lock(&self.marks).insert(task_id, mark);
        Starting {
            gate: self,
            task_id,
            held: Some(held),
        }
    }

    /// The tasks whose turn is starting and not written yet, each with since when.
    pub(super) fn under_way(&self) -> Vec<(i64, i64)> {
        lock(&self.marks)
            .iter()
            .map(|(task, m)| (*task, m.since))
            .collect()
    }

    /// Ask the task's start that is under way to stop: whether that was asked before, or nothing when none is.
    fn ask_stop(&self, task_id: i64) -> Option<bool> {
        lock(&self.marks)
            .get_mut(&task_id)
            .map(|m| std::mem::replace(&mut m.stop, true))
    }

    /// The gate, for something about no task's sandbox (a budget's allowance).
    pub(super) fn any(&self) -> MutexGuard<'_, Closing> {
        self.when(|c| c.0)
    }

    /// The gate, once no sandbox is being made at all.
    pub(super) fn all(&self) -> MutexGuard<'_, Closing> {
        let mut held = self.any();
        held.0 = true;
        let mut held = self
            .changed
            .wait_while(held, |_| !lock(&self.marks).is_empty())
            .unwrap_or_else(|e| e.into_inner());
        // From here the guard itself keeps everyone out; they look again once it is let go.
        held.0 = false;
        self.changed.notify_all();
        held
    }

    fn when(&self, waits: impl Fn(&Closing) -> bool) -> MutexGuard<'_, Closing> {
        self.changed
            .wait_while(lock(&self.held), |c| waits(c))
            .unwrap_or_else(|e| e.into_inner())
    }
}

impl Engine {
    /// Stop the item's turn that is starting: it is written, so that what follows a stopped turn follows, and its
    /// program is not started. False when none is starting.
    pub(super) fn stop_starting(&self, task_id: i64) -> R<bool> {
        match self.starting.ask_stop(task_id) {
            None => return Ok(false),
            Some(true) => return Ok(true),
            Some(false) => {}
        }
        self.rec(
            "person",
            "session.stop",
            &subject(task_id),
            json!({"starting": true, "program_was_running": false}),
        )
        .map_err(|e| no(500, e))?;
        self.tell(
            task_id,
            0,
            "Stop asked by a person while the turn was starting. The agent's program is not started.",
        );
        Ok(true)
    }

    /// In a debug build, `WORKROOM_TEST_SLOW_START` (milliseconds) makes the copying of a turn's files take that long
    /// for a task whose title holds "slow start", so the flow check sees what happens meanwhile. A release build is
    /// compiled without it, as the other test hooks are.
    pub(super) fn test_slow_start(_task: &Value) {
        #[cfg(debug_assertions)]
        if let Some(ms) = std::env::var("WORKROOM_TEST_SLOW_START")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|_| _task["title"].as_str().unwrap_or("").contains("slow start"))
        {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Do `f` for each of `items`, in their order and at most [`AT_ONCE`] at once, and wait for the last: for starts of
/// different tasks.
pub(super) fn side_by_side<T: Send>(items: Vec<T>, f: impl Fn(T) + Sync) {
    let threads = items.len().min(AT_ONCE);
    let line = Mutex::new(items.into_iter());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                // Its own statement: the line is let go before the work, for the other threads.
                let next = lock(&line).next();
                let Some(item) = next else { return };
                f(item);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::Arc;

    const SOON: Duration = Duration::from_secs(20);
    const NOT_YET: Duration = Duration::from_millis(200);

    /// Run `f` on a thread; what is received says that it is through.
    fn on_a_thread(gate: &Arc<Gate>, f: impl FnOnce(&Gate) + Send + 'static) -> Receiver<()> {
        let (done, through) = channel();
        let gate = gate.clone();
        std::thread::spawn(move || {
            f(&gate);
            let _ = done.send(());
        });
        through
    }

    /// Task 1 with its sandbox being made, until the sender is dropped; the receiver says that its start is done.
    fn making_one(gate: &Arc<Gate>) -> (std::sync::mpsc::Sender<()>, Receiver<()>) {
        let (made, copying) = channel::<()>();
        let (began, begun) = channel();
        let through = on_a_thread(gate, move |g| {
            g.start(1, g.of(1)).apart(|| {
                began.send(()).unwrap();
                let _ = copying.recv();
            });
        });
        begun.recv_timeout(SOON).unwrap();
        (made, through)
    }

    #[test]
    fn a_start_does_not_wait_for_another_tasks_copying_and_its_own_task_does() {
        let gate = Arc::new(Gate::default());
        let (made, one) = making_one(&gate);
        let two = on_a_thread(&gate, |g| g.start(2, g.of(2)).apart(|| ()));
        two.recv_timeout(SOON)
            .expect("task 2 starts while task 1's files are copied");
        let again = on_a_thread(&gate, |g| drop(g.of(1)));
        assert!(again.recv_timeout(NOT_YET).is_err(), "task 1 is not free");
        drop(made);
        one.recv_timeout(SOON).unwrap();
        again.recv_timeout(SOON).unwrap();
    }

    #[test]
    fn a_restart_waits_for_every_copying_and_no_start_gets_in_front_of_it() {
        let gate = Arc::new(Gate::default());
        let (made, one) = making_one(&gate);
        let (let_go, held) = channel::<()>();
        let (got, restarting) = channel();
        let restart = on_a_thread(&gate, move |g| {
            let _all = g.all();
            got.send(g.under_way().len()).unwrap();
            let _ = held.recv();
        });
        while !lock(&gate.held).0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let two = on_a_thread(&gate, |g| g.start(2, g.of(2)).apart(|| ()));
        assert!(two.recv_timeout(NOT_YET).is_err(), "the restart is first");
        assert!(restarting.try_recv().is_err(), "a sandbox is half made");
        drop(made);
        one.recv_timeout(SOON).unwrap();
        assert_eq!(restarting.recv_timeout(SOON), Ok(0));
        assert!(two.recv_timeout(NOT_YET).is_err(), "the restart holds it");
        // A restart that could not be made lets the others go on.
        drop(let_go);
        restart.recv_timeout(SOON).unwrap();
        two.recv_timeout(SOON).unwrap();
    }

    #[test]
    fn side_by_side_does_each_once_and_no_more_than_the_limit_at_once() {
        // Now, the most at once, and which were done.
        let seen = Mutex::new((0, 0, Vec::new()));
        let changed = Condvar::new();
        side_by_side((0..AT_ONCE * 3).collect(), |n| {
            let mut s = lock(&seen);
            s.0 += 1;
            s.1 = s.1.max(s.0);
            changed.notify_all();
            // The first ones wait for each other: they really are at work together.
            let (s, _) = changed
                .wait_timeout_while(s, SOON, |s| s.1 < AT_ONCE)
                .unwrap();
            drop(s);
            // Long enough for one too many to be seen.
            std::thread::sleep(Duration::from_millis(20));
            let mut s = lock(&seen);
            s.0 -= 1;
            s.2.push(n);
        });
        let (now, most, mut done) = seen.into_inner().unwrap();
        done.sort_unstable();
        assert_eq!((now, most), (0, AT_ONCE));
        assert_eq!(done, (0..AT_ONCE * 3).collect::<Vec<_>>());
    }

    #[test]
    fn a_start_that_panics_leaves_its_task_free() {
        let gate = Gate::default();
        let ran = catch_unwind(AssertUnwindSafe(|| {
            gate.start(1, gate.of(1)).apart(|| panic!("on purpose"))
        }));
        assert!(ran.is_err());
        drop(gate.of(1));
        assert!(gate.under_way().is_empty());
    }

    #[test]
    fn a_stop_while_a_task_starts_is_kept_until_its_turn_is_written() {
        let gate = Gate::default();
        assert_eq!(gate.ask_stop(1), None, "nothing starts");
        let mut start = gate.start(1, gate.of(1));
        start.apart(|| {
            // Neither the ask nor the look waits for the copying.
            assert_eq!(gate.under_way().len(), 1);
            assert_eq!(gate.ask_stop(1), Some(false));
            assert_eq!(gate.ask_stop(1), Some(true));
        });
        // The gate is held again, and the turn not written yet: it still counts.
        assert_eq!(gate.under_way().len(), 1);
        assert!(start.written());
        assert!(gate.under_way().is_empty());
        drop(start);
        assert!(!gate.start(1, gate.of(1)).written(), "only that start");
    }
}
