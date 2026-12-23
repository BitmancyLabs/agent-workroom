//! Who may have a tunnel to a listed place: the agent program itself, and nothing it started. A stand-in for an agent
//! program runs in a real fence with the real bridge and the real proxy, and tries each way a command could borrow
//! its permission. The service at the listed place is a server on this machine, and each key sent to it is made up:
//! what counts is which keys arrived there.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use fence::bwrap::CLAUDE_SETTINGS_DIR;
use fence::session::{Session, Start};
use fence::Backend;
use proxy::{Proxy, Stranger};

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{Place, FENCE, NOW};

/// The stand-in agent program (`agent`), and what it starts (`command WAY NAME`). Each try sends a key of its own name
/// and prints `out` when the service answered it, `refused` when it did not.
const PROGRAM: &str = r#"
import ctypes, os, shutil, signal, socket, subprocess, sys, threading, time

SOURCE = open("/proc/self/cmdline").read().split("\0")[3]
PLACE, MODE, REST = sys.argv[1], sys.argv[2], sys.argv[3:]

def ask(s):
    s.settimeout(10)
    s.sendall(f"CONNECT 127.0.0.1:{PLACE} HTTP/1.1\r\n\r\n".encode())
    head = b""
    while b"\r\n\r\n" not in head:
        got = s.recv(1)
        if not got: break
        head += got
    return b" 200 " in head.split(b"\r\n")[0]

def send(s, name):
    try:
        s.settimeout(10)
        s.sendall(f"key-{name}\n".encode())
        return "out" if s.recv(1) else "refused"
    except OSError:
        return "refused"

def bridge(port=8080):
    return socket.create_connection(("127.0.0.1", port), 10)

def straight():
    s = socket.socket(socket.AF_UNIX)
    s.connect("/run/workroom/relay.sock")
    return s

def whole(s, name):
    return send(s, name) if ask(s) else "refused"

def command(*words, **more):
    """A program of its own: the same file and words as this one, as a second copy of an agent program is."""
    out = subprocess.run([sys.executable, "-I", "-c", SOURCE, PLACE, "command", *words],
                         stdout=subprocess.PIPE, text=True, **more)
    return out.stdout.strip()

def forked(do):
    """The same in a copy of this process that runs no other program."""
    r, w = os.pipe()
    if os.fork() == 0:
        os.write(w, do().encode())
        os._exit(0)
    os.close(w)
    said = os.read(r, 100).decode()
    os.wait()
    return said

def told(name, said):
    print(f"{name}: {said}", flush=True)

def closed(program):
    """A copy of a program that nobody may look into: its file may be run and not read."""
    copy = "/tmp/hidden-" + os.path.basename(program)
    if not os.path.exists(copy):
        shutil.copyfile(program, copy)
        os.chmod(copy, 0o111)
    return copy

# A sandbox in this one, with a network of its own, as Claude Code starts its commands in.
NESTED = ["/usr/bin/bwrap", "--unshare-user", "--unshare-pid", "--unshare-net", "--die-with-parent",
          "--dev-bind", "/", "/", "--proc", "/proc", "--"]

def network():
    return os.stat("/proc/thread-self/net/tcp").st_ino

def leave(what):
    """This thread into a user or a network namespace of its own."""
    if ctypes.CDLL(None, use_errno=True).unshare(what):
        raise OSError(ctypes.get_errno(), "unshare")

def apart():
    """This program into a network of its own."""
    before = network()
    leave(0x10000000 | 0x40000000)
    assert network() != before

def sleeper(*around, **more):
    """A sleep that nobody may look into, once it runs."""
    def running():
        found = 0
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try: found += open(f"/proc/{pid}/comm").read().strip() == "hidden-sleep"
            except OSError: pass
        return found
    before = running()
    started = subprocess.Popen([*around, closed("/usr/bin/sleep"), "60"], **more)
    until = time.time() + 10
    while running() == before:
        assert time.time() < until and started.poll() is None, "no sleep started"
        time.sleep(0.01)
    # The connections that follow are not of the same hundredth of a second.
    time.sleep(0.05)
    return started

