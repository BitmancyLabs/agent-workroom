//! Pausing commands while the computer runs out of memory (`machine.pause_below`).
//!
//! The lines for turns (`turn_line.rs`) and heavy commands (`check_line.rs`) say what may start. What an agent starts
//! in its own shell asks neither, and what already runs may grow at any time. So one thread looks at the memory that
//! is free. Below a floor it holds commands still where they are (`fence::pause`), until there is room again. Nothing
//! is ended: a command that is held takes no more memory, and goes on as if nothing had happened.
//!
//! - **What is paused** is a command and all it started: one Workroom runs in a sandbox of its own (a check, a setup,
//!   a workflow's command), or one an agent runs from its shell, whatever program it is ([`Processes::commands`]).
//!   Never the agent program: its conversation with its model stays open, and what is said to it is heard. Never
//!   anything Workroom did not start, and nothing small ([`BIG`]): holding it would help nobody.
//! - **Which** ([`decide`]): Workroom's own first, since their time limit does not count the pause, then the agents';
//!   of each the youngest first, one after another while memory stays short. The oldest that works is never paused.
//! - **It goes on** when there is room, the one that waited longest first; when nothing else works any more, whatever
//!   the memory says; and after [`LONGEST`] at the latest, so that a figure that is wrong stops nothing for good.
//! - **Nothing is left paused**: a command is let go before its sandbox is ended or kept ready (dropping [`Watched`]).
//!   When Workroom itself is killed, its sandboxes end with it (`--die-with-parent`), held or not.

use super::*;
use fence::pause::{self, Id, Processes};
use std::sync::atomic::AtomicU64;
use std::time::Instant;

/// A command that holds less memory of its own than this is not paused.
const BIG: u64 = 256 << 20;
/// The wait between two looks: with much memory free, when it comes near the floor, and below it.
const FAR: Duration = Duration::from_secs(1);
const NEAR: Duration = Duration::from_millis(250);
const SHORT: Duration = Duration::from_millis(100);
/// For how long a command of Workroom's own that has just started is looked at every [`NEAR`], so that a short one is seen
/// at its most.
const FRESH: Duration = Duration::from_secs(15);
/// How long a pause is given to show in the free memory before the next command is paused too. Below half the floor
/// there is no such wait.
const SETTLE: Duration = Duration::from_millis(500);
/// The wait between two commands that go on because there is room: the first takes its memory back meanwhile.
const APART: Duration = Duration::from_secs(2);
/// A command that used no processor time for so long does not work: it is not the oldest that goes on while others wait.
const IDLE: Duration = Duration::from_secs(10);
/// The longest pause. An agent program's own time limit for a command goes on meanwhile, so it is not much longer than
/// what such a program waits: Claude Code lets one go on in the background after 2 minutes, and ends it after 10.
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// After that a command is not paused again for so long.
const SPARED: Duration = Duration::from_secs(60);
/// How long a command's processes are given to stop: a deep tree takes some looks at all of `/proc`, and the computer is
/// busy just then.
const HOLD_WAIT: Duration = Duration::from_secs(3);
/// A pause that is over sooner is not worth a word: memory that swings about the floor would fill the task with them.
const SAY_AFTER: Duration = Duration::from_secs(5);

/// Whose command it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Workroom's own, in a sandbox of its own.
    Own,
    /// One an agent runs from its shell.
    Agents,
}

/// A sandbox that is watched: a turn's, or that of a command of Workroom's own.
struct Sandbox {
    n: u64,
    root: Id,
    kind: Kind,
    task: i64,
    sid: i64,
    /// What the task is told is paused.
    what: String,
    paused: Vec<Paused>,
    /// The pauses that are over, together, and since when the first of those that last does.
    before: Duration,
    since: Option<Instant>,
    /// What was free when it began, and whether the task was told of it.
    free: u64,
    told: bool,
    /// Each command's processor time when it was last seen to have used some, and when that was.
    worked: HashMap<Id, (u64, Instant)>,
    /// Commands that are not to be paused before this.
    spared: HashMap<Id, Instant>,
    /// Since when it is watched, and the most memory of its own a command of Workroom's held (`command_memory.rs`).
    came: Instant,
    most: u64,
}

