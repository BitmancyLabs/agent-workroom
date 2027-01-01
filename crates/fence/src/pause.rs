//! Holding a fenced program, and everything it started, still between two turns, and letting it go on again.
//!
//! A program kept ready for the next turn (`agent.warm_minutes`) is not left running: every process of its tree is
//! stopped with `SIGSTOP`, which no process can catch, block or ignore. Behind bubblewrap the tree is the whole
//! sandbox: the fence has a process namespace of its own, so a process that leaves its parent is taken in by the
//! namespace's first process, which is in the tree. A process namespace made inside it (Claude Code's sandbox for a
//! command) is part of the same tree: its first process is a child of a process here, and takes in what is left
//! behind below it.
//! While the tree is held nothing in it runs: it writes no file of the work copy while the work is brought out,
//! reaches nothing on the network, and uses no processor time.
//!
//! The tree is read from `/proc` (each process's parent), again and again until every process in it is stopped and
//! none came since the last look: a process that forks while the tree is being held is found on the next look, and a
//! stopped process makes no more. Each signal is sent through a process handle (`pidfd`) opened after the process was
//! found, and only to a process whose parent is still in the tree, so a number the system gave to another process
//! meanwhile is never signalled.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal};

/// How long [`hold`] waits between two looks at the tree.
const LOOK_EVERY: Duration = Duration::from_millis(5);
/// The bit of `SIGSTOP` in the signals `/proc/PID/status` lists as waiting to be taken.
const STOP_BIT: u64 = 1 << (Signal::STOP.as_raw() - 1);
/// The programs a sandbox is started with, before the program it is for: [`Processes::commands`] looks below them.
const STARTERS: [&str; 3] = ["workroom-fence", "systemd-run", "bwrap"];
/// The shells an agent program runs its commands with.
const SHELLS: [&str; 9] = [
    "sh", "bash", "dash", "ash", "busybox", "zsh", "fish", "ksh", "mksh",
];

/// One process as `/proc/PID/stat` says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stat {
    name: String,
    parent: u32,
    state: char,
    /// The processor time it has used and the processes it has waited for have used, in the system's ticks.
    used: u64,
    /// When it started, in ticks since the system did. With its number it names one process for good.
    started: u64,
}

/// A process from the text of its `/proc/PID/stat`. The name between the brackets may hold brackets and spaces
/// itself, so the fields are read after the last `)`.
fn parse_stat(text: &str) -> Option<Stat> {
    let (open, close) = (text.find('(')?, text.rfind(')')?);
    let name = text.get(open + 1..close)?.to_string();
    let fields: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let number = |at: usize| fields.get(at).and_then(|f| f.parse::<u64>().ok());
    Some(Stat {
        name,
        state: fields.first()?.chars().next()?,
        parent: fields.get(1)?.parse().ok()?,
        used: (11..15).filter_map(number).sum(),
        started: number(19).unwrap_or(0),
    })
}

fn stat_of(pid: u32) -> Option<Stat> {
    // Read as bytes: a program may give itself a name that is not UTF-8.
    let text = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&String::from_utf8_lossy(&text))
}

/// A process by its number and its start, so that another one the system gave the number to later is not taken for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    pub pid: u32,
    /// When it started, in the system's ticks: of two, the smaller is the older.
    pub started: u64,
}

impl Id {
    /// The process that has this number now.
    pub fn of(pid: u32) -> Option<Id> {
        stat_of(pid).map(|s| Id {
            pid,
            started: s.started,
        })
    }
}

/// Every process of the system at one moment.
pub struct Processes(HashMap<u32, Stat>);

