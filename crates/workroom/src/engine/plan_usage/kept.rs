//! What each account last said of its plan, kept so that a program is asked seldom and good numbers are not lost.
//!
//! - An answer is used as it is for [`AGE`]. After that it is still shown while the program is asked again in the
//!   background.
//! - An ask that fails takes nothing away: the last numbers stay, with the time they are from and why there are no
//!   newer ones. The next ask waits longer after each failure in a row, up to [`LONGEST_WAIT`]; "Check again" does not
//!   wait.
//! - Old numbers are not shown for ever: one whose window has started again since is left out, and all of them are
//!   after [`KEEP`].
//! - One account is asked by one program at a time: whoever else wants the answer waits for that one.
//!
//! The key of an answer names the program and the sign-in file's time (`super::usage`), so numbers of one sign-in are
//! never shown for another. Nothing is kept on disk here: how much of each limit is used is, for the part of a plan the
//! person keeps for themselves (`kept_for_me.rs`).

use std::collections::HashMap;
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::Value;

/// How long an answer is used as it is, in seconds: each ask starts a program, which asks its maker's server.
const AGE: i64 = 300;
/// How soon after an ask a turn's end may ask the program again, in seconds.
const AFTER_TURN_WAIT: i64 = 60;
/// The longest wait after failures in a row, in seconds.
const LONGEST_WAIT: i64 = 3600;
/// An answer older than this is shown with its time.
const SHOW_TIME_AFTER: i64 = 2 * AGE;
/// How long the last good numbers are shown, and an account nobody looks at is remembered.
const KEEP: i64 = 24 * 3600;
/// An ask that has not ended by then never will (its thread died): the program may be asked again.
const LOST_AFTER: i64 = 60;
/// How long to wait for an answer that somebody else asked for.
const WAIT_FOR_OTHER: Duration = Duration::from_secs(30);

/// What a program answered when asked how much of its plan is used.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Plan {
    /// Its quotas, at least one.
    Quotas(Vec<Value>),
    /// It answered that there is nothing to tell, with why: older numbers are no longer true either.
    Nothing(String),
    /// It could not be asked, or its answer could not be read, with why: older numbers may still be true.
    Failed(String),
}

/// What is told of an account's plan now.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Told {
    pub quotas: Vec<Value>,
    /// When the quotas were given (Unix seconds), new or not.
    pub given: Option<i64>,
    /// When the quotas are from (Unix seconds), when they are not new.
    pub as_of: Option<i64>,
    /// Why there are no quotas, or none newer.
    pub why: Option<String>,
    /// It is being asked again: a newer answer comes soon.
    pub asking: bool,
    /// Its last answer was that there is nothing to tell, which is no failure.
    pub none: bool,
}

#[derive(Default)]
struct Kept {
    last: Option<(i64, Vec<Value>)>,
    why: Option<String>,
    /// Failures in a row.
    fails: u32,
    /// When it was last asked and answered or failed.
    tried: Option<i64>,
    /// The number of the ask that runs now, and when it began.
    asking: Option<(u64, i64)>,
    /// The turn-end counter for this account when the last (or running) ask began.
    asked_at_turn: u64,
    used: i64,
}

impl Kept {
    fn due(&self, now: i64) -> bool {
        let wait = (AGE << self.fails.saturating_sub(1).min(8)).min(LONGEST_WAIT);
        // A clock set back is no reason to wait longer, and a window that has started again since is asked about at once.
        self.tried.is_none_or(|t| {
            let again = |(_, all): &(i64, Vec<Value>)| all.iter().any(|q| started_again(q, t, now));
            now < t || now - t >= wait || self.last.as_ref().is_some_and(again)
        })
    }

    fn told(&self, now: i64) -> Told {
        let mut told = Told {
            why: self.why.clone(),
            asking: self.asking.is_some(),
            ..Told::default()
        };
        let Some((at, quotas)) = &self.last else {
            told.none = self.tried.is_some() && self.fails == 0;
            return told;
        };
        if now - at < KEEP {
            told.quotas = quotas
                .iter()
                .filter(|q| !started_again(q, *at, now))
                .cloned()
                .collect();
        }
        if told.quotas.is_empty() {
            told.why
                .get_or_insert_with(|| "the last numbers it gave are out of date".into());
            return told;
        }
        told.given = Some(*at);
        if self.fails > 0 || now - at > SHOW_TIME_AFTER {
            told.as_of = Some(*at);
        }
        told
    }
}

/// Whether the quota's window ended after its numbers were given: they are of the window before.
pub(super) fn started_again(quota: &Value, at: i64, now: i64) -> bool {
    let resets = match &quota["resets"] {
        Value::String(s) => s.parse::<jiff::Timestamp>().ok().map(|t| t.as_second()),
        // Seconds; a value in milliseconds is read as such.
        v => v
            .as_f64()
            .map(|t| if t > 1e12 { t / 1000.0 } else { t } as i64),
    };
    resets.is_some_and(|r| r > at && r <= now)
}

