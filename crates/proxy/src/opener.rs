//! Who opened a connection: the agent program itself, or something it started.
//!
//! A network list says where a session may connect, not whose account is used there. A command that carries somebody
//! else's login could send files to that account at a listed place. So a tunnel to a listed place is given only to
//! the agent program, which has the person's login: the very process Workroom started, not one that runs the same
//! file. A place in [`Checked::open`] is for commands and tool programs too.
//!
//! How the two are told apart, from outside the sandbox, in what the kernel says (`/proc`, `SO_PEERCRED`):
//!
//! - Before the agent program begins, the script that starts the fence's bridge says on the relay socket which
//!   processes the bridge is ([`HELLO`]). Nothing else runs in the sandbox then, so what it says is believed, once
//!   for each sandbox started: the process it runs in becomes the agent program (`exec` keeps the process), and its
//!   first process ends the sandbox when the program ends. The sandbox's first process must be one this program
//!   started, in one process namespace below this program's own: a sandbox made inside the sandbox is neither.
//! - A connection to a listed place must come from a process the bridge itself made for it. The kernel's table of
//!   the sandbox's connections then says which socket is at the other end of the bridge's, and that socket must be
//!   open in the agent program and in no other process of the sandbox, and not be one a command would inherit.
//! - Processes are known by number and start time, so a number used again is not taken for the one before.
//! - A program that starts another is copied first, with all it has open, and the copy begins the other program a
//!   moment later. The kernel marks a copy that has begun none: it is the agent program's own code and no command, so
//!   the look is made again until it is gone, for at most [`BEGINS`]. So it is while a program's open files cannot be
//!   read, as for a moment while any program begins. The tunnel still needs a look that finds the
//!   connection in the agent program alone.
//! - Some programs can never be looked into, not even by the same person: Claude Code starts each command through such
//!   a helper, which stays as long as the command runs. One of them does not stand in the way when it is in another
//!   network than the agent program ([`elsewhere`]) and what the agent program started it by was there before the
//!   connection was ([`Checked::older`]). In another network it cannot reach the bridge, so it has made no connection
//!   of its own there since it moved, and one it made before is not the agent program's; older than the connection, it
//!   did not inherit it. In the agent program's own network, or when either cannot be told, the connection is refused.
//!   The agent program's network is learned once, from its process, before it begins.
//!
//!   What that leaves open: the agent program itself could hand such an older program a copy of its connection in a
//!   message, or start one so soon after connecting that the bridge has not taken the connection yet, without the mark
//!   that closes it there. On a busy machine that moment is longer, and a command can hold the bridge up to make it so.
//!   That is accepted: only the agent program can do either, no command can take the connection from it, and refusing
//!   for every such program would cut Claude Code off while any command of its own runs.
//! - It is looked at twice: when the tunnel is asked for, and when its first bytes are here, before any is sent on.
//!   After that the connection carries the agent program's own TLS, which nobody without its keys can go on with.
//! - Whatever cannot be read or does not fit is refused.
//!
//! What this is not: a check of what the agent program sends, or of who had it send that. A command that gets the
//! agent program to make a request for it (a server the program runs on `localhost`, the debugger a Node program opens
//! there at the signal SIGUSR1, the program's memory where `kernel.yama.ptrace_scope` is 0) is not seen here. Nor is a socket held only by the kernel's own means (one on its
//! way in a message, one registered with `io_uring`): a command gets one only from a program that hands it over.

use super::*;
use std::collections::{HashMap, HashSet};

/// The word that begins what the bridge's start script says: `WORKROOM-BRIDGE FIRST SECOND`, the numbers its two
/// processes have in the sandbox (the second is 0 without one), and an empty line.
pub const HELLO: &str = "WORKROOM-BRIDGE";
/// The bridge's two ports inside the sandbox (`fence::bwrap::SANDBOX_PROXY_URL`, `SANDBOX_WORKROOM_URL`).
const PORTS: [u16; 2] = [8080, 8081];
/// How many programs that were refused are remembered.
const MAX_STRANGERS: usize = 32;
/// `O_CLOEXEC` as `/proc/PID/fdinfo` writes it: a program started by the holder does not inherit the file.
const CLOSED_ON_EXEC: u32 = 0o2000000;

