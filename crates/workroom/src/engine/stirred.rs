//! Area: Base.
//!
//! That something happened to a task, for who waits for it (`GET /api/tasks/N/status?wait=S`, `standing.rs`): such a
//! wait looks when there is news of its task, in place of looking all the time. Only tasks somebody waits for are
//! counted, so nothing is kept of the others.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::lock;

#[derive(Default)]
pub(super) struct Stirred {
    /// By task: how many wait for it, and how often something happened to it since the first of them came.
    waited_for: Mutex<HashMap<i64, (usize, u64)>>,
    more: Condvar,
}

/// One who waits for a task's news.
pub(super) struct Watch<'a> {
    stirred: &'a Stirred,
    task_id: i64,
    /// What the count was when it was asked last.
    seen: u64,
}

impl Stirred {
    /// Something happened to the task.
    pub(super) fn stir(&self, task_id: i64) {
        if let Some((_, times)) = lock(&self.waited_for).get_mut(&task_id) {
            *times += 1;
            self.more.notify_all();
        }
    }

    pub(super) fn watch(&self, task_id: i64) -> Watch<'_> {
        let mut waited_for = lock(&self.waited_for);
        let (waiting, times) = waited_for.entry(task_id).or_default();
        *waiting += 1;
        Watch {
            stirred: self,
            task_id,
            seen: *times,
        }
    }

    #[cfg(test)]
    pub(super) fn nobody_waits(&self) -> bool {
        lock(&self.waited_for).is_empty()
    }
}

impl Watch<'_> {
    /// From here on news counts: asked before a look, so that what happens during the look is not missed.
    pub(super) fn looks(&mut self) {
        let waited_for = lock(&self.stirred.waited_for);
        self.seen = waited_for.get(&self.task_id).map_or(0, |w| w.1);
    }

    /// Wait for news since [`Watch::looks`], for `most` at the longest.
    pub(super) fn wait(&self, most: Duration) {
        let none_yet = |now: &mut HashMap<i64, (usize, u64)>| {
            now.get(&self.task_id).is_some_and(|w| w.1 == self.seen)
        };
        let waited_for = lock(&self.stirred.waited_for);
        let waited = self
            .stirred
            .more
            .wait_timeout_while(waited_for, most, none_yet);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        let mut waited_for = lock(&self.stirred.waited_for);
        if let Some(w) = waited_for.get_mut(&self.task_id) {
            w.0 -= 1;
            if w.0 == 0 {
                waited_for.remove(&self.task_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);
    const SHORT: Duration = Duration::from_millis(50);

    #[test]
    fn a_wait_ends_with_news_of_its_task_also_when_it_came_during_the_look() {
        let stirred = Stirred::default();
        let began = Instant::now();
        let mut watch = stirred.watch(1);
        watch.looks();
        stirred.stir(1);
        watch.wait(LONG);
        // News that a look has begun after is over, and another task's is none.
        watch.looks();
        stirred.stir(2);
        let quiet = Instant::now();
        watch.wait(SHORT);
        assert!(quiet.elapsed() >= SHORT);
        std::thread::scope(|s| {
            s.spawn(|| watch.wait(LONG));
            s.spawn(|| {
                std::thread::sleep(SHORT);
                stirred.stir(1);
            });
        });
        assert!(began.elapsed() < LONG);
    }

    #[test]
    fn nothing_is_kept_of_a_task_that_nobody_waits_for() {
        let stirred = Stirred::default();
        stirred.stir(1);
        assert!(stirred.nobody_waits());
        let (one, other) = (stirred.watch(1), stirred.watch(1));
        drop(one);
        stirred.stir(1);
        assert_eq!(lock(&stirred.waited_for)[&1], (1, 1));
        drop(other);
        assert!(stirred.nobody_waits());
    }
}
