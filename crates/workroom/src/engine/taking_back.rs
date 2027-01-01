//! While one thread takes back what a changed settings file no longer allows ("always allow" answers, shared folders),
//! the others that ask for the agents wait for it. Else one of them would have the new settings and the old answers at
//! once: an agent that starts just then would be shown a folder of an organization its project has left.
//!
//! Area: Base.

use super::{lock, no, R};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Condvar, Mutex};
use std::thread::{current, ThreadId};

#[derive(Default)]
pub(super) struct TakingBack {
    /// The thread that takes back now, and how many times it began: what it calls may see the next change.
    who: Mutex<Option<(ThreadId, usize)>>,
    done: Condvar,
    /// All that the settings of now end is taken back. Until it is, no answer kept in the database is used.
    holds: AtomicBool,
}

/// One taking back, until it is dropped.
pub(super) struct Taking<'a>(&'a TakingBack);

impl TakingBack {
    pub(super) fn holds(&self) -> bool {
        self.wait();
        self.holds.load(SeqCst)
    }

    pub(super) fn known(&self) -> R<()> {
        let why = "what was always allowed or shared is not yet held against the settings as they are now: allow it once, or try again in a moment";
        self.holds().then_some(()).ok_or_else(|| no(409, why))
    }

    pub(super) fn set(&self, holds: bool) {
        self.holds.store(holds, SeqCst);
    }

    /// Wait until no other thread takes back. The thread that does goes on at once: what it calls asks for the agents.
    pub(super) fn wait(&self) {
        let mut who = lock(&self.who);
        while who.is_some_and(|(thread, _)| thread != current().id()) {
            who = self.done.wait(who).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// This thread takes back from now on. `None`: another one does, so wait first, with no lock held that it needs.
    pub(super) fn begin(&self) -> Option<Taking<'_>> {
        let me = current().id();
        let mut who = lock(&self.who);
        let times = match *who {
            Some((thread, _)) if thread != me => return None,
            Some((_, times)) => times,
            None => 0,
        };
        *who = Some((me, times + 1));
        Some(Taking(self))
    }
}

impl Drop for Taking<'_> {
    fn drop(&mut self) {
        let mut who = lock(&self.0.who);
        *who = who
            .map(|(thread, times)| (thread, times - 1))
            .filter(|(_, times)| *times > 0);
        if who.is_none() {
            self.0.done.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn others_wait_until_all_is_taken_back_and_the_one_that_does_it_never() {
        let taking = TakingBack::default();
        taking.wait();
        let first = taking.begin().expect("nobody takes back");
        let again = taking.begin().expect("the same thread may begin again");
        taking.wait();
        let (say, heard) = channel();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                say.send(taking.begin().is_none()).unwrap();
                taking.wait();
                say.send(true).unwrap();
            });
            assert_eq!(heard.recv(), Ok(true), "another thread cannot begin");
            drop(again);
            let early = heard.recv_timeout(Duration::from_millis(100));
            assert!(early.is_err(), "it waits while the first still does it");
            drop(first);
            assert_eq!(heard.recv_timeout(Duration::from_secs(20)), Ok(true));
        });
        assert!(taking.begin().is_some());
    }

    #[test]
    fn one_that_panics_leaves_nobody_waiting() {
        let taking = TakingBack::default();
        let broken = std::thread::scope(|threads| {
            let one = threads.spawn(|| {
                let _taking = taking.begin();
                panic!("while it takes back");
            });
            one.join()
        });
        assert!(broken.is_err());
        taking.wait();
    }
}