struct Paused {
    top: Id,
    held: Vec<Id>,
    since: Instant,
}

/// The sandboxes that are watched.
#[derive(Default)]
pub(super) struct Watch {
    sandboxes: Mutex<Vec<Sandbox>>,
    last: AtomicU64,
}

/// A sandbox's place in the watch. Dropping it lets go whatever is paused in it, and nothing in it is paused after.
pub(super) struct Watched {
    watch: Arc<Watch>,
    n: u64,
}

impl Watched {
    fn read<T>(&self, of: impl Fn(&Sandbox) -> T) -> Option<T> {
        lock(&self.watch.sandboxes)
            .iter()
            .find(|s| s.n == self.n)
            .map(of)
    }

    /// Whether something in it is paused now.
    pub(super) fn paused(&self) -> bool {
        self.read(|s| !s.paused.is_empty()).unwrap_or(false)
    }

    /// The most memory it was seen to hold at one time; 0 for a command that was over before a look at it.
    pub(super) fn most(&self) -> u64 {
        self.read(|s| s.most).unwrap_or(0)
    }

    /// How long something in it was paused, all together.
    pub(super) fn paused_for(&self) -> Duration {
        self.read(|s| s.before + s.since.map_or(Duration::ZERO, |since| since.elapsed()))
            .unwrap_or_default()
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // Under the lock, so that a pause that is being made is over, and is let go here.
        let mut sandboxes = lock(&self.watch.sandboxes);
        if let Some(at) = sandboxes.iter().position(|s| s.n == self.n) {
            let gone = sandboxes.remove(at);
            for p in &gone.paused {
                pause::release_part(gone.root, &p.held);
            }
        }
    }
}

/// A command as [`decide`] sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Command {
    kind: Kind,
    /// When it was started, in the system's ticks.
    started: u64,
    /// How long it has been paused, when it is.
    paused: Option<Duration>,
    /// It has used processor time lately.
    works: bool,
    /// It was paused for as long as it may be, a short while ago.
    spared: bool,
}

/// What the watch knows of the memory.
#[derive(Debug, Clone, Copy)]
struct Memory {
    free: u64,
    floor: u64,
    /// There was room at the last look too.
    roomy: bool,
    /// How long ago the last command was paused, or went on.
    moved: Duration,
}

impl Memory {
    /// Enough is free for a paused command to go on: half as much again as the floor, or it would be paused at once.
    fn room(&self) -> bool {
        self.free >= self.floor + self.floor / 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Pause(usize),
    GoOn(usize),
}

/// The one thing to do now, if any.
fn decide(memory: &Memory, commands: &[Command]) -> Option<Step> {
    let paused = || {
        commands
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.paused.map(|p| (i, c, p)))
    };
    // Long enough, whatever the memory says.
    if let Some((i, ..)) = paused().find(|(_, _, p)| *p >= LONGEST) {
        return Some(Step::GoOn(i));
    }
    let working = || {
        commands
            .iter()
            .enumerate()
            .filter(|(_, c)| c.paused.is_none() && c.works)
    };
    let oldest = working().min_by_key(|(_, c)| c.started).map(|(i, _)| i);
    let has_room = memory.room() && memory.roomy && memory.moved >= APART;
    if oldest.is_none() || has_room {
        return paused()
            .max_by_key(|(_, _, p)| *p)
            .map(|(i, ..)| Step::GoOn(i));
    }
    let at_once = memory.free < memory.floor / 2;
    if memory.free >= memory.floor || (memory.moved < SETTLE && !at_once) {
        return None;
    }
    working()
        .filter(|(i, c)| Some(*i) != oldest && !c.spared)
        .max_by_key(|(_, c)| (c.kind == Kind::Own, c.started))
        .map(|(i, _)| Step::Pause(i))
}

/// What a task is told when the first of its commands is paused, and when the last goes on.
struct News {
    task: i64,
    sid: i64,
    text: String,
    paused: bool,
}

