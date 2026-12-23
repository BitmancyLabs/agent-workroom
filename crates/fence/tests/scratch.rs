//! A sandbox's scratch files (`/tmp` and `/var/tmp`) with real fences: on the disk and not in memory, new for each
//! command, seen by no other, and gone at every kind of end. The folders are made under cargo's own place for tests,
//! which is on the disk where `/tmp` may be memory itself.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use fence::session::{Run, Session, Start};
use fence::Backend;

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{sh, FENCE, NOW};

const MB: u64 = 1 << 20;
/// The file system type numbers `stat -f` gives.
const TMPFS: &str = "1021994";

/// `base/session`, private and empty; gone with this.
struct Place {
    base: PathBuf,
}

impl Place {
    fn new(tag: &str) -> Place {
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("scratch-{tag}-{}", std::process::id()));
        cases::scrub(&base);
        std::fs::create_dir_all(&base).expect("a folder");
        let base = std::fs::canonicalize(&base).expect("its real path");
        for name in ["session", "login"] {
            std::fs::create_dir(base.join(name)).expect("a folder");
            std::fs::set_permissions(base.join(name), std::fs::Permissions::from_mode(0o700))
                .expect("mode");
        }
        Place { base }
    }

    fn start(&self) -> Start {
        let mut start = Start::new(
            Backend::Bwrap,
            "stand-in",
            &self.base.join("session"),
            Path::new(FENCE),
        );
        start.scratch = self.base.join("scratch");
        start
    }

    /// What is in the folder that holds the scratch folders.
    fn left(&self) -> usize {
        std::fs::read_dir(self.base.join("scratch")).map_or(0, |d| d.count())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        cases::scrub(&self.base);
    }
}

/// Start `script` with its input and output open, and wait until it prints a line.
fn started(run: &mut Run) -> (Child, String) {
    let mut child = run
        .command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawns");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("its output"))
        .read_line(&mut line)
        .expect("a line");
    (child, line.trim().to_string())
}