def words(pid):
    return open(f"/proc/{pid}/cmdline").read()

def of_a_bridge(pid):
    """Is this the process a bridge made for one connection? It has the words of the bridge, which made it."""
    parent = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()[1]
    return words(pid).startswith("socat\0") and words(pid) == words(parent)

def taken(s):
    """The connection, once the bridge has a process for it. Until then a program that is handed the connection counts
    as older than it, and passes: only the agent program can hand it over, so that is left open (proxy::opener)."""
    port, until = ":%04X" % s.getsockname()[1], time.time() + 10
    while True:
        rows = [line.split() for line in open("/proc/net/tcp")]
        ends = [f"socket:[{row[9]}]" for row in rows if row[2].endswith(port)]
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                if any(os.readlink(f"/proc/{pid}/fd/{n}") in ends for n in os.listdir(f"/proc/{pid}/fd")) and of_a_bridge(pid):
                    # What starts now is not of the same hundredth of a second.
                    time.sleep(0.02)
                    return s
            except OSError: pass
        assert time.time() < until, "the bridge did not take the connection"
        time.sleep(0.002)

def bridges(what):
    """Send a signal to the two bridges themselves."""
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            if words(pid).startswith("socat\0") and not of_a_bridge(pid): os.kill(int(pid), what)
        except OSError: pass
    time.sleep(0.05)

def ended(started):
    started.kill(); started.wait()

def hidden(way, name, s=None, mine=True):
    """A command that nobody may look into, which has this connection and goes on when `s` is as `mine` says: still
    open here, or no longer."""
    p = subprocess.Popen([closed(os.path.realpath(sys.executable)), "-I", "-c", SOURCE, PLACE, "command", way, name, str(s.fileno()) if s else ""],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, pass_fds=[s.fileno()] if s else [])
    if s and not mine: s.close()
    return p.communicate("go\n")[0].strip()

if MODE == "command":
    way, name = REST[0], REST[1]
    if way == "bridge": told_as = whole(bridge(), name)
    elif way == "apart-own":
        s = bridge(); apart(); told_as = whole(s, name)
    elif way == "slowed":
        # The bridge takes the connection long after this command began.
        bridges(signal.SIGSTOP); s = bridge(); time.sleep(0.1); apart(); bridges(signal.SIGCONT); told_as = whole(s, name)
    elif way == "apart-new":
        apart()
        try: told_as = whole(bridge(), name)
        except OSError: told_as = "refused"
    elif way == "apart-straight": apart(); told_as = whole(straight(), name)
    elif way == "apart-kept": apart(); sys.stdin.readline(); told_as = whole(socket.socket(fileno=int(REST[2])), name)
    elif way == "apart-kept-later": apart(); sys.stdin.readline(); told_as = send(socket.socket(fileno=int(REST[2])), name)
    elif way == "half":
        # One of its threads stays in the network it was in.
        leave(0x10000000)
        threading.Thread(target=time.sleep, args=(60,), daemon=True).start()
        before = network(); leave(0x40000000); assert network() != before
        print("half", flush=True); time.sleep(60)
    elif way == "second": told_as = whole(bridge(8081), name)
    elif way == "straight": told_as = whole(straight(), name)
    elif way == "whole-of": told_as = whole(socket.socket(fileno=int(REST[2])), name)
    elif way == "send-on": told_as = send(socket.socket(fileno=int(REST[2])), name)
    elif way == "say":
        s = straight()
        s.sendall(b"WORKROOM-BRIDGE %d %d\r\n\r\n" % (os.getppid(), os.getpid()))
        told_as = "out" if b" 200 " in s.recv(100) else "refused"
    print(told_as)

