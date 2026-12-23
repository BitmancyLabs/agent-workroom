//! A restart of Workroom that is kind to running work: an update, or saved settings that are used from the next start.
//!
//! Asked for (`POST /api/restart`: the page's Restart Workroom, or `workroom service restart`), it does not happen at
//! once. It has a closing part: no new turn starts; what runs (turns, what follows them, checks, a workflow's
//! commands) comes to its end; and Workroom starts again as soon as nothing is left, or when the time set for it is up
//! (`restart.wait_minutes`). Only then is a turn cut. "Now" skips the wait, for when something is broken.
//!
//! - **A turn that was cut on purpose already is waited for longer** (`cuts.rs`), or updates close together would cut
//!   one long turn again and again. While one runs, the restart has an open part before the closing one: new turns
//!   start as usual, so that the longer wait holds nobody back. The closing part begins when no such turn runs any
//!   more, or when just enough is left for it of `restart.wait_longer_minutes`, which is the most that both take
//!   together. Once it has begun it is not undone, but by calling the restart off. A turn that has waited
//!   [`ANSWER_GRACE`] for the person's answer is not waited for longer: that has no end in sight.
//! - New turns start in the open part although an update's files may be in place already, so it needs the programs
//!   this Workroom started with (`programs.rs`). Without them there is no open part.
//! - **A turn that would have started meanwhile is not lost.** A person's message waits in its item's line, another
//!   agent's message waits as it does for a busy agent, a team chat keeps its line, and any other turn (a workflow's
//!   step, a failed check sent back, a task's start) is kept in `resume_after_limit` with `held` set
//!   ([`Engine::hold_turn`]) and starts once Workroom is up. So nobody has to notice, and no workflow stops over it.
//! - **A turn that is cut stays marked as running**, as after a crash: the next start brings its work back and goes on
//!   with it (`recover.rs`). That it was cut on purpose, and why, is in a field of its own (`turns.cut_why`), which
//!   its agent, the item's conversation and the page say.
//! - A second ask while one waits joins it, so several updates in a row make one restart. It does not move the time.
//! - It can be called off, until it happens. What was held then starts at once.
//!
//! The start again is the same program in the same process (`exec`), with the same command line and environment: what
//! a person would get from Ctrl+C and `workroom start` in the terminal it runs in. Asked for by `workroom service`,
//! it is systemd that restarts the service, so that a unit written anew is used (`api/mod.rs` does either). Idle
//! sessions' sandboxes are ended first, as a stop would end them, and their work is already on the task's branch.
//!
//! What does not come through here has no wait: `systemctl --user stop` or `restart`, a signal, the machine going down.
//! The process ends at once, as it always did, and the next start brings the cut work back (`stopping.rs`).

use super::*;

/// What [`Engine::begin_turn_with`] gives in place of a turn's number when Workroom waits to restart: the turn is kept,
/// and starts once Workroom is up again.
pub(super) const HELD: i64 = 0;

/// How Workroom starts again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The same program in the same process.
    InPlace,
    /// Its systemd user service of this name is restarted.
    Service(String),
}

/// How long a turn may wait for the person's answer, in seconds, and still be waited for longer: an answer given at
/// once ends no wait, and one that does not come holds no update up.
const ANSWER_GRACE: u64 = 120;

/// How long a restart is to wait, as whoever asks for it says: at once, or with minutes in place of the settings'.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask {
    pub now: bool,
    /// The closing part, in place of `restart.wait_minutes`.
    pub wait: Option<u64>,
    /// The most for all of it, however often a turn was cut.
    pub at_most: Option<u64>,
}

/// The seconds a restart may take: its closing part, and all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Times {
    closing: i64,
    all: i64,
}

impl Ask {
    /// `wait` and `longer` are the settings' minutes. A closing part of 0 is no wait at all.
    fn times(self, wait: u64, longer: u64) -> Times {
        let most = if self.now { Some(0) } else { self.at_most };
        let cap = |m: u64| most.map_or(m, |most| m.min(most));
        let closing = cap(self.wait.unwrap_or(wait));
        let all = if closing == 0 {
            0
        } else {
            cap(longer).max(closing)
        };
        let secs = |m: u64| minutes_waited(m * 60) as i64;
        Times {
            closing: secs(closing),
            all: secs(all),
        }
    }
}