/// How [`Shelf::told`] decides whether to ask the program.
#[derive(Clone, Copy)]
pub(super) enum Look {
    /// Reading the list: keep what is fresh, and ask again after a turn ended.
    List,
    /// Keeping part of a plan: ask only by the age of the last answer, never for a turn's end.
    DueOnly,
    /// Forced ("Check again", or a change of sign-in or program).
    Fresh,
}

#[derive(Default)]
struct All {
    by_key: HashMap<String, Kept>,
    asks: u64,
    /// The last turn-end sequence number for each account (`who`), and when it ended.
    turns: HashMap<String, (u64, i64)>,
    turn_seq: u64,
}

#[derive(Default)]
pub(super) struct Shelf {
    all: Mutex<All>,
    answered: Condvar,
}

pub(super) static SHELF: LazyLock<Shelf> = LazyLock::new(Shelf::default);

impl Shelf {
    fn lock(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether what is kept under `key` is too old to go by, and may be asked again.
    pub(super) fn due(&self, key: &str, now: i64) -> bool {
        self.lock().by_key.get(key).is_none_or(|k| k.due(now))
    }

    /// Note that a turn of the account `who` ended at `now`, without starting any program.
    pub(super) fn turn_ended(&self, who: &str, now: i64) {
        let mut all = self.lock();
        all.turn_seq += 1;
        let seq = all.turn_seq;
        all.turns.retain(|k, (_, at)| k == who || now - *at < KEEP);
        all.turns.insert(who.to_string(), (seq, now));
    }

    /// What is told under `key` at `now`. The program is asked with `ask` when it is due (or, for [`Look::List`],
    /// after a turn of `who` ended and [`AFTER_TURN_WAIT`] has passed): in the background when there is an answer to
    /// show meanwhile, else (or with [`Look::Fresh`]) before this gives one.
    pub(super) fn told(
        &'static self,
        key: &str,
        who: &str,
        now: i64,
        look: Look,
        ask: impl FnOnce() -> Plan + Send + 'static,
    ) -> Told {
        let fresh = matches!(look, Look::Fresh);
        let after_turn = matches!(look, Look::List);
        let mut all = self.lock();
        all.by_key
            .retain(|k, v| k == key || v.asking.is_some() || now - v.used < KEEP);
        let turn_seq = all.turns.get(who).map_or(0, |&(seq, _)| seq);
        loop {
            let kept = all.by_key.entry(key.to_string()).or_default();
            kept.used = now;
            kept.asking = kept.asking.filter(|(_, at)| now - at < LOST_AFTER);
            let show_kept = kept.tried.is_some() && !fresh;
            // After failures the longer waits stay as they are: only a due ask runs then.
            let waiting_turn = after_turn
                && kept.tried.is_some()
                && kept.fails == 0
                && turn_seq > kept.asked_at_turn;
            let turn_due = waiting_turn
                && kept
                    .tried
                    .is_none_or(|t| !(0..AFTER_TURN_WAIT).contains(&(now - t)));
            if show_kept && (kept.asking.is_some() || (!kept.due(now) && !turn_due)) {
                let mut told = kept.told(now);
                if waiting_turn {
                    told.asking = true;
                }
                return told;
            }
            if kept.asking.is_none() {
                break;
            }
            // Somebody else asks already: their answer is as new as one of our own.
            let running = |all: &mut All| all.by_key.get(key).is_some_and(|k| k.asking.is_some());
            all = self
                .answered
                .wait_timeout_while(all, WAIT_FOR_OTHER, running)
                .unwrap_or_else(|p| p.into_inner())
                .0;
            // None: every answer was let go meanwhile, so it is asked anew.
            if let Some(kept) = all.by_key.get(key) {
                let mut told = kept.told(now);
                if kept.tried.is_none() {
                    told.why = Some("it has not answered yet".into());
                }
                return told;
            }
        }
        all.asks += 1;
        let number = all.asks;
        let kept = all.by_key.entry(key.to_string()).or_default();
        let prev_turn = std::mem::replace(&mut kept.asked_at_turn, turn_seq);
        kept.asking = Some((number, now));
        if kept.tried.is_some() && !fresh {
            let told = kept.told(now);
            let name = key.to_string();
            let started = std::thread::Builder::new()
                .name("plan-asked-again".into())
                .spawn(move || self.keep(&name, number, now, ask()));
            if started.is_err() {
                kept.asking = None;
                kept.asked_at_turn = prev_turn;
            }
            return told;
        }
        drop(all);
        let plan = ask();
        self.keep(key, number, now, plan.clone());
        match self.lock().by_key.get(key) {
            Some(kept) => kept.told(now),
            // Let go while it was asked: this answer is told, and not kept.
            None => {
                let mut kept = Kept::default();
                kept.take(now, plan);
                kept.told(now)
            }
        }
    }

    /// Keep the answer of ask `number`, unless it was let go or another ask took its place.
    fn keep(&self, key: &str, number: u64, now: i64, plan: Plan) {
        let mut all = self.lock();
        if let Some(kept) = all
            .by_key
            .get_mut(key)
            .filter(|k| k.asking.is_some_and(|(n, _)| n == number))
        {
            kept.asking = None;
            kept.take(now, plan);
        }
        drop(all);
        self.answered.notify_all();
    }

    pub(super) fn forget(&self) {
        let mut all = self.lock();
        all.by_key.clear();
        all.turns.clear();
        drop(all);
        self.answered.notify_all();
    }
}

impl Kept {
    fn take(&mut self, now: i64, plan: Plan) {
        self.tried = Some(now);
        self.fails = match plan {
            Plan::Failed(_) => self.fails.saturating_add(1),
            _ => 0,
        };
        self.why = match plan {
            Plan::Quotas(quotas) => {
                self.last = Some((now, quotas));
                None
            }
            Plan::Nothing(why) => {
                self.last = None;
                Some(why)
            }
            Plan::Failed(why) => Some(why),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const T: i64 = 1_900_000_000;

    fn shelf() -> &'static Shelf {
        Box::leak(Box::default())
    }

    fn quotas(used: i64) -> Plan {
        Plan::Quotas(vec![json!({"name": "Weekly limit", "used_percent": used})])
    }

    /// Waits until the ask in the background has ended.
    fn settle(shelf: &Shelf) {
        let all = shelf.lock();
        let (all, late) = shelf
            .answered
            .wait_timeout_while(all, Duration::from_secs(10), |all| {
                all.by_key.values().any(|k| k.asking.is_some())
            })
            .unwrap();
        drop(all);
        assert!(!late.timed_out());
    }

    fn look(fresh: bool) -> Look {
        if fresh {
            Look::Fresh
        } else {
            Look::List
        }
    }

    #[test]
    fn numbers_are_kept_for_their_age_then_shown_while_asked_again() {
        let s = shelf();
        let first = s.told("k", "w", T, look(false), || quotas(1));
        assert_eq!((first.as_of, first.asking), (None, false));
        let same = s.told("k", "w", T + AGE - 1, look(false), || panic!("not due"));
        assert_eq!(same, first);
        let old = s.told("k", "w", T + AGE, look(false), || quotas(2));
        assert_eq!(old.quotas, first.quotas);
        assert!(old.asking);
        settle(s);
        let new = s.told("k", "w", T + AGE + 1, look(false), || panic!("not due"));
        assert_eq!(new.quotas[0]["used_percent"], 2);
        // Looked at again much later: the old numbers say when they are from until the new ones are here.
        let later = s.told("k", "w", T + 7200, look(false), || quotas(3));
        assert_eq!((later.as_of, later.asking), (Some(T + AGE), true));
    }

    #[test]
    fn a_failure_keeps_the_last_numbers_and_waits_longer_each_time() {
        let s = shelf();
        s.told("k", "w", T, look(true), || quotas(1));
        let failed = s.told("k", "w", T + 10, look(true), || {
            Plan::Failed("no network".into())
        });
        assert_eq!(
            (
                failed.quotas.len(),
                failed.as_of,
                failed.why.as_deref(),
                failed.asking
            ),
            (1, Some(T), Some("no network"), false)
        );
        let mut at = T + 10;
        for wait in [300, 600, 1200, 2400, 3600, 3600] {
            s.told("k", "w", at + wait - 1, look(false), || panic!("not due"));
            at += wait;
            s.told("k", "w", at, look(false), || {
                Plan::Failed("no network".into())
            });
            settle(s);
        }
        // "Check again" does not wait, and an answer ends the failures.
        let new = s.told("k", "w", at + 1, look(true), || quotas(5));
        assert_eq!((new.as_of, new.why), (None, None));
        s.told("k", "w", at + 300, look(false), || panic!("not due"));
        assert!(s.told("k", "w", at + 301, look(false), || quotas(6)).asking);
    }

    #[test]
    fn numbers_that_are_no_longer_true_are_not_shown() {
        let s = shelf();
        let soon = jiff::Timestamp::from_second(T + 100).unwrap().to_string();
        let both = vec![
            json!({"name": "5-hour limit", "resets": soon}),
            json!({"name": "Weekly limit", "resets": T + 90_000}),
        ];
        s.told("k", "w", T, look(true), move || Plan::Quotas(both));
        // Asked about again as soon as a window has started again, once.
        assert!(s.due("other", T) && !s.due("k", T + 99) && s.due("k", T + 100));
        let failed = || Plan::Failed("down".into());
        assert_eq!(s.told("k", "w", T + 99, look(true), failed).quotas.len(), 2);
        let after = s.told("k", "w", T + 100, look(true), failed);
        assert_eq!(after.quotas.len(), 1, "a window that started again");
        assert!(!s.due("k", T + 101) && !after.none);
        let day = s.told("k", "w", T + KEEP, look(true), failed);
        assert!(day.quotas.is_empty() && day.as_of.is_none() && day.why.is_some());
        // An answer that there is nothing to tell takes older numbers away.
        s.told("n", "w", T, look(true), || quotas(1));
        let none = s.told("n", "w", T + 1, look(true), || {
            Plan::Nothing("no plan".into())
        });
        assert_eq!(
            (none.quotas.len(), none.why.as_deref(), none.none),
            (0, Some("no plan"), true)
        );
    }

    #[test]
    fn one_ask_answers_everybody_who_waits_and_a_let_go_answer_is_not_kept() {
        let s = shelf();
        let asked = Arc::new(AtomicUsize::new(0));
        let all: Vec<_> = (0..4)
            .map(|_| {
                let asked = asked.clone();
                std::thread::spawn(move || {
                    s.told("k", "w", T, look(false), move || {
                        asked.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(200));
                        quotas(1)
                    })
                })
            })
            .collect();
        for one in all {
            assert_eq!(one.join().unwrap().quotas.len(), 1);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Signed in anew while it was asked: the answer is of the sign-in before.
        let told = s.told("k", "w", T + 1, look(true), move || {
            s.forget();
            quotas(9)
        });
        assert_eq!(told.quotas.len(), 1);
        assert_eq!(
            s.told("k", "w", T + 2, look(false), || quotas(2)).quotas[0]["used_percent"],
            2
        );
    }

    #[test]
    fn a_turn_end_asks_again_at_most_once_a_minute_and_is_not_forgotten() {
        let s = shelf();
        let asked = Arc::new(AtomicUsize::new(0));
        let ask = |n: i64| {
            let asked = asked.clone();
            move || {
                asked.fetch_add(1, Ordering::SeqCst);
                quotas(n)
            }
        };
        assert_eq!(
            s.told("k", "w", T, Look::List, ask(0)).quotas[0]["used_percent"],
            0
        );
        // Another account's turn changes nothing here.
        s.turn_ended("other", T + 10);
        assert!(
            !s.told("k", "w", T + 10, Look::List, || panic!("other account"))
                .asking
        );
        // Within the minute: nothing is asked yet, `asking` keeps the page polling, and the end is remembered.
        s.turn_ended("w", T + 10);
        assert!(!s.due("k", T + 10), "keep_for_me goes by age alone");
        let due_only = s.told("k", "w", T + 10, Look::DueOnly, || panic!("not due by age"));
        assert!(!due_only.asking);
        let waiting = s.told("k", "w", T + 10, Look::List, || panic!("within the minute"));
        assert!(waiting.asking && waiting.quotas[0]["used_percent"] == 0);
        s.turn_ended("w", T + 20);
        let still = s.told("k", "w", T + 59, Look::List, || {
            panic!("still within the minute")
        });
        assert!(still.asking);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Once the minute is up, both ended turns trigger a single ask.
        let again = s.told("k", "w", T + 60, Look::List, ask(2));
        assert!(again.asking);
        settle(s);
        let updated = s.told("k", "w", T + 61, Look::List, || panic!("answered"));
        assert!(!updated.asking && updated.quotas[0]["used_percent"] == 2);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // A turn ending while an ask is already running is answered only after that ask's minute.
        s.turn_ended("w", T + 120);
        let slow = s.told("k", "w", T + 120, Look::List, ask(3));
        assert!(slow.asking);
        s.turn_ended("w", T + 121);
        settle(s);
        let after_first = s.told("k", "w", T + 122, Look::List, || {
            panic!("within the minute")
        });
        assert!(after_first.asking && after_first.quotas[0]["used_percent"] == 3);
        let final_ask = s.told("k", "w", T + 180, Look::List, ask(4));
        assert!(final_ask.asking);
        settle(s);
        let done = s.told("k", "w", T + 181, Look::List, || panic!("answered"));
        assert!(!done.asking && done.quotas[0]["used_percent"] == 4);
        assert_eq!(asked.load(Ordering::SeqCst), 4);
        // After a failure the longer backoff stays as it is, and the page stops polling.
        s.turn_ended("w", T + 240);
        s.told("k", "w", T + 240, Look::List, || {
            Plan::Failed("down".into())
        });
        settle(s);
        s.turn_ended("w", T + 310);
        let backed_off = s.told("k", "w", T + 310, Look::List, || panic!("in backoff"));
        assert!(!backed_off.asking);
    }
}