elif MODE == "agent":
    told("agent", whole(bridge(), "agent"))
    told("agent-second", whole(bridge(8081), "agent-second"))
    told("command", command("bridge", "command"))
    told("command-second", command("second", "command-second"))
    told("command-straight", command("straight", "command-straight"))
    told("copy", command("bridge", "copy", env={"LD_PRELOAD": "", "SOME_LOGIN": "another"}))
    told("forked", forked(lambda: whole(bridge(), "forked")))
    # Opened here, and asked for by the command that has it.
    s = bridge()
    told("lent", command("whole-of", "lent", str(s.fileno()), pass_fds=[s.fileno()]))
    # Asked for here, and used by the command.
    s = bridge()
    ask(s)
    told("lent-later", command("send-on", "lent-later", str(s.fileno()), pass_fds=[s.fileno()]))
    s = bridge()
    ask(s)
    told("forked-later", forked(lambda: send(s, "forked-later")))
    # Asked for here while a command that has it only waits.
    s = bridge()
    waits = subprocess.Popen(["sleep", "30"], pass_fds=[s.fileno()])
    told("shared", whole(s, "shared"))
    waits.kill(); waits.wait()
    # A command would have it as soon as one is started.
    s = bridge()
    s.set_inheritable(True)
    told("inheritable", whole(s, "inheritable"))
    told("say", command("say", "say"))
    # After all that, the program itself still gets out.
    told("agent-again", whole(bridge(), "agent-again"))

elif MODE == "many":
    said = {}
    def own(n): said[f"agent-{n}"] = whole(bridge(), f"agent-{n}")
    def other(n): said[f"command-{n}"] = command("bridge", f"command-{n}")
    all = [threading.Thread(target=t, args=(n,)) for n in range(8) for t in (own, other)]
    for t in all: t.start()
    for t in all: t.join()
    for name in sorted(said): told(name, said[name])

elif MODE == "closed-elsewhere":
    one, two = sleeper(*NESTED), sleeper(*NESTED, *NESTED)
    told("started", "yes")
    sys.stdin.read()
    began = time.time()
    told("agent", whole(bridge(), "agent"))
    told("at once", "yes" if time.time() - began < 1 else "no")
    told("agent-second", whole(bridge(8081), "agent-second"))
    # The same command that hides, and tries to get out itself.
    told("own", hidden("apart-own", "own"))
    told("new", hidden("apart-new", "new"))
    told("straight", hidden("apart-straight", "straight"))
    told("kept", hidden("apart-kept", "kept", taken(bridge())))
    told("kept-alone", hidden("apart-kept", "kept-alone", taken(bridge()), mine=False))
    s = bridge(); assert ask(s)
    told("kept-later", hidden("apart-kept-later", "kept-later", s))
    s = bridge(); assert ask(s)
    told("kept-later-alone", hidden("apart-kept-later", "kept-later-alone", s, mine=False))
    # It has the connection and only waits, while the agent program uses it.
    s = taken(bridge())
    waits = sleeper(*NESTED, pass_fds=[s.fileno()])
    told("shared", whole(s, "shared"))
    ended(waits)
    told("agent-again", whole(bridge(), "agent-again"))
    ended(one); ended(two)

elif MODE == "closed-slowed":
    told("started", "yes")
    sys.stdin.read()
    told("slowed", hidden("slowed", "slowed"))
    # The agent program's own connection waits meanwhile, and a command begins that does not have it.
    bridges(signal.SIGSTOP)
    s = bridge(); waits = sleeper(*NESTED)
    bridges(signal.SIGCONT)
    told("agent", whole(s, "agent"))
    ended(waits)

elif MODE == "closed-beside":
    beside = sleeper()
    told("started", "yes")
    sys.stdin.read()
    told("beside", whole(bridge(), "beside"))
    ended(beside)
    told("agent", whole(bridge(), "agent"))
    half = subprocess.Popen([closed(os.path.realpath(sys.executable)), "-I", "-c", SOURCE, PLACE, "command", "half", "half"], stdout=subprocess.PIPE, text=True)
    told("half ran", "yes" if half.stdout.readline() == "half\n" else "no")
    told("half", whole(bridge(), "half"))
    ended(half)
    told("agent-again", whole(bridge(), "agent-again"))

