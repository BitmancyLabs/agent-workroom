//! `workroom service`: Workroom as a systemd user service, so the page is there after a login or a reboot and comes
//! back by itself when the program ends with a fault.
//!
//!   workroom service install [--name NAME] [--dry-run]
//!   workroom service restart [--now | [--wait MINUTES] [--at-most MINUTES]] [--name NAME]
//!   workroom service uninstall | status | start | stop [--name NAME]
//!   workroom service logs [-f] [--name NAME]
//!
//! `restart`, and `install` over a service that runs, wait for running checks and other long commands
//! (`service/restart.rs`) unless `--now` is given; `stop` does not.
//!
//! It writes one unit file, `~/.config/systemd/user/NAME.service` (NAME is `workroom` unless given), that runs this
//! very program with `start`, and asks this user's systemd to start it at login. Nothing runs as root and no system
//! setting changes: keeping it running while nobody is logged in needs `loginctl enable-linger`, which is printed for
//! the person to run, as `doctor` prints its fixes.
//!
//! A user unit does not see the login shell's environment, so the unit carries what `start` would have read from it:
//! the PATH (where the agent programs are found) and every Workroom setting given as an environment variable.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::{Command, ExitCode, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use fence::session::SYSTEMCTL;

use crate::checks::{render, Status};
use crate::doctor;
use crate::installed::{
    linger_lines, lingers, manager_answers, name_flag, on_path, state_of, summary, unit_file,
    user_name,
};
use crate::machine_checks::commands_problem;
use crate::settings::{self, Settings};
use crate::task_cli::client::Client;

mod restart;

const JOURNALCTL: &str = "/usr/bin/journalctl";
/// How long `install` waits for the page to answer before it shows the log.
const READY_WAIT: Duration = Duration::from_secs(30);
const DOCS: &str = "https://github.com/BitmancyLabs/agent-workroom#run-it-as-a-service";

/// Variables a person may set for Workroom besides the settings: where the settings file is, and more certificate
/// authorities for key accounts.
const MORE_VARS: [&str; 2] = ["WORKROOM_CONFIG", "WORKROOM_EXTRA_ROOTS"];

/// A unit name of letters, digits, `-`, `_` and `.`, starting with a letter, digit or `_`, so that it is one file and
/// one word to systemctl, and never read as an option.
fn check_name(name: &str) -> Result<(), String> {
    let ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok && !name.ends_with(".service") {
        Ok(())
    } else {
        Err(format!(
            "{name:?} cannot be a service's name: use letters, digits, - and _, starting with a letter or digit (without .service)"
        ))
    }
}

