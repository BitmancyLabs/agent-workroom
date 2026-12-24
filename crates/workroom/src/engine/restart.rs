//! A restart of Workroom that is kind to running work: an update, or saved settings that are used from the next start.
//!
//! Asked for (`POST /api/restart`: the page's Restart Workroom, or `workroom service restart`), it does not happen at
//! once. Until it does, no new turn starts and no new command that takes long (`check_line.rs`); the turns that run go
//! on. It waits for what a cut would cost the most: the commands that take long and run now (a check, an agent's
//! `run_check`, a workflow's command, a project's setup), and Workroom's own work between two things (a turn that is
//! being started, what follows one that has ended). Workroom starts again as soon as none of that is left, or when the
//! time set for it is up (`restart.wait_minutes`, counted from the ask). "Now" skips the wait, for when something is
//! broken.
//!
//! - **A turn is not waited for.** One that runs then is cut, and goes on by itself after the start: it costs little
//!   (its conversation is still there), where a command that was cut begins again from its start. A turn may take
//!   hours, a command takes minutes, so waiting for commands has an end in sight and waiting for turns has none.
//! - **A command that would have started meanwhile waits in its line**, as it waits for room, and so does not begin
//!   only to be cut: it starts when the restart is called off, and is asked for again after the start.
//! - **A turn that would have started meanwhile is not lost.** A person's message waits in its item's line, another
//!   agent's message waits as it does for a busy agent, a team chat keeps its line, and any other turn (a workflow's
//!   step, a failed check sent back, a task's start) is kept in `resume_after_limit` with `held` set
//!   ([`Engine::hold_turn`]) and starts once Workroom is up. So nobody has to notice, and no workflow stops over it.
//! - **A turn that is cut stays marked as running**, as after a crash: the next start brings its work back and goes on
//!   with it (`recover.rs`). That it was cut on purpose, and why, is in a field of its own (`turns.cut_why`), which
//!   its agent, the item's conversation and the page say.
//! - A second ask while one waits joins it, so several updates in a row make one restart. It does not move the time,
//!   unless it asks for sooner.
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

/// How long a restart is to wait, as whoever asks for it says: at once, or with minutes in place of the settings'.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask {
    pub now: bool,
    /// The minutes it waits for running commands, in place of `restart.wait_minutes`.
    pub wait: Option<u64>,
    /// No longer than this, whatever `wait` or the settings say.
    pub at_most: Option<u64>,
}

impl Ask {
    /// The seconds the restart waits at most. `wait` is the settings' minutes; 0 is no wait at all.
    fn secs(self, wait: u64) -> i64 {
        if self.now {
            return 0;
        }
        let minutes = self.wait.unwrap_or(wait);
        let minutes = self.at_most.map_or(minutes, |most| minutes.min(most));
        minutes_waited(minutes * 60) as i64
    }
}

/// A restart that was asked for and has not happened yet.
#[derive(Clone, Debug)]
pub(super) struct Waiting {
    since: i64,
    /// When it happens whatever still runs.
    until: i64,
    how: How,
    /// The port the page is on after it.
    port: u16,
    /// Who asked for it first.
    person: String,
    /// Asked for with no wait at all, at first or while it waited.
    now: bool,
}

impl Waiting {
    /// Asked for again: the time that was said first holds, unless this ask is for sooner.
    fn sooner(&mut self, at: i64, secs: i64) {
        self.until = self.until.min(at + secs);
        self.now |= secs == 0;
    }

    /// Whether it was asked for with no wait at all.
    fn at_once(&self) -> bool {
        self.now
    }
}

/// What goes on in a task that a restart now would cut ([`Engine::still_at_work`]).
struct AtWork {
    what: &'static str,
    since: i64,
    asks: bool,
    cuts: i64,
    /// Whether the restart waits for it.
    waited: bool,
}

impl AtWork {
    fn of(what: &'static str, waited: bool) -> AtWork {
        AtWork {
            what,
            since: 0,
            asks: false,
            cuts: 0,
            waited,
        }
    }
}

/// Whether a restart waits, and why the last one did not happen.
#[derive(Default)]
pub(super) struct Restarting {
    pub(super) waiting: Option<Waiting>,
    failed: String,
}