#[cfg(test)]
thread_local! {
    /// How often this thread looked at all processes, for the test that holding takes few looks.
    static LOOKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl Processes {
    pub fn now() -> Processes {
        #[cfg(test)]
        LOOKS.with(|looks| looks.set(looks.get() + 1));
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Processes(HashMap::new());
        };
        Processes(
            dir.filter_map(Result::ok)
                .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
                .filter_map(|pid| Some((pid, stat_of(pid)?)))
                .collect(),
        )
    }

    /// Whether the process is there: this one, not another with its number.
    pub fn has(&self, id: Id) -> bool {
        self.0.get(&id.pid).is_some_and(|s| s.started == id.started)
    }

    /// Whether the process is there and has not ended: one that has may wait, as a zombie, for its parent to ask.
    fn lives(&self, id: Id) -> bool {
        self.has(id)
            && self
                .0
                .get(&id.pid)
                .is_some_and(|s| !matches!(s.state, 'Z' | 'X' | 'x'))
    }

    fn id(&self, pid: u32) -> Option<Id> {
        self.0.get(&pid).map(|s| Id {
            pid,
            started: s.started,
        })
    }

    /// `root` and every process below it, by parent: each one after its parent.
    pub fn tree(&self, root: u32) -> Vec<u32> {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, stat) in &self.0 {
            children.entry(stat.parent).or_default().push(*pid);
        }
        let mut tree = Vec::new();
        let mut next = vec![root];
        let mut seen = HashSet::new();
        while let Some(pid) = next.pop() {
            if !self.0.contains_key(&pid) || !seen.insert(pid) {
                continue;
            }
            tree.push(pid);
            next.extend(children.get(&pid).into_iter().flatten().copied());
        }
        tree
    }

    /// The processes above `pid`, up to and with `root`, nearest first.
    fn above(&self, pid: u32, root: u32) -> Vec<u32> {
        let mut above = Vec::new();
        let mut at = pid;
        while at != root && above.len() < self.0.len() {
            let Some(stat) = self.0.get(&at) else { break };
            at = stat.parent;
            above.push(at);
        }
        above
    }

    /// The commands the agent program in the sandbox `root` has running: the topmost shell of each. The agent program
    /// is the first program below the sandbox's own start that is neither a part of that start nor a shell. What runs
    /// below it without a shell on the way (the bridge to the network, a tool server, the program itself started
    /// again by a launcher) is not a command, and is not named here.
    pub fn commands(&self, root: u32) -> Vec<Id> {
        let is = |pid: u32, names: &[&str]| {
            self.0
                .get(&pid)
                .is_some_and(|s| names.contains(&s.name.as_str()))
        };
        let starts = |pid: u32| is(pid, &STARTERS) || is(pid, &SHELLS);
        let tree = self.tree(root);
        let agent = tree
            .iter()
            .filter(|p| !starts(**p) && self.above(**p, root).iter().all(|a| starts(*a)))
            .filter_map(|p| self.id(*p))
            .min_by_key(|id| (id.started, id.pid));
        let Some(agent) = agent else {
            return Vec::new();
        };
        let start = self.above(agent.pid, root);
        let shell = |pid: u32| is(pid, &SHELLS) && !start.contains(&pid);
        tree.into_iter()
            .filter(|p| shell(*p) && !self.above(*p, root).iter().any(|a| shell(*a)))
            .filter_map(|p| self.id(p))
            .collect()
    }

    /// The memory that is the processes' own (what they hold, without the files they read), in bytes. What the system
    /// has moved out to disk (swap) counts too: it does so when memory is short, and the program still holds it and
    /// takes it back as it works.
    pub fn own_memory(&self, pids: &[u32]) -> u64 {
        pids.iter().map(|pid| own_kb(&status_of(*pid))).sum::<u64>() * 1024
    }

    /// The processor time the processes have used, with that of the ones below them that have ended, in ticks.
    pub fn used(&self, pids: &[u32]) -> u64 {
        pids.iter()
            .filter_map(|p| self.0.get(p))
            .map(|s| s.used)
            .sum()
    }

    /// Whether `pid` runs nothing and will run nothing until it is let go: it is stopped or has ended; or it is a
    /// program that starts another (`vfork`, which `sh` uses) and waits in the kernel until that one has begun. When
    /// the one it starts was stopped first, that wait does not end, and the stop that is sent to it waits as well.
    fn still(&self, pid: u32) -> bool {
        match self.0.get(&pid).map(|s| s.state) {
            None => true,
            Some('D') => {
                let started_and_stopped = |s: &Stat| s.parent == pid && stopped(s.state);
                self.0.values().any(started_and_stopped) && stop_waits(pid)
            }
            Some(state) => stopped(state),
        }
    }
}

/// Whether `pid` can no longer ask after the processes it started, looked at now: it is stopped, or it is in the middle
/// of a call to the system that no signal cuts short and will take the stop that waits for it before anything else.
fn asks_nothing(pid: u32) -> bool {
    match stat_of(pid).map(|s| s.state) {
        None => true,
        Some('D') => stop_waits(pid),
        Some(state) => stopped(state),
    }
}