/// A word for a unit file, in double quotes: systemd reads `%` as the start of a specifier, `\\` and `"` as quoting,
/// and, in a command line only (`command`), `$` as a variable; each is written so that it stands for itself.
fn quoted(word: &str, command: bool) -> String {
    let mut out = String::from("\"");
    for c in word.chars() {
        match c {
            '%' => out.push_str("%%"),
            '$' if command => out.push_str("$$"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The unit file that runs `program start`, with `env` (name, value) set for it.
pub fn unit_text(program: &Path, env: &[(String, String)]) -> String {
    let mut text = String::new();
    text.push_str(
        "# Written by `workroom service install`; it writes this file again each time it is run.\n",
    );
    text.push_str("# The environment below is the one it was run in. `workroom service uninstall` removes this file.\n");
    text.push_str("[Unit]\n");
    text.push_str("Description=Workroom: coding agents run from a page in your browser\n");
    text.push_str(&format!("Documentation={DOCS}\n"));
    // A start that keeps failing (a check of the machine that fails, a port someone else took) stops being retried
    // after five tries in two minutes, and `workroom service status` says so, in place of retrying forever.
    text.push_str("StartLimitIntervalSec=120\nStartLimitBurst=5\n\n");
    text.push_str("[Service]\n");
    text.push_str("Type=exec\n");
    text.push_str(&format!(
        "ExecStart={} start\n",
        quoted(&program.to_string_lossy(), true)
    ));
    for (name, value) in env {
        text.push_str(&format!(
            "Environment={}\n",
            quoted(&format!("{name}={value}"), false)
        ));
    }
    text.push_str("Restart=on-failure\nRestartSec=5\n");
    // Agents run in sandboxes of their own, which end with the program; a stop gives it time to say so.
    text.push_str("TimeoutStopSec=30\n\n");
    text.push_str("[Install]\nWantedBy=default.target\n");
    text
}

/// The environment the unit carries: PATH, and each Workroom variable that is set here.
fn carried_env(get: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut env = Vec::new();
    if let Some(path) = get("PATH").filter(|p| !p.is_empty()) {
        env.push(("PATH".to_string(), path));
    }
    let names = settings::SETTINGS.iter().map(|s| s.var).chain(MORE_VARS);
    for name in names {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            env.push((name.to_string(), v));
        }
    }
    env
}

/// How a person types this program: `workroom` when PATH finds this very one, else its path.
pub fn this_command() -> String {
    let this = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    match (this, on_path()) {
        (Some(t), Some(p)) if t == p => "workroom".into(),
        (Some(t), _) => t.display().to_string(),
        (None, _) => "workroom".into(),
    }
}

/// `systemctl --user WORDS`, its output passed through. Every start and restart asked here is one a person asked for.
fn systemctl(words: &[&str]) -> Result<(), String> {
    uncounted(words, &|words, quiet| {
        let mut command = Command::new(SYSTEMCTL);
        command.arg("--user").args(words).stdin(Stdio::null());
        if quiet {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
        command.status()
    })
}

/// `run` the words (and whether to hide what it prints). Before a start or restart, systemd's count of the unit's
/// starts is set back, so that this one does not use up the start limit (`StartLimitBurst`), which is for starts that
/// keep failing. That this fails is no error: there may be nothing to set back.
fn uncounted(
    words: &[&str],
    run: &dyn Fn(&[&str], bool) -> std::io::Result<ExitStatus>,
) -> Result<(), String> {
    if let ["start" | "restart", .., unit] = words {
        let _ = run(&["reset-failed", "--", unit], true);
    }
    let status = run(words, false).map_err(|e| format!("systemctl could not be started: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "systemctl --user {} ended with {status}",
            words.join(" ")
        ))
    }
}

/// Is this very process the main one of the user service `name`? Asked before a restart is left to systemd: a Workroom
/// started in a terminal, or another service's, would go on running beside the one systemd restarts.
pub fn runs_this_process(name: &str) -> bool {
    let unit = format!("{name}.service");
    let in_unit = std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|t| in_unit(&t, &unit));
    if check_name(name).is_err() || !in_unit {
        return false;
    }
    crate::ask::ask(
        Path::new(SYSTEMCTL),
        &["--user", "show", "-p", "MainPID", "--value", "--", &unit],
        Duration::from_secs(10),
        &[],
        None,
    )
    .is_ok_and(|p| p.stdout.trim() == std::process::id().to_string())
}

/// Does `/proc/PID/cgroup` say that the process is directly in the unit?
fn in_unit(cgroup: &str, unit: &str) -> bool {
    cgroup
        .lines()
        .filter_map(|l| l.rsplit('/').next())
        .any(|last| last == unit)
}

/// Have systemd restart the user service `name`. It does not wait for it: asked from the service itself, the answer
/// would be this process's end.
pub fn restart_unit(name: &str) -> Result<(), String> {
    systemctl(&["restart", "--no-block", "--", &format!("{name}.service")])
}

/// Restart the service that runs, once the commands that run have ended (`service/restart.rs`). False: called off meanwhile.
fn restart_kindly(w: &Words, unit: &str) -> Result<bool, String> {
    let default = Settings::load().map_or(0, |s| s.restart_wait_secs()) / 60;
    // A settings file that cannot be read names no page to ask; `--now` works all the same.
    let next = match Client::new(None) {
        Ok(page) => {
            let page = page.answered_within(Duration::from_secs(10));
            restart::ask(&page, &w.name, w.wait, default)?
        }
        Err(_) if w.wait.now => restart::Next::Systemd,
        Err(why) => return Err(why),
    };
    match next {
        restart::Next::Done => Ok(true),
        restart::Next::Systemd => systemctl(&["restart", "--", unit]).map(|()| true),
        restart::Next::CalledOff => {
            eprintln!("The restart was called off on the page. Workroom runs on as it was.");
            Ok(false)
        }
    }
}

fn restart(w: &Words) -> Result<bool, String> {
    let unit = format!("{}.service", w.name);
    if !unit_file(&w.name)?.exists() || manager_answers().is_err() {
        // Refused there, in its words.
        return pass_on("restart", w);
    }
    if state_of("is-active", &unit) != "active" {
        return pass_on("restart", w);
    }
    let done = restart_kindly(w, &unit)?;
    if done {
        println!("{unit} was restarted.");
    }
    Ok(done)
}

/// Where the page answers: its address and port as `start` will take them from the settings.
fn page_place(settings: &Settings) -> Result<(IpAddr, u16), String> {
    let host = settings::host(None, settings)?;
    let port = settings::port(None, settings)?;
    // Listening on every address includes this machine's own.
    let ask_at = if host.is_unspecified() {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host
    };
    Ok((ask_at, port))
}

/// Ask the page for its health, as a monitor on this machine would. Some(status word) when it answered.
pub fn health(at: IpAddr, port: u16) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&(at, port).into(), Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let host = match at {
        IpAddr::V6(a) => format!("[{a}]:{port}"),
        IpAddr::V4(a) => format!("{a}:{port}"),
    };
    write!(
        s,
        "GET /api/health HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut text = String::new();
    let _ = s.take(256 << 10).read_to_string(&mut text);
    if !text.starts_with("HTTP/1.") {
        return None;
    }
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    Some(match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) if v["status"].is_string() => health_words(&v),
        _ => text.lines().next().unwrap_or("").to_string(),
    })
}

