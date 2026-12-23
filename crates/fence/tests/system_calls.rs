//! The list of system calls a sandbox may make (`fence::seccomp`), with real sandboxes: what is refused, what the two
//! openings let through, that nothing starts without the list, and that ordinary work goes on under it.
//!
//! Each refusal has a control: the same try outside the sandbox. Where these tests run in a sandbox that has such a list
//! itself (a check of Workroom's own), the control is refused too and says nothing; the test then says so on standard
//! error, past the test runner's capture, and fails in CI, whose runners are in no sandbox.

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use fence::bwrap::{CLAUDE_SETTINGS_DIR, DEFAULT_BWRAP};
use fence::session::{Session, Start};
use fence::Backend;

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{Place, FENCE, NOW};

const PYTHON: &str = "/usr/bin/python3";

/// One line for each try: the kernel's error, or "done". The calls are given arguments that the kernel refuses in words
/// of its own, so that "Operation not permitted" is the filter's, except the user namespace, which is really made.
const TRIES: &str = r#"
import ctypes, errno, os, platform
libc = ctypes.CDLL(None, use_errno=True)
x86 = platform.machine() == "x86_64"
def tries(name, number, *args):
    pid = os.fork()
    if pid == 0:
        done = libc.syscall(number, *args) != -1
        os._exit(0 if done else ctypes.get_errno())
    code = os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])
    print(name, errno.errorcode[code] if code else "done", flush=True)
tries("namespace", 272 if x86 else 97, 0x10000000)
tries("namespace by clone", 56 if x86 else 220, 0x10000011, 0, 0, 0, 0)
tries("perf_event_open", 298 if x86 else 241, 0, 0, -1, -1, 0)
tries("keyctl", 250 if x86 else 219, 9999)
tries("get_mempolicy", 239 if x86 else 236, 0, 0, 0, 0, 999)
tries("io_uring_setup", 425, 0, 0)
tries("clone3", 435, 0, 0)
"#;

/// One line for each try of a socket that reaches a part of the kernel nothing here uses: whether the list refused it
/// before the kernel saw it ("EPERM"), or it got through to the kernel ("reached", whatever the kernel then said). SCTP,
/// asked for by its protocol and by SOCK_SEQPACKET on an internet family, and the two reuseport BPF-attach options, are
/// refused; ordinary sockets and SO_REUSEPORT, which servers use, get through. The fd for setsockopt need not be good:
/// the list looks at the option, not the socket.
const SOCKET_TRIES: &str = r#"
import ctypes, errno, os, platform
libc = ctypes.CDLL(None, use_errno=True)
x86 = platform.machine() == "x86_64"
SOCKET = 41 if x86 else 198
SOCKETPAIR = 53 if x86 else 199
SETSOCKOPT = 54 if x86 else 208
def tries(name, number, *args):
    pid = os.fork()
    if pid == 0:
        done = libc.syscall(number, *args) != -1
        os._exit(0 if done else ctypes.get_errno())
    code = os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])
    print(name, "EPERM" if code == errno.EPERM else "reached", flush=True)
fd = libc.socket(2, 1, 0)
tries("sctp", SOCKET, 2, 1, 132)
tries("sctp seqpacket", SOCKET, 2, 5, 0)
tries("sctp socketpair", SOCKETPAIR, 2, 1, 132)
tries("reuseport cbpf", SETSOCKOPT, fd, 1, 51, 0, 0)
tries("reuseport ebpf", SETSOCKOPT, fd, 1, 52, 0, 0)
tries("tcp", SOCKET, 2, 1, 0)
tries("udp", SOCKET, 2, 2, 0)
tries("unix seqpacket", SOCKET, 1, 5, 0)
tries("unix socketpair", SOCKETPAIR, 1, 1, 0)
tries("reuseport", SETSOCKOPT, fd, 1, 15, 0, 0)
"#;

const SOCKETS_REFUSED: &str = "sctp EPERM\n\
                               sctp seqpacket EPERM\n\
                               sctp socketpair EPERM\n\
                               reuseport cbpf EPERM\n\
                               reuseport ebpf EPERM\n\
                               tcp reached\n\
                               udp reached\n\
                               unix seqpacket reached\n\
                               unix socketpair reached\n\
                               reuseport reached\n";