/// What the thread that waits is to do now.
pub enum Due<'a> {
    Wait,
    CalledOff,
    /// Restart: no turn starts while the guard is held. Whoever makes the restart holds it until the process is
    /// replaced; whoever waits first lets go of it and asks again.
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

/// Why a turn was cut, as its agent and the person are told: at once, or by a restart that waited for commands.
pub(super) fn cut_words(update: bool, at_once: bool) -> String {
    let why = if update { "to update it" } else { "on purpose" };
    if at_once {
        format!("Workroom was restarted {why}, without waiting for anything that ran")
    } else {
        format!("Workroom was restarted {why}. A restart waits for commands that take long, not for turns")
    }
}

impl Engine {
    /// A restart is asked for by the person: at once, or once the commands that run have ended, within the minutes
    /// that `ask` or the settings say. True when it is the first ask, whose caller then waits with
    /// [`Engine::restart_due`]; one that waits already takes this ask in.
    pub fn restart_ask(&self, ask: Ask, how: How, port: u16) -> R<bool> {
        let secs = ask.secs(self.agents().restart_wait_secs / 60);
        let at = now();
        let first = {
            let mut r = lock(&self.restarting);
            r.failed.clear();
            let first = r.waiting.is_none();
            let w = r.waiting.get_or_insert_with(|| Waiting {
                since: at,
                until: at + secs,
                how: how.clone(),
                port,
                person: people::at_hand(),
                now: secs == 0,
            });
            if !first {
                w.sooner(at, secs);
                if how != How::InPlace {
                    w.how = how.clone();
                }
                w.port = port;
            }
            // From here on no heavy command starts: one that started now would only be cut.
            self.check_line.shut(true);
            first
        };
        let work = self.still_at_work();
        let waited = work.iter().filter(|w| w["waited"] == true).count();
        let via = match &how {
            How::InPlace => "page",
            How::Service(_) => "service",
        };
        if let Err(e) = self.rec(
            "person",
            "workroom.restart_asked",
            "workroom",
            json!({"via": via, "now": ask.now, "wait_minutes": secs / minutes_waited(60).max(1) as i64,
                "update": program_replaced(), "at_work": work.len(), "waits_for": waited, "joins": !first}),
        ) {
            if first {
                self.restart_dropped("");
            }
            return Err(no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            ));
        }
        self.restart_changed();
        Ok(first)
    }

    /// No restart waits any more: heavy commands start again. `failed` is why, when it could not be made. Whether one
    /// waited.
    fn restart_dropped(&self, failed: &str) -> bool {
        let mut r = lock(&self.restarting);
        r.failed = failed.to_string();
        let waited = r.waiting.take().is_some();
        self.check_line.shut(false);
        waited
    }

    /// The person calls the restart off: turns and commands start again, those held first.
    pub fn restart_call_off(self: &Arc<Self>) -> R<Value> {
        if !self.restart_dropped("") {
            return Err(no(409, "no restart of Workroom is waiting"));
        }
        self.happened("person", "workroom.restart_off", "workroom", json!({}));
        self.start_what_was_held();
        Ok(self.restart_view())
    }

    /// The restart that waited cannot be made (the settings were changed into something no start would take): it is
    /// called off, and the page says why.
    pub fn restart_failed(self: &Arc<Self>, why: &str) {
        self.restart_dropped(why);
        self.drop_kept_places();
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
    /// since when, until when at most, that it waits for commands and not for turns (`for`, which an earlier version
    /// did not say), whether it is an update, and what a restart now would cut (`at_work`), each with whether it is
    /// waited for (`waited`).
    pub fn restart_view(&self) -> Value {
        let (waiting, failed) = {
            let r = lock(&self.restarting);
            (r.waiting.clone(), r.failed.clone())
        };
        let waiting = waiting.map(|w| {
            json!({"since": w.since, "until": w.until, "for": "commands",
                "update": program_replaced(), "port": w.port,
                "at_work": self.still_at_work()})
        });
        json!({"run": this_run(), "waiting": waiting, "failed": failed})
    }

    /// The items a restart now would cut something of: a turn that runs or starts, or what follows one (`turn`), a check
    /// (`check`), or what a workflow does (`workflow`). Each once, with since when its turn runs, whether that turn
    /// waits for the person's answer, how often in a row it was cut before (`cuts`), the command of its that takes
    /// long and runs now (`runs`, in the page's words), and whether a restart waits for it (`waited`): it does for such
    /// a command and for Workroom's own work between two things, not for a turn, nor for a command that only waits
    /// in line.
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
        let n = |r: &Value, k: &str| r[k].as_i64().unwrap_or(0);
        let mut found: std::collections::BTreeMap<i64, AtWork> = turns
            .iter()
            .map(|t| {
                let at_work = AtWork {
                    since: n(t, "since"),
                    asks: t["asked"].as_i64().is_some(),
                    cuts: self.cuts_before(n(t, "session_id"), n(t, "turn")).all,
                    ..AtWork::of("turn", false)
                };
                (n(t, "task_id"), at_work)
            })
            .collect();
        let checking: Vec<i64> = lock(&self.checking).keys().copied().collect();
        let commands: Vec<i64> = lock(&self.commands).keys().copied().collect();
        let flowing: Vec<i64> = lock(&self.flowing).iter().copied().collect();
        let following: Vec<i64> = lock(&self.following).keys().copied().collect();
        // After the lists above: a command that got its place since is then seen as one that runs.
        let (runs, in_line) = self.check_line.tasks();
        for (id, since) in starting {
            // Its turn is not written yet. It is waited for whatever the time ([`Engine::restart_due`]).
            found.entry(id).or_insert_with(|| AtWork {
                since,
                cuts: self.cuts_of_task(id).all,
                ..AtWork::of("turn", true)
            });
        }
        for (ids, what) in [(checking, "check"), (commands, "workflow")] {
            for id in ids {
                // A check or a workflow's command of the task, beside a turn of it or alone. It is waited for, unless
                // it only stands in line for its place, which it does not get before the restart, or is a check that
                // runs in the project's CI: its runs go on there, and the check that begins again after the restart
                // reads them (`check_ci.rs`), so a cut costs it nothing.
                let here = what != "check" || !self.checks_in_ci(id);
                found
                    .entry(id)
                    .or_insert_with(|| AtWork::of(what, false))
                    .waited |= here && !in_line.contains(&id);
            }
        }
        for (ids, what) in [(flowing, "workflow"), (following, "turn")] {
            for id in ids {
                // With no turn that runs, it is Workroom's own work between two things, which is short.
                found
                    .entry(id)
                    .or_insert_with(|| AtWork::of(what, !in_line.contains(&id)));
            }
        }
        for id in runs.keys() {
            found
                .entry(*id)
                .or_insert_with(|| AtWork::of("check", true))
                .waited = true;
        }
        found
            .into_iter()
            .map(|(id, w)| {
                let title = self.task(id).map(|t| t.title).unwrap_or_default();
                // `runs`: the command of its that has its place and runs, in words. `again`: false for one that
                // nothing runs again after a restart that cut it (a workflow's command).
                let own = runs.get(&id);
                json!({"task": id, "title": title, "what": w.what, "since": w.since, "asks": w.asks,
                    "cuts": w.cuts, "runs": own.filter(|o| o.runs).map_or("", |o| o.what),
                    "again": own.is_none_or(|o| o.again), "waited": w.waited})
            })
            .collect()
    }

    /// Whether the task's project runs its check in its CI, and not on this machine.
    fn checks_in_ci(&self, task_id: i64) -> bool {
        let project = |task: Value| self.row("projects", task["project_id"].as_i64()?).ok();
        self.row("tasks", task_id)
            .ok()
            .and_then(project)
            .is_some_and(|p| check_ci::in_ci(&p))
    }

    /// Whether the restart that waits is to be made now: nothing it waits for runs any more, or its time is up. Then
    /// what is left is cut ([`Engine::cut_for_restart`]) while the lock a turn starts under is held.
    pub fn restart_due(&self) -> Due<'_> {
        // A turn whose files are still being copied is waited for whatever the time: nothing says yet that it is there,
        // so cut now it would be lost, and written, a moment later, it goes on after the restart as any cut turn.
        let waits = |w: &Waiting| {
            !self.starting.under_way().is_empty()
                || now() < w.until && self.still_at_work().iter().any(|x| x["waited"] == true)
        };
        let waiting = |e: &Engine| lock(&e.restarting).waiting.clone();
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
            Some(w) => {
                // From here on no command starts at all, also none that the wait did not hold back: it would only
                // be cut. A restart that cannot be made opens the line again ([`Engine::restart_failed`]).
                self.check_line.shut_for_all();
                Due::Go(w.how, guard)
            }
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
        let (runs, _) = self.check_line.tasks();
        let mut commands: Vec<i64> = runs
            .iter()
            .filter(|(_, c)| c.runs)
            .map(|(id, _)| *id)
            .collect();
        commands.sort_unstable();
        people::by(&w.person, || {
            self.rec(
            "person",
            "workroom.restart",
            "workroom",
            json!({"via": if w.how == How::InPlace { "page" } else { "service" }, "update": update,
                "waited_s": now() - w.since, "running_turns": cut.len(), "cut_turns": cut,
                "cut_commands": commands}),
        )
        })
        .map_err(|e| {
            no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            )
        })?;
        let why = cut_words(update, w.at_once());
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
        // The line for heavy commands ends with this process: its order is written down for the start that follows.
        self.keep_places();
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
        let principal = acting::acting_for().unwrap_or_default();
        let person = self.person_for(by, &principal, task_id);
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, why, held, extra, person_id) \
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, \
                 (SELECT COALESCE(MAX(id), 0) FROM turns), 'restart', 1, ?10, ?11)",
                params![sid, task_id, at, text, extra.request, by, principal,
                    cut.chain, cut.hop, kept, person],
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

    #[test]
    fn the_wait_is_one_time_and_the_least_of_what_is_said() {
        let minutes = |ask: Ask, set| ask.secs(set) / 60;
        let wait = |m| Ask {
            wait: Some(m),
            ..Ask::default()
        };
        let at_most = |m| Ask {
            at_most: Some(m),
            ..Ask::default()
        };
        assert_eq!(minutes(Ask::default(), 10), 10);
        assert_eq!((minutes(wait(15), 10), minutes(wait(5), 10)), (15, 5));
        // "At most" never makes it longer, with the settings' minutes or with the ask's.
        assert_eq!((minutes(at_most(20), 10), minutes(at_most(4), 10)), (10, 4));
        let both = Ask {
            at_most: Some(40),
            ..wait(15)
        };
        assert_eq!(minutes(both, 10), 15);
        // No wait is no wait, whoever says it.
        let now = Ask {
            now: true,
            ..wait(15)
        };
        assert_eq!(
            (
                minutes(now, 10),
                minutes(wait(0), 10),
                minutes(Ask::default(), 0)
            ),
            (0, 0, 0)
        );
    }

    fn asked_at(at: i64, secs: i64) -> Waiting {
        Waiting {
            since: at,
            until: at + secs,
            how: How::InPlace,
            port: 1,
            person: String::new(),
            now: secs == 0,
        }
    }

    #[test]
    fn asked_again_it_happens_no_later_and_sooner_when_that_is_asked() {
        let mut w = asked_at(1000, 600);
        w.sooner(1300, 600);
        assert_eq!((w.until, w.at_once()), (1600, false));
        w.sooner(1300, 120);
        assert_eq!(w.until, 1420);
        assert!(!w.at_once());
        // Asked for with no wait, at first or while it waited, it says afterwards that it waited for nothing.
        w.sooner(1350, 0);
        assert_eq!((w.until, w.at_once()), (1350, true));
        assert!(asked_at(1000, 0).at_once());
    }

    #[test]
    fn a_turn_cut_on_purpose_is_told_why_and_a_command_goes_bare() {
        let why = cut_words(true, false);
        assert_eq!(why, "Workroom was restarted to update it. A restart waits for commands that take long, not for turns");
        assert!(cut_words(false, true).contains("on purpose, without waiting"));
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
