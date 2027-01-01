//! A searching program in its sandbox, from its start to its end. It is asked to end as soon as its answer is there, when
//! the time is nearly up, and when the turn that asked is stopped; what it then says it used is waited for [`LAST`].
//!
//! Area: Project setup.

use super::*;
use std::time::Instant;

/// How long a program has to say what it used, once it was asked to end.
pub(super) const LAST: Duration = Duration::from_secs(2);

const NO_ROOM: &str =
    "The search was not started: its sandbox could not be made on this computer, and nothing is \
                       searched without one";
const NO_TIME: &str = "The search was stopped: it took too long";
const TURN_STOPPED: &str = "The search was stopped with the turn that asked for it";

/// The sandbox of one search, and what belongs to it.
pub(in crate::engine) struct Room {
    pub fence: Session,
    /// The program, where the sandbox has it.
    pub program: String,
    pub sign_in: Option<entry::SignInShown>,
    /// The sandbox's way out, open as long as this is held.
    pub way_out: Option<Proxy>,
}

/// Who makes the sandbox: what makes that of a turn, which is above this file (`session/for_search.rs`).
pub(in crate::engine) trait MakesRoom {
    fn room_for_search(&self, agent: &AgentEntry, dir: &Path) -> R<Room>;
    /// Nothing of it is left.
    fn clear_room(&self, room: Option<Room>, dir: &Path);
}

/// What came of a run.
pub(super) struct Ran {
    pub found: Result<Answer, String>,
    /// Never less than the program said while it ran.
    pub used: Reported,
    /// The account's limit that the program ran into.
    pub limit: Option<Limit>,
    pub started: bool,
}

impl Ran {
    pub fn not_started(why: &str) -> Ran {
        // What exactly went wrong is for who runs Workroom.
        eprintln!("workroom: no sandbox for a search: {why}");
        Ran {
            found: Err(NO_ROOM.into()),
            used: Reported::default(),
            limit: None,
            started: false,
        }
    }
}

/// How long a run may take, whether it is still wanted, and who is told what it used until now.
pub(super) struct Bounds<'a> {
    pub until: Instant,
    pub go_on: &'a (dyn Fn() -> bool + Sync),
    pub so_far: &'a (dyn Fn(&Reported) + Sync),
}

/// A program that runs.
struct Going<'a> {
    program: &'a dyn Program,
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    unit: Option<String>,
    /// When it is ended, once it was asked to end; and why Workroom asked, where no step of its own said so.
    ends: Mutex<Option<(Instant, Option<&'static str>)>>,
    over: AtomicBool,
}

