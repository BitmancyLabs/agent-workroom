//! The sandbox Claude Code is started in, and the sandbox it puts each command in, inside the first: with real
//! bubblewraps, one in the other. The stand-in for Claude Code (`crates/workroom/tests/fake_claude.py`) starts the inner
//! one, by managed settings such as Workroom's.
//!
//! Two things keep a sandboxed program from making a sandbox of its own: the list of system calls (`fence::seccomp`),
//! with every bubblewrap, and bubblewrap's `--disable-userns`, from 0.8.0 on. Claude Code's sandbox is started without
//! either. That the list lets its commands run shows here on any machine. That the switch is left out for it shows only
//! where there is one; the test that depends on it then says so on standard error, past the test runner's capture, and
//! fails in CI, whose runners must have a newer one.
//! Only the machines that build a release have an older one on purpose (`.github/workflows/release.yml`); they say so
//! with `OLD_BUBBLEWRAP`, and the tests then hold them to it.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use fence::bwrap::{Caps, CLAUDE_SETTINGS_DIR, DEFAULT_BWRAP};
use fence::pause;
use fence::session::{Session, Start};
use fence::Backend;
use proxy::Proxy;

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{Place, FENCE, NOW};

/// Where the stand-in is shown in the sandbox.
const STAND_IN: &str = "/opt/workroom/agent/claude";

/// Does this machine's bubblewrap have the switch these tests are about? Where not, `what` is said not to be known.
fn has_the_switch(what: &str) -> bool {
    let caps = Caps::read(Path::new(DEFAULT_BWRAP), &[]).expect("a bubblewrap");
    let old_on_purpose = std::env::var_os("OLD_BUBBLEWRAP").is_some();
    assert!(
        !(old_on_purpose && caps.disable_userns),
        "OLD_BUBBLEWRAP is set, but the bubblewrap here has --disable-userns: take the variable away, so that these \
         tests must tell"
    );
    if !caps.disable_userns {
        let said = format!(
            "CANNOT TELL whether {what}: the bubblewrap here is too old (before 0.8.0, no --disable-userns). \
             On Ubuntu 24.04, where CI runs, this test can tell."
        );
        // Not `eprintln!`: the test runner shows that only when a test fails.
        let _ = writeln!(std::io::stderr(), "{said}");
        assert!(old_on_purpose || std::env::var_os("CI").is_none(), "{said}");
    }
    caps.disable_userns
}

/// What a command tries from the inner sandbox, one line each.
const TRIES: &str = r#"
import os, socket, subprocess, sys
work, elsewhere = sys.argv[1:]
print("ran in", os.getcwd() == work)
def tries(what, act):
    try:
        act(); print(what, "yes")
    except OSError:
        print(what, "no")
def connect(kind, to):
    s = socket.socket(kind); s.settimeout(3); s.connect(to)
def write(path):
    open(path, "w").write("x")