#[test]
fn sctp_and_reuseport_bpf_attach_are_refused_while_ordinary_sockets_are_left_alone() {
    let place = Place::new("sockets");
    let mut session = Session::start(start(&place)).expect("a session");
    let (_, said, err) = run(&mut session, &[PYTHON, "-I", "-c", SOCKET_TRIES]);
    assert_eq!(said, SOCKETS_REFUSED, "stderr: {err}");
    // The control: outside the sandbox every try reaches the kernel, so none of the EPERMs above is the kernel's own.
    if in_a_filter() {
        cannot_tell("whether the refused sockets reach the kernel outside: these tests run under such a list");
        return;
    }
    let out = Command::new(PYTHON)
        .args(["-I", "-c", SOCKET_TRIES])
        .output();
    let said = String::from_utf8(out.expect("it runs").stdout).expect("text");
    for line in said.lines() {
        assert!(line.ends_with("reached"), "outside: {said}");
    }
}

/// Say that `what` cannot be told here, past the test runner's capture; in CI that is a failure.
fn cannot_tell(what: &str) {
    let said = format!("CANNOT TELL {what}");
    let _ = writeln!(std::io::stderr(), "{said}");
    assert!(std::env::var_os("CI").is_none(), "{said}");
}

/// Do these tests run under a filter themselves?
fn in_a_filter() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .expect("this process")
        .lines()
        .any(|l| l.starts_with("Seccomp:") && !l.ends_with('0'))
}

fn start(place: &Place) -> Start {
    Start::new(Backend::Bwrap, "claude", &place.session(), Path::new(FENCE))
}