/// `root` and every process below it now.
pub fn tree(root: u32) -> Vec<u32> {
    Processes::now().tree(root)
}

/// Whether processes can be read and signalled here as this module does it.
pub fn works() -> bool {
    let me = std::process::id();
    let handle = i32::try_from(me)
        .ok()
        .and_then(Pid::from_raw)
        .map(|p| rustix::process::pidfd_open(p, rustix::process::PidfdFlags::empty()));
    Id::of(me).is_some_and(|id| id.started > 0) && handle.is_some_and(|h| h.is_ok())
}

/// A state in which a process does not run: stopped, stopped while traced, a zombie, or dead.
fn stopped(state: char) -> bool {
    matches!(state, 'T' | 't' | 'Z' | 'X' | 'x')
}

/// Whether a `SIGSTOP` was sent to `pid` that it has not taken yet.
fn stop_waits(pid: u32) -> bool {
    words_of(&status_of(pid), &["SigPnd:", "ShdPnd:"])
        .iter()
        .filter_map(|bits| u64::from_str_radix(bits, 16).ok())
        .any(|bits| bits & STOP_BIT != 0)
}

/// The text of `/proc/PID/status`, empty once the process is gone.
fn status_of(pid: u32) -> String {
    let status = std::fs::read(format!("/proc/{pid}/status")).unwrap_or_default();
    String::from_utf8_lossy(&status).into_owned()
}

/// What a `status` text says after each of `names`, in its order.
fn words_of<'a>(status: &'a str, names: &[&str]) -> Vec<&'a str> {
    status
        .lines()
        .filter_map(|l| names.iter().find_map(|n| l.strip_prefix(n)))
        .map(str::trim)
        .collect()
}

/// The memory a process's `status` text says is its own, in memory and moved out to disk, in kB.
fn own_kb(status: &str) -> u64 {
    words_of(status, &["RssAnon:", "VmSwap:"])
        .iter()
        .filter_map(|words| words.split_whitespace().next()?.parse::<u64>().ok())
        .sum()
}

/// Send `signal` to `pid`, which was found in the tree of `root`: through a handle to the process, and only when its
/// parent is still one of `tree`, or it is the root itself and not another process that has its number now. False when
/// it was not sent.
fn signal(pid: u32, root: Id, tree: &HashSet<u32>, sig: Signal) -> bool {
    let Some(p) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    let Ok(handle) = rustix::process::pidfd_open(p, rustix::process::PidfdFlags::empty()) else {
        return false;
    };
    // Asked after the handle is open: the handle holds this process, so the answer is about the process signalled.
    let ours = stat_of(pid).is_some_and(|s| {
        if pid == root.pid {
            s.started == root.started
        } else {
            tree.contains(&s.parent)
        }
    });
    ours && rustix::process::pidfd_send_signal(&handle, sig).is_ok()
}

/// Stop `root` and every process below it, and wait until each is stopped and no new one has come, for at most
/// `wait`. Returns the processes held that live ([`all_live`]). When the tree could not be held in time, what was stopped is let go
/// again ([`release`]) and the reason is returned: the caller then ends the program instead of keeping it.
pub fn hold(root: u32, wait: Duration) -> Result<Vec<Id>, String> {
    let id = Id::of(root).ok_or("the program has ended")?;
    let mut held = hold_tree(id, id, wait, |all, pid| all.still(pid))?;
    let all = Processes::now();
    held.retain(|id| all.lives(*id));
    Ok(held)
}

/// End `root` and every process below it: for a program with no fence around it, whose processes nothing else ends with
/// it, also those that left its group. They are held still first, so that none starts another meanwhile, for at most
/// `wait`; where that is not done in time, those that are there then are ended.
pub fn end_tree(root: u32, wait: Duration) {
    let there = hold(root, wait).unwrap_or_else(|_| {
        let all = Processes::now();
        let tree = all.tree(root);
        tree.into_iter().filter_map(|pid| all.id(pid)).collect()
    });
    end(&there);
}

/// End every process that was started with `mark` (`NAME=value`) in its environment, wherever it is by now: a process
/// passes it on to what it starts, so this finds also what a program that has ended left running. One that was started
/// with an environment of its own making is not found.
pub fn end_marked(mark: &str) {
    end_found(|| marked(mark));
}