/// `PF_FORKNOEXEC` in the flags of `/proc/PID/stat`: a copy of its parent that has not begun a program of its own.
const COPY_OF_ITS_PARENT: u32 = 0x40;
/// How long a copy of the agent program may take to begin the program it was made for.
const BEGINS: Duration = Duration::from_secs(2);
/// How long after a first refusal a program in another network is looked into again, before it counts as one that
/// cannot be: any program is closed to others for a moment (far below a millisecond) while it begins.
const SETTLES: Duration = Duration::from_millis(20);

/// A process by its number and its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Id {
    pid: u32,
    started: u64,
}

/// A sandbox that was started, as its start script said.
struct Run {
    /// Its first process, which ends with the agent program and ends every other.
    first: Id,
    /// The agent program.
    agent: Id,
    /// The agent program's network ([`network`]).
    network: u64,
    /// The bridge's processes.
    bridges: Vec<Id>,
}

/// A connection to a listed place that was refused because something else than the agent program opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stranger {
    /// `host:port`
    pub place: String,
    /// The program that has the connection, by its path in the sandbox. Empty when it is not known.
    pub program: String,
    /// The words it was started with, itself included.
    pub words: Vec<String>,
    /// The words of the programs between it and the agent program, the nearest first. None when the agent program is
    /// not above it, or not known.
    pub between: Option<Vec<Vec<String>>>,
}

/// The check of a session's tunnels.
pub(super) struct Checked {
    /// The places any program of the sandbox may reach.
    open: Vec<(String, u16)>,
    runs: Mutex<Vec<Run>>,
    strangers: Mutex<Vec<Stranger>>,
    /// The agent program that runs now was given a tunnel itself.
    agent_passed: AtomicBool,
}

/// Why a connection is not the agent program's.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum No {
    /// Another program opened it, or has it too.
    Other(Box<Stranger>),
    /// A copy of the agent program has it too, which begins another program in a moment ([`BEGINS`]).
    Copy(Box<Stranger>),
    /// It cannot be told, and why.
    Unknown(String),
    /// It cannot be told now, and why: a program's open files cannot be read, as for a moment while it begins, or
    /// the connection is not in what was read.
    NotYet(String),
}

impl No {
    /// The refusal, as the program that asked reads it.
    pub(super) fn said(&self, place: &str) -> String {
        match self {
            No::Other(who) | No::Copy(who) => {
                let who = match who.program.as_str() {
                    "" => "another program".to_string(),
                    program => format!("{program}, another program,"),
                };
                format!(
                    "refused: only the agent program itself may connect to {place}, and {who} opened this connection. \
                     The person can let commands and tool programs reach a place with the setting agent.commands_egress"
                )
            }
            No::Unknown(why) | No::NotYet(why) => format!(
                "refused: only the agent program itself may connect to {place}, and Workroom could not tell who \
                 opened this connection ({why})"
            ),
        }
    }
}

fn unknown<T>(why: impl Into<String>) -> Result<T, No> {
    Err(No::Unknown(why.into()))
}

/// The fields of `/proc/PID/stat` after the program's name, which may hold spaces and brackets of its own.
fn fields(pid: u32) -> Option<Vec<String>> {
    let text = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let text = String::from_utf8_lossy(&text);
    let after = text.get(text.rfind(')')? + 1..)?;
    Some(after.split_whitespace().map(String::from).collect())
}

/// The parent and the start of a process.
fn stat(pid: u32) -> Option<(u32, u64)> {
    let fields = fields(pid)?;
    Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
}

/// Is this process a copy of `of`, which made it, that has not begun a program of its own yet? The kernel takes the
/// mark off a moment before it closes what the new program does not inherit; until then the new program has no words
/// to read yet, which one that runs has.
fn copy_of(pid: u32, of: u32) -> bool {
    let marked = |fields: Vec<String>| {
        let parent: u32 = fields.get(1)?.parse().ok()?;
        let flags: u32 = fields.get(6)?.parse().ok()?;
        Some((parent == of, flags & COPY_OF_ITS_PARENT != 0))
    };
    match fields(pid).and_then(marked) {
        Some((true, true)) => true,
        Some((true, false)) => {
            std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|w| w.is_empty())
        }
        _ => false,
    }
}

