//! `/api/restart`: Workroom starts again once the commands that run have ended (`engine/restart.rs` says what it waits
//! for and for how long). Here is what surrounds the wait: whether the next start would work at all, asked when the restart is asked
//! for and again right before it, and the start itself, in this process or by systemd.

use super::*;
use crate::engine::restart::{Ask, Due, How};

/// How this program was started: the words after `start`, and the port it listens on. A restart starts it again with
/// them.
pub(super) static STARTED: OnceLock<(Vec<String>, u16)> = OnceLock::new();

/// How often the thread that waits looks whether anything still runs.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How long systemd gets to end this process after it said it would, before the program starts itself again.
const SYSTEMD_WAIT: Duration = Duration::from_secs(30);

/// How long a restart that is due waits at most, in all, for answers about it that are not written yet: a reader that
/// takes nothing does not hold the restart up for longer.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// That limit; a test that holds an answer back sets a longer one, so that a slow machine does not end its hold.
fn answer_limit() -> Duration {
    crate::test_hooks::number(test_hook!("WORKROOM_TEST_RESTART_ANSWER_SECS"))
        .map_or(ANSWER_LIMIT, Duration::from_secs)
}

/// The answers to `POST /api/restart` that are still to be written. The program replaces itself and every connection
/// ends with it, so whoever asked for the restart is answered first: without that, a busy machine made the restart and
/// lost the answer that said so.
pub(super) struct Answers {
    owed: Mutex<usize>,
    written: std::sync::Condvar,
}