/// End what `look` finds, until two looks in a row find nothing. One is not enough: the environment of a process that
/// is just changing into another program reads as empty, and so does not show the mark for a moment.
fn end_found(mut look: impl FnMut() -> Vec<Id>) {
    let mut none_before = false;
    // Again while there are any: one may have started another before it was ended.
    for _ in 0..MARKED_LOOKS {
        let there = look();
        if there.is_empty() && none_before {
            return;
        }
        none_before = there.is_empty();
        end(&there);
        std::thread::sleep(LOOK_EVERY);
    }
}

/// How often [`end_marked`] looks again. An ended process is still there for a moment.
const MARKED_LOOKS: u32 = 100;

fn marked(mark: &str) -> Vec<Id> {
    let all = Processes::now();
    let has = |pid: u32| {
        // Only of this user's processes can it be read; of one that has ended nothing is left in it.
        let vars = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
        vars.split(|b| *b == 0).any(|var| var == mark.as_bytes())
    };
    all.0
        .keys()
        .filter(|pid| has(**pid))
        .filter_map(|pid| all.id(*pid))
        .collect()
}

fn end(processes: &[Id]) {
    for &id in processes {
        let Some(pid) = i32::try_from(id.pid).ok().and_then(Pid::from_raw) else {
            continue;
        };
        // Asked after the handle is open, so that the answer is about the process that is ended.
        if let Ok(handle) = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()) {
            if Id::of(id.pid) == Some(id) {
                let _ = rustix::process::pidfd_send_signal(&handle, Signal::KILL);
            }
        }
    }
}

/// Whether each of `held` ([`hold`]) still lives. A held process runs nothing and so cannot end by itself: one that is
/// gone was ended from outside, by a person or by a system short of memory. What is above it does not notice before it
/// is let go.
pub fn all_live(held: &[Id]) -> bool {
    let all = Processes::now();
    held.iter().all(|id| all.lives(*id))
}

/// The same for a part of the tree of `root`: `top`, a process in it, and every process below that one, so that it
/// takes no more memory. A process in the middle of a call to the system (a long write to a busy disk) counts as held
/// once the stop waits for it: it takes it before it runs anything of its own again. Returns the processes held, for
/// [`release_part`].
pub fn hold_part(root: Id, top: Id, wait: Duration) -> Result<Vec<Id>, String> {
    hold_tree(root, top, wait, |all, pid| {
        all.still(pid) || stop_waits(pid)
    })
}