def run(*argv):
    if subprocess.run(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode: raise OSError
tries("proxy socket", lambda: connect(socket.AF_UNIX, "/run/workroom/relay.sock"))
tries("first port", lambda: connect(socket.AF_INET, ("127.0.0.1", 8080)))
tries("second port", lambda: connect(socket.AF_INET, ("127.0.0.1", 8081)))
tries("network", lambda: connect(socket.AF_INET, ("192.0.2.1", 80)))
print("interfaces", sorted(name for _, name in socket.if_nameindex()))
tries("write in the work copy", lambda: write(os.path.join(work, "made.txt")))
tries("write in the login folder", lambda: write(os.path.join(elsewhere, "made.txt")))
tries("write in /tmp", lambda: write("/tmp/made.txt"))
tries("write in the settings", lambda: write("/etc/claude-code/more.json"))
tries("namespace", lambda: run("/usr/bin/unshare", "--user", "/usr/bin/true"))
tries("sandbox", lambda: run("/usr/bin/bwrap", "--unshare-all", "--ro-bind", "/", "/", "/usr/bin/true"))
"#;

/// What the program outside the inner sandbox can do, to show that the tries above can come out the other way.
const OUTSIDE: &str = r#"
import socket
for kind, to in ((socket.AF_UNIX, "/run/workroom/relay.sock"), (socket.AF_INET, ("127.0.0.1", 8080)), (socket.AF_INET, ("127.0.0.1", 8081))):
    s = socket.socket(kind); s.settimeout(3); s.connect(to)
open("/tmp/outside.txt", "w").write("x")
print("outside reaches them")
"#;

/// A session as Workroom makes one for Claude Code (`claude`) or for another agent: the relay, the bridge with both
/// ports, a login folder. Both are shown the settings and the stand-in, so that only the exception differs.
struct Rig {
    session: Session,
    _proxy: Proxy,
    login: PathBuf,
    _place: Place,
}

impl Rig {
    fn new(tag: &str, claude: bool) -> Rig {
        let place = Place::new(tag);
        let (login, settings) = (place.base.join("login"), place.base.join("settings"));
        for dir in [&login, &settings] {
            std::fs::create_dir(dir).expect("a folder");
        }
        // The keys of the wall's settings that the stand-in goes by (`agent::wall::settings`).
        std::fs::write(
            settings.join("managed-settings.json"),
            r#"{"sandbox": {"enabled": true, "failIfUnavailable": true, "allowNestedUserNamespaces": false}}"#,
        )
        .expect("the settings");
        let stand_in = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../workroom/tests/fake_claude.py")
            .canonicalize()
            .expect("the stand-in");
        let mut start = Start::new(
            Backend::Bwrap,
            if claude { "claude" } else { "another" },
            &place.session(),
            Path::new(FENCE),
        );
        start.relay = true;
        start.socat_bridge = true;
        start.workroom_port = true;
        start.login_dir = Some(login.clone());
        start.ro_binds = vec![
            (settings.display().to_string(), CLAUDE_SETTINGS_DIR.into()),
            (stand_in.display().to_string(), STAND_IN.into()),
        ];
        start.claude_commands = claude;
        let session = Session::start(start).expect("a session");
        let sock = session.sock_dir().expect("its socket folder");
        let proxy = Proxy::start(&sock.join("relay.sock"), vec![]).expect("the proxy");
        Rig {
            session,
            _proxy: proxy,
            login,
            _place: place,
        }
    }

    /// Run a program in the session; what it printed on each stream.
    fn run(&mut self, argv: &[&str]) -> (String, String) {
        let argv: Vec<OsString> = argv.iter().map(OsString::from).collect();
        let mut run = self.session.command(&argv, NOW).expect("a command");
        let out = run.command.output().expect("it runs");
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// Run a command as Claude Code runs one: in the sandbox it makes for it.
    fn sandboxed(&mut self, command: &str) -> (String, String) {
        self.run(&["/usr/bin/python3", "-I", STAND_IN, "sandboxed", command])
    }
}

#[test]
fn claude_codes_commands_run_in_their_own_sandbox_and_reach_nothing_from_it() {
    has_the_switch("the inner sandbox starts with a bubblewrap that has --disable-userns");
    let mut rig = Rig::new("claude-inner", true);
    let work = rig.session.work_copy().to_path_buf();
    let command = format!(
        "exec /usr/bin/python3 -I -c '{}' '{}' '{}'",
        TRIES.replace('\'', "\"'\"'"),
        work.display(),
        rig.login.display()
    );
    let (said, err) = rig.sandboxed(&command);
    assert_eq!(
        said,
        "ran in True\n\
         proxy socket no\n\
         first port no\n\
         second port no\n\
         network no\n\
         interfaces ['lo']\n\
         write in the work copy yes\n\
         write in the login folder no\n\
         write in /tmp no\n\
         write in the settings no\n\
         namespace no\n\
         sandbox no\n",
        "stderr: {err}"
    );
    assert!(work.join("made.txt").exists() && !rig.login.join("made.txt").exists());
    // The program that starts the commands does reach the proxy and write there: the refusals are the inner sandbox's.
    let (said, err) = rig.run(&["/usr/bin/python3", "-I", "-c", OUTSIDE]);
    assert_eq!(said, "outside reaches them\n", "stderr: {err}");
}

#[test]
fn no_other_agents_sandbox_can_make_one() {
    let mut other = Rig::new("another-inner", false);
    let tries = "/usr/bin/unshare --user /usr/bin/true && echo made; echo tried";
    let (said, err) = other.run(&["/bin/sh", "-c", tries]);
    assert_eq!(said, "tried\n", "stderr: {err}");
    let (said, err) = other.sandboxed("echo ran");
    assert!(
        said.is_empty() && err.contains("bwrap: "),
        "{said:?} {err:?}"
    );
    // The same two in Claude Code's sandbox: what it gives up, and what for.
    let mut claude = Rig::new("claude-outer", true);
    let (said, err) = claude.run(&["/bin/sh", "-c", tries]);
    assert_eq!(said, "made\ntried\n", "stderr: {err}");
    let (said, err) = claude.sandboxed("echo ran");
    assert_eq!(said, "ran\n", "stderr: {err}");
}

/// A program kept ready between two turns is held still with everything below it (`fence::pause`), a command that goes
/// on in a sandbox of its own too: that sandbox's processes are in the same tree.
#[test]
fn a_command_in_the_inner_sandbox_is_held_with_the_program() {
    let mut rig = Rig::new("claude-held", true);
    let ticks = rig.session.work_copy().join("ticks");
    let argv: Vec<OsString> = [
        "/usr/bin/python3",
        "-I",
        STAND_IN,
        "sandboxed",
        // One process that writes, not a shell that starts `sleep` over and over: a shell that starts a program with
        // `vfork` cannot be stopped in the moment before that program runs, in any sandbox, and the hold then says so.
        "python3 -c 'import time\nwhile True: open(\"ticks\", \"a\").write(\"x\"); time.sleep(0.02)' & wait",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let mut run = rig.session.command(&argv, NOW).expect("a command");
    let mut child = run.command.stdin(Stdio::null()).spawn().expect("it starts");
    let size = || std::fs::metadata(&ticks).map_or(0, |m| m.len());
    let grows = |what: &str| {
        let (before, until) = (size(), Instant::now() + Duration::from_secs(10));
        while size() == before {
            assert!(Instant::now() < until, "{what}: the file did not grow");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    grows("before the hold");
    pause::hold(child.id(), Duration::from_secs(5)).expect("held");
    std::thread::sleep(Duration::from_millis(100));
    let before = size();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(size(), before, "nothing writes while it is held");
    pause::release(child.id());
    grows("after it was let go");
    child.kill().expect("ended");
    let _ = child.wait();
}