/// What the thread keeps between two looks.
struct Eye {
    moved: Instant,
    roomy: bool,
}

impl Watch {
    fn add(self: &Arc<Self>, root: u32, kind: Kind, task: i64, sid: i64, what: &str) -> Watched {
        let n = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        // One that has ended already is not watched.
        if let Some(root) = Id::of(root) {
            lock(&self.sandboxes).push(Sandbox {
                n,
                root,
                kind,
                task,
                sid,
                what: what.to_string(),
                paused: Vec::new(),
                before: Duration::ZERO,
                since: None,
                free: 0,
                told: false,
                worked: HashMap::new(),
                spared: HashMap::new(),
                came: Instant::now(),
                most: 0,
            });
        }
        Watched {
            watch: self.clone(),
            n,
        }
    }

    /// One look: pause a command, or let one go on, or neither. Gives how long to wait for the next look, and what to
    /// tell whom.
    fn look(
        &self,
        eye: &mut Eye,
        floor: u64,
        memory: impl Fn() -> Option<u64>,
    ) -> (Duration, Vec<News>) {
        let mut news = Vec::new();
        let mut sandboxes = lock(&self.sandboxes);
        let any = sandboxes.iter().any(|s| !s.paused.is_empty());
        // Switched off, or the memory cannot be read: nothing is short, and what is paused goes on.
        let free = memory().filter(|_| floor > 0).unwrap_or(u64::MAX);
        let plenty = !any && free >= floor.saturating_mul(2);
        let own = |s: &Sandbox| s.kind == Kind::Own;
        if sandboxes.is_empty() || (plenty && !sandboxes.iter().any(own)) {
            eye.roomy = true;
            for s in sandboxes.iter_mut() {
                s.worked.clear();
            }
            return (FAR, news);
        }
        let all = Processes::now();
        for s in sandboxes.iter_mut().filter(|s| own(s)) {
            s.most = s.most.max(all.own_memory(&all.tree(s.root.pid)));
        }
        if plenty {
            eye.roomy = true;
            for s in sandboxes.iter_mut() {
                s.worked.clear();
            }
            let fresh = |s: &Sandbox| own(s) && s.came.elapsed() < FRESH;
            return (
                if sandboxes.iter().any(fresh) {
                    NEAR
                } else {
                    FAR
                },
                news,
            );
        }
        let now = Instant::now();
        let mut at = Vec::new();
        let mut commands = Vec::new();
        for (i, s) in sandboxes.iter_mut().enumerate() {
            s.forget(&all, &mut news);
            let tops = match s.kind {
                Kind::Own => vec![s.root],
                Kind::Agents => all.commands(s.root.pid),
            };
            s.worked.retain(|top, _| tops.contains(top));
            s.spared.retain(|_, until| *until > now);
            for p in &s.paused {
                at.push((i, p.top));
                commands.push(Command {
                    kind: s.kind,
                    started: p.top.started,
                    paused: Some(p.since.elapsed()),
                    works: false,
                    spared: false,
                });
            }
            for top in tops {
                if s.paused.iter().any(|p| p.top == top) {
                    continue;
                }
                let tree = all.tree(top.pid);
                if all.own_memory(&tree) < BIG {
                    continue;
                }
                let used = all.used(&tree);
                let worked = s.worked.entry(top).or_insert((used, now));
                if used != worked.0 {
                    *worked = (used, now);
                }
                at.push((i, top));
                commands.push(Command {
                    kind: s.kind,
                    started: top.started,
                    paused: None,
                    works: worked.1.elapsed() < IDLE,
                    spared: s.spared.contains_key(&top),
                });
            }
        }
        let memory = Memory {
            free,
            floor,
            roomy: eye.roomy,
            moved: eye.moved.elapsed(),
        };
        match decide(&memory, &commands) {
            Some(Step::Pause(c)) => {
                let (i, top) = at[c];
                eye.moved = Instant::now();
                sandboxes[i].pause(top, free);
            }
            Some(Step::GoOn(c)) => {
                let (i, top) = at[c];
                eye.moved = Instant::now();
                let longest = commands[c].paused >= Some(LONGEST);
                sandboxes[i].go_on(top, longest, &mut news);
            }
            None => {}
        }
        for s in sandboxes.iter_mut() {
            s.tell(&mut news);
        }
        eye.roomy = memory.room();
        (if free < floor { SHORT } else { NEAR }, news)
    }
}