fn hold_tree(
    root: Id,
    top: Id,
    wait: Duration,
    held: impl Fn(&Processes, u32) -> bool,
) -> Result<Vec<Id>, String> {
    let until = Instant::now() + wait;
    let mut last: Vec<u32> = Vec::new();
    loop {
        let all = Processes::now();
        let members: HashSet<u32> = if all.has(root) {
            all.tree(root.pid).into_iter().collect()
        } else {
            HashSet::new()
        };
        if !all.has(top) || !members.contains(&top.pid) {
            // The rest of what was stopped may live on without its top.
            release_these(root, &last);
            return Err("the program has ended".into());
        }
        let mut now = all.tree(top.pid);
        let mut running = 0;
        for pid in &now {
            if held(&all, *pid) {
                continue;
            }
            running += 1;
            // Each after its parent: a shell that watches its commands, and still runs when one of them is stopped,
            // takes it for stopped by the person, says so and goes on without it. The parent's state is read again, so
            // that a deep tree is not stopped one level a look.
            if *pid == top.pid || all.0.get(pid).is_some_and(|s| asks_nothing(s.parent)) {
                signal(*pid, root, &members, Signal::STOP);
            }
        }
        now.sort_unstable();
        if running == 0 && now == last {
            return Ok(now.into_iter().filter_map(|pid| all.id(pid)).collect());
        }
        last = now;
        if Instant::now() >= until {
            release_these(root, &last);
            return Err(format!(
                "{running} of the program's {} processes did not stop within {} ms",
                last.len(),
                wait.as_millis()
            ));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Let `root` and every process below it go on. Returns how many were sent the signal.
pub fn release(root: u32) -> usize {
    match Id::of(root) {
        Some(id) => release_these(id, &[root]),
        None => 0,
    }
}

/// Let what [`hold_part`] held go on, also what is left of it when its top has ended meanwhile (an agent program may
/// end the shell of a command, and what the shell had started stays). Returns how many were sent the signal.
pub fn release_part(root: Id, held: &[Id]) -> usize {
    let all = Processes::now();
    let there: Vec<u32> = held
        .iter()
        .filter(|id| all.has(**id))
        .map(|id| id.pid)
        .collect();
    release_these(root, &there)
}

/// Whether one of `held` runs again, though nobody here let it go: an agent program that ends a command of its own
/// lets it go on first, so that it can end.
pub fn goes_again(all: &Processes, held: &[Id]) -> bool {
    held.iter()
        .any(|id| all.has(*id) && !all.still(id.pid) && !stop_waits(id.pid))
}

/// Let `pids`, all in the tree of `root`, and every process below them go on: those that were started first last, so
/// that a shell that asks after its command finds it running and not stopped.
fn release_these(root: Id, pids: &[u32]) -> usize {
    let all = Processes::now();
    if !all.has(root) {
        return 0;
    }
    let tree = all.tree(root.pid);
    let members: HashSet<u32> = tree.iter().copied().collect();
    let these: HashSet<u32> = pids.iter().flat_map(|pid| all.tree(*pid)).collect();
    tree.iter()
        .rev()
        .filter(|pid| these.contains(pid) && signal(**pid, root, &members, Signal::CONT))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn stat(name: &str, parent: u32, state: char, started: u64) -> Stat {
        Stat {
            name: name.into(),
            parent,
            state,
            used: 0,
            started,
        }
    }

    #[test]
    fn a_stat_line_is_read_after_the_last_bracket() {
        assert_eq!(
            parse_stat("12 (a) b) c) S 7 12 12 0"),
            Some(stat("a) b) c", 7, 'S', 0))
        );
        assert_eq!(
            parse_stat("3 (sh) T 1 3 3 0 -1 4194560 100 200 0 0 5 6 70 80 20 0 1 0 4321 9 9"),
            Some(Stat {
                used: 161,
                ..stat("sh", 1, 'T', 4321)
            })
        );
        assert_eq!(parse_stat("nothing here"), None);
    }

    #[test]
    fn a_tree_is_ended_with_what_left_its_group() {
        use std::io::BufRead;
        let mut root = std::process::Command::new("/bin/sh")
            .args(["-c", "setsid sleep 60 & echo $!; wait"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(root.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let below = Id::of(line.trim().parse().unwrap()).unwrap();
        end_tree(root.id(), Duration::from_secs(5));
        assert!(!root.wait().unwrap().success());
        let since = Instant::now();
        while Processes::now().lives(below) {
            assert!(since.elapsed() < Duration::from_secs(5), "it still runs");
            std::thread::sleep(LOOK_EVERY);
        }
        // One that is gone: nothing to end, and no other process with its number.
        end_tree(root.id(), Duration::from_millis(50));
    }

    /// A program with `mark` in its environment, left running by the one that started it.
    fn left_running(mark: &str) -> Id {
        let (name, value) = mark.split_once('=').unwrap();
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", "setsid sleep 60 >/dev/null 2>&1 & echo $!"])
            .env(name, value)
            .output()
            .unwrap();
        let pid = String::from_utf8(out.stdout).unwrap();
        Id::of(pid.trim().parse().unwrap()).unwrap()
    }

    #[test]
    fn what_a_program_that_has_ended_left_running_is_ended() {
        let mark = format!("WORKROOM_SESSION=test-{}", std::process::id());
        let (left, others) = (left_running(&mark), left_running(&format!("{mark}0")));
        end_marked(&mark);
        let now = Processes::now();
        assert!(!now.lives(left) && now.lives(others));
        end(&[others]);
    }

    /// A process that changes into another program in the moment of a look is missed by it: here by the first one, and
    /// by one after another was ended.
    #[test]
    fn what_one_look_missed_is_ended_by_the_next() {
        let mark = format!("WORKROOM_SESSION=missed-{}", std::process::id());
        let (first, second) = (left_running(&mark), left_running(&mark));
        let finds = [vec![], vec![first], vec![], vec![second], vec![]];
        let mut looks = 0;
        end_found(|| {
            looks += 1;
            finds.get(looks - 1).cloned().unwrap_or_default()
        });
        assert_eq!(looks, 6, "done after two looks in a row that find none");
        // The looks here are made up, so none waited until the two were gone.
        let since = Instant::now();
        while [first, second].iter().any(|id| Processes::now().lives(*id)) {
            assert!(since.elapsed() < Duration::from_secs(5), "it still runs");
            std::thread::sleep(LOOK_EVERY);
        }
    }

    #[test]
    fn a_tree_is_its_root_and_everything_below_it() {
        let all = Processes(HashMap::from([
            (1, stat("init", 0, 'S', 1)),
            (10, stat("a", 1, 'S', 2)),
            (11, stat("b", 10, 'S', 3)),
            (12, stat("c", 11, 'R', 4)),
            (20, stat("d", 1, 'S', 5)),
        ]));
        assert_eq!(all.tree(10), [10, 11, 12]);
        assert!(all.tree(99).is_empty());
    }

    #[test]
    fn memory_moved_out_to_disk_is_still_the_programs_own() {
        let status = "Name:\tcargo\nVmRSS:\t  120000 kB\nRssAnon:\t  100000 kB\nRssFile:\t   20000 kB\nVmSwap:\t  400000 kB\n";
        assert_eq!(own_kb(status), 500_000);
        assert_eq!(own_kb(""), 0);
    }

    /// What an agent program started is told from the program itself, whatever the two are called.
    #[test]
    fn the_commands_of_an_agent_are_the_topmost_shells_below_it() {
        let mut all = HashMap::from([
            (10, stat("bwrap", 1, 'S', 10)),
            (11, stat("bwrap", 10, 'S', 11)),
            // The agent program has taken the place of the start's shell: the bridge that shell started is its child.
            (12, stat("node", 11, 'S', 12)),
            (13, stat("socat", 12, 'S', 13)),
            // Started again by itself, it is still the agent; a tool server without a shell is no command either.
            (14, stat("node", 12, 'S', 14)),
            (15, stat("tool-server", 14, 'S', 15)),
            // A command, in a sandbox of its own, and what it runs, other shells among it.
            (20, stat("bwrap", 14, 'S', 20)),
            (21, stat("bash", 20, 'S', 21)),
            (22, stat("make", 21, 'S', 22)),
            (23, stat("sh", 22, 'S', 23)),
            (24, stat("cc", 23, 'R', 24)),
            // One left running by a shell that has ended: the sandbox's first process has taken it in.
            (30, stat("bash", 11, 'S', 30)),
            (31, stat("sleep", 30, 'S', 31)),
        ]);
        let commands = |all: &HashMap<u32, Stat>| {
            let mut tops: Vec<u32> = Processes(all.clone())
                .commands(10)
                .iter()
                .map(|c| c.pid)
                .collect();
            tops.sort_unstable();
            tops
        };
        assert_eq!(commands(&all), [21, 30]);
        // While the sandbox starts there is no agent yet, and so no command: its shell is not one.
        all.retain(|pid, _| *pid < 12);
        all.insert(12, stat("sh", 11, 'S', 12));
        assert!(commands(&all).is_empty());
        // An agent program that is started through a shell of its own (a launcher script).
        all.insert(13, stat("agent", 12, 'S', 13));
        assert!(commands(&all).is_empty());
        all.insert(14, stat("sh", 13, 'S', 14));
        assert_eq!(commands(&all), [14]);
    }

    fn size(path: &std::path::Path) -> u64 {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }

    /// A program whose children write on their own, one of them in the background after its parent went on: held,
    /// nothing in its tree writes; let go, they write again. Without the hold the file would grow while it waits.
    #[test]
    fn a_held_tree_does_nothing_until_it_is_let_go() {
        let dir = std::env::temp_dir().join(format!("fence-pause-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ticks = dir.join("ticks");
        let script = format!(
            "(while :; do echo x >> '{0}'; sleep 0.02; done) & sh -c \"while :; do echo y >> '{0}'; sleep 0.02; done\" & wait",
            ticks.display()
        );
        let mut child = Command::new("/bin/sh")
            .args(["-c", &script])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let grows = |what: &str| {
            let before = size(&ticks);
            let until = Instant::now() + Duration::from_secs(5);
            while size(&ticks) == before {
                assert!(Instant::now() < until, "{what}: the file did not grow");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // Both writers are there, whichever the system let run first.
        let until = Instant::now() + Duration::from_secs(5);
        while !std::fs::read_to_string(&ticks).is_ok_and(|t| t.contains('x') && t.contains('y')) {
            assert!(Instant::now() < until, "both writers write");
            std::thread::sleep(Duration::from_millis(10));
        }
        let held = hold(child.id(), Duration::from_secs(5)).unwrap();
        assert!(held.len() >= 3, "the shell and its two writers: {held:?}");
        assert!(all_live(&held));
        // A write that was under way when the tree stopped may still land; after that, nothing.
        std::thread::sleep(Duration::from_millis(100));
        let before = size(&ticks);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(size(&ticks), before, "nothing in a held tree writes");
        let all = Processes::now();
        assert!(all.tree(child.id()).iter().all(|pid| all.still(*pid)));
        assert!(release(child.id()) >= 3);
        grows("after it was let go");
        // Held again and ended while held: a stopped process still ends on a kill.
        let held = hold(child.id(), Duration::from_secs(5)).unwrap();
        let members = tree(child.id());
        // One of its writers is ended from outside: the shell, held still, has not noticed, and the tree looks whole.
        let writer = held.iter().find(|id| id.pid != child.id()).unwrap();
        let writer = Pid::from_raw(writer.pid as i32).unwrap();
        rustix::process::kill_process(writer, Signal::KILL).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while all_live(&held) {
            assert!(Instant::now() < until, "the one that was ended is missed");
            std::thread::sleep(Duration::from_millis(10));
        }
        for pid in &members {
            let _ =
                rustix::process::kill_process(Pid::from_raw(*pid as i32).unwrap(), Signal::KILL);
        }
        child.wait().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_that_ended_is_not_held() {
        let mut child = Command::new("/bin/true").spawn().unwrap();
        child.wait().unwrap();
        assert!(hold(child.id(), Duration::from_millis(200)).is_err());
    }

    /// A program that starts another with `vfork`, as `sh` does, waits in the kernel until that one has begun.
    /// Stopped just then, the other never begins, and the first is never seen as stopped though it runs nothing.
    #[test]
    fn a_program_that_waits_for_one_it_starts_is_held_as_well() {
        // `posix_spawn` waits like that too, and the new one opens the file here before it begins: a pipe that nobody
        // writes to yet.
        let dir = std::env::temp_dir().join(format!("fence-vfork-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pipe = dir.join("pipe");
        assert!(Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        let script = "import os, sys\n\
            first = [(os.POSIX_SPAWN_OPEN, 0, sys.argv[1], os.O_RDONLY, 0)]\n\
            pid = os.posix_spawn('/bin/true', ['true'], {}, file_actions=first)\n\
            sys.exit(os.waitpid(pid, 0)[1] + 7)";
        let mut child = Command::new("python3")
            .args(["-c", script])
            .arg(&pipe)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let state = || stat_of(child.id()).unwrap().state;
        let until = Instant::now() + Duration::from_secs(20);
        while state() != 'D' || tree(child.id()).len() < 2 {
            assert!(Instant::now() < until, "it waits for the one it starts");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(hold(child.id(), Duration::from_secs(5)).unwrap().len(), 2);
        assert_eq!(state(), 'D', "it is held in the middle of its wait");
        assert_eq!(release(child.id()), 2);
        // Both go on: with somebody to write to the pipe the new one begins, and the first sees it end.
        let writer = std::fs::OpenOptions::new().write(true).open(&pipe);
        drop(writer.unwrap());
        assert_eq!(child.wait().unwrap().code(), Some(7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A shell with job control (agent programs run commands through one) puts each command in a group of its own and
    /// is told when it is stopped. Held with it and let go after it, the shell sees nothing of the pause, and gives the
    /// command's own answer. It would say 147, and leave the command behind.
    #[test]
    fn a_shell_that_watches_its_commands_does_not_see_the_pause() {
        // The others make the time longer between the first signal of a pause and the last.
        let others = "sleep 2 & ".repeat(40);
        let work = "i=0; while [ $i -lt 40 ]; do sleep 0.01; i=$((i+1)); done; exit 7";
        let mut child = Command::new("bash")
            .args(["-c", &format!("set -m; {others} sh -c '{work}'; exit $?")])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let root = Id::of(child.id()).unwrap();
        let mut pauses = 0;
        while let Ok(held) = hold_part(root, root, Duration::from_secs(5)) {
            pauses += usize::from(held.len() > 1);
            std::thread::sleep(Duration::from_millis(5));
            release_part(root, &held);
            std::thread::sleep(Duration::from_millis(10));
            if child.try_wait().unwrap().is_some() {
                break;
            }
        }
        assert_eq!(child.wait().unwrap().code(), Some(7));
        assert!(pauses > 5, "it was paused while the command ran: {pauses}");
    }

    /// A command is often many programs deep. Its levels are stopped one after another, but not one a look: on a busy
    /// computer each look at all processes takes long.
    #[test]
    fn a_deep_tree_is_held_in_a_few_looks() {
        const DEEP: u32 = 16;
        let script = "if [ $1 -gt 1 ]; then sh -c \"$0\" \"$0\" $(($1 - 1)); else sleep 300; fi; :";
        let mut child = Command::new("sh")
            .args(["-c", script, script, &DEEP.to_string()])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let root = Id::of(child.id()).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while tree(root.pid).len() <= DEEP as usize {
            assert!(Instant::now() < until, "all of them start");
            std::thread::sleep(Duration::from_millis(20));
        }
        // Counted, not timed: how long a look takes depends on what else the computer does. The best of some, as others
        // may keep the processor from any one.
        let looks = || LOOKS.with(std::cell::Cell::get);
        let best = (0..20)
            .map(|_| {
                let before = looks();
                let held = hold_part(root, root, Duration::from_secs(20)).unwrap();
                let took = looks() - before;
                assert_eq!(held.len(), DEEP as usize + 1);
                release_part(root, &held);
                std::thread::sleep(LOOK_EVERY);
                took
            })
            .min()
            .unwrap();
        assert!(best < DEEP, "a look for each level: {best}");
        for pid in tree(root.pid) {
            let _ = rustix::process::kill_process(Pid::from_raw(pid as i32).unwrap(), Signal::KILL);
        }
        child.wait().unwrap();
    }

    /// Only a part of the tree is held, the rest goes on; and when the part's top is ended while it is held, what is
    /// left of it is let go all the same.
    #[test]
    fn a_part_of_a_tree_is_held_alone_and_let_go_without_its_top() {
        // `prctl` makes the first process take in what its children leave behind, as a sandbox's first process does.
        let script = "import ctypes, subprocess, time\n\
            ctypes.CDLL(None).prctl(36, 1, 0, 0, 0)\n\
            a = subprocess.Popen(['/bin/sh', '-c', 'sleep 300; :'])\n\
            b = subprocess.Popen(['/bin/sh', '-c', 'sleep 300; :'])\n\
            time.sleep(300)";
        let mut child = Command::new("python3")
            .args(["-c", script])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let root = Id::of(child.id()).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while tree(root.pid).len() < 5 {
            assert!(Instant::now() < until, "the two commands start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut commands = Processes::now().commands(root.pid);
        commands.sort_by_key(|c| c.pid);
        assert_eq!(commands.len(), 2);
        let held = hold_part(root, commands[0], Duration::from_secs(5)).unwrap();
        assert_eq!(held.len(), 2, "the shell and its program");
        let all = Processes::now();
        let runs = all
            .tree(root.pid)
            .iter()
            .filter(|p| !all.still(**p))
            .count();
        assert_eq!(runs, 3, "the rest is not held");
        assert!(!goes_again(&all, &held));
        rustix::process::kill_process(Pid::from_raw(commands[0].pid as i32).unwrap(), Signal::KILL)
            .unwrap();
        let left = *held.iter().find(|h| **h != commands[0]).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while stat_of(left.pid).is_some_and(|s| s.parent != root.pid) {
            assert!(Instant::now() < until, "the first process takes it in");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(Processes::now().still(left.pid));
        assert!(release_part(root, &held) >= 1);
        let until = Instant::now() + Duration::from_secs(5);
        while Processes::now().still(left.pid) {
            assert!(Instant::now() < until, "it goes on");
            std::thread::sleep(Duration::from_millis(10));
        }
        for pid in tree(root.pid) {
            let _ = rustix::process::kill_process(Pid::from_raw(pid as i32).unwrap(), Signal::KILL);
        }
        child.wait().unwrap();
        // The number may be another's by now: nothing is sent to it.
        assert_eq!(release_part(root, &held), 0);
    }
}