impl Going<'_> {
    /// A program that takes nothing any more has ended, or will be ended.
    fn write(&self, line: &Value) {
        let _ = write_line(&self.stdin, &line.to_string());
    }

    fn wrap_up(&self, why: Option<&'static str>) {
        let mut ends = lock(&self.ends);
        if ends.is_none() {
            *ends = Some((Instant::now() + LAST, why));
            drop(ends);
            self.write(&self.program.so_far());
            self.write(&self.program.enough());
        }
    }

    fn end(&self) {
        end_program(&self.child);
        if let Some(unit) = &self.unit {
            kill_unit(unit);
        }
    }

    /// Beside the reading: the sign-in as a turn has it, renewed when another session renewed it, and the end.
    fn watch(&self, bounds: &Bounds, sign_in: Option<&entry::SignInShown>) {
        let mut said = false;
        while !self.over.load(Ordering::SeqCst) {
            if let Some(Err(why)) = sign_in.map(entry::SignInShown::refresh) {
                if !std::mem::replace(&mut said, true) {
                    eprintln!("workroom: {why}");
                }
            }
            if !(bounds.go_on)() {
                self.wrap_up(Some(TURN_STOPPED));
            } else if Instant::now() + LAST >= bounds.until {
                self.wrap_up(Some(NO_TIME));
            }
            if lock(&self.ends).is_some_and(|(at, _)| Instant::now() >= at) {
                self.end();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn read(&self, from: &mut impl BufRead, words: &str, bounds: &Bounds) -> Ran {
        let mut reading = Reading::new(self.program, words);
        let (mut found, mut known, mut limit) = (None, Reported::default(), None);
        while let Some(steps) = reading.next(from) {
            for step in steps {
                match step {
                    Step::Ready => {}
                    Step::Plan(plan) => {
                        if plan.stands == Stands::Full && plan.extra != Some(true) {
                            limit = Some(plan.limit);
                        }
                    }
                    Step::Write(line) => {
                        // Held while it is written: a program that was asked to end is allowed nothing any more.
                        let ends = lock(&self.ends);
                        if ends.is_none() {
                            self.write(&line);
                            self.write(&self.program.so_far());
                        }
                    }
                    Step::SoFar(used) => {
                        known = at_least(used, known);
                        (bounds.so_far)(&known);
                    }
                    Step::Found(answer) => {
                        found = Some(Ok(answer));
                        self.wrap_up(None);
                    }
                    Step::Stop(why) => {
                        found = Some(Err(why.to_string()));
                        self.wrap_up(None);
                    }
                    Step::Stuck => self.end(),
                    Step::Used(used) => {
                        known = at_least(used, known);
                        self.end();
                    }
                }
            }
        }
        let asked = lock(&self.ends).and_then(|(_, why)| why);
        Ran {
            found: match (found, asked) {
                (Some(Ok(answer)), _) => Ok(answer),
                (_, Some(why)) => Err(why.into()),
                (found, None) => found.unwrap_or_else(|| Err(ENDED.into())),
            },
            used: known,
            limit,
            started: true,
        }
    }
}

/// What was said last, with what was known before in place of a number that is missing or smaller.
pub(super) fn at_least(mut now: Reported, known: Reported) -> Reported {
    if now.model.is_empty() {
        now.model = known.model;
    }
    if now.cost_usd < known.cost_usd {
        (now.cost_usd, now.no_cost) = (known.cost_usd, known.no_cost);
    }
    if let Some(known) = known.tokens {
        now.tokens = Some(now.tokens.map_or(known, |said| said.most(known)));
        now.no_tokens.clear();
    }
    now
}

/// Run the program once for `words`. The thread that calls this starts it and stays until it has ended, so that it ends
/// with Workroom, however that ends.
pub(super) fn run(program: &dyn Program, room: &mut Room, words: &str, bounds: &Bounds) -> Ran {
    let argv: Vec<OsString> = std::iter::once(room.program.as_str())
        .chain(program.args().iter().copied())
        .map(OsString::from)
        .collect();
    if let Some(Err(why)) = room.sign_in.as_ref().map(entry::SignInShown::show) {
        return Ran::not_started(&why);
    }
    let mut run = match room.fence.command(&argv) {
        Ok(run) => run,
        Err(e) => return Ran::not_started(&e.to_string()),
    };
    run.command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    // SAFETY: as for a turn's program (`turn/spawn.rs`): one system call between fork and exec, which is
    // async-signal-safe and touches no memory of the parent's.
    #[allow(unsafe_code)]
    unsafe {
        run.command.pre_exec(|| {
            Ok(rustix::process::set_parent_process_death_signal(Some(
                rustix::process::Signal::KILL,
            ))?)
        });
    }
    let mut child = match run.command.spawn() {
        Ok(child) => child,
        Err(e) => return Ran::not_started(&e.to_string()),
    };
    // A program that reads nothing can't hold up who writes to it, and who ends it with them.
    let stdin = child.stdin.take();
    let stdin = stdin.filter(|to| rustix::io::ioctl_fionbio(to, true).is_ok());
    let stdout: Box<dyn Read> = match child.stdout.take() {
        Some(stdout) => Box::new(stdout),
        None => Box::new(std::io::empty()),
    };
    let going = Going {
        program,
        child: Mutex::new(child),
        stdin: Mutex::new(stdin),
        unit: run.unit().map(str::to_string),
        ends: Mutex::new(None),
        over: AtomicBool::new(false),
    };
    going.write(&program.first());
    let mut ran = std::thread::scope(|s| {
        s.spawn(|| going.watch(bounds, room.sign_in.as_ref()));
        let ran = going.read(&mut BufReader::new(stdout), words, bounds);
        going.over.store(true, Ordering::SeqCst);
        ran
    });
    going.end();
    let status = lock(&going.child).wait();
    if let Some(unit) = &going.unit {
        end_killed_unit(unit);
    }
    if let Ok(Outcome::Fence(why)) = status.map(|status| room.fence.outcome(&run, status)) {
        ran = Ran::not_started(&why);
    }
    ran
}