impl Sandbox {
    fn pause(&mut self, top: Id, free: u64) {
        match pause::hold_part(self.root, top, HOLD_WAIT) {
            Ok(held) => {
                let since = Instant::now();
                self.paused.push(Paused { top, held, since });
                if self.since.is_none() {
                    self.since = Some(since);
                    self.free = free;
                }
            }
            // It has ended, or could not be held in time and was let go: another is looked for meanwhile.
            Err(_) => {
                self.spared.insert(top, Instant::now() + IDLE);
            }
        }
    }

    /// Tell the task once that a command of it is paused, when that lasts. One that belongs to no task has nobody to
    /// tell.
    fn tell(&mut self, news: &mut Vec<News>) {
        let lasts = self.since.is_some_and(|s| s.elapsed() >= SAY_AFTER);
        if !lasts || self.told || self.task == 0 {
            return;
        }
        self.told = true;
        news.push(News {
            task: self.task,
            sid: self.sid,
            text: format!(
                "Paused: this computer is short of memory ({:.1} GB was free). {} stands still where it is, and goes on by itself when there is room.",
                self.free as f64 / turn_line::GB as f64,
                self.what
            ),
            paused: true,
        });
    }

    fn go_on(&mut self, top: Id, longest: bool, news: &mut Vec<News>) {
        if let Some(i) = self.paused.iter().position(|p| p.top == top) {
            let p = self.paused.remove(i);
            pause::release_part(self.root, &p.held);
        }
        // What it did before its pause says nothing about now: counted from here, it works until it is seen idle.
        self.worked.remove(&top);
        if longest {
            self.spared.insert(top, Instant::now() + SPARED);
        }
        self.over(news);
    }

    /// What is no longer paused is forgotten: a command that has ended, or that its agent program let go on to end it.
    /// What is left of it is let go.
    fn forget(&mut self, all: &Processes, news: &mut Vec<News>) {
        let (root, worked) = (self.root, &mut self.worked);
        self.paused.retain(|p| {
            let there = all.has(p.top) && !pause::goes_again(all, &p.held);
            if !there {
                pause::release_part(root, &p.held);
                worked.remove(&p.top);
            }
            there
        });
        self.over(news);
    }

    /// Nothing in it is paused any more: its pause is over.
    fn over(&mut self, news: &mut Vec<News>) {
        if !self.paused.is_empty() {
            return;
        }
        let Some(since) = self.since.take() else {
            return;
        };
        let took = since.elapsed();
        self.before += took;
        if !std::mem::take(&mut self.told) {
            return;
        }
        news.push(News {
            task: self.task,
            sid: self.sid,
            text: format!("{} goes on after {}.", self.what, words_for(took)),
            paused: false,
        });
    }
}