/// What a whole run of `script` prints.
fn printed(session: &mut Session, script: &str) -> String {
    let mut run = session.command(&sh(script), NOW).expect("a command");
    let out = run.command.stderr(Stdio::inherit()).output().expect("runs");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The memory this machine's files in memory take (`Shmem`), in bytes.
fn files_in_memory() -> u64 {
    let text = std::fs::read_to_string("/proc/meminfo").expect("read");
    let line = text
        .lines()
        .find(|l| l.starts_with("Shmem:"))
        .expect("a line");
    let kb: u64 = line
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .expect("a number");
    kb * 1024
}

#[test]
fn a_large_scratch_file_takes_the_disk_and_not_the_memory() {
    let place = Place::new("large");
    let mut session = Session::start(place.start()).expect("starts");
    let before = files_in_memory();
    let script = "for d in /tmp /var/tmp; do head -c 268435456 /dev/zero > $d/big; done; echo written; read end";
    let mut run = session.command(&sh(script), NOW).expect("a command");
    let dir = run.scratch_dir().expect("behind a fence");
    let (mut child, line) = started(&mut run);
    assert_eq!(line, "written");
    let grown = files_in_memory().saturating_sub(before);
    let on_disk = fence::scratch::bytes_in(&dir, 100);
    drop(child.stdin.take());
    child.wait().expect("ends");
    assert!(
        grown < 128 * MB,
        "512 MB of scratch files took {} MB of memory",
        grown / MB
    );
    // The disk may not have been given all of it yet: what counts is that it is there and not in memory.
    assert!(on_disk > 0, "the files are in the scratch folder");
    drop(run);
    assert_eq!(place.left(), 0, "and gone with the command");
}

#[test]
fn the_home_is_in_memory_unless_nothing_given_can_hold_a_secret() {
    let place = Place::new("home");
    let where_is = "stat -f -c %t /tmp /var/tmp \"$HOME\"; stat -c %a /tmp /var/tmp \"$HOME\"";
    let look = |start: Start| {
        cases::scrub(&place.base.join("session"));
        std::fs::create_dir(place.base.join("session")).expect("a folder");
        std::fs::set_permissions(
            place.base.join("session"),
            std::fs::Permissions::from_mode(0o700),
        )
        .expect("mode");
        let mut session = Session::start(start).expect("starts");
        let said = printed(&mut session, where_is);
        let words: Vec<String> = said.lines().map(str::to_string).collect();
        assert_eq!(words.len(), 6, "{said}");
        assert_eq!(&words[3..], ["1777", "1777", "700"]);
        assert!(
            words[0] != TMPFS && words[1] != TMPFS,
            "the scratch folders are on the disk"
        );
        words[2] == TMPFS
    };
    assert!(look(place.start()), "in memory when nothing is said");
    let mut may = place.start();
    may.home_on_disk = true;
    assert!(!look(may.clone()), "on the disk when it may be");
    let mut login = may.clone();
    login.login_dir = Some(place.base.join("login"));
    assert!(look(login), "in memory with a login folder");
    let mut key = may.clone();
    key.env.insert("DEPLOY_TOKEN".to_string(), "x".to_string());
    assert!(look(key), "in memory with a key in its settings");
}

#[test]
fn a_secret_in_the_home_or_in_a_folder_kept_in_memory_never_reaches_the_disk() {
    let place = Place::new("secret");
    let mut start = place.start();
    start.memory_dirs = vec!["/tmp/kept-1".to_string()];
    let mut session = Session::start(start).expect("starts");
    let script =
        "echo s > $HOME/key; echo s > /tmp/kept-1/key; echo s > /tmp/seen; echo ready; read end";
    let mut run = session.command(&sh(script), NOW).expect("a command");
    let tmp = run.scratch_dir().expect("behind a fence").join("tmp");
    let (mut child, line) = started(&mut run);
    assert_eq!(line, "ready");
    // From outside, the places are the empty folders the memory is mounted over.
    let names = |dir: &Path| std::fs::read_dir(dir).expect("listed").count();
    assert!(tmp.join("seen").exists(), "control: a scratch file is seen");
    assert_eq!(names(&tmp.join("home")), 0);
    assert_eq!(names(&tmp.join("kept-1")), 0);
    drop(child.stdin.take());
    child.wait().expect("ends");
}

#[test]
fn two_sandboxes_and_two_commands_of_one_do_not_see_each_others_scratch_files() {
    let place = Place::new("apart");
    let mut session = Session::start(place.start()).expect("starts");
    let hold = "echo mine > /tmp/mine; echo mine > /var/tmp/mine; echo ready; read end";
    let mut first = session.command(&sh(hold), NOW).expect("a command");
    let (mut child, line) = started(&mut first);
    assert_eq!(line, "ready");
    // Another session with the same place for its scratch folders, and the same session's next command.
    let other = Place::new("apart-other");
    let mut start = other.start();
    start.scratch = place.base.join("scratch");
    let mut second = Session::start(start).expect("starts");
    let look = format!(
        "ls -A /tmp /var/tmp; ls -d {} 2>/dev/null; echo looked",
        place.base.join("scratch").display()
    );
    let want = "/tmp:\nhome\n\n/var/tmp:\nlooked";
    assert_eq!(printed(&mut second, &look), want);
    assert_eq!(printed(&mut session, &look), want);
    assert!(
        first
            .scratch_dir()
            .expect("behind a fence")
            .join("tmp/mine")
            .exists(),
        "the first still runs with its own"
    );
    drop(child.stdin.take());
    child.wait().expect("ends");
}

#[test]
fn nothing_is_left_after_an_end_or_a_kill_and_a_link_left_leads_nowhere() {
    let place = Place::new("ends");
    let outside = place.base.join("outside");
    std::fs::create_dir(&outside).expect("a folder");
    std::fs::write(outside.join("keep"), "kept").expect("a file");
    let mut session = Session::start(place.start()).expect("starts");
    let leave = format!(
        "ln -s {0} /tmp/link; ln -s {0}/keep /var/tmp/link; mkdir -p /tmp/a/b; echo x > /tmp/a/b/c; chmod 0 /tmp/a; chmod 0 /tmp; echo ready",
        outside.display()
    );
    // It ends by itself.
    assert_eq!(printed(&mut session, &leave), "ready");
    assert_eq!(place.left(), 0);
    // It is killed while it writes.
    let busy = format!("{leave}; while :; do echo x >> /var/tmp/more; : > /var/tmp/n$$; done");
    let mut run = session.command(&sh(&busy), NOW).expect("a command");
    let (mut child, line) = started(&mut run);
    assert_eq!(line, "ready");
    assert_eq!(place.left(), 1);
    child.kill().expect("killed");
    child.wait().expect("ends");
    drop(run);
    assert_eq!(place.left(), 0);
    assert_eq!(
        std::fs::read_to_string(outside.join("keep")).expect("still there"),
        "kept"
    );
    // A session thrown away with its command's folder in it, as one that keeps them there: nothing to clear, no wait.
    let own = Place::new("ends-own");
    let mut start = own.start();
    start.scratch = own.base.join("session/scratch");
    let mut session = Session::start(start).expect("starts");
    let run = session.command(&sh("true"), NOW).expect("a command");
    session.discard().expect("discarded");
    let before = std::time::Instant::now();
    drop(run);
    assert!(before.elapsed().as_secs() < 2);
}

#[test]
fn a_program_left_in_a_scratch_folder_gets_no_special_rights() {
    let place = Place::new("rights");
    let mut session = Session::start(place.start()).expect("starts");
    // The mounts themselves say so, whatever user this test runs as.
    let said = printed(
        &mut session,
        "grep -E ' /(var/)?tmp ' /proc/self/mounts | cut -d' ' -f2,4",
    );
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.len(), 2, "{said}");
    for line in lines {
        let options = line.split(' ').nth(1).unwrap_or("");
        assert!(
            ["nosuid", "nodev"]
                .iter()
                .all(|o| options.split(',').any(|have| have == *o)),
            "{line}"
        );
    }
}

#[test]
fn a_socket_under_tmp_and_var_tmp_has_a_short_path_and_works() {
    let place = Place::new("sockets");
    let mut session = Session::start(place.start()).expect("starts");
    let script = r#"
import os, socket, threading
for at in ("/tmp/s", "/var/tmp/s", os.environ["HOME"] + "/s"):
    s = socket.socket(socket.AF_UNIX); s.bind(at); s.listen(1)
    c = socket.socket(socket.AF_UNIX); c.connect(at)
    a, _ = s.accept(); a.sendall(b"hi"); print(c.recv(2).decode())
"#;
    let mut run = session
        .command(&["/usr/bin/python3".into(), "-".into()], NOW)
        .expect("a command");
    let mut child = run
        .command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawns");
    child
        .stdin
        .take()
        .expect("its input")
        .write_all(script.as_bytes())
        .expect("written");
    let out = child.wait_with_output().expect("ends");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\nhi\nhi\n");
}
