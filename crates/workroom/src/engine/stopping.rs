//! Workroom is told to stop: systemd stops its service or the machine goes down (SIGTERM), Ctrl+C in its terminal
//! (SIGINT), or that terminal closes (SIGHUP).
//!
//! It still ends at once and waits for no turn. But first it writes on each turn that runs that it was told to
//! (`turns.cut_why`), so that the next start does not take the cut for a fault the turn may have caused (`cuts.rs`), and
//! an item whose turn ended just now goes on to where it rests (`actions/between.rs`), which nothing does after a start.
//! What cannot be caught writes nothing and is a fault, as it should be: a crash, SIGKILL (the kernel's when memory is
//! out, too) and a power cut.
//!
//! The write has [`AT_MOST`]; a Workroom that hangs so that it cannot write ends without it, and that counts as a
//! fault too. After it the signal does what it would have done, so whoever sent it sees the end it expects.

use std::os::unix::net::UnixStream;
use std::sync::atomic::AtomicI32;
use std::sync::OnceLock;

use rustix::process::{getpid, kill_process, Signal};

use super::*;

/// The signals that tell a program to stop, by their numbers, which are the same on every Linux.
const TOLD_BY: [(i32, Signal); 3] = [(15, Signal::TERM), (2, Signal::INT), (1, Signal::HUP)];
/// What `signal` takes and gives for "as the system does it" and "take no notice" (`SIG_DFL`, `SIG_IGN`).
const DEFAULT: usize = 0;
const IGNORED: usize = 1;
/// The longest the write may take: well under the 30 seconds systemd gives (`service.rs`).
const AT_MOST: Duration = Duration::from_secs(2);
/// The longest the workflows' own actions are let go on: they take milliseconds, the start of an agent's turn a second or
/// two. What takes longer is said after the next start.
const ACTIONS_AT_MOST: Duration = Duration::from_secs(5);

const WHY: &str = "Workroom was told to stop (its service was stopped or restarted, it was ended in its terminal, or this machine went down)";

/// The signal that came; 0 for none.
static TOLD: AtomicI32 = AtomicI32::new(0);
/// Written to by the handler, to wake the thread that does the work.
static WAKE: OnceLock<UnixStream> = OnceLock::new();

#[allow(unsafe_code)]
extern "C" {
    /// The C library's `signal(2)`, which every program of Rust's standard library is linked with.
    fn signal(number: i32, handler: usize) -> usize;
}

/// What runs when a signal comes, in the middle of whatever a thread was doing: it may do next to nothing. It sets a
/// number and makes one system call.
extern "C" fn told(number: i32) {
    TOLD.store(number, Ordering::SeqCst);
    if let Some(wake) = WAKE.get() {
        let _ = rustix::io::write(wake, &[1]);
    }
}

#[allow(unsafe_code)]
fn set(number: i32, handler: usize) -> usize {
    // SAFETY: `handler` is `SIG_DFL`, or `told`, which has the signature a handler has and does only what a handler
    // may: an atomic store, a read of a cell that was filled before the handler was set, and `write(2)`.
    unsafe { signal(number, handler) }
}

/// From here on a stop is written down before it happens. Called once, when the page opens. A signal that
/// whoever started Workroom had it take no notice of (`nohup`) stays so. A program started from here gets the
/// system's own handling: `exec` puts a handler back to it.
pub(super) fn listen(engine: &Arc<Engine>) {
    let Ok((mut woken, wake)) = UnixStream::pair() else {
        return;
    };
    // A second signal while the first is dealt with must never hold up the thread it interrupts.
    let _ = wake.set_nonblocking(true);
    if WAKE.set(wake).is_err() {
        return;
    }
    let me = Arc::downgrade(engine);
    let listens = std::thread::Builder::new()
        .name("told-to-stop".into())
        .spawn(move || {
            let mut one = [0];
            if woken.read_exact(&mut one).is_err() {
                return;
            }
            if let Some(engine) = me.upgrade() {
                let (done, written) = std::sync::mpsc::channel();
                let _ = std::thread::Builder::new()
                    .name("cut-on-purpose".into())
                    .spawn(move || {
                        engine.cut_on_purpose(WHY);
                        engine.let_workflows_rest(ACTIONS_AT_MOST);
                        // And what these began meanwhile.
                        engine.cut_on_purpose(WHY);
                        let _ = done.send(());
                    });
                let _ = written.recv_timeout(AT_MOST + ACTIONS_AT_MOST);
            }
            end();
        });
    // With nobody to end the program, the signals stay as they were.
    if listens.is_err() {
        return;
    }
    for (number, _) in TOLD_BY {
        if set(number, told as extern "C" fn(i32) as usize) == IGNORED {
            set(number, IGNORED);
        }
    }
}

/// Workroom is about to start again and has marked the turns it cuts: from here on a signal ends it at once, as the
/// system does it. Caught, one would be lost when the program replaces itself. A service's restart sends one from the
/// very `systemctl` that Workroom asked for it, which ends with Workroom: a Workroom that lives on for a moment would
/// take that for a failure, and start itself again in the middle of systemd's restart. Never comes back when the
/// signal is here already.
pub(super) fn let_go() {
    for (number, _) in TOLD_BY {
        if set(number, DEFAULT) == IGNORED {
            set(number, IGNORED);
        }
    }
    hold_if_told();
}

/// End as the signal would have ended it.
fn end() -> ! {
    let number = TOLD.load(Ordering::SeqCst);
    if let Some((_, which)) = TOLD_BY.iter().find(|(n, _)| *n == number) {
        set(number, DEFAULT);
        let _ = kill_process(getpid(), *which);
        std::thread::sleep(Duration::from_millis(500));
    }
    std::process::exit(128 + number);
}

/// The turn's program has ended. When that is because Workroom and its programs were told to stop together (Ctrl+C
/// reaches all of them, and so does a service's stop), the turn did not end: it is cut, and the next start goes on
/// with it. So nothing more is done with it here, and the program ends in a moment.
pub(super) fn hold_if_told() {
    while TOLD.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::time::Instant;

    /// Set in the program the test starts: this test alone, in a process of its own, since a signal is a process's.
    const OF_ITS_OWN: &str = "STOPPING_TEST_OF_ITS_OWN";

    /// The signal of a service's restart ends a Workroom that was about to start again, and nothing of it goes on.
    #[test]
    fn once_a_restart_has_cut_what_runs_a_signal_ends_workroom_at_once() {
        if std::env::var_os(OF_ITS_OWN).is_none() {
            let done = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--nocapture"])
                .arg("engine::stopping::tests::once_a_restart_has_cut_what_runs_a_signal_ends_workroom_at_once")
                .env(OF_ITS_OWN, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stdout);
            assert!(said.contains("caught, it lives on"), "{said}");
            assert_eq!(done.status.signal(), Some(15), "{said}");
            return;
        }
        let dir = testdir::TestDir::new("wr", "stopping-restart");
        let e = crate::engine::tests::engine_in(&dir, "");
        set(15, told as extern "C" fn(i32) as usize);
        kill_process(getpid(), Signal::TERM).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while TOLD.swap(0, Ordering::SeqCst) == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("caught, it lives on");
        e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
            .unwrap();
        e.cut_for_restart().unwrap();
        kill_process(getpid(), Signal::TERM).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    }
}
