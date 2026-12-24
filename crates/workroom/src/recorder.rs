//! Writing the running Workroom's steps to the record, and keeping each step that happened until the record has it.
//!
//! There are two kinds of step, and each has its way in:
//! - **asked first** ([`Recorder::ask`]): the step happens only once its entry is in the record. When the record
//!   cannot be written, the answer is an error and the caller does not go on.
//! - **happened** ([`Recorder::happened`]): nothing can be refused any more. When the record cannot take it soon
//!   (another program holds the database, the disk stalls), it is kept in a file of its own beside the record
//!   (`ledger::waiting`), and a thread writes it to the record as soon as that works. Its entry has the time it was
//!   written, as every entry has, and says in `detail.late` when it happened.
//!
//! What waits goes in first, in the order it happened, before any newer entry of this Workroom: `ask` writes it
//! before its own, and `happened` puts a step behind it. A step goes through the same append as every other entry (its
//! lock, chain, `fsync` and anchor copy), with the keys already taken out of its detail (`record_entry::to_ledger`).
//!
//! Exactly once: a step leaves the file only after its entry is in the record, and its entry carries its id. A stop in
//! between leaves both, so after a start (and after an append that could not be undone) the record is searched for the
//! ids of what waits before any of it is written, once what a stop cut short is finished or cut.
//!
//! When that file cannot be written either (the disk is full), the step is kept in memory and tried again, and
//! [`Recorder::waiting`] says so for the page: those steps are lost if Workroom stops before it is over.
//!
//! Locks: `to` (the record) before `late` (what waits); `seen` is taken last and never held while anything is waited
//! for, so reading how many wait never waits for a disk.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError, Weak};
use std::time::{Duration, Instant};

use ledger::json::{Map, Value};
use ledger::record::now_ts;
use ledger::waiting::{self, Step};
use ledger::{NewEntry, Record};
use store::Store;

/// How long the record is waited for.
#[derive(Clone, Copy)]
pub(crate) struct Waits {
    /// By a step that is asked first, in all: the lock, what waits before it, and its own entry.
    pub ask: Duration,
    /// By one try of such a step. Between two tries it lets go of the record's lock: who reads the record waits no longer.
    pub each: Duration,
    /// By a step that happened, before it is kept in the file of waiting steps.
    pub happened: Duration,
    /// Between two tries to write what waits.
    pub again: Duration,
}

impl Default for Waits {
    fn default() -> Waits {
        Waits {
            ask: store::giving_way::WAIT,
            each: Duration::from_secs(5),
            happened: Duration::from_secs(1),
            again: Duration::from_millis(500),
        }
    }
}

/// A step as it goes to the record: its detail has no key in it any more.
pub(crate) struct Entry {
    pub actor: String,
    pub action: String,
    pub subject: String,
    pub detail: Map,
}

impl Entry {
    fn step(self, at: u64, maybe: Option<String>) -> Step {
        Step {
            id: crate::password::random_hex::<16>().unwrap_or_else(|_| made_id()),
            at,
            actor: self.actor,
            action: self.action,
            subject: self.subject,
            detail: self.detail,
            maybe,
        }
    }
}

/// An id where the kernel gives no random bytes: no other step of this data folder has it.
fn made_id() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    ledger::hex::sha256_hex(format!("{at} {} {n}", std::process::id()))
}

/// What waits, for the page and the health check.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Waiting {
    /// How many steps that happened are not in the record yet.
    pub steps: usize,
    /// When the first of them happened.
    pub since: u64,
    /// Why the record did not take them at the last try.
    pub why: String,
    /// Why they are not on the disk either, only in this program's memory; empty when they are.
    pub only_in_memory: String,
}

impl Waiting {
    /// The same for the page and for `GET /api/health`; null when nothing waits.
    pub fn json(&self) -> serde_json::Value {
        if self.steps == 0 {
            return serde_json::Value::Null;
        }
        serde_json::json!({"steps": self.steps, "since": self.since, "why": self.why,
            "only_in_memory": self.only_in_memory, "words": self.words()})
    }

