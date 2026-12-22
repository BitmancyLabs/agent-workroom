//! The gate that turns start through, and that everything that ends, moves or merges a task goes through too.
//!
//! A start has two short parts that must exclude every other start (its checks; its budgets and its row in the
//! database), and between them a long one that is about its own task alone: making the sandbox, which copies the
//! work copy in. The gate is held for the short parts and let go for the long one ([`Gate::apart`]), and the task
//! stays marked meanwhile:
//!
//! - whoever comes for the same task ([`Gate::of`]: a second start, Finish, Discard, a move) waits until its start is
//!   done, as if the gate had been held all along;
//! - a restart ([`Gate::all`]) waits until no sandbox is half made, and no new start gets in front of it;
//! - other tasks go on.

use std::collections::HashSet;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, MutexGuard};

use super::lock;
use super::recover::AT_ONCE;

#[derive(Default)]
pub(super) struct Gate {
    held: Mutex<Making>,
    /// Told whenever a task's mark goes, and when a restart that held the others back is through.
    changed: Condvar,
}

/// What the gate guards: the tasks whose sandbox is being made now.
#[derive(Default)]
pub struct Making {
    tasks: HashSet<i64>,
    /// A restart waits for them: nobody else gets in.
    closing: bool,
}

impl Gate {
    /// The gate, for something about this task: once no start of it is under way.
    pub(super) fn of(&self, task_id: i64) -> MutexGuard<'_, Making> {
        self.when(|m| m.closing || m.tasks.contains(&task_id))
    }

    /// The gate, for something about no task's sandbox (a budget's allowance).
    pub(super) fn any(&self) -> MutexGuard<'_, Making> {
        self.when(|m| m.closing)
    }

    /// The gate, once no sandbox is being made at all.
    pub(super) fn all(&self) -> MutexGuard<'_, Making> {
        let mut held = self.any();
        held.closing = true;
        let mut held = self
            .changed
            .wait_while(held, |m| !m.tasks.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        // From here the guard itself keeps everyone out; they look again once it is let go.
        held.closing = false;
        self.changed.notify_all();
        held
    }

    fn when(&self, waits: impl Fn(&Making) -> bool) -> MutexGuard<'_, Making> {
        self.changed
            .wait_while(lock(&self.held), |m| waits(m))
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Do `work`, which is about this task alone, with the gate let go and the task marked; then take the gate again.
    /// What may have changed meanwhile for other reasons than this task's (a budget, a pause) is the caller's to look
    /// at again.
    pub(super) fn apart<'a, T>(
        &'a self,
        task_id: i64,
        mut held: MutexGuard<'a, Making>,
        work: impl FnOnce() -> T,
    ) -> (MutexGuard<'a, Making>, T) {
        held.tasks.insert(task_id);
        drop(held);
        // The mark goes also when the work panics: the task would never start again.
        let done = catch_unwind(AssertUnwindSafe(work));
        let mut held = lock(&self.held);
        held.tasks.remove(&task_id);
        self.changed.notify_all();
        match done {
            Ok(done) => (held, done),
            Err(panic) => {
                drop(held);
                resume_unwind(panic)
            }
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
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::Arc;
    use std::time::Duration;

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
            drop(g.apart(1, g.of(1), || {
                began.send(()).unwrap();
                let _ = copying.recv();
            }));
        });
        begun.recv_timeout(SOON).unwrap();
        (made, through)
    }

    #[test]
    fn a_start_does_not_wait_for_another_tasks_copying_and_its_own_task_does() {
        let gate = Arc::new(Gate::default());
        let (made, one) = making_one(&gate);
        let two = on_a_thread(&gate, |g| drop(g.apart(2, g.of(2), || ())));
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
            let all = g.all();
            got.send(all.tasks.len()).unwrap();
            let _ = held.recv();
        });
        while !lock(&gate.held).closing {
            std::thread::sleep(Duration::from_millis(1));
        }
        let two = on_a_thread(&gate, |g| drop(g.apart(2, g.of(2), || ())));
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
            drop(gate.apart(1, gate.of(1), || panic!("on purpose")))
        }));
        assert!(ran.is_err());
        assert!(gate.of(1).tasks.is_empty());
    }
}