/// A health answer in words: its status, and what each check that did not pass said.
fn health_words(v: &serde_json::Value) -> String {
    let status = v["status"].as_str().unwrap_or("?");
    let notes: Vec<String> = v["checks"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|c| c.as_array()?.first())
        .filter(|c| c["status"].as_str() != Some("pass"))
        .filter_map(|c| {
            // With what to do about it, where the check says so.
            let fix = c["fix"].as_array().into_iter().flatten();
            let mut said = vec![c["output"].as_str()?];
            said.extend(fix.filter_map(|f| f.as_str()));
            Some(said.join(". To do: "))
        })
        .collect();
    if notes.is_empty() {
        status.to_string()
    } else {
        format!("{status}: {}", notes.join("; "))
    }
}

fn page_url(at: IpAddr, port: u16) -> String {
    match at {
        IpAddr::V6(a) => format!("http://[{a}]:{port}/"),
        IpAddr::V4(a) => format!("http://{a}:{port}/"),
    }
}

/// The last lines of the service's log, for a start that did not come up.
fn recent_log(unit: &str) {
    let _ = Command::new(JOURNALCTL)
        .args(["--user", "-u", unit, "-n", "30", "--no-pager", "-o", "cat"])
        .stdin(Stdio::null())
        .status();
}

struct Words {
    name: String,
    dry_run: bool,
    follow: bool,
    /// How long a restart waits for running commands.
    wait: restart::Wait,
}