/// Run a program in a sandbox: how it ended, and its two streams.
fn run(session: &mut Session, argv: &[&str]) -> (Option<i32>, String, String) {
    let argv: Vec<OsString> = argv.iter().map(OsString::from).collect();
    let mut run = session.command(&argv, NOW).expect("a command");
    let out = run.command.output().expect("it runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A program at `path`, written by a child so that no file is open for writing when it is run.
fn script(path: &Path, body: &str) {
    let done = Command::new("/bin/sh")
        .args([
            "-c",
            "printf '#!/bin/bash\\n%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"",
            "sh",
        ])
        .arg(path)
        .arg(body)
        .status();
    assert!(done.expect("a shell").success());
}

const REFUSED: &str = "namespace EPERM\n\
                       namespace by clone EPERM\n\
                       perf_event_open EPERM\n\
                       keyctl EPERM\n\
                       get_mempolicy EPERM\n\
                       io_uring_setup EPERM\n\
                       clone3 ENOSYS\n";

#[test]
fn a_sandboxed_program_is_refused_new_namespaces_and_rare_calls_on_any_bubblewrap() {
    let place = Place::new("calls");
    // The system's bubblewrap, and one that has no --disable-userns: the same program, whose help leaves it out.
    let old = place.base.join("bwrap-old");
    script(
        &old,
        &format!(
            "if [ \"$1\" = --help ]; then {DEFAULT_BWRAP} --help 2>&1 | grep -v -e --disable-userns; exit 0; fi\n\
             case \" $* \" in *\" --disable-userns \"*) exit 9;; esac\n\
             exec {DEFAULT_BWRAP} \"$@\""
        ),
    );
    for bwrap in [None, Some(old)] {
        let place = Place::new(if bwrap.is_some() {
            "calls-old"
        } else {
            "calls-own"
        });
        let mut start = start(&place);
        start.bwrap = bwrap;
        let mut session = Session::start(start).expect("a session");
        let (_, said, err) = run(&mut session, &[PYTHON, "-I", "-c", TRIES]);
        assert_eq!(said, REFUSED, "stderr: {err}");
    }
    // The control: outside, each of them gets as far as the call itself.
    let out = Command::new(PYTHON).args(["-I", "-c", TRIES]).output();
    let said = String::from_utf8(out.expect("it runs").stdout).expect("text");
    for line in ["namespace done", "namespace by clone done"] {
        assert!(said.contains(line), "outside: {said}");
    }
    if in_a_filter() {
        cannot_tell("whether the rare calls work outside: these tests run under such a list");
        return;
    }
    for name in ["perf_event_open", "keyctl", "get_mempolicy"] {
        let line = said.lines().find(|l| l.starts_with(name));
        let line = line.expect("its line");
        assert!(!line.ends_with(" EPERM"), "outside: {line}");
    }
}

#[test]
fn the_two_openings_let_a_sandbox_be_made_and_nothing_else_of_the_list() {
    let opened = REFUSED
        .replace("namespace EPERM", "namespace done")
        .replace("by clone EPERM", "by clone done");
    let inner = [
        DEFAULT_BWRAP,
        "--unshare-all",
        "--ro-bind",
        "/",
        "/",
        "--proc",
        "/proc",
        "/bin/echo",
        "inner",
    ];
    for claude in [true, false] {
        let place = Place::new(if claude {
            "opening-claude"
        } else {
            "opening-check"
        });
        let settings = place.base.join("settings");
        std::fs::create_dir(&settings).expect("a folder");
        let mut start = start(&place);
        start.claude_commands = claude;
        start.nested = !claude;
        start.ro_binds = vec![(settings.display().to_string(), CLAUDE_SETTINGS_DIR.into())];
        let mut session = Session::start(start).expect("a session");
        let (_, said, err) = run(&mut session, &[PYTHON, "-I", "-c", TRIES]);
        assert_eq!(said, opened, "claude {claude}, stderr: {err}");
        let (code, said, err) = run(&mut session, &inner);
        assert_eq!((code, said.as_str()), (Some(0), "inner\n"), "{err}");
        // The list goes on holding in the sandbox made there.
        let mut argv = inner[..inner.len() - 2].to_vec();
        argv.extend([PYTHON, "-I", "-c", TRIES]);
        let (_, said, err) = run(&mut session, &argv);
        assert!(
            said.contains("keyctl EPERM") && said.contains("io_uring_setup EPERM"),
            "{said} {err}"
        );
    }
}

/// A whole 32-bit program for this machine's 32-bit side, that ends with 7: `exit(7)` by the 32-bit call table.
fn a_32_bit_program() -> Vec<u8> {
    let (machine, flags, code): (u16, u32, &[u8]) = if cfg!(target_arch = "x86_64") {
        // mov eax, 1; mov ebx, 7; int 0x80
        (3, 0, &[0xB8, 1, 0, 0, 0, 0xBB, 7, 0, 0, 0, 0xCD, 0x80])
    } else {
        // mov r7, #1; mov r0, #7; svc 0
        (
            40,
            0x0500_0000,
            &[1, 0x70, 0xA0, 0xE3, 7, 0, 0xA0, 0xE3, 0, 0, 0, 0xEF],
        )
    };
    const BASE: u32 = 0x10000;
    const HEADERS: u32 = 52 + 32;
    let size = HEADERS + code.len() as u32;
    let mut out = vec![0x7F, b'E', b'L', b'F', 1, 1, 1];
    out.resize(16, 0);
    let half = |out: &mut Vec<u8>, v: u16| out.extend(v.to_le_bytes());
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    half(&mut out, 2);
    half(&mut out, machine);
    for v in [1, BASE + HEADERS, 52, 0, flags] {
        word(&mut out, v);
    }
    for v in [52, 32, 1, 0, 0, 0] {
        half(&mut out, v);
    }
    // One part, read and run: the whole file.
    for v in [1, 0, BASE, BASE, size, size, 5, 0x1000] {
        word(&mut out, v);
    }
    out.extend(code);
    out
}

#[test]
fn a_32_bit_program_is_ended_at_its_first_call() {
    let place = Place::new("calls-32");
    let mut session = Session::start(start(&place)).expect("a session");
    let program = session.work_copy().join("old");
    // Copied by a child, so that it is not open for writing here while another test starts a program.
    let made = place.base.join("old");
    std::fs::write(&made, a_32_bit_program()).expect("a file");
    std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o755)).expect("its mode");
    let copied = Command::new("/bin/cp")
        .arg("-p")
        .args([&made, &program])
        .status();
    assert!(copied.expect("cp").success());
    let outside = Command::new("/bin/sh")
        .args(["-c", "\"$0\"; echo $?"])
        .arg(&program)
        .output()
        .expect("a shell");
    if String::from_utf8_lossy(&outside.stdout) != "7\n" {
        let why = "what becomes of a 32-bit program: this machine, or a list these tests run under, runs none";
        // Many arm64 servers, CI's among them, have a processor with no 32-bit side at all. Every x86-64 one has it.
        if cfg!(target_arch = "aarch64") {
            let _ = writeln!(std::io::stderr(), "CANNOT TELL {why}");
        } else {
            cannot_tell(why);
        }
        return;
    }
    let (_, said, err) = run(&mut session, &["/bin/sh", "-c", "./old; echo $?"]);
    assert_eq!(said, "159\n", "128 and signal 31; stderr: {err}");
}