    /// What it means, for a person who has never heard of a database.
    fn words(&self) -> String {
        let (steps, is, them) = match self.steps {
            1 => ("1 step that happened".to_string(), "is", "it"),
            n => (format!("{n} steps that happened"), "are", "them"),
        };
        if self.only_in_memory.is_empty() {
            format!(
                "{steps} {is} not in the record yet: it could not be written just then. Workroom keeps {them} safe beside the record and adds {them} as soon as it can."
            )
        } else {
            format!(
                "Steps are not being written down: {steps} {is} only in Workroom's memory, and lost if it stops now. It tries again all the time. Why: {}.",
                self.only_in_memory
            )
        }
    }
}

struct Kept {
    step: Step,
    /// An entry may have been made of it already: it was read from the file at a start, or an append of it could not
    /// be undone.
    unsure: bool,
}

#[derive(Default)]
struct Late {
    steps: VecDeque<Kept>,
    /// The file does not hold what `steps` holds, and why it could not be written.
    unsaved: Option<String>,
    /// Why the record did not take them.
    why: String,
    /// The thread that tries again is there.
    helped: bool,
}

pub(crate) struct Recorder {
    file: PathBuf,
    to: Mutex<(Record, Store)>,
    late: Mutex<Late>,
    seen: Mutex<Waiting>,
    waits: Waits,
    /// Called by the thread that tries again, holding no lock, when what `waiting` says has changed.
    changed: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Take a lock by `until`; None when it was held all that time.
fn lock_by<T>(m: &Mutex<T>, until: Instant) -> Option<MutexGuard<'_, T>> {
    loop {
        match m.try_lock() {
            Ok(held) => return Some(held),
            Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() >= until => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

const BUSY: &str = "an entry before this one still waits for the disk or the database";

impl Recorder {
    /// The record in `file`, with what waited for it when Workroom last stopped. A damaged file of waiting steps is
    /// set aside as it is, what is whole in it still waits, and a step that says so waits behind it.
    pub fn open(file: PathBuf, store: Store, waits: Waits) -> Result<Recorder, String> {
        let mut late = Late::default();
        if let Some(found) = waiting::read(&file)? {
            let mut steps = found.steps;
            if found.damaged > 0 {
                let kept_in = waiting::set_aside(&file, now_ts())?;
                eprintln!(
                    "workroom: {} line(s) of the steps that wait to go into the record are damaged; the file is kept as {kept_in} beside the record",
                    found.damaged
                );
                let entry = Entry {
                    actor: "workroom".into(),
                    action: "record.waiting_damaged".into(),
                    subject: "record".into(),
                    detail: Map::from([
                        ("lines".into(), Value::Int(found.damaged.to_string())),
                        ("whole".into(), Value::Int(steps.len().to_string())),
                        ("kept_in".into(), Value::Str(kept_in)),
                    ]),
                };
                steps.push(entry.step(now_ts(), None));
                waiting::save(&file, steps.iter())?;
            }
            late.steps
                .extend(steps.into_iter().map(|step| Kept { step, unsure: true }));
        }
        let me = Recorder {
            to: Mutex::new((Record::new(&file), store)),
            file,
            late: Mutex::default(),
            seen: Mutex::default(),
            waits,
            changed: OnceLock::new(),
        };
        me.show(&late);
        *lock(&me.late) = late;
        Ok(me)
    }

    /// Have `f` called whenever what [`Recorder::waiting`] says has changed.
    pub fn when_changed(&self, f: impl Fn() + Send + Sync + 'static) {
        let _ = self.changed.set(Box::new(f));
    }

    pub fn waiting(&self) -> Waiting {
        lock(&self.seen).clone()
    }

    /// Whether a step `action` whose detail says `value` under `key` waits. One that does not is in the record already,
    /// if it ever happened: whoever has to know asks this first and reads the record after it.
    pub fn waits(&self, action: &str, key: &str, value: &str) -> bool {
        lock(&self.late).steps.iter().any(|k| {
            k.step.action == action && k.step.detail.get(key).and_then(Value::as_str) == Some(value)
        })
    }

    /// Write a step that has not happened yet, and give its entry's number. An error means that it is not in the
    /// record, and must not happen.
    pub fn ask(&self, e: Entry) -> Result<u64, String> {
        let until = Instant::now() + self.waits.ask;
        loop {
            let this = until.min(Instant::now() + self.waits.each);
            match self.ask_by(&e, this) {
                // Its time was up, and nothing of it is in the record: once more, after who reads the record.
                Err((_, false)) if Instant::now() >= this && this < until => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                tried => return tried.map_err(|(why, _)| why),
            }
        }
    }

    /// One try of [`Recorder::ask`], given up at `until`. An error says why, and whether the entry may be in the record
    /// all the same.
    fn ask_by(&self, e: &Entry, until: Instant) -> Result<u64, (String, bool)> {
        let mut held = lock_by(&self.to, until).ok_or((BUSY.to_string(), false))?;
        held.1.give_up_at(Some(until));
        self.write_waiting(&mut held, until).map_err(|e| {
            let why = format!("steps that happened before this one wait to be written: {e}");
            (why, false)
        })?;
        let (record, store) = &mut *held;
        let entry = NewEntry {
            org: "local",
            actor: &e.actor,
            action: &e.action,
            subject: &e.subject,
            detail: e.detail.clone(),
        };
        let made = record
            .append_until(entry, now_ts(), Some(until), store)
            .map_err(|f| (f.why, f.may_stand.is_some()))?;
        match made.get("seq") {
            Some(Value::Int(n)) => n
                .parse()
                .map_err(|_| ("the new entry's number is not a number".into(), true)),
            _ => Err(("the new entry has no number".into(), true)),
        }
    }

    /// Write a step that has happened: now when the record can take it soon, else as soon as it can.
    pub fn happened(self: &Arc<Self>, e: Entry) {
        let at = now_ts();
        let until = Instant::now() + self.waits.happened;
        let late = lock(&self.late);
        if !late.steps.is_empty() {
            return self.keep(late, e.step(at, None), false, None);
        }
        drop(late);
        let Some(mut held) = lock_by(&self.to, until) else {
            return self.keep(lock(&self.late), e.step(at, None), false, Some(BUSY.into()));
        };
        // One that waited for the lock before this one may have been kept meanwhile.
        let late = lock(&self.late);
        if !late.steps.is_empty() {
            return self.keep(late, e.step(at, None), false, None);
        }
        drop(late);
        held.1.give_up_at(Some(until));
        let (record, store) = &mut *held;
        let entry = NewEntry {
            org: "local",
            actor: &e.actor,
            action: &e.action,
            subject: &e.subject,
            detail: e.detail.clone(),
        };
        if let Err(f) = record.append_until(entry, now_ts(), Some(until), store) {
            // Still under the record's lock, so that no newer step of this Workroom goes in before it.
            let unsure = f.may_stand.is_some();
            self.keep(
                lock(&self.late),
                e.step(at, f.may_stand),
                unsure,
                Some(f.why),
            );
        }
    }

    /// Put a step behind those that wait, on the disk too, and see to it that they are tried again.
    fn keep(
        self: &Arc<Self>,
        mut late: MutexGuard<'_, Late>,
        step: Step,
        unsure: bool,
        why: Option<String>,
    ) {
        if let Some(why) = why {
            if late.steps.is_empty() {
                eprintln!(
                    "workroom: the record cannot be written now ({why}): what happens meanwhile is kept in {} and goes in as soon as it can",
                    waiting::file_of(&self.file).display()
                );
            }
            late.why = why;
        }
        late.steps.push_back(Kept { step, unsure });
        self.save(&mut late);
        if !late.helped {
            let me = Arc::downgrade(self);
            let again = self.waits.again;
            late.helped = std::thread::Builder::new()
                .name("record-waiting".into())
                .spawn(move || help(&me, again))
                .is_ok();
        }
        self.show(&late);
    }

    /// Make the file hold what waits. A failure is kept in `unsaved`, and tried again by the thread.
    fn save(&self, late: &mut Late) {
        let was = late.unsaved.take();
        if let Err(e) = waiting::save(&self.file, late.steps.iter().map(|k| &k.step)) {
            if was.is_none() && !late.steps.is_empty() {
                eprintln!(
                    "workroom: STEPS ARE NOT BEING WRITTEN DOWN: neither the record nor the file of waiting steps can be written ({e}); they are in memory only, and lost if Workroom stops now"
                );
            }
            late.unsaved = Some(e);
        }
    }

    fn show(&self, late: &Late) {
        let mut now = Waiting::default();
        if let Some(first) = late.steps.front() {
            now = Waiting {
                steps: late.steps.len(),
                since: first.step.at,
                why: late.why.clone(),
                only_in_memory: late.unsaved.clone().unwrap_or_default(),
            };
        }
        *lock(&self.seen) = now;
    }

    /// Write what waits to the record, in order, until all of it is there or one cannot be written by `until`.
    fn write_waiting(&self, to: &mut (Record, Store), until: Instant) -> Result<(), String> {
        let (record, store) = to;
        let mut left = false;
        // Only the holder of the record's lock takes a step from the front; others put theirs at the back.
        let done = (|| loop {
            left |= self.leave_out_written(record, store, until)?;
            let Some(step) = lock(&self.late).steps.front().map(|k| k.step.clone()) else {
                return Ok(());
            };
            let entry = NewEntry {
                org: "local",
                actor: &step.actor,
                action: &step.action,
                subject: &step.subject,
                detail: step.entry_detail(),
            };
            match record.append_until(entry, now_ts(), Some(until), store) {
                Ok(_) => {
                    lock(&self.late).steps.pop_front();
                    left = true;
                }
                Err(f) => {
                    if let Some(kept) = lock(&self.late).steps.front_mut() {
                        kept.unsure |= f.may_stand.is_some();
                    }
                    return Err(f.why);
                }
            }
        })();
        let mut late = lock(&self.late);
        if left {
            self.save(&mut late);
        }
        if let Err(why) = &done {
            late.why = why.clone();
        }
        self.show(&late);
        done
    }

    /// Of the steps of which an entry may have been made already, take out those whose entry is in the record. Gives
    /// whether any was.
    fn leave_out_written(
        &self,
        record: &Record,
        store: &mut Store,
        until: Instant,
    ) -> Result<bool, String> {
        let unsure: Vec<(String, Vec<String>)> = lock(&self.late)
            .steps
            .iter()
            .filter(|k| k.unsure)
            .map(|k| (k.step.id.clone(), k.step.marks()))
            .collect();
        if unsure.is_empty() {
            return Ok(false);
        }
        let marks: Vec<String> = unsure.iter().flat_map(|(_, m)| m.clone()).collect();
        let mut there = record
            .holds(&marks, now_ts(), Some(until), store)?
            .into_iter();
        let written: Vec<&str> = unsure
            .iter()
            .filter(|(_, marks)| there.by_ref().take(marks.len()).fold(false, |a, b| a | b))
            .map(|(id, _)| id.as_str())
            .collect();
        let mut late = lock(&self.late);
        late.steps
            .retain(|k| !written.contains(&k.step.id.as_str()));
        for (id, _) in &unsure {
            for k in late.steps.iter_mut().filter(|k| k.step.id == *id) {
                k.unsure = false;
                k.step.maybe = None;
            }
        }
        Ok(!written.is_empty())
    }

    /// One more try. Gives whether nothing waits any more, and the thread that tries may end.
    fn try_again(&self) -> bool {
        let until = Instant::now() + self.waits.happened;
        if let Some(mut held) = lock_by(&self.to, until) {
            held.1.give_up_at(Some(until));
            let _ = self.write_waiting(&mut held, until);
        }
        let mut late = lock(&self.late);
        if late.unsaved.is_some() {
            self.save(&mut late);
        }
        let done = late.steps.is_empty() && late.unsaved.is_none();
        // Under the same lock as `keep`, which starts another thread from here on.
        late.helped = !done;
        self.show(&late);
        done
    }
}

/// The thread that writes what waits: there while anything waits, and no longer than the recorder.
fn help(me: &Weak<Recorder>, again: Duration) {
    let mut told = Waiting::default();
    loop {
        std::thread::sleep(again);
        let Some(me) = me.upgrade() else { return };
        let before = me.waiting();
        let done = me.try_again();
        let now = me.waiting();
        if done {
            eprintln!(
                "workroom: the record is written again: nothing waits any more{}",
                match before.steps.max(told.steps) {
                    0 => String::new(),
                    n => format!(" (of {n} steps kept meanwhile)"),
                }
            );
        }
        if (now.steps, &now.only_in_memory) != (told.steps, &told.only_in_memory) {
            if let Some(f) = me.changed.get() {
                f();
            }
            told = now;
        }
        if done {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