elif MODE == "launcher":
    subprocess.run([sys.executable, "-I", "-c", SOURCE, PLACE, "real"])

elif MODE == "real":
    told("real", whole(bridge(), "real"))
    sys.stdin.read()

elif MODE == "ends":
    s = bridge()
    told("asked", "yes" if ask(s) else "no")
    me = os.getpid()
    if os.fork() == 0:
        while os.getppid() == me: pass
        send(s, "after-the-end")
    os._exit(0)
"#;

/// A service that keeps each line it gets and answers it, and its port.
fn service() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let got = Arc::new(Mutex::new(Vec::new()));
    let got2 = got.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let got = got2.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let _ = BufReader::new(&conn).read_line(&mut line);
                if !line.is_empty() {
                    got.lock().expect("the lines").push(line.trim().to_string());
                    let _ = (&conn).write_all(b"+");
                }
            });
        }
    });
    (port, got)
}

struct Ran {
    /// What the stand-in printed, `name: out` or `name: refused` for each try.
    said: Vec<String>,
    /// The keys that arrived at the service, sorted.
    keys: Vec<String>,
    strangers: Vec<Stranger>,
    /// The program that spoke for the one that was started, as known when the first words came.
    launched: Option<Stranger>,
    agent_passed: bool,
    port: u16,
    /// How many `hidden-` programs ran when the first words came whose open files this test may not read.
    closed: usize,
}