/// "40 seconds", "2 minutes".
fn words_for(time: Duration) -> String {
    let secs = time.as_secs().max(1);
    let (n, unit) = if secs < 120 {
        (secs, "second")
    } else {
        (secs / 60, "minute")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

impl Engine {
    /// Start the thread that watches the memory. It ends when the engine does.
    pub(super) fn start_memory_watch(self: &Arc<Self>) {
        if !pause::works() {
            eprintln!("workroom: programs cannot be paused on this system, so none is when memory runs short (machine.pause_below)");
            return;
        }
        let me = Arc::downgrade(self);
        let _ = std::thread::Builder::new()
            .name("memory-watch".into())
            .spawn(move || {
                let mut eye = Eye {
                    moved: Instant::now(),
                    roomy: true,
                };
                loop {
                    let Some(engine) = me.upgrade() else {
                        return;
                    };
                    let floor = engine.agents().machine_pause_below.map_or_else(
                        || command_memory::own_floor(crate::memory::all_and_free().0),
                        |n| n * turn_line::GB,
                    );
                    let (wait, news) = engine
                        .memory_watch
                        .look(&mut eye, floor, || crate::memory::all_and_free().1);
                    for n in news {
                        engine.emit(
                            n.task,
                            n.sid,
                            "note",
                            json!({"text": n.text, "paused_for_memory": n.paused}),
                        );
                    }
                    drop(engine);
                    std::thread::sleep(wait);
                }
            });
    }

    /// Watch the sandbox of a turn, started as process `root`: the commands its agent runs may be paused.
    pub(super) fn watch_agent(&self, root: u32, task_id: i64, sid: i64) -> Watched {
        let what = "A command the agent runs";
        self.memory_watch
            .add(root, Kind::Agents, task_id, sid, what)
    }

    /// Watch a sandbox Workroom started as process `root` for a command, which may be paused as a whole. Whose it is,
    /// the place on the machine says that this thread took for it.
    pub(super) fn watch_command(&self, root: u32) -> Watched {
        let (task, what) = self.check_line.here().unwrap_or((0, "A command"));
        self.memory_watch.add(root, Kind::Own, task, 0, what)
    }
}

#[cfg(test)]
mod tests {
    use super::command_memory::own_floor;
    use super::*;
    use std::process::{Child, Command as Program};

    const GB: u64 = turn_line::GB;
    const MB: u64 = 1 << 20;

    fn command(kind: Kind, started: u64) -> Command {
        Command {
            kind,
            started,
            paused: None,
            works: true,
            spared: false,
        }
    }

    fn free(gb: u64) -> Memory {
        Memory {
            free: gb * GB,
            floor: 4 * GB,
            roomy: true,
            moved: Duration::from_secs(60),
        }
    }

    #[test]
    fn the_youngest_is_paused_first_and_the_oldest_never() {
        use Kind::{Agents, Own};
        let mut all = vec![
            command(Agents, 1),
            command(Own, 2),
            command(Agents, 4),
            command(Own, 3),
        ];
        assert_eq!(decide(&free(4), &all), None);
        let mut order = Vec::new();
        while let Some(Step::Pause(i)) = decide(&free(3), &all) {
            all[i].paused = Some(Duration::from_secs(1));
            order.push(i);
        }
        // Workroom's own before the agents', of each the youngest; the oldest goes on however little is free.
        assert_eq!(order, [3, 1, 2]);
        assert_eq!(decide(&free(0), &all), None);
        // The oldest is not paused either when it is Workroom's own.
        let own = [command(Own, 1), command(Agents, 2)];
        assert_eq!(decide(&free(3), &own), Some(Step::Pause(1)));
        assert_eq!(decide(&free(0), &own[..1]), None);
        // One after another, unless hardly anything is left.
        let just = |gb| Memory {
            moved: Duration::from_millis(100),
            ..free(gb)
        };
        assert_eq!(decide(&just(3), &own), None);
        assert_eq!(decide(&just(1), &own), Some(Step::Pause(1)));
    }

    #[test]
    fn a_paused_one_goes_on_when_there_is_room_or_nothing_else_works() {
        use Kind::{Agents, Own};
        let held = |c: Command, secs| Command {
            paused: Some(Duration::from_secs(secs)),
            works: false,
            ..c
        };
        let mut all = [
            command(Agents, 1),
            held(command(Agents, 2), 20),
            held(command(Own, 3), 30),
        ];
        assert_eq!(decide(&free(5), &all), None, "above the floor is not room");
        assert_eq!(decide(&free(6), &all), Some(Step::GoOn(2)));
        let once = Memory {
            roomy: false,
            ..free(6)
        };
        assert_eq!(decide(&once, &all), None, "one look is not enough");
        let just = Memory {
            moved: Duration::from_secs(1),
            ..free(6)
        };
        assert_eq!(decide(&just, &all), None, "one after another");
        // The one that went on does nothing any more: it must not hold up the others for ever.
        all[0].works = false;
        assert_eq!(decide(&free(1), &all), Some(Step::GoOn(2)));
        all[0].works = true;
        // The longest pause, whatever is free.
        all[1].paused = Some(Duration::from_secs(299));
        assert_eq!(decide(&free(1), &all), None);
        all[1].paused = Some(LONGEST);
        assert_eq!(decide(&free(1), &all), Some(Step::GoOn(1)));
        all[1].paused = None;
        all[1].works = true;
        all[1].spared = true;
        assert_eq!(decide(&free(1), &all), None, "and not again at once");
    }

    #[test]
    fn with_nothing_set_the_floor_is_the_computers_own() {
        assert_eq!(own_floor(Some(2 * GB)), GB / 2);
        assert_eq!(own_floor(Some(8 * GB)), GB);
        assert_eq!(own_floor(Some(60 * GB)), 3 * GB);
        assert_eq!(own_floor(Some(512 * GB)), 4 * GB);
        assert_eq!(own_floor(None), 0);
        assert_eq!(words_for(Duration::from_millis(1300)), "1 second");
        assert_eq!(words_for(Duration::from_secs(119)), "119 seconds");
        assert_eq!(words_for(Duration::from_secs(150)), "2 minutes");
    }

    /// A program that takes `mb` of memory and then counts until this is dropped.
    struct Eater(Child);

    impl Eater {
        fn id(&self) -> u32 {
            self.0.id()
        }
    }

    impl Drop for Eater {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn eater(mb: u64) -> Eater {
        let script = format!(
            "a = bytearray({mb} << 20)\nprint('held', flush=True)\nn = 0\nwhile True: n += 1"
        );
        let child = Program::new("python3")
            .args(["-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = Eater(child.unwrap());
        // Its own word for it comes first: for a moment after its start a program is still a copy of the one that started
        // it, and shows the memory of these tests as its own.
        let mut said = [0; 5];
        let out = child.0.stdout.as_mut().unwrap();
        std::io::Read::read_exact(out, &mut said).expect("it takes its memory");
        let until = Instant::now() + Duration::from_secs(20);
        while Processes::now().own_memory(&[child.id()]) < mb * MB {
            assert!(Instant::now() < until, "it takes its memory");
            std::thread::sleep(Duration::from_millis(10));
        }
        child
    }

    fn runs(child: &Eater) -> bool {
        let used = || Processes::now().used(&[child.id()]);
        let before = used();
        std::thread::sleep(Duration::from_millis(300));
        used() > before
    }

    /// Everything the watch remembers happened so much earlier.
    fn earlier(watch: &Watch, by: Duration) {
        for s in lock(&watch.sandboxes).iter_mut() {
            s.since = s.since.map(|t| t - by);
            s.paused.iter_mut().for_each(|p| p.since -= by);
            s.worked.values_mut().for_each(|w| w.1 -= by);
        }
    }

    /// When nothing works any more one goes on, and the next only when that one is seen idle too: what it did before
    /// its pause, however long ago, says nothing about it. All would start together while memory is short.
    #[test]
    fn one_that_goes_on_has_its_time_to_work_before_the_next_does() {
        let watch = Arc::new(Watch::default());
        let mut eye = Eye {
            moved: Instant::now(),
            roomy: true,
        };
        let mut eaters = Vec::new();
        for _ in 0..3 {
            eaters.push(eater(300));
            std::thread::sleep(Duration::from_millis(30));
        }
        let mut watched: Vec<Watched> = (1..)
            .zip(&eaters)
            .map(|(task, e)| watch.add(e.id(), Kind::Own, task, 0, "It"))
            .collect();
        let mut look = || watch.look(&mut eye, 4 * GB, || Some(GB));
        look();
        look();
        let paused = |w: &[Watched]| w.iter().filter(|w| w.paused()).count();
        assert_eq!(paused(&watched), 2);
        earlier(&watch, IDLE);
        // The oldest has ended.
        drop(watched.remove(0));
        look();
        assert_eq!(paused(&watched), 1, "one goes on");
        look();
        assert_eq!(paused(&watched), 1, "and the other waits");
    }

    #[test]
    fn the_most_a_command_of_workrooms_held_is_seen_also_while_much_memory_is_free() {
        let watch = Arc::new(Watch::default());
        let mut eye = Eye {
            moved: Instant::now(),
            roomy: true,
        };
        let (own, agents) = (eater(120), eater(120));
        let one = watch.add(own.id(), Kind::Own, 1, 0, "It");
        let two = watch.add(agents.id(), Kind::Agents, 1, 0, "It");
        assert_eq!(one.most(), 0);
        let mut look = || watch.look(&mut eye, 4 * GB, || Some(60 * GB)).0;
        assert_eq!(look(), NEAR, "one that has just started is looked at often");
        let most = one.most();
        assert!((120 * MB..200 * MB).contains(&most), "{most}");
        drop(own);
        lock(&watch.sandboxes)[0].came -= FRESH;
        assert_eq!(look(), FAR);
        assert_eq!(one.most(), most, "it stays when it holds less");
        assert_eq!(two.most(), 0, "an agent's sandbox is not measured");
    }

    #[test]
    fn real_programs_are_paused_and_go_on_and_none_is_left_paused() {
        let watch = Arc::new(Watch::default());
        let mut eye = Eye {
            moved: Instant::now() - APART,
            roomy: true,
        };
        let first = eater(300);
        std::thread::sleep(Duration::from_millis(30));
        let (small, second) = (eater(20), eater(300));
        let one = watch.add(first.id(), Kind::Own, 1, 0, "The first");
        let two = watch.add(second.id(), Kind::Own, 2, 0, "The second");
        let three = watch.add(small.id(), Kind::Own, 3, 0, "The small one");
        let mut look = |gb: u64| watch.look(&mut eye, 4 * GB, || Some(gb * GB));
        let (wait, news) = look(20);
        // They have just started: with much free too they are looked at often, to see the most they hold.
        assert!(wait == NEAR && news.is_empty());
        let (wait, news) = look(3);
        assert!(wait == SHORT && two.paused() && news.is_empty());
        // Said once, and only when it lasts.
        earlier(&watch, SAY_AFTER);
        let (_, news) = look(3);
        assert!(news.len() == 1 && news[0].task == 2 && news[0].paused);
        assert_eq!(news[0].text, "Paused: this computer is short of memory (3.0 GB was free). The second stands still where it is, and goes on by itself when there is room.");
        assert!(two.paused() && !runs(&second) && runs(&first) && runs(&small));
        assert!(
            look(1).1.is_empty(),
            "the oldest goes on, and the small one"
        );
        assert!(!one.paused() && !three.paused() && runs(&first));
        std::thread::sleep(APART);
        look(9);
        let (_, news) = look(9);
        assert!(news.len() == 1 && news[0].task == 2 && !news[0].paused);
        assert!(
            news[0].text.starts_with("The second goes on after "),
            "{}",
            news[0].text
        );
        assert!(!two.paused() && runs(&second));
        assert!(two.paused_for() >= APART && one.paused_for().is_zero());
        // Paused again, for a moment: nothing is said, neither then nor when it is over.
        look(1);
        assert!(two.paused());
        std::thread::sleep(APART);
        assert!(look(9).1.is_empty() && look(9).1.is_empty() && !two.paused());
        // And again, and its place in the watch given up: it goes on, and is not paused any more.
        look(1);
        assert!(two.paused());
        drop(two);
        assert!(runs(&second));
        look(1);
        assert!(runs(&second) && runs(&first));
        // Switched off while one is paused: it goes on.
        let two = watch.add(second.id(), Kind::Own, 2, 0, "The second");
        look(1);
        assert!(two.paused());
        watch.look(&mut eye, 0, || Some(GB));
        std::thread::sleep(APART);
        watch.look(&mut eye, 0, || Some(GB));
        assert!(!two.paused() && runs(&second));
    }
}