/// A restart that was asked for and has not happened yet.
#[derive(Clone, Debug)]
pub(super) struct Waiting {
    since: i64,
    /// When it happens whatever still runs.
    until: i64,
    /// How long its closing part takes at most.
    closing_secs: i64,
    /// Its closing part has begun: no turn starts.
    closing: bool,
    how: How,
    /// The port the page is on after it.
    port: u16,
}

impl Waiting {
    /// When its closing part begins at the latest.
    fn closes(&self) -> i64 {
        self.until - self.closing_secs
    }

    /// Asked for again: the time that was said first holds, unless this ask is for sooner.
    fn sooner(&mut self, at: i64, t: Times) {
        if self.closing {
            self.until = self.until.min(at + t.closing);
        } else {
            self.closing_secs = self.closing_secs.min(t.closing);
            self.until = self.until.min(at + t.all);
        }
    }

    /// Begin the closing part when it is due: no turn runs that is waited for longer (`longer`), or its time has
    /// come. Whether it began now.
    fn close_when_due(&mut self, at: i64, longer: bool) -> bool {
        if self.closing || longer && at < self.closes() {
            return false;
        }
        self.closing = true;
        self.until = self.until.min(at + self.closing_secs);
        true
    }

    /// The minutes from the ask to the end of the wait, as the settings count them.
    fn minutes(&self) -> u64 {
        (self.until - self.since).max(0) as u64 / minutes_waited(60).max(1)
    }
}

/// What goes on in a task that a restart now would cut ([`Engine::still_at_work`]).
struct AtWork {
    what: &'static str,
    since: i64,
    asks: bool,
    cuts: i64,
    longer: bool,
}

impl AtWork {
    fn of(what: &'static str) -> AtWork {
        AtWork {
            what,
            since: 0,
            asks: false,
            cuts: 0,
            longer: false,
        }
    }
}

/// Whether a restart waits, and why the last one did not happen.
#[derive(Default)]
pub(super) struct Restarting {
    waiting: Option<Waiting>,
    failed: String,
}

/// What the thread that waits is to do now.
pub enum Due<'a> {
    Wait,
    CalledOff,
    /// Restart: no turn starts while the guard is held, and it is held until the process is replaced.
    Go(How, MutexGuard<'a, starting::Closing>),
}

/// This run of the program, told apart from the one before and after it: `exec` keeps the process's number.
pub fn this_run() -> &'static str {
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    RUN.get_or_init(|| {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        format!("{}-{at}", std::process::id())
    })
}

/// Whether the program this process runs was replaced on disk since it started, as an update does it: the restart then
/// is an update.
fn program_replaced() -> bool {
    std::fs::read_link("/proc/self/exe").is_ok_and(|p| p.to_string_lossy().ends_with(" (deleted)"))
}

/// Why a turn was cut, as its agent and the person are told: after `minutes` of waiting, or at once.
pub(super) fn cut_words(update: bool, minutes: u64) -> String {
    let why = if update { "to update it" } else { "on purpose" };
    match minutes {
        0 => format!("Workroom was restarted {why}, without waiting for running turns"),
        1 => format!("Workroom was restarted {why}, after it had waited 1 minute for running turns to end"),
        n => format!("Workroom was restarted {why}, after it had waited {n} minutes for running turns to end"),
    }
}

impl Engine {
    /// Whether a restart is in its closing part, so that no turn starts.
    pub(super) fn starts_no_turns(&self) -> bool {
        lock(&self.restarting)
            .waiting
            .as_ref()
            .is_some_and(|w| w.closing)
    }

