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
/// runs that it waits for.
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
    // Long enough for the answer to reach whoever asked.
    std::thread::sleep(Duration::from_millis(300));
    let why = loop {
        match engine.restart_due() {
            Due::Wait => std::thread::sleep(LOOK_EVERY),
            Due::CalledOff => return,
            Due::Go(how, guard) => {
                // The settings may have changed while it waited.
                match ready().and_then(|r| engine.cut_for_restart().map(|()| r)) {
                    Ok(r) => go(&how, r),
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
fn go(how: &How, r: Ready) -> ! {
    use std::os::unix::process::CommandExt;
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