#[test]
fn nothing_starts_without_the_list() {
    let marker = |place: &Place| place.session().join("work/ran");
    let tries = |bwrap_does: &str, tag: &str| {
        let place = Place::new(tag);
        let bwrap = place.base.join("bwrap");
        script(&bwrap, bwrap_does);
        let mut start = start(&place);
        start.bwrap = Some(bwrap);
        let ended = Session::start(start)
            .and_then(|mut session| {
                let argv = ["/bin/sh", "-c", "echo ran > ran"].map(OsString::from);
                session.command(&argv, NOW)
            })
            .map(|mut run| run.command.output().expect("it runs"));
        (ended, marker(&place).exists())
    };
    // A bubblewrap that cannot take a list is refused before anything runs.
    let (ended, ran) = tries(
        &format!("{DEFAULT_BWRAP} --help 2>&1 | grep -v -e --seccomp"),
        "calls-cannot",
    );
    let why = match ended {
        Ok(out) => String::from_utf8_lossy(&out.stderr).into_owned(),
        Err(e) => e.to_string(),
    };
    assert!(why.contains("does not offer --seccomp") && !ran, "{why}");
    // A list the kernel does not take: the descriptor is given another file's bytes. The last one is the control: the
    // list as it was made, through the same stand-in.
    for (tag, bytes, runs) in [
        ("calls-junk", Some("\\377\\377\\0\\0\\0\\0\\0\\0"), false),
        ("calls-cut", Some("\\0\\0\\0"), false),
        ("calls-control", None, true),
    ] {
        let swap = bytes.map_or(String::new(), |b| {
            format!("printf '{b}' > \"$0.list\"; eval \"exec $n< \\\"\\$0.list\\\"\"")
        });
        let (ended, ran) = tries(
            &format!(
                "if [ \"$1\" = --help ]; then exec {DEFAULT_BWRAP} --help; fi\n\
                 n=; last=; for word in \"$@\"; do [ \"$last\" = --seccomp ] && n=$word; last=$word; done\n\
                 [ -n \"$n\" ] || exit 9\n{swap}\nexec {DEFAULT_BWRAP} \"$@\""
            ),
            tag,
        );
        let out = ended.expect("a session");
        assert_eq!(
            (out.status.success(), ran),
            (runs, runs),
            "{tag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The folder a tool is installed in, as the tool itself says it: what the PATH has may be a small starter for a
/// program that lies elsewhere.
fn installed(tool: &str, asks: &[&str]) -> Option<PathBuf> {
    let out = Command::new(tool).args(asks).output().ok()?;
    let said = String::from_utf8(out.stdout).ok()?;
    let dir = std::fs::canonicalize(said.trim()).ok()?;
    (out.status.success() && dir.join("bin").is_dir() && dir != Path::new("/")).then_some(dir)
}

/// The first program of this name on this process's PATH, by its real path.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .find_map(|dir| std::fs::canonicalize(dir.join(name)).ok())
}

/// The kinds of work an agent does, each in a sandbox like an agent's. A tool that does not start in the same sandbox
/// without the list (this machine does not have it, or it needs a folder the sandbox does not show) is named and left
/// out. One that starts there has to do its work under the list.
#[test]
fn ordinary_work_goes_on() {
    let place = Place::new("ordinary");
    let rust = installed("rustc", &["--print", "sysroot"]);
    let node = installed(
        "node",
        &["-p", "path.dirname(path.dirname(process.execPath))"],
    );
    let go = installed("go", &["env", "GOROOT"]);
    let mut shown: Vec<PathBuf> = [&rust, &node, &go].into_iter().flatten().cloned().collect();
    // As Workroom's own sessions show it: `cc` is a link through it on Debian and Ubuntu.
    shown.push("/etc/alternatives".into());
    shown.retain(|dir| dir.is_dir() && !dir.starts_with("/usr"));
    let binds: Vec<(String, String)> = shown
        .into_iter()
        .map(|dir| dir.display().to_string())
        .map(|dir| (dir.clone(), dir))
        .collect();
    let mut start_one = start(&place);
    start_one.ro_binds = binds.clone();
    let mut session = Session::start(start_one).expect("a session");
    // The same sandbox without the list: a stand-in that leaves `--seccomp N` out and changes nothing else.
    let bare_place = Place::new("ordinary-bare");
    let bare_bwrap = bare_place.base.join("bwrap-bare");
    script(
        &bare_bwrap,
        &format!(
            "words=(); while [ $# -gt 0 ]; do case \"$1\" in --) break;; --seccomp) shift 2;; *) words+=(\"$1\"); shift;; esac; done\n\
             exec {DEFAULT_BWRAP} \"${{words[@]}}\" \"$@\""
        ),
    );
    let mut bare_start = start(&bare_place);
    bare_start.bwrap = Some(bare_bwrap);
    bare_start.ro_binds = binds;
    let mut bare = Session::start(bare_start).expect("a session without the list");
    let filter = ["/bin/grep", "^Seccomp:", "/proc/self/status"];
    let (_, said, err) = run(&mut session, &filter);
    assert_eq!(said, "Seccomp:\t2\n", "under the list: {err}");
    if !in_a_filter() {
        let (_, said, err) = run(&mut bare, &filter);
        assert_eq!(said, "Seccomp:\t0\n", "the control is under no list: {err}");
    }
    let at = |dir: &Option<PathBuf>, name: &str| {
        dir.as_ref()
            .map(|d| d.join("bin").join(name).display().to_string())
    };
    let system = |name: &str| {
        let path = format!("/usr/bin/{name}");
        Path::new(&path).exists().then_some(path)
    };
    // What to run as $0, and what it prints.
    let work: [(&str, Option<String>, &str, &str); 7] = [
        (
            "git",
            system("git"),
            "\"$0\" init -q g && cd g && echo x > a && \"$0\" add a && \
             \"$0\" -c user.name=a -c user.email=a@example.com commit -qm one && \"$0\" log --format=%s",
            "one\n",
        ),
        (
            "Python: threads, processes, a socket, sqlite",
            system("python3"),
            "\"$0\" -I -c 'import multiprocessing as m, socket, sqlite3, subprocess, threading\n\
             t = threading.Thread(target=len, args=(\"\",)); t.start(); t.join()\n\
             s = socket.create_server((\"127.0.0.1\", 0)); c = socket.create_connection(s.getsockname())\n\
             p = m.get_context(\"fork\").Pool(2); n = sum(p.map(abs, [-1, -2])); p.close(); p.join()\n\
             sqlite3.connect(\"t.db\").execute(\"create table t (a)\")\n\
             print(n, subprocess.run([\"/bin/echo\", \"child\"], capture_output=True, text=True).stdout.strip())'",
            "3 child\n",
        ),
        (
            "C, built and run",
            system("gcc"),
            "printf 'int f(int a) { return a + 1; }\\nint main(void) { return f(1); }\\n' > c.c && \
             \"$0\" -g c.c -o c && ./c; echo $?",
            "2\n",
        ),
        (
            "gdb: a break, address randomising turned off",
            system("gdb").filter(|_| system("gcc").is_some()),
            "\"$0\" -nx -q -batch -ex 'break f' -ex run -ex 'print a' ./c 2>&1 | \
             grep -e '^\\$1' -e 'randomization' -e 'not permitted'",
            "$1 = 1\n",
        ),
        (
            "Node: files, a worker, a child, a server",
            at(&node, "node"),
            "\"$0\" -e 'const { Worker } = require(\"worker_threads\"), http = require(\"http\");\n\
             require(\"fs\").promises.readFile(\"c.c\").then(() => new Worker(\"\", { eval: true }).on(\"exit\", () => {\n\
             const s = http.createServer((q, r) => r.end(\"served\")).listen(0, \"127.0.0.1\", () => http.get({ port: s.address().port },\n\
             (r) => r.on(\"data\", (d) => { console.log(String(d), String(require(\"child_process\").execSync(\"echo child\")).trim()); s.close(); process.exit(); })));\n\
             }))'",
            "served child\n",
        ),
        (
            "Rust, built and run",
            at(&rust, "rustc"),
            "echo 'fn main() { std::thread::spawn(|| println!(\"rust\")).join().unwrap() }' > r.rs && \
             \"$0\" r.rs -o r && ./r",
            "rust\n",
        ),
        (
            "Go, built and run",
            at(&go, "go"),
            "mkdir -p go && cd go && printf 'package main\\nfunc main() { c := make(chan int); go func() { c <- 1 }(); <-c; println(\"go\") }\\n' > m.go && \
             GOCACHE=$PWD/cache GOFLAGS=-mod=mod GOTOOLCHAIN=local \"$0\" run m.go 2>&1",
            "go\n",
        ),
    ];
    let mut tried = 0;
    for (what, program, script, wanted) in work {
        let left_out = |why: &str| {
            let _ = writeln!(
                std::io::stderr(),
                "NOT TRIED under the list of system calls, not here: {what} ({why})"
            );
        };
        let Some(program) = program else {
            left_out("not found on this machine");
            continue;
        };
        let version = if what.starts_with("Go") {
            "version"
        } else {
            "--version"
        };
        let (code, _, err) = run(&mut bare, &[&program, version]);
        if code != Some(0) {
            left_out(&format!(
                "{program} does not start in a sandbox without the list either: {}",
                err.trim()
            ));
            continue;
        }
        // Each work is done without the list too, so that a failure says at once whether the list is to blame.
        let without = run(&mut bare, &["/bin/sh", "-c", script, &program]);
        let (_, said, err) = run(&mut session, &["/bin/sh", "-c", script, &program]);
        assert_eq!(said, wanted, "{what}: {err}\nwithout the list: {without:?}");
        tried += 1;
    }
    assert!(tried > 0, "no tool started, so nothing was tried");
}

/// A browser, in a check that may use one: with its own sandbox off (as Playwright starts it), and with it on, which
/// only a check that may make sandboxes has room for.
#[test]
fn a_browser_draws_a_page_with_and_without_its_own_sandbox() {
    let browser = on_path("chromium").filter(|_| Path::new("/etc/fonts").is_dir());
    let Some(browser) = browser else {
        let _ = writeln!(
            std::io::stderr(),
            "NOT TRIED under the list of system calls, not here: a browser"
        );
        return;
    };
    let dir = browser.parent().expect("its folder").display().to_string();
    for own_sandbox in [false, true] {
        let place = Place::new(if own_sandbox {
            "browser-own"
        } else {
            "browser"
        });
        let mut start = start(&place);
        start.nested = own_sandbox;
        start.ro_binds = vec![(dir.clone(), dir.clone())];
        start
            .ro_binds
            .push(("/etc/fonts".into(), "/etc/fonts".into()));
        let mut session = Session::start(start).expect("a session");
        let program = browser.display().to_string();
        let mut argv = vec![
            program.as_str(),
            "--headless",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            "--dump-dom",
        ];
        if !own_sandbox {
            argv.push("--no-sandbox");
        }
        argv.push("data:text/html,<p id=a></p><script>a.textContent=6*7</script>");
        let (_, said, err) = run(&mut session, &argv);
        assert!(
            said.contains("<p id=\"a\">42</p>"),
            "own sandbox {own_sandbox}: {said} {err}"
        );
    }
}