fn parse(verb: &str, args: &[String]) -> Result<Words, String> {
    let mut w = Words {
        name: "workroom".into(),
        dry_run: false,
        follow: false,
        wait: restart::Wait::default(),
    };
    let restarts = matches!(verb, "install" | "restart");
    let mut words = crate::cmdline::Words::new(args);
    while let Some(a) = words.next() {
        match a {
            "--name" => {
                w.name = words.value_or("--name needs a name")?;
                check_name(&w.name)?;
            }
            "--dry-run" if verb == "install" => w.dry_run = true,
            "-f" | "--follow" if verb == "logs" => w.follow = true,
            "--now" if restarts => w.wait.now = true,
            "--wait" | "--at-most" if restarts => {
                let word = a.to_string();
                let minutes = words
                    .value_or("--wait and --at-most need a number of minutes")?
                    .parse()
                    .ok()
                    .filter(|m| *m <= 24 * 60)
                    .ok_or(format!(
                        "{word} needs a whole number of minutes, at most 1440"
                    ))?;
                if word == "--wait" {
                    w.wait.minutes = Some(minutes);
                } else {
                    w.wait.at_most = Some(minutes);
                }
            }
            other => return Err(format!("unknown word {other}")),
        }
    }
    if w.wait.now && (w.wait.minutes.is_some() || w.wait.at_most.is_some()) {
        return Err(
            "--now does not wait: give it, or --wait and --at-most MINUTES, not both".into(),
        );
    }
    Ok(w)
}

const USAGE: &str = "usage: workroom service install [--dry-run] [WAIT] | restart [WAIT] | uninstall | status | start | stop | logs [-f]  (each takes --name NAME)
  WAIT: --now | [--wait MINUTES] [--at-most MINUTES]
  restart, and install over a service that runs, wait for the checks and other long commands that run, not for
  agents' turns: a turn is cut at the restart and goes on by itself. --now does not wait. --wait: for how many
  minutes, in place of the settings'; a command like one that an earlier restart cut is waited for longer, until
  it ends (an hour from its start at the most).
  --at-most: no longer than this, whatever else is said";

/// `workroom service`.
pub fn main(args: &[String]) -> ExitCode {
    let Some(verb) = args.first().map(String::as_str) else {
        return crate::cmdline::usage(USAGE);
    };
    let words = match parse(verb, &args[1..]) {
        Ok(w) => w,
        Err(why) => return crate::cmdline::usage(&format!("workroom service: {why}\n{USAGE}")),
    };
    let done = match verb {
        "install" => install(&words),
        "uninstall" => uninstall(&words),
        "status" => status(&words),
        "restart" => restart(&words),
        "start" | "stop" => pass_on(verb, &words),
        "logs" => logs(&words),
        _ => return crate::cmdline::usage(USAGE),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => crate::cmdline::failed(&format!("service {verb}"), why),
    }
}

/// Is this program a build inside a cargo `target` folder, which the next build replaces?
fn in_build_folder(program: &Path) -> bool {
    let parts: Vec<_> = program
        .components()
        .map(|c| c.as_os_str().to_owned())
        .collect();
    parts
        .windows(2)
        .any(|w| w[0] == "target" && (w[1] == "release" || w[1] == "debug"))
}

/// Is the page password (`stored`) ready for a service that listens on `host`? On an address other machines reach, with none
/// yet, `start` prints a one-time link that chooses it. Printed by a service, it would go to the journal, where its
/// readers could use it first and you would not see it.
fn password_ready(host: IpAddr, stored: Result<Option<String>, String>) -> Result<(), String> {
    match stored {
        _ if host.is_loopback() => Ok(()),
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(format!(
            "not installed: the page would listen on {host}, and there is no page password yet. A service would \
             print the one-time link that chooses it into the journal, where you would not see it.\n  Choose one \
             first, then run this again: workroom password set"
        )),
        Err(why) => Err(format!(
            "not installed: the page would listen on {host}, and {why}.\n  Then run this again."
        )),
    }
}

/// What `install` has systemctl do once the unit is written, in order. The restart is for a service that does not run;
/// one that runs is left to `restart_kindly` instead.
fn install_steps(unit: &str) -> [Vec<&str>; 3] {
    [
        vec!["daemon-reload"],
        vec!["enable", "--quiet", "--", unit],
        vec!["restart", "--", unit],
    ]
}

/// The commands of `install_steps` as a dry run names them: all that `uncounted` would run, and none of it run.
fn install_words(unit: &str) -> String {
    let said = std::cell::RefCell::new(Vec::new());
    for step in install_steps(unit) {
        let _ = uncounted(&step, &|words, _| {
            said.borrow_mut()
                .push(format!("systemctl --user {}", words.join(" ")));
            Ok(ExitStatus::default())
        });
    }
    said.into_inner().join("; ")
}