/// One answer that is owed, from before the restart is asked for until the answer is written.
pub(super) struct Answering(&'static Answers);

static ANSWERS: Answers = Answers::new();

impl Answers {
    const fn new() -> Self {
        Answers {
            owed: Mutex::new(0),
            written: std::sync::Condvar::new(),
        }
    }

    fn owe(&'static self) -> Answering {
        *lock(&self.owed) += 1;
        Answering(self)
    }

    /// Whether one is owed now.
    fn owed(&self) -> bool {
        *lock(&self.owed) > 0
    }

    /// Wait until none is owed any more, `limit` at most. Whether none is.
    fn wait(&self, limit: Duration) -> bool {
        if *lock(&self.owed) == 0 {
            return true;
        }
        let owed = lock(&self.owed);
        match self
            .written
            .wait_timeout_while(owed, limit, |owed| *owed > 0)
        {
            Ok((owed, _)) => *owed == 0,
            Err(_) => false,
        }
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        *lock(&self.0.owed) -= 1;
        self.0.written.notify_all();
    }
}

/// The request asks for a restart: its answer is owed until whoever holds this lets go of it. A test can hold the
/// answer back meanwhile ([`held_for_a_test`]).
pub(super) fn answering(req: &Request) -> Option<Answering> {
    // As `route` reads the path.
    (req.method == "POST" && req.path.trim_matches('/') == "api/restart").then(|| ANSWERS.owe())
}

/// Where a test holds a request for a restart, to see that the restart waits for its answer: after the route has given
/// the answer and before it is written, and again once it is `written`, before the request lets go of what it owes.
pub(super) fn held_for_a_test(written: bool) {
    crate::test_hooks::wait(if written {
        test_hook!("WORKROOM_TEST_RESTART_ANSWERED_HOLD")
    } else {
        test_hook!("WORKROOM_TEST_RESTART_ANSWER_HOLD")
    });
}

/// What the next start is made of.
struct Ready {
    exe: PathBuf,
    words: Vec<String>,
    port: u16,
}

/// Would the next start work? Refused when the settings would stop it: the page would then be gone until someone
/// starts it in a terminal.
fn ready() -> R<Ready> {
    let (mut words, listening) = STARTED.get().cloned().ok_or(no(
        500,
        "Not restarted: how this program was started is not known",
    ))?;
    let given = parse_args(&words).map_err(|e| no(500, format!("Not restarted: {e}")))?;
    let s = Settings::load().map_err(|e| no(409, format!("Not restarted: {e}")))?;
    settings::check_all(&s, None).map_err(|e| no(409, format!("Not restarted: {e}")))?;
    let host = settings::host(given.host.clone(), &s)
        .map_err(|e| no(409, format!("Not restarted: {e}")))?;
    crate::https::load(&s, host).map_err(|e| no(409, format!("Not restarted: https: {e}")))?;
    // A start on any free port (`--port 0`) comes back on the port it has now, so the page finds it again.
    if given.port == Some(0) {
        if let Some(i) = words.iter().position(|w| w == "--port") {
            words[i + 1] = listening.to_string();
        }
    }
    let port = match given.port {
        Some(0) => listening,
        _ => settings::port(given.port, &s).map_err(|e| no(409, format!("Not restarted: {e}")))?,
    };
    if port != listening {
        TcpListener::bind((host, port)).map_err(|e| {
            no(
                409,
                format!("Not restarted: the new port {port} cannot be listened on ({e})"),
            )
        })?;
    }
    // Where a new one was installed meanwhile, that one is started.
    let exe = agent::entry::this_program().map_err(|e| no(500, format!("Not restarted: {e}")))?;
    if !exe.is_file() {
        return Err(no(
            409,
            format!("Not restarted: there is no program at {}", exe.display()),
        ));
    }
    Ok(Ready { exe, words, port })
}

/// `POST /api/restart`: `{"now": true}` does not wait for anything that runs; `{"wait_minutes": N}` is how long it
/// waits for running commands, in place of `restart.wait_minutes`; `{"at_most_minutes": N}` is the most it waits
/// whatever either says; `{"service": NAME}` has systemd restart the user service of that name, which must be what runs
/// this program. Answers first: `restarting` says that it happens right after the answer, as it does where nothing
/// runs that it waits for, and the program does not replace itself before that answer is written ([`answering`]),
/// unless that takes longer than `ANSWER_LIMIT`.
pub(super) fn ask(engine: &Arc<Engine>, body: &Value) -> R<Value> {
    let minutes = |key: &str| match &body[key] {
        Value::Null => Ok(None),
        v => v.as_u64().filter(|m| *m <= 24 * 60).map(Some).ok_or(no(
            400,
            format!("{key} is a whole number of minutes, at most 1440"),
        )),
    };
    let wait = Ask {
        now: body["now"].as_bool().unwrap_or(false),
        wait: minutes("wait_minutes")?,
        at_most: minutes("at_most_minutes")?,
    };
    let how = match body["service"].as_str() {
        None => How::InPlace,
        Some(name) if crate::service::runs_this_process(name) => How::Service(name.to_string()),
        Some(name) => {
            return Err(no(
                409,
                format!("the service {name} is not what runs this Workroom"),
            ))
        }
    };
    let port = ready()?.port;
    if engine.restart_ask(wait, how, port)? {
        let me = engine.clone();
        let started = std::thread::Builder::new()
            .name("restart".into())
            .spawn(move || wait_and_go(&me));
        if let Err(e) = started {
            let why = format!("Not restarted: {e}");
            engine.restart_failed(&why);
            return Err(no(500, why));
        }
    }
    let view = engine.restart_view();
    let work = view["waiting"]["at_work"]
        .as_array()
        .is_some_and(|w| w.iter().any(|w| w["waited"] == true));
    let time_left = view["waiting"]["until"].as_i64().unwrap_or(0) > now();
    Ok(json!({"restarting": !(work && time_left), "port": port, "restart": view}))
}

/// Wait until the restart is due, then make it. Ends without one when it is called off, or cannot be made.
fn wait_and_go(engine: &Arc<Engine>) {
    // Until when a restart that is due waits for the answers about it that are not written yet: one limit for all of
    // them, counted from the moment it is due.
    let mut answers_by = None;
    let why = loop {
        match engine.restart_due() {
            Due::Wait => {
                // Not due, or no longer: the next time it is, the answers have their whole time again.
                answers_by = None;
                std::thread::sleep(LOOK_EVERY);
            }
            Due::CalledOff => return,
            Due::Go(how, guard) => {
                let by = *answers_by.get_or_insert_with(|| Instant::now() + answer_limit());
                let left = by.saturating_duration_since(Instant::now());
                // Whoever asked for it hears that it is made, before anything is cut for it. That is waited for
                // without the lock a turn starts under, and then it is asked again whether the restart is due: it may
                // have been called off meanwhile, and somebody else may have asked.
                if ANSWERS.owed() && !left.is_zero() {
                    drop(guard);
                    crate::test_hooks::wait(test_hook!("WORKROOM_TEST_RESTART_OWES_ANSWER"));
                    ANSWERS.wait(left);
                    continue;
                }
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_RESTART_CUTS"));
                // The settings may have changed while it waited.
                match ready().and_then(|r| engine.cut_for_restart().map(|()| r)) {
                    Ok(r) => go(&how, r, by),
                    Err(e) => {
                        drop(guard);
                        break e.text;
                    }
                }
            }
        }
    };
    engine.restart_failed(&why);
}

/// Start again, and never come back.
fn go(how: &How, r: Ready, answers_by: Instant) -> ! {
    use std::os::unix::process::CommandExt;
    // Whoever asked again while the turns were cut is owed an answer too, for what is left of that time: every
    // connection ends with this program. No turn starts meanwhile.
    ANSWERS.wait(answers_by.saturating_duration_since(Instant::now()));
    println!("Workroom starts again, as asked.");
    if let How::Service(name) = how {
        match crate::service::restart_unit(name) {
            Ok(()) => std::thread::sleep(SYSTEMD_WAIT),
            Err(e) => eprintln!("workroom: {e}"),
        }
        eprintln!(
            "workroom: systemd did not restart {name}.service, so the program starts itself again"
        );
    }
    let e = std::process::Command::new(&r.exe)
        .arg("start")
        .args(&r.words)
        .exec();
    eprintln!("workroom: the restart failed: {e}");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_waits_for_the_answers_it_owes_and_no_longer_than_its_limit() {
        static OWED: Answers = Answers::new();
        assert!(OWED.wait(Duration::ZERO), "none is owed");
        let first = OWED.owe();
        let second = OWED.owe();
        assert!(!OWED.wait(Duration::ZERO));
        drop(first);
        assert!(
            !OWED.wait(Duration::from_millis(1)),
            "one is still owed, and the limit ends the wait"
        );
        // The one that waits is told when the last answer is written: it does not sit out its limit. The writer gives
        // it a moment to begin its wait; begun later, the wait finds nothing owed and this shows nothing, which is no
        // failure.
        let (begun, begins) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            begins.recv().unwrap();
            std::thread::sleep(Duration::from_millis(50));
            drop(second);
        });
        let since = Instant::now();
        begun.send(()).unwrap();
        assert!(OWED.wait(Duration::from_secs(60)));
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "told, not timed out"
        );
        writer.join().unwrap();
        assert!(OWED.wait(Duration::ZERO));
    }

    #[test]
    fn only_the_request_that_asks_for_a_restart_is_owed_an_answer() {
        let asks = |method: &str, path: &str| {
            let mut req = Request::empty();
            req.method = method.into();
            req.path = path.into();
            answering(&req).is_some()
        };
        assert!(asks("POST", "/api/restart"));
        assert!(asks("POST", "/api/restart/"), "as the route reads it");
        for (method, path) in [
            ("GET", "/api/restart"),
            ("POST", "/api/restart/cancel"),
            ("POST", "/api/tasks"),
        ] {
            assert!(!asks(method, path), "{method} {path}");
        }
    }
}