fn id(pid: u32) -> Option<Id> {
    stat(pid).map(|(_, started)| Id { pid, started })
}

fn alive(id: &Id) -> bool {
    stat(id.pid).is_some_and(|(_, started)| started == id.started)
}

/// The numbers a process has, from this program's process namespace down to its own.
fn numbers(pid: u32) -> Option<Vec<u32>> {
    let text = std::fs::read(format!("/proc/{pid}/status")).ok()?;
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().find_map(|l| l.strip_prefix("NSpid:"))?;
    line.split_whitespace().map(|n| n.parse().ok()).collect()
}

/// `first` and every process below it, by parent. A process that loses its parent is taken in by the first one.
fn below(first: u32) -> Option<Vec<u32>> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if let Some((parent, _)) = stat(pid) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let (mut out, mut next, mut seen) = (Vec::new(), vec![first], HashSet::new());
    while let Some(pid) = next.pop() {
        if seen.insert(pid) {
            out.push(pid);
            next.extend(children.get(&pid).into_iter().flatten());
        }
    }
    Some(out)
}

/// Is this error only that the process or its file is gone?
fn gone(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(3)
}

/// Why a program's open files were not read.
struct Unread {
    /// The system does not let this person look into the program; any other failure says nothing of the program.
    closed: bool,
    why: &'static str,
}

impl Unread {
    fn files(e: &std::io::Error) -> Unread {
        Unread {
            closed: e.kind() == std::io::ErrorKind::PermissionDenied,
            why: "a program's open files cannot be read",
        }
    }
}

/// The network a thread is in, as the number of the kernel's table of its connections: each network has a table of its
/// own. It can be read of a program that nobody may look into, unlike `/proc/PID/ns/net`. `of` is `PID` or
/// `PID/task/THREAD`.
fn network(of: &str) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let table = std::fs::metadata(format!("/proc/{of}/net/tcp")).ok()?;
    Some(table.ino())
}

/// Is this process in another network than `network`, with every thread? No when that cannot be told.
fn elsewhere(pid: u32, than: u64) -> bool {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return false;
    };
    let mut any = false;
    for task in tasks {
        let Ok(task) = task else { return false };
        let thread = format!("{pid}/task/{}", task.file_name().to_string_lossy());
        if network(&thread).is_none_or(|its| its == than) {
            return false;
        }
        any = true;
    }
    any
}

/// The sockets open in a folder of open files (`/proc/PID/fd`), each with the file's number. None when it is gone.
fn sockets(dir: &str) -> Result<Option<Vec<(u64, String)>>, Unread> {
    let list = match std::fs::read_dir(dir) {
        Ok(list) => list,
        Err(e) if gone(&e) => return Ok(None),
        Err(e) => return Err(Unread::files(&e)),
    };
    let mut out = Vec::new();
    for entry in list {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) if gone(&e) => return Ok(None),
            Err(e) => return Err(Unread::files(&e)),
        };
        match std::fs::read_link(entry.path()) {
            Ok(to) => {
                let inode = to
                    .to_str()
                    .and_then(|t| t.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok());
                if let Some(inode) = inode {
                    out.push((inode, entry.file_name().to_string_lossy().into_owned()));
                }
            }
            Err(e) if gone(&e) => {}
            Err(e) => return Err(Unread::files(&e)),
        }
    }
    Ok(Some(out))
}