    /// A restart is asked for by the person: at once, or once what runs has ended, within the minutes that `ask` or
    /// the settings say. True when it is the first ask, whose caller then waits with [`Engine::restart_due`]; one that
    /// waits already takes this ask in.
    pub fn restart_ask(&self, ask: Ask, how: How, port: u16) -> R<bool> {
        let agents = self.agents();
        // With no programs of its own kept, no turn may start once an update's are in place.
        let longer = if crate::programs::kept() {
            agents.restart_longer_secs / 60
        } else {
            0
        };
        let times = ask.times(agents.restart_wait_secs / 60, longer);
        let work = self.still_at_work();
        let waits_longer = work.iter().any(|w| w["longer"] == true);
        let at = now();
        let first = {
            let mut r = lock(&self.restarting);
            r.failed.clear();
            let first = r.waiting.is_none();
            let w = r.waiting.get_or_insert_with(|| Waiting {
                since: at,
                until: at + times.all,
                closing_secs: times.closing,
                closing: false,
                how: how.clone(),
                port,
            });
            if !first {
                w.sooner(at, times);
                if how != How::InPlace {
                    w.how = how.clone();
                }
                w.port = port;
            }
            w.close_when_due(at, waits_longer);
            first
        };
        let via = match &how {
            How::InPlace => "page",
            How::Service(_) => "service",
        };
        if let Err(e) = self.rec(
            "person",
            "workroom.restart_asked",
            "workroom",
            json!({"via": via, "now": ask.now, "wait_minutes": times.closing / minutes_waited(60).max(1) as i64,
                "wait_longer_minutes": times.all / minutes_waited(60).max(1) as i64, "waits_longer": waits_longer,
                "update": program_replaced(), "at_work": work.len(), "joins": !first}),
        ) {
            if first {
                lock(&self.restarting).waiting = None;
            }
            return Err(no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            ));
        }
        self.restart_changed();
        Ok(first)
    }

    /// The person calls the restart off: turns start again, those held first.
    pub fn restart_call_off(self: &Arc<Self>) -> R<Value> {
        if lock(&self.restarting).waiting.take().is_none() {
            return Err(no(409, "no restart of Workroom is waiting"));
        }
        self.happened("person", "workroom.restart_off", "workroom", json!({}));
        self.start_what_was_held();
        Ok(self.restart_view())
    }

    /// The restart that waited cannot be made (the settings were changed into something no start would take): it is
    /// called off, and the page says why.
    pub fn restart_failed(self: &Arc<Self>, why: &str) {
        {
            let mut r = lock(&self.restarting);
            r.waiting = None;
            r.failed = why.to_string();
        }
        eprintln!("workroom: {why}");
        self.start_what_was_held();
    }

    /// No restart waits any more, in this same run: what it held back goes on, as it would after a start.
    fn start_what_was_held(self: &Arc<Self>) {
        self.restart_changed();
        let me = self.clone();
        let _ = std::thread::Builder::new()
            .name("held-turns".into())
            .spawn(move || {
                me.resume_tick(crate::clock::clock());
                me.rooms_in_line();
                me.flow_recover_waiting(None);
                me.check_waits_again(None);
                me.line_soon();
            });
    }

    fn restart_changed(&self) {
        self.emit(0, 0, "state", json!({"restart": true}));
    }

    /// `GET /api/restart`, and `restart` in the state: which run of the program this is, and the restart that waits:
    /// since when, until when at most, whether its closing part has begun and when it does at the latest (`closes`),
    /// whether it is an update, and what it waits for.
    pub fn restart_view(&self) -> Value {
        let (waiting, failed) = {
            let r = lock(&self.restarting);
            (r.waiting.clone(), r.failed.clone())
        };
        let waiting = waiting.map(|w| {
            json!({"since": w.since, "until": w.until, "closing": w.closing, "closes": w.closes(),
                "update": program_replaced(), "port": w.port,
                "at_work": self.still_at_work()})
        });
        json!({"run": this_run(), "waiting": waiting, "failed": failed})
    }

    /// The items a restart now would cut something of: a turn that runs or starts, or what follows one (`turn`), a check
    /// (`check`), or what a workflow does (`workflow`). Each once, with since when its turn runs, whether that turn
    /// waits for the person's answer, how often in a row it was cut before (`cuts`), and whether a restart waits for it
    /// longer (`longer`).
    pub(super) fn still_at_work(&self) -> Vec<Value> {
        // Before the turns that are written: one that is written between the two looks is then seen by the second.
        let starting = self.starting.under_way();
        let turns = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT s.task_id, t.session_id, t.id AS turn, MIN(t.started_ts) AS since, \
                     (SELECT MIN(p.asked_ts) FROM permissions p WHERE p.task_id = s.task_id AND p.state = 'pending') AS asked \
                     FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running' GROUP BY s.task_id",
                    [],
                )
            })
            .unwrap_or_default();
        let answer_by = now() - minutes_waited(ANSWER_GRACE) as i64;
        let n = |r: &Value, k: &str| r[k].as_i64().unwrap_or(0);
        let mut found: std::collections::BTreeMap<i64, AtWork> = turns
            .iter()
            .map(|t| {
                let cuts = self.cuts_before(n(t, "session_id"), n(t, "turn"));
                let asked = t["asked"].as_i64();
                let at_work = AtWork {
                    what: "turn",
                    since: n(t, "since"),
                    asks: asked.is_some(),
                    cuts: cuts.all,
                    longer: cuts.on_purpose()
                        && asked.is_none_or(|at| at > answer_by)
                        && !self.bringing_back(n(t, "task_id")),
                };
                (n(t, "task_id"), at_work)
            })
            .collect();
        let checking: Vec<i64> = lock(&self.checking).keys().copied().collect();
        let commands: Vec<i64> = lock(&self.commands).keys().copied().collect();
        let flowing: Vec<i64> = lock(&self.flowing).iter().copied().collect();
        let following: Vec<i64> = lock(&self.following).keys().copied().collect();
        for (id, since) in starting {
            // Its turn is not written yet: the last one that is says whether this one goes on with a cut one.
            found.entry(id).or_insert_with(|| {
                let cuts = self.cuts_of_task(id);
                AtWork {
                    since,
                    cuts: cuts.all,
                    longer: cuts.on_purpose(),
                    ..AtWork::of("turn")
                }
            });
        }
        for (ids, what) in [
            (checking, "check"),
            (commands, "workflow"),
            (flowing, "workflow"),
            (following, "turn"),
        ] {
            for id in ids {
                found.entry(id).or_insert_with(|| AtWork::of(what));
            }
        }
        found
            .into_iter()
            .map(|(id, w)| {
                let title = self.task(id).map(|t| t.title).unwrap_or_default();
                json!({"task": id, "title": title, "what": w.what, "since": w.since, "asks": w.asks,
                    "cuts": w.cuts, "longer": w.longer})
            })
            .collect()
    }

    /// Whether the restart that waits is to be made now: nothing runs any more, or its time is up. Then what is left
    /// is cut ([`Engine::cut_for_restart`]) while the lock a turn starts under is held.
    pub fn restart_due(&self) -> Due<'_> {
        // A turn whose files are still being copied is waited for whatever the time: nothing says yet that it is there,
        // so cut now it would be lost, and written, a moment later, it goes on after the restart as any cut turn.
        let waits = |w: &Waiting| {
            !self.starting.under_way().is_empty()
                || now() < w.until && !self.still_at_work().is_empty()
        };
        let waiting = |e: &Engine| lock(&e.restarting).waiting.clone();
        if waiting(self).is_some_and(|w| !w.closing) {
            let longer = self.still_at_work().iter().any(|w| w["longer"] == true);
            let began = match lock(&self.restarting).waiting.as_mut() {
                None => return Due::CalledOff,
                Some(w) => w.close_when_due(now(), longer),
            };
            if !began {
                return Due::Wait;
            }
            self.restart_changed();
        }
        match waiting(self) {
            None => return Due::CalledOff,
            Some(w) if waits(&w) => return Due::Wait,
            Some(_) => {}
        }
        // Asked again with the gate held and no start under way: one let through before the restart was asked for may
        // have become a turn since the look above.
        let guard = self.starting.all();
        match waiting(self) {
            None => Due::CalledOff,
            Some(w) if waits(&w) => Due::Wait,
            Some(w) => Due::Go(w.how, guard),
        }
    }

    /// The last thing before the process goes: the restart is in the record, each turn it cuts is marked as cut on
    /// purpose and its item says so, and every idle sandbox is ended. Called with the guard of [`Engine::restart_due`]
    /// held.
    pub fn cut_for_restart(&self) -> R<()> {
        let Some(w) = lock(&self.restarting).waiting.clone() else {
            return Err(no(409, "no restart of Workroom is waiting"));
        };
        let update = program_replaced();
        let cut = self
            .db(|c| db::rows(c, "SELECT id FROM turns WHERE state = 'running'", []))
            .unwrap_or_default();
        let cut: Vec<i64> = cut.iter().filter_map(|r| r["id"].as_i64()).collect();
        self.rec(
            "person",
            "workroom.restart",
            "workroom",
            json!({"via": if w.how == How::InPlace { "page" } else { "service" }, "update": update,
                "waited_s": now() - w.since, "running_turns": cut.len(), "cut_turns": cut}),
        )
        .map_err(|e| {
            no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            )
        })?;
        let why = cut_words(update, w.minutes());
        let running = self.cut_on_purpose(&why);
        for r in &running {
            // `warn`: a line of its own in the conversation, never folded into those of the sandbox's setup.
            self.emit(
                r["task_id"].as_i64().unwrap_or(0),
                r["session_id"].as_i64().unwrap_or(0),
                "note",
                json!({"text": format!("{why}. This turn had not ended, so it was cut here."), "warn": true}),
            );
        }
        let sessions: Vec<i64> = lock(&self.live).keys().copied().collect();
        let pending = self
            .db(|c| db::rows(c, "SELECT id, work_pending FROM sessions", []))
            .unwrap_or_default();
        for sid in sessions {
            // A turn that runs is cut by the new start, which brings back what it wrote and starts it again: ended
            // here, its end would be taken for the agent's own.
            if running
                .iter()
                .any(|r| r["session_id"].as_i64() == Some(sid))
            {
                continue;
            }
            let kept = pending
                .iter()
                .any(|s| s["id"].as_i64() == Some(sid) && s["work_pending"] != "");
            self.drop_live(sid, !kept);
        }
        stopping::let_go();
        Ok(())
    }

    /// A turn that was to start while a restart waits: kept, to start once Workroom is up again (`resume_tick`, from
    /// the row that starts a cut turn again, with `held` set), with everything it was to be started with. Refused
    /// where whoever starts it keeps it better: another agent's messages wait by themselves, and a team chat's room
    /// decides who speaks. A person's waiting message stays in its line, and so does a turn that was to start from the
    /// line for room (`turn_line.rs`): it is kept there, and nowhere else. A task in that line has its one place there,
    /// so what comes for it now waits there too.
    pub(super) fn hold_turn(
        &self,
        sid: i64,
        task: &Value,
        text: &str,
        by: &str,
        extra: &composer::Extra,
    ) -> R<i64> {
        if extra.queued.is_some() || extra.from_line {
            return Ok(HELD);
        }
        if !extra.woken.is_empty() || !task["room"].as_str().unwrap_or("").is_empty() {
            return Err(no(
                409,
                "Workroom is about to restart, and starts no turn until it has",
            ));
        }
        let task_id = task["id"].as_i64().unwrap_or(0);
        if self.in_line(task_id) {
            self.line_up(&turn_line::Waiting {
                sid,
                task_id,
                prompt: text,
                by,
                preface: &extra.preface,
                extra,
                account: &self.agent_id(task_id),
                read_only: self.step_reads(task)?,
            })?;
            return Ok(turn_line::IN_LINE);
        }
        let cut = extra
            .after_limit
            .clone()
            .or(extra.after_restart.clone())
            .unwrap_or_default();
        let at = now();
        let kept = self.with_the_steps_behind(task_id, extra.stored_whole().to_string());
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, why, held, extra) \
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, \
                 (SELECT COALESCE(MAX(id), 0) FROM turns), 'restart', 1, ?10)",
                params![sid, task_id, at, text, extra.request, by, acting::acting_for().unwrap_or_default(),
                    cut.chain, cut.hop, kept],
            )
        })?;
        // A task never started stays so until its turn is there: a discard, or Start pressed again, is as before.
        let state = if task["state"] == TaskState::New {
            TaskState::New
        } else {
            TaskState::Idle
        };
        let words = "Workroom is about to restart, so no turn starts now. This one is kept, and starts by itself once Workroom is up again.";
        self.tell(task_id, sid, words);
        self.set_task(task_id, state, "starts once Workroom has restarted");
        Ok(HELD)
    }

    /// Whether a turn of the item is kept until Workroom has restarted.
    pub(super) fn turn_held(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND held = 1",
                params![task_id],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// Why a turn was cut on purpose; empty for one that was not.
    pub(super) fn cut_why(&self, turn_id: i64) -> String {
        self.db(|c| {
            db::one(
                c,
                "SELECT cut_why FROM turns WHERE id = ?1",
                params![turn_id],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["cut_why"].as_str().map(str::to_string))
        .unwrap_or_default()
    }
}

/// What the agent is told when a turn cut on purpose starts again: first that it was, and why, then the start side's
/// words. A command of the agent's own (`/compact`) goes bare: with words before it, it would be read as a message.
pub(super) fn told_cut_on_purpose(why: &str, request: &str, prompt: String) -> String {
    if why.is_empty() || rest::is_agent_command(request) {
        return prompt;
    }
    format!("{why}. Your turn had not ended by then, so it was cut: nothing you did caused it.\n\n{prompt}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(ask: Ask) -> (i64, i64) {
        let t = ask.times(15, 60);
        (t.closing / 60, t.all / 60)
    }

    #[test]
    fn the_closing_part_and_the_most_in_all_are_two_things() {
        let wait = |m| Ask {
            wait: Some(m),
            ..Ask::default()
        };
        let at_most = |m| Ask {
            at_most: Some(m),
            ..Ask::default()
        };
        assert_eq!(times(Ask::default()), (15, 60));
        // `--wait 15`, as every script says it, takes nothing from the longer wait; one past it is all of it.
        assert_eq!(times(wait(15)), (15, 60));
        assert_eq!(times(wait(5)), (5, 60));
        assert_eq!(times(wait(90)), (90, 90));
        assert_eq!(times(at_most(20)), (15, 20));
        assert_eq!(times(at_most(10)), (10, 10));
        // No wait is no wait, whoever says it.
        let now = Ask {
            now: true,
            ..wait(15)
        };
        assert_eq!((times(now), times(wait(0))), ((0, 0), (0, 0)));
        assert_eq!(Ask::default().times(0, 60).all, 0);
        // The longer wait off.
        let off = Ask::default().times(15, 0);
        assert_eq!(off.all, off.closing);
    }

    fn asked_at(at: i64, closing: i64, all: i64) -> Waiting {
        Waiting {
            since: at,
            until: at + all,
            closing_secs: closing,
            closing: false,
            how: How::InPlace,
            port: 1,
        }
    }

    #[test]
    fn it_closes_when_the_long_turn_ends_or_in_time_for_the_last_moment_said() {
        // None to wait longer for: closed from the ask on, for as long as ever.
        let mut w = asked_at(1000, 900, 3600);
        assert!(w.close_when_due(1000, false));
        assert_eq!((w.closing, w.until, w.minutes()), (true, 1900, 15));
        // The long turn ends early: the closing part follows then.
        let mut w = asked_at(1000, 900, 3600);
        assert!(!w.close_when_due(1000, true) && !w.close_when_due(2000, true));
        assert!(w.close_when_due(2200, false));
        assert_eq!((w.until, w.minutes()), (3100, 35));
        // It does not end: closed in time, and never past what was said.
        let mut w = asked_at(1000, 900, 3600);
        assert!(!w.close_when_due(3699, true));
        assert!(w.close_when_due(3700, true));
        assert_eq!((w.until, w.minutes()), (4600, 60));
        // Once closed, a turn to wait longer for opens nothing again.
        assert!(!w.close_when_due(3800, true) && w.closing);
    }

    #[test]
    fn asked_again_it_happens_no_later_and_sooner_when_that_is_asked() {
        let t = |closing, all| Times { closing, all };
        let mut w = asked_at(1000, 900, 3600);
        w.sooner(1600, t(900, 3600));
        assert_eq!((w.until, w.closing_secs), (4600, 900));
        w.sooner(1600, t(300, 600));
        assert_eq!((w.until, w.closing_secs), (2200, 300));
        // Now: closed and due in the same moment.
        w.sooner(1700, t(0, 0));
        assert!(w.close_when_due(1700, true) && w.until == 1700);
        let mut w = asked_at(1000, 900, 900);
        w.close_when_due(1000, false);
        w.sooner(1100, t(900, 3600));
        assert_eq!(w.until, 1900);
    }

    #[test]
    fn a_turn_cut_on_purpose_is_told_why_and_a_command_goes_bare() {
        let why = cut_words(true, 15);
        assert_eq!(why, "Workroom was restarted to update it, after it had waited 15 minutes for running turns to end");
        assert!(cut_words(false, 0).contains("without waiting"));
        assert!(cut_words(false, 1).contains("1 minute for"));
        let told = told_cut_on_purpose(&why, "fix it", "Go on: fix it".into());
        assert!(
            told.starts_with(&why) && told.ends_with("\n\nGo on: fix it"),
            "{told}"
        );
        // A crash has no reason to give, and an agent's own command is one only at the start of its prompt.
        assert_eq!(told_cut_on_purpose("", "fix it", "Go on".into()), "Go on");
        assert_eq!(
            told_cut_on_purpose(&why, "/compact", "/compact".into()),
            "/compact"
        );
    }
}