fn install(w: &Words) -> Result<bool, String> {
    let program = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("cannot find this program's own path: {e}"))?;
    let file = unit_file(&w.name)?;
    let unit = format!("{}.service", w.name);
    let env = carried_env(&|n| std::env::var(n).ok());
    let text = unit_text(&program, &env);
    if w.dry_run {
        println!("Would write {}:\n", file.display());
        print!("{text}");
        println!("\nthen: {}", install_words(&unit));
        return Ok(true);
    }
    manager_answers().map_err(|why| {
        format!(
            "{why}.\n  A service needs systemd's user manager, which a container or WSL often does not have.\n  \
             Run Workroom in a terminal instead (workroom start), or in tmux or screen to keep it after you leave."
        )
    })?;
    // The same checks `start` makes. A service that cannot start would only be restarted and fail again.
    let settings = Settings::load()?;
    let mut checks = doctor::all(&settings, None, None)?;
    let (at, port) = page_place(&settings)?;
    let host = settings::host(None, &settings)?;
    password_ready(host, crate::password::stored(settings.path.as_deref()))?; // leak-gate: allow password module call, no secret
    let ours_running = state_of("is-active", &unit) == "active";
    // The port check is a warning in `doctor`; for a service it decides, unless it is this service that holds it.
    if ours_running {
        checks.retain(|c| c.name != "port");
    }
    // Told, and no reason to stop: Workroom starts where Claude Code's commands cannot run, and other agents work there.
    let commands = commands_problem(&checks).cloned();
    eprint!("{}", render(commands.as_slice()));
    let blocking: Vec<_> = checks
        .iter()
        .filter(|c| commands.as_ref().is_none_or(|told| c.name != told.name))
        .filter(|c| c.status == Status::Fail || (c.name == "port" && c.status == Status::Warn))
        .cloned()
        .collect();
    if !blocking.is_empty() {
        eprint!("{}", render(&blocking));
        return Err(
            "not installed: the service would not start. Fix the above and run this again".into(),
        );
    }
    let dir = file.parent().expect("a unit file is in a folder");
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let before = std::fs::read_to_string(&file).ok();
    let tmp = file.with_extension("service.new");
    std::fs::write(&tmp, &text)
        .and_then(|_| std::fs::rename(&tmp, &file))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    println!(
        "{} {}",
        match &before {
            None => "Wrote",
            Some(b) if *b == text => "Kept",
            Some(_) => "Updated",
        },
        file.display()
    );
    println!("  runs:  {} start", program.display());
    let named: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
    println!("  with:  {} (as set here now)", named.join(", "));
    if in_build_folder(&program) {
        println!(
            "  note:  this is a build in a cargo target folder, which the next build replaces under the service.\n          \
             `make install` or scripts/install.sh puts a copy of its own in ~/.local/bin; run `service install` from there."
        );
    }
    let [reload, enable, begin] = install_steps(&unit);
    systemctl(&reload)?;
    systemctl(&enable)?;
    // A restart, not a start: one that already runs then takes the program and unit as they are now.
    if !ours_running {
        systemctl(&begin)?;
    } else if !restart_kindly(w, &unit)? {
        return Ok(false);
    }
    let started = Instant::now();
    let mut answer = None;
    while started.elapsed() < READY_WAIT {
        answer = health(at, port);
        if answer.is_some() || state_of("is-active", &unit) == "failed" {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    match answer {
        Some(state) => {
            println!(
                "\nWorkroom runs as the service {unit}, at {}",
                page_url(at, port)
            );
            println!("  health: {state} (GET /api/health)");
        }
        None => {
            eprintln!(
                "\nThe service did not answer at {} within {} seconds. Its log:\n",
                page_url(at, port),
                READY_WAIT.as_secs()
            );
            recent_log(&unit);
            return Ok(false);
        }
    }
    if !user_name().is_some_and(|u| lingers(&u)) {
        println!();
        for l in linger_lines() {
            println!("{l}");
        }
    }
    println!(
        "\n  workroom service status   whether it runs\n  workroom service logs -f  what it prints\n  workroom service restart  after an update (it waits for running checks and long commands; --now does not)\n  workroom service uninstall"
    );
    Ok(true)
}

fn uninstall(w: &Words) -> Result<bool, String> {
    let file = unit_file(&w.name)?;
    let unit = format!("{}.service", w.name);
    if !file.exists() {
        println!("There is no {} : nothing to take out.", file.display());
        return Ok(true);
    }
    if manager_answers().is_ok() {
        systemctl(&["disable", "--now", "--quiet", "--", &unit])?;
    }
    std::fs::remove_file(&file).map_err(|e| format!("cannot remove {}: {e}", file.display()))?;
    if manager_answers().is_ok() {
        systemctl(&["daemon-reload"])?;
    }
    println!(
        "Stopped {unit} and removed {}. Your data and settings are kept.",
        file.display()
    );
    Ok(true)
}

fn status(w: &Words) -> Result<bool, String> {
    let Some(check) = summary(&w.name) else {
        println!(
            "There is no service {}: Workroom runs only when you start it.\n  To run it as one: workroom service install{}",
            w.name,
            name_flag(&w.name)
        );
        return Ok(false);
    };
    print!("{}", render(std::slice::from_ref(&check)));
    if let Ok(settings) = Settings::load() {
        if let Ok((at, port)) = page_place(&settings) {
            match health(at, port) {
                Some(state) => println!("  page: {} (health: {state})", page_url(at, port)),
                None => println!("  page: nothing answers at {}", page_url(at, port)),
            }
        }
    }
    Ok(check.status == Status::Pass)
}

fn pass_on(verb: &str, w: &Words) -> Result<bool, String> {
    let file = unit_file(&w.name)?;
    if !file.exists() {
        return Err(format!(
            "there is no service {} (no {}): install it with workroom service install{}",
            w.name,
            file.display(),
            name_flag(&w.name)
        ));
    }
    manager_answers()?;
    systemctl(&[verb, "--", &format!("{}.service", w.name)])?;
    Ok(true)
}

fn logs(w: &Words) -> Result<bool, String> {
    let unit = format!("{}.service", w.name);
    let mut args = vec!["--user", "-u", &unit, "--no-pager", "-o", "short-iso"];
    if w.follow {
        args.extend(["-f", "-n", "50"]);
    } else {
        args.extend(["-n", "200"]);
    }
    let status = Command::new(JOURNALCTL)
        .args(&args)
        .status()
        .map_err(|e| format!("journalctl could not be started: {e}"))?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_others_reach_needs_its_password_and_a_damaged_one_is_not_called_missing() {
        let dir = testdir::TestDir::new("wr", "service-password");
        let settings = dir.join("config.toml");
        let (away, here) = (Ipv4Addr::UNSPECIFIED.into(), Ipv4Addr::LOCALHOST.into());
        let ready = |host| password_ready(host, crate::password::stored(Some(&settings))); // leak-gate: allow password module call, no secret
        assert!(ready(away).unwrap_err().contains("no page password yet"));
        std::fs::write(dir.join("page-password"), "damaged").unwrap();
        let why = ready(away).unwrap_err();
        assert!(why.contains("is damaged or cannot be read") && !why.contains("no page password"));
        assert_eq!(ready(here), Ok(()));
        let made_up = crate::password::random_hex::<16>().unwrap(); // leak-gate: allow password module call, no secret
        crate::password::choose(Some(&settings), &made_up).unwrap(); // leak-gate: allow password module call, no secret
        assert_eq!(ready(away), Ok(()));
    }

    #[test]
    fn each_verb_takes_only_its_own_options() {
        let read = |verb: &str, words: &[&str]| {
            parse(
                verb,
                &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
            )
        };
        let w = read("install", &["--name", "wr-2", "--dry-run"]).unwrap();
        assert_eq!(
            (w.name.as_str(), w.dry_run, w.follow),
            ("wr-2", true, false)
        );
        assert!(read("logs", &["-f"]).unwrap().follow);
        assert_eq!(read("status", &[]).unwrap().name, "workroom");
        assert_eq!(
            read("status", &["--name"]).err().unwrap(),
            "--name needs a name"
        );
        assert_eq!(
            read("logs", &["--dry-run"]).err().unwrap(),
            "unknown word --dry-run"
        );
        assert_eq!(read("install", &["-f"]).err().unwrap(), "unknown word -f");
        let w = read("restart", &[]).unwrap();
        assert_eq!(
            w.wait,
            restart::Wait::default(),
            "it waits unless told not to"
        );
        assert!(read("restart", &["--now"]).unwrap().wait.now);
        let w = read("install", &["--wait", "40", "--at-most", "50"]).unwrap();
        assert_eq!((w.wait.minutes, w.wait.at_most), (Some(40), Some(50)));
        for (verb, words) in [
            ("restart", vec!["--now", "--wait", "5"]),
            ("restart", vec!["--now", "--at-most", "5"]),
            ("restart", vec!["--at-most"]),
            ("restart", vec!["--wait"]),
            ("restart", vec!["--wait", "soon"]),
            ("restart", vec!["--wait", "1441"]),
            ("stop", vec!["--now"]),
        ] {
            assert!(read(verb, &words).is_err(), "{verb} {words:?}");
        }
    }

    #[test]
    fn a_process_is_told_to_be_a_services_own_by_its_cgroup() {
        let own = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/workroom.service\n";
        assert!(in_unit(own, "workroom.service"));
        assert!(!in_unit(own, "room.service"));
        // Another service, a terminal, and a sandbox's scope below the service.
        assert!(!in_unit(own, "workroom-2.service"));
        assert!(!in_unit(
            "0::/user.slice/user-1000.slice/session-3.scope\n",
            "workroom.service"
        ));
        assert!(!in_unit(
            "0::/app.slice/workroom.service/agent\n",
            "workroom.service"
        ));
    }

    #[test]
    fn the_unit_runs_this_program_with_the_environment_it_was_given() {
        let env = vec![
            ("PATH".to_string(), "/opt/a/.local/bin:/usr/bin".to_string()),
            ("WORKROOM_PORT".to_string(), "7481".to_string()),
        ];
        let text = unit_text(Path::new("/opt/a/.local/bin/workroom"), &env);
        assert!(
            text.contains("ExecStart=\"/opt/a/.local/bin/workroom\" start\n"),
            "{text}"
        );
        assert!(
            text.contains("Environment=\"PATH=/opt/a/.local/bin:/usr/bin\"\n"),
            "{text}"
        );
        assert!(
            text.contains("Environment=\"WORKROOM_PORT=7481\"\n"),
            "{text}"
        );
        assert!(text.contains("Restart=on-failure\n"), "{text}");
        assert!(text.contains("WantedBy=default.target\n"), "{text}");
        // Retrying stops after a few failed starts in a row, so a start that cannot work does not loop for ever.
        assert!(text.contains("StartLimitBurst=5\n"), "{text}");
    }

    #[test]
    fn what_systemd_would_read_as_a_specifier_or_a_variable_stands_for_itself() {
        assert_eq!(quoted("/opt/100%/bin", true), "\"/opt/100%%/bin\"");
        assert_eq!(quoted("a$HOME", true), "\"a$$HOME\"");
        // In Environment= a `$` means nothing to systemd, so it is written as it is.
        assert_eq!(quoted("PATH=/opt/a$b", false), "\"PATH=/opt/a$b\"");
        assert_eq!(quoted("100%", false), "\"100%%\"");
        assert_eq!(quoted("say \"hi\"\\", true), "\"say \\\"hi\\\"\\\\\"");
        assert_eq!(
            quoted("/my folder/workroom", true),
            "\"/my folder/workroom\""
        );
    }

    #[test]
    fn the_unit_carries_path_and_the_workroom_variables_and_nothing_else() {
        let env = carried_env(&|n| match n {
            "PATH" => Some("/usr/local/bin:/usr/bin".into()),
            "WORKROOM_HOME" => Some("/srv/wr".into()),
            "WORKROOM_CONFIG" => Some("/srv/wr.toml".into()),
            "WORKROOM_AGENT_PROGRAM" => Some("".into()),
            "ANTHROPIC_API_KEY" | "HOME" | "SSH_AUTH_SOCK" => Some("not for the unit".into()),
            _ => None,
        });
        let names: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["PATH", "WORKROOM_HOME", "WORKROOM_CONFIG"]);
    }

    #[test]
    fn health_says_why_it_is_not_a_pass() {
        let v = serde_json::json!({"status": "warn", "checks": {
            "consent:accepted": [{"status": "warn", "output": "not accepted"}],
            "database:responsive": [{"status": "pass"}],
        }});
        assert_eq!(health_words(&v), "warn: not accepted");
        // What to do is said with it, where the check says so.
        let v = serde_json::json!({"status": "fail", "checks": {
            "work:starting": [{"status": "fail", "output": "a part is stuck", "fix": ["restart it"]}],
        }});
        assert_eq!(health_words(&v), "fail: a part is stuck. To do: restart it");
        assert_eq!(
            health_words(&serde_json::json!({"status": "pass", "checks": {}})),
            "pass"
        );
    }

    #[test]
    fn a_start_a_person_asks_for_does_not_count_towards_the_start_limit() {
        use std::os::unix::process::ExitStatusExt;
        // What systemctl is given for the words, when each call that begins with `fails` fails.
        let given = |words: &[&str], fails: &str| {
            let calls = std::cell::RefCell::new(Vec::new());
            let done = uncounted(words, &|words, quiet| {
                calls.borrow_mut().push((words.join(" "), quiet));
                Ok(ExitStatus::from_raw(i32::from(words[0] == fails) << 8))
            });
            (calls.into_inner(), done.is_ok())
        };
        let reset = ("reset-failed -- wr.service".to_string(), true);
        for words in [
            &["restart", "--", "wr.service"][..],
            &["restart", "--no-block", "--", "wr.service"],
            &["start", "--", "wr.service"],
        ] {
            let both = vec![reset.clone(), (words.join(" "), false)];
            assert_eq!(given(words, ""), (both.clone(), true));
            // Nothing to set back is no reason not to start; a start that fails is still said.
            assert_eq!(given(words, "reset-failed"), (both.clone(), true));
            assert_eq!(given(words, words[0]), (both, false));
        }
        for words in [
            &["stop", "--", "wr.service"][..],
            &["disable", "--now", "--quiet", "--", "wr.service"],
            &["daemon-reload"],
        ] {
            assert_eq!(given(words, ""), (vec![(words.join(" "), false)], true));
        }
    }

    #[test]
    fn a_dry_run_names_every_command_of_the_install_in_order() {
        assert_eq!(
            install_words("wr-2.service"),
            "systemctl --user daemon-reload; systemctl --user enable --quiet -- wr-2.service; \
             systemctl --user reset-failed -- wr-2.service; systemctl --user restart -- wr-2.service"
        );
    }

    #[test]
    fn a_name_is_one_plain_word() {
        assert!(check_name("workroom").is_ok());
        assert!(check_name("workroom-test_2").is_ok());
        for bad in [
            "",
            "../x",
            "a b",
            "x.service",
            ".hidden",
            "a/b",
            "a;b",
            "-Hhost",
            "--user",
            "-x",
        ] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_cargo_build_is_told_apart_from_an_installed_copy() {
        assert!(in_build_folder(Path::new(
            "/src/wr/target/release/workroom"
        )));
        assert!(in_build_folder(Path::new("/src/wr/target/debug/workroom")));
        assert!(!in_build_folder(Path::new("/opt/a/.local/bin/workroom")));
        assert!(!in_build_folder(Path::new("/opt/target/workroom")));
    }
}