/// Does this process have the socket open, in any of its threads (one can have open files of its own)?
fn has_open(pid: u32, inode: u64) -> Result<bool, Unread> {
    let tasks = match std::fs::read_dir(format!("/proc/{pid}/task")) {
        Ok(tasks) => tasks,
        Err(e) if gone(&e) => return Ok(false),
        Err(_) => {
            return Err(Unread {
                closed: false,
                why: "a program's threads cannot be read",
            })
        }
    };
    for task in tasks.flatten() {
        let dir = format!("/proc/{pid}/task/{}/fd", task.file_name().to_string_lossy());
        if sockets(&dir)?.is_some_and(|all| all.iter().any(|(i, _)| *i == inode)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A connection of the kernel's table that is up: its own port, the other end's, and its socket. Both ends on
/// 127.0.0.1, also as a program with an IPv6 socket has it.
fn connections(text: &str) -> Vec<(u16, u16, u64)> {
    let port = |end: &str| {
        let (address, port) = end.split_once(':')?;
        ["0100007F", "0000000000000000FFFF00000100007F"]
            .contains(&address)
            .then(|| u16::from_str_radix(port, 16).ok())?
    };
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            let up = *f.get(3)? == "01";
            up.then_some((port(f[1])?, port(f[2])?, f.get(9)?.parse().ok()?))
        })
        .collect()
}

/// The first words a process was started with.
fn words(pid: u32) -> Vec<String> {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|all| {
            all.split(|b| *b == 0)
                .take(8)
                .filter(|w| !w.is_empty())
                .map(|w| String::from_utf8_lossy(w).chars().take(200).collect())
                .collect()
        })
        .unwrap_or_default()
}

/// What a process is, for the person: its program, the words it was started with, and what started it.
fn who(pid: u32, agent: u32, place: &str) -> Box<Stranger> {
    let (mut between, mut at) = (Vec::new(), pid);
    let between = loop {
        match stat(at) {
            Some((parent, _)) if parent == agent => break Some(between),
            Some((parent, _)) if parent > 1 && between.len() < 16 => {
                between.push(words(parent));
                at = parent;
            }
            _ => break None,
        }
    };
    Box::new(Stranger {
        place: place.to_string(),
        program: std::fs::read_link(format!("/proc/{pid}/exe"))
            .map(|p| p.to_string_lossy().chars().take(400).collect())
            .unwrap_or_default(),
        words: words(pid),
        between,
    })
}

/// The program that speaks in the place of `agent`, which only started it: it has the very pipes `agent` was given as
/// its input and its output. A command or a tool program gets pipes of its own. `place` stays empty.
pub fn launched_by(agent: u32) -> Option<Stranger> {
    let end = |pid: u32, n: u32| {
        let to = std::fs::read_link(format!("/proc/{pid}/fd/{n}")).ok()?;
        to.to_str()?.starts_with("pipe:").then_some(to)
    };
    let own = (end(agent, 0)?, end(agent, 1)?);
    below(agent)?
        .into_iter()
        .filter(|pid| *pid != agent && !copy_of(*pid, agent))
        .find(|pid| end(*pid, 0).as_ref() == Some(&own.0) && end(*pid, 1).as_ref() == Some(&own.1))
        .map(|pid| *who(pid, agent, ""))
}

/// The process at the other end of a connection to the relay socket, as the kernel wrote it down when it connected.
fn peer(conn: &UnixStream) -> Option<u32> {
    let peer = rustix::net::sockopt::socket_peercred(conn).ok()?;
    u32::try_from(peer.pid.as_raw_nonzero().get()).ok()
}

impl Checked {
    pub(super) fn new(open: Vec<(String, u16)>) -> Checked {
        Checked {
            open,
            runs: Mutex::new(Vec::new()),
            strangers: Mutex::new(Vec::new()),
            agent_passed: AtomicBool::new(false),
        }
    }

    /// Was the agent program that runs now given a tunnel itself?
    pub(super) fn agent_passed(&self) -> bool {
        self.agent_passed.load(Ordering::Relaxed)
    }

    /// The program that speaks in the agent program's place, when that is only a launcher ([`launched_by`]).
    pub(super) fn launched(&self) -> Option<Stranger> {
        let agent = lock(&self.runs).last().map(|r| r.agent)?;
        alive(&agent).then(|| launched_by(agent.pid)).flatten()
    }

    /// Is the place open to any program of the sandbox?
    pub(super) fn is_open(&self, host: &str, port: u16) -> bool {
        self.open.iter().any(|(h, p)| h == host && *p == port)
    }

    pub(super) fn strangers(&self) -> Vec<Stranger> {
        lock(&self.strangers).clone()
    }

