//! Area: Base.
//!
//! One answer for all who ask the same thing at the same time, such as what the line for room shows
//! (`Engine::line_as_shown`): every open page and every wait for a task asks it again and again, and each answer reads the
//! database many times.
//!
//! Whoever asks gets an answer whose making began after they asked, never an older one. So one who finds an answer
//! being made waits for the next, and all who wait meanwhile get that same one: however many ask, at most two are made
//! one after the other, and nobody is told what was true before their question.

use std::sync::{Condvar, Mutex, PoisonError};

use super::lock;

pub(super) struct Shared<T> {
    now: Mutex<Now<T>>,
    /// An answer is there, or its making ended without one.
    ended: Condvar,
}

struct Now<T> {
    /// How many makings have begun; each has its number from here.
    begun: u64,
    /// One is under way.
    making: bool,
    /// The newest answer, with the number of its making.
    answer: Option<(u64, T)>,
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        let now = Now {
            begun: 0,
            making: false,
            answer: None,
        };
        Shared {
            now: Mutex::new(now),
            ended: Condvar::new(),
        }
    }
}

/// A making under way: gone, also when it panics, the next of those who wait makes the answer.
struct Making<'a, T>(&'a Shared<T>);

impl<T> Drop for Making<'_, T> {
    fn drop(&mut self) {
        lock(&self.0.now).making = false;
        self.0.ended.notify_all();
    }
}

impl<T: Clone> Shared<T> {
    /// How many answers were begun, for a test.
    #[cfg(test)]
    pub(super) fn begun(&self) -> u64 {
        lock(&self.now).begun
    }

    /// The answer, made by `make` unless somebody else makes one that begins from now on.
    pub(super) fn get(&self, make: impl FnOnce() -> T) -> T {
        let mut now = lock(&self.now);
        let first_that_will_do = now.begun + 1;
        while now.making {
            now = self.ended.wait(now).unwrap_or_else(PoisonError::into_inner);
            if let Some((_, answer)) = now.answer.as_ref().filter(|a| a.0 >= first_that_will_do) {
                return answer.clone();
            }
        }
        now.begun += 1;
        now.making = true;
        let mine = now.begun;
        drop(now);
        let making = Making(self);
        let answer = make();
        lock(&self.now).answer = Some((mine, answer.clone()));
        drop(making);
        answer
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    use super::*;

    const SOON: Duration = Duration::from_secs(20);

    /// Start a making that stands still until the sender given back is used or dropped.
    fn stands_still(
        shared: &Arc<Shared<usize>>,
        gives: usize,
    ) -> (mpsc::Sender<()>, std::thread::JoinHandle<usize>) {
        let (go, goes) = mpsc::channel();
        let (begun, has_begun) = mpsc::channel();
        let shared = shared.clone();
        let made = std::thread::spawn(move || {
            shared.get(|| {
                begun.send(()).unwrap();
                goes.recv().expect("its making was made to fail");
                gives
            })
        });
        has_begun.recv_timeout(SOON).unwrap();
        (go, made)
    }

    #[test]
    fn who_asks_during_a_making_gets_the_next_one_and_all_of_them_the_same() {
        let shared = Arc::new(Shared::default());
        let (go, first) = stands_still(&shared, 1);
        let made = Arc::new(AtomicUsize::new(1));
        let (tell, asked) = mpsc::channel();
        let askers: Vec<_> = (0..10)
            .map(|_| {
                let (shared, made, tell) = (shared.clone(), made.clone(), tell.clone());
                std::thread::spawn(move || {
                    tell.send(()).unwrap();
                    shared.get(|| made.fetch_add(1, Ordering::SeqCst) + 1)
                })
            })
            .collect();
        (0..10).for_each(|_| asked.recv_timeout(SOON).unwrap());
        // Time for them to ask, having said so: one that asks later still is answered right too, by another making.
        std::thread::sleep(Duration::from_millis(200));
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap(), 1);
        for asker in askers {
            assert!(asker.join().unwrap() > 1, "begun after the question");
        }
        assert!(made.load(Ordering::SeqCst) < 6, "made for each of them");
        // With nobody at it, an answer that is there already is from before the question.
        assert_eq!(shared.get(|| 3), 3);
    }

    #[test]
    fn a_making_that_panics_leaves_nobody_waiting() {
        let shared = Arc::new(Shared::default());
        let (go, first) = stands_still(&shared, 1);
        let (tell, told) = mpsc::channel();
        let waits = shared.clone();
        std::thread::spawn(move || tell.send(waits.get(|| 2)));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        drop(go);
        assert!(first.join().is_err());
        assert_eq!(told.recv_timeout(SOON), Ok(2));
    }
}