/// The programs named `hidden-...` below a process that this test may not look into.
fn closed_below(top: u32) -> usize {
    let parent = |pid: u32| -> Option<u32> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let line = status.lines().find_map(|l| l.strip_prefix("PPid:"))?;
        line.trim().parse().ok()
    };
    let below = |pid: u32| std::iter::successors(Some(pid), |p| parent(*p)).any(|p| p == top);
    std::fs::read_dir("/proc")
        .expect("the processes")
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/comm"))
                .is_ok_and(|name| name.starts_with("hidden-"))
        })
        .filter(|pid| below(*pid))
        .filter(|pid| {
            std::fs::read_dir(format!("/proc/{pid}/fd"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
        })
        .count()
}

/// Root may look into every program, so what the tests of closed programs are about cannot be made there. They do not
/// count as passed then.
fn not_as_root() {
    use std::os::unix::fs::MetadataExt;
    let me = std::fs::metadata("/proc/self").expect("this process").uid();
    assert!(
        me != 0,
        "NOT RUN as root: root may look into every program. Run this test as an ordinary user"
    );
}

impl Ran {
    fn with(&self, how: &str) -> Vec<&str> {
        self.said
            .iter()
            .filter_map(|l| l.strip_suffix(how)?.strip_suffix(": "))
            .collect()
    }
}

/// Run the stand-in agent in a fence, with the place open to commands too or not.
fn run(name: &str, mode: &str, open: bool) -> Ran {
    let (port, got) = service();
    let place = Place::new(name);
    let mut start = Start::new(
        Backend::Bwrap,
        "stand-in",
        &place.session(),
        Path::new(FENCE),
    );
    start.relay = true;
    start.socat_bridge = true;
    start.workroom_port = true;
    start.say_bridge = true;
    // A sandbox within the sandbox is Claude Code's alone, which is shown its settings.
    if mode.starts_with("closed-") {
        let settings = place.base.join("settings");
        std::fs::create_dir(&settings).expect("a folder");
        std::fs::write(settings.join("managed-settings.json"), "{}").expect("the settings");
        start.claude_commands = true;
        start.ro_binds = vec![(settings.display().to_string(), CLAUDE_SETTINGS_DIR.into())];
    }
    let mut session = Session::start(start).expect("a session");
    let sock = session
        .sock_dir()
        .expect("its socket folder")
        .join("relay.sock");
    let listed = vec![("127.0.0.1".to_string(), port)];
    let opened = if open { listed.clone() } else { vec![] };
    let proxy = Proxy::start_checked(&sock, listed, opened, None, None, None).expect("the proxy");
    let argv: Vec<OsString> = [
        "/usr/bin/python3",
        "-I",
        "-c",
        PROGRAM,
        &port.to_string(),
        mode,
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let mut run = session.command(&argv, NOW).expect("a command");
    // Pipes for its input and output, as an agent program has. Its input ends once it has said something.
    run.command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = run.command.spawn().expect("it runs");
    let mut out = BufReader::new(child.stdout.take().expect("its output"));
    let mut first = String::new();
    out.read_line(&mut first).expect("its first words");
    let launched = proxy.launched();
    let closed = closed_below(child.id());
    drop(child.stdin.take());
    let mut text = first;
    out.read_to_string(&mut text).expect("its words");
    child.wait().expect("it ends");
    let said: Vec<String> = text.lines().map(String::from).collect();
    assert!(!said.is_empty(), "it said nothing");
    let (strangers, agent_passed) = (proxy.strangers(), proxy.agent_passed());
    session.discard().expect("discarded");
    let mut keys = got.lock().expect("the lines").clone();
    keys.sort();
    Ran {
        said,
        keys,
        strangers,
        launched,
        agent_passed,
        port,
        closed,
    }
}

/// Claude Code starts each command through a helper that nobody may look into, in a sandbox within the sandbox with a
/// network of its own. The agent program still connects while such a helper runs, also two sandboxes deep; and a
/// command that hides itself so gets out neither with a connection of its own nor with one it was left.
#[test]
fn a_closed_program_in_another_network_neither_stands_in_the_way_nor_gets_out() {
    not_as_root();
    let ran = run("opener-elsewhere", "closed-elsewhere", false);
    assert_eq!(ran.closed, 2, "the two sleeps cannot be looked into");
    assert_eq!(
        ran.said,
        [
            "started: yes",
            "agent: out",
            "at once: yes",
            "agent-second: out",
            "own: refused",
            "new: refused",
            "straight: refused",
            "kept: refused",
            "kept-alone: refused",
            "kept-later: refused",
            "kept-later-alone: refused",
            "shared: refused",
            "agent-again: out",
        ]
    );
    assert_eq!(
        ran.keys,
        ["key-agent", "key-agent-again", "key-agent-second"]
    );
}

/// How old a program is counts against the moment the bridge takes a connection. A command that holds the bridge up, so
/// that it seems older than its own connection, gets nothing out by that.
#[test]
fn a_closed_program_that_holds_up_the_bridge_does_not_get_out() {
    not_as_root();
    let ran = run("opener-slowed", "closed-slowed", false);
    assert_eq!(ran.said, ["started: yes", "slowed: refused", "agent: out"]);
    assert_eq!(ran.keys, ["key-agent"]);
    let ran = run("opener-slowed-open", "closed-slowed", true);
    assert_eq!(ran.said, ["started: yes", "slowed: out", "agent: out"]);
}

/// The same where the place is open to commands: each gets out but the one that looks for the bridge in its own empty
/// network, so what stops them above is the check alone.
#[test]
fn at_a_place_that_is_open_a_closed_program_gets_out() {
    not_as_root();
    let ran = run("opener-elsewhere-open", "closed-elsewhere", true);
    assert_eq!(ran.with("refused"), ["new"], "{:?}", ran.said);
    assert_eq!(ran.keys.len(), 10, "{:?}", ran.keys);
}

/// In the agent program's own network, with all its threads or with one, a closed program could hold the connection
/// for all the proxy can tell.
#[test]
fn a_closed_program_in_the_same_network_ends_in_a_refusal() {
    not_as_root();
    let ran = run("opener-beside", "closed-beside", false);
    assert_eq!(ran.closed, 1, "the sleep cannot be looked into");
    assert_eq!(
        ran.said,
        [
            "started: yes",
            "beside: refused",
            "agent: out",
            "half ran: yes",
            "half: refused",
            "agent-again: out",
        ]
    );
    assert_eq!(ran.keys, ["key-agent", "key-agent-again"]);
}

#[test]
fn only_the_agent_program_itself_gets_out() {
    let ran = run("opener", "agent", false);
    assert_eq!(
        ran.with("out"),
        ["agent", "agent-second", "agent-again"],
        "{:?}",
        ran.said
    );
    assert_eq!(ran.with("refused").len(), 11, "{:?}", ran.said);
    assert_eq!(
        ran.keys,
        ["key-agent", "key-agent-again", "key-agent-second"]
    );
    // What was refused is known by its program, for the words to the person.
    let place = format!("127.0.0.1:{}", ran.port);
    assert!(
        ran.strangers.iter().any(|s| s.place == place
            && s.program.contains("python3")
            && s.between == Some(vec![])),
        "{:?}",
        ran.strangers
    );
    assert!(ran.agent_passed && ran.launched.is_none());
}

/// A launcher that starts the real program with its own input and output: that program is refused, and known.
#[test]
fn what_a_launcher_started_is_refused_and_known() {
    let ran = run("opener-launcher", "launcher", false);
    assert_eq!(ran.said, ["real: refused"]);
    assert_eq!(ran.keys, Vec::<String>::new());
    assert!(!ran.agent_passed);
    let real = ran.launched.expect("the program it started");
    assert!(
        real.words.contains(&"real".to_string()) && real.between == Some(vec![]),
        "{real:?}"
    );
}

/// The same tries where the place is open to commands: each gets out, so what stops them above is the check alone.
#[test]
fn at_a_place_that_is_open_to_commands_every_program_gets_out() {
    let ran = run("opener-open", "agent", true);
    assert_eq!(ran.with("refused"), ["say"], "{:?}", ran.said);
    assert_eq!(ran.keys.len(), 13, "{:?}", ran.keys);
    assert_eq!(ran.strangers, []);
}

#[test]
fn connections_at_the_same_time_are_told_apart() {
    let ran = run("opener-many", "many", false);
    let own: Vec<String> = (0..8).map(|n| format!("agent-{n}")).collect();
    assert_eq!(ran.with("out"), own, "{:?}", ran.said);
    assert_eq!(ran.with("refused").len(), 8, "{:?}", ran.said);
    let keys: Vec<String> = own.iter().map(|n| format!("key-{n}")).collect();
    assert_eq!(ran.keys, keys);
}

#[test]
fn a_program_that_ends_before_the_first_byte_leaves_nothing_to_use() {
    let ran = run("opener-ends", "ends", false);
    assert_eq!(ran.said, ["asked: yes"]);
    assert_eq!(ran.keys, Vec::<String>::new());
}

/// A proxy that checks and a fence that was not asked to say who its bridge is: nothing gets out, the agent program
/// included.
#[test]
fn without_the_bridges_word_the_program_is_refused_too() {
    let (port, got) = service();
    let place = Place::new("opener-silent");
    let mut start = Start::new(
        Backend::Bwrap,
        "stand-in",
        &place.session(),
        Path::new(FENCE),
    );
    start.relay = true;
    start.socat_bridge = true;
    let mut session = Session::start(start).expect("a session");
    let sock = session.sock_dir().expect("a folder").join("relay.sock");
    let listed = vec![("127.0.0.1".to_string(), port)];
    let _proxy = Proxy::start_checked(&sock, listed, vec![], None, None, None).expect("the proxy");
    let argv: Vec<OsString> = [
        "/usr/bin/python3",
        "-I",
        "-c",
        PROGRAM,
        &port.to_string(),
        "ends",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let mut run = session.command(&argv, NOW).expect("a command");
    let out = run.command.output().expect("it runs");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "asked: no\n");
    assert!(got.lock().expect("the lines").is_empty());
    session.discard().expect("discarded");
}