    pub(super) fn remember(&self, no: &No) {
        if let No::Other(who) | No::Copy(who) = no {
            let mut all = lock(&self.strangers);
            if all.len() < MAX_STRANGERS && !all.contains(who) {
                all.push((**who).clone());
            }
        }
    }

    /// Take what a sandbox's start script says ([`HELLO`]), before its program begins.
    pub(super) fn hello(&self, conn: &UnixStream, line: &str) -> Result<(), String> {
        let mut words = line.split(' ').skip(1).map(str::parse::<u32>);
        let (Some(Ok(one)), Some(Ok(two)), None) = (words.next(), words.next(), words.next())
        else {
            return Err("it is not two numbers".into());
        };
        // Up from who says it: the sandbox's first process, and the one below it, which becomes the program.
        let mut at = peer(conn).ok_or("its process is not known")?;
        let mut agent = at;
        loop {
            let numbers = numbers(at).ok_or("its process is gone")?;
            if numbers.len() != 2 {
                return Err("it does not come from the sandbox itself".into());
            }
            if numbers[1] == 1 {
                break;
            }
            agent = at;
            at = stat(at).ok_or("its process is gone")?.0;
        }
        let first = id(at).ok_or("the sandbox is gone")?;
        // The sandbox is one this program started: this program is above it.
        let mut above = at;
        while above != std::process::id() {
            above = match stat(above) {
                Some((parent, _)) if parent > 1 || parent == std::process::id() => parent,
                _ => return Err("the sandbox is not one Workroom started".into()),
            };
        }
        let mut bridges = Vec::new();
        for pid in below(at).ok_or("the system's processes cannot be read")? {
            let is_bridge = stat(pid).is_some_and(|(parent, _)| parent == agent)
                && numbers(pid)
                    .is_some_and(|n| n.len() == 2 && n[1] != 0 && [one, two].contains(&n[1]));
            if is_bridge {
                bridges.extend(id(pid));
            }
        }
        if bridges.len() != 1 + usize::from(two != 0) {
            return Err("the bridge is not among its processes".into());
        }
        // What the check itself will need is looked at now, so that a machine where it cannot be read says so at
        // the start and not at the first connection.
        sockets(&format!("/proc/{agent}/fd")).map_err(|unread| unread.why)?;
        let network = network(&agent.to_string()).ok_or("its network cannot be told")?;
        let agent = id(agent).ok_or("the sandbox is gone")?;
        let mut runs = lock(&self.runs);
        runs.retain(|r| alive(&r.first));
        if runs.iter().any(|r| r.first == first) {
            return Err("this sandbox has said it before".into());
        }
        runs.push(Run {
            first,
            agent,
            network,
            bridges,
        });
        // What was seen of a program before this one says nothing of it.
        lock(&self.strangers).clear();
        self.agent_passed.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// Is this connection to the relay socket the agent program's own? `place` is what it asks for, for the words.
    pub(super) fn is_agents(&self, conn: &UnixStream, place: &str) -> Result<(), No> {
        let until = std::time::Instant::now() + BEGINS;
        loop {
            match self.look(conn, place) {
                Err(No::Copy(_) | No::NotYet(_)) if std::time::Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(no) => return Err(no),
                Ok(()) => {
                    self.agent_passed.store(true, Ordering::Relaxed);
                    return Ok(());
                }
            }
        }
    }

    /// Was the program that leads to `pid` started before a connection made at `opened`? Up from `pid`, it is the last
    /// one below the agent program, or below the sandbox's first process, which takes in what lost its parent: all
    /// below it has only what it had. The system counts in hundredths of a second; the same one is not before.
    fn older(pid: u32, agent: &Id, first: &Id, opened: u64) -> Option<bool> {
        let mut at = pid;
        for _ in 0..64 {
            let (parent, started) = stat(at)?;
            if parent == agent.pid || parent == first.pid {
                return Some(started < opened);
            }
            at = parent;
        }
        None
    }

    /// One look for [`Checked::is_agents`].
    fn look(&self, conn: &UnixStream, place: &str) -> Result<(), No> {
        let Some(by) = peer(conn) else {
            return unknown("the process at its other end is not known");
        };
        // The bridge makes this process once the connection is there.
        let Some((made_by, opened)) = stat(by) else {
            return unknown("the process at its other end is gone");
        };
        let found = lock(&self.runs).iter().find_map(|r| {
            let bridge = r.bridges.iter().find(|b| b.pid == made_by)?;
            Some((r.first, r.agent, r.network, *bridge))
        });
        let Some((first, agent, network, bridge)) = found else {
            // Not by the bridge: something went to the relay socket itself. The agent program never does.
            return Err(No::Other(who(by, 0, place)));
        };
        if !alive(&first) || !alive(&agent) || !alive(&bridge) {
            return unknown("the agent program has ended");
        }
        let cannot = |unread: Unread| No::Unknown(unread.why.into());
        let mine = sockets(&format!("/proc/{by}/fd"))
            .map_err(cannot)?
            .unwrap_or_default();
        let table = |name: &str| std::fs::read_to_string(format!("/proc/{by}/net/{name}"));
        let Ok(v4) = table("tcp") else {
            return unknown("the sandbox's connections cannot be read");
        };
        // A machine without IPv6 has no second table.
        let v6 = table("tcp6").unwrap_or_default();
        let near = connections(&v4)
            .into_iter()
            .find(|(own, _, inode)| PORTS.contains(own) && mine.iter().any(|(i, _)| i == inode));
        // The table is read in pieces: a line can be missed or come twice while other connections come and go.
        let over = || No::NotYet("the connection is over".into());
        let (own, theirs, _) = near.ok_or_else(over)?;
        let ends: HashSet<u64> = connections(&v4)
            .into_iter()
            .chain(connections(&v6))
            .filter(|(p, other, inode)| *p == theirs && *other == own && *inode != 0)
            .map(|(_, _, inode)| inode)
            .collect();
        let mut ends = ends.into_iter();
        let (Some(end), None) = (ends.next(), ends.next()) else {
            return Err(over());
        };
        let Some(all) = below(first.pid) else {
            return unknown("the system's processes cannot be read");
        };
        let named = |pid: u32, why: &str| {
            let name = std::fs::read_to_string(format!("/proc/{pid}/comm"));
            format!("{}: {why}", name.unwrap_or_default().trim())
        };
        let (mut copy, mut closed) = (None, Vec::new());
        for pid in all {
            // Read before its files: a copy that has begun its program by then no longer has the connection.
            let is_copy = copy_of(pid, agent.pid);
            let has = pid != agent.pid
                && match has_open(pid, end) {
                    Ok(has) => has,
                    Err(unread) if unread.closed && elsewhere(pid, network) => {
                        closed.push(pid);
                        false
                    }
                    Err(unread) => return Err(No::NotYet(named(pid, unread.why))),
                };
            if has && !is_copy {
                return Err(No::Other(who(pid, agent.pid, place)));
            }
            if has {
                copy = Some(pid);
            }
        }
        // Programs in another network that could not be looked into: again, now that none of them only begins.
        if !closed.is_empty() {
            std::thread::sleep(SETTLES);
        }
        for pid in closed {
            match has_open(pid, end) {
                Ok(false) => {}
                Ok(true) => return Err(No::Other(who(pid, agent.pid, place))),
                Err(unread) if unread.closed && elsewhere(pid, network) => {
                    match Checked::older(pid, &agent, &first, opened) {
                        Some(true) => {}
                        // Waiting changes nothing of this: said at once, so that the agent program can connect anew.
                        Some(false) => {
                            return unknown(named(
                                pid,
                                "its open files cannot be read, and it began after the connection",
                            ))
                        }
                        None => return Err(No::NotYet(named(pid, unread.why))),
                    }
                }
                Err(unread) => return Err(No::NotYet(named(pid, unread.why))),
            }
        }
        if let Some(pid) = copy {
            return Err(No::Copy(who(pid, agent.pid, place)));
        }
        let dir = format!("/proc/{}/fd", agent.pid);
        let held: Vec<String> = sockets(&dir)
            .map_err(cannot)?
            .unwrap_or_default()
            .into_iter()
            .filter(|(inode, _)| *inode == end)
            .map(|(_, file)| file)
            .collect();
        if held.is_empty() {
            return unknown("no program of the sandbox has it open");
        }
        for file in held {
            let flags = std::fs::read_to_string(format!("/proc/{}/fdinfo/{file}", agent.pid))
                .ok()
                .and_then(|text| {
                    let line = text.lines().find_map(|l| l.strip_prefix("flags:"))?;
                    u32::from_str_radix(line.trim(), 8).ok()
                });
            match flags {
                Some(flags) if flags & CLOSED_ON_EXEC != 0 => {}
                Some(_) => return unknown("a command the agent program starts would have it too"),
                None => return unknown("the connection is over"),
            }
        }
        // Still the same three, now that all was read: none of the numbers was another process's meanwhile.
        if !alive(&agent) || !alive(&bridge) || stat(by).is_none_or(|(p, _)| p != bridge.pid) {
            return unknown("the agent program has ended");
        }
        Ok(())
    }
}

/// Pass bytes both ways, as [`join`] does, for a connection that must be the agent program's own: its first bytes
/// are sent on only once it was looked at again with them here. What the far side says first goes to the program
/// meanwhile; nothing of the program's goes out before.
pub(super) fn join_checked(
    conn: UnixStream,
    far: TcpStream,
    checked: &Checked,
    place: &str,
    counts: &Counts,
) {
    let (Ok(conn_down), Ok(far_down)) = (conn.try_clone(), far.try_clone()) else {
        return;
    };
    let down = std::thread::spawn(move || {
        pump(&far_down, &conn_down);
        let _ = conn_down.shutdown(Shutdown::Write);
    });
    let mut first = [0u8; 16384];
    if let Ok(n @ 1..) = (&conn).read(&mut first) {
        match checked.is_agents(&conn, place) {
            Ok(()) => {
                if (&far).write_all(&first[..n]).is_ok() {
                    pump(&conn, &far);
                }
            }
            Err(no) => {
                checked.remember(&no);
                count(counts, place, false);
                let _ = (far.shutdown(Shutdown::Both), conn.shutdown(Shutdown::Both));
            }
        }
    }
    let _ = far.shutdown(Shutdown::Write);
    let _ = down.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_table_is_read_for_connections_that_are_up_on_this_machine() {
        let text = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
            0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 11 1\n\
            1: 0100007F:1F90 0100007F:C000 01 00000000:00000000 00:00000000 00000000  1000        0 12 1\n\
            2: 0100007F:C000 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 13 1\n\
            3: 0100007F:C001 0100007F:1F90 06 00000000:00000000 03:00000000 00000000     0        0 0 3\n\
            4: 0200007F:C002 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 14 1\n\
            5: 0000000000000000FFFF00000100007F:C003 0000000000000000FFFF00000100007F:1F90 01 0:0 0:0 0 1000 0 15 1\n";
        assert_eq!(
            connections(text),
            [(8080, 49152, 12), (49152, 8080, 13), (49155, 8080, 15)]
        );
    }

    #[test]
    fn a_process_is_known_by_its_start_too() {
        let me = id(std::process::id()).expect("this process");
        assert!(alive(&me));
        // Another process that the system gave the same number later has another start.
        assert!(!alive(&Id {
            started: me.started + 1,
            ..me
        }));
    }

    #[test]
    fn a_connection_from_no_sandbox_is_refused_and_so_is_its_word() {
        let (one, _two) = UnixStream::pair().expect("a pair");
        let checked = Checked::new(vec![]);
        assert!(matches!(
            checked.is_agents(&one, "a.example:443"),
            Err(No::Other(_))
        ));
        assert!(checked.hello(&one, "WORKROOM-BRIDGE 3 4").is_err());
        assert!(checked.hello(&one, "WORKROOM-BRIDGE x").is_err());
        assert!(lock(&checked.runs).is_empty());
    }

    #[test]
    fn the_refusal_names_the_program_and_the_setting() {
        let no = No::Other(Box::new(Stranger {
            place: "a.example:443".into(),
            program: "/usr/bin/curl".into(),
            words: vec!["curl".into()],
            between: Some(vec![]),
        }));
        let said = no.said("a.example:443");
        assert!(said.contains("/usr/bin/curl") && said.contains("agent.commands_egress"));
    }
}
