//! `workroom doctor`: what this machine needs for Workroom, checked one by one, with the fix for each failure.
//! It changes nothing and runs nothing as another user: a fix that needs `sudo` is printed for a person to run.
//!
//!   workroom doctor [--json] [--home DIR] [--port N]
//!
//! The checks themselves are in `machine_checks.rs` (the ones that do not depend on settings, which `workroom start`
//! runs too) and `settings_checks.rs`. Here they are put together, for `doctor`, `setup`, the service and the page.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::checks::{blocking, check, render, Check, Status};
use crate::machine_checks::{
    commands_check, commands_problem, commands_unknown, machine_as_set, Places,
};
use crate::settings::{self, Settings};
use crate::settings_checks::configured;

/// The sandbox program, beside this one.
pub fn fence_bin() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    Ok(exe.with_file_name("workroom-fence"))
}

/// Every check, for `doctor` and `setup`.
pub fn all(
    settings: &Settings,
    home: Option<&Path>,
    port: Option<u16>,
) -> Result<Vec<Check>, String> {
    Ok(every(
        &fence_bin()?,
        &Places::system(),
        settings,
        home,
        port,
    ))
}

/// The checks of the machine, then those of the settings, for the terminal and for the page: with Claude Code's
/// commands tried, right after the sandbox itself, where Claude Code is on offer.
pub fn every(
    fence_bin: &Path,
    at: &Places,
    settings: &Settings,
    home: Option<&Path>,
    port: Option<u16>,
) -> Vec<Check> {
    let mut checks = machine_as_set(fence_bin, at, settings);
    let user_home = crate::paths::user_home();
    let data = home
        .map(Path::to_path_buf)
        .or_else(|| settings::home_folder(None, settings))
        .unwrap_or_else(|| PathBuf::from("/nonexistent"));
    // Where no sandbox starts at all, that is the thing to fix first, and it is told already.
    let sandbox = checks
        .iter()
        .position(|c| c.name == "sandbox" && c.status == Status::Pass);
    if let Some(n) = sandbox {
        let commands = commands_check(fence_bin, at, settings, user_home.as_deref(), &data);
        checks.splice(n + 1..n + 1, commands);
    }
    checks.extend(crate::machine_checks::memory_read_check(
        settings,
        user_home.as_deref(),
        &data,
    ));
    checks.extend(configured(settings, home, port));
    checks
}

/// How Workroom itself is installed, for `doctor` only: whether `workroom` on PATH is this program, and the service.
/// A port that is taken is said again when the service is what holds it. Never a failure: it runs either way.
fn install_checks(checks: &[Check]) -> Vec<Check> {
    let mut out = Vec::new();
    let this = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    if let Some(this) = &this {
        let dir = this
            .parent()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        match crate::installed::on_path() {
            Some(p) if p == *this => {}
            Some(p) => out.push(check(
                "install",
                Status::Warn,
                format!("`workroom` on PATH is {}, not this one ({})", p.display(), this.display()),
                vec!["Two copies can differ in version; keep one, or call this one by its path.".into()],
            )),
            None => out.push(check(
                "install",
                Status::Warn,
                format!("{dir} is not on PATH, so `workroom` alone is not found"),
                vec![
                    format!("Add it: export PATH=\"{dir}:$PATH\"  (and the same line in ~/.profile)"),
                    "Or install a copy of its own in ~/.local/bin: scripts/install.sh, or make install in a clone".into(),
                ],
            )),
        }
    }
    let service = crate::installed::summary("workroom");
    if let Some(s) = &service {
        let ours = s.words.contains(": active");
        if ours
            && checks
                .iter()
                .any(|c| c.name == "port" && c.status == Status::Warn)
        {
            out.push(check(
                "port",
                Status::Pass,
                "taken by the Workroom service, as it should be",
                vec![],
            ));
        }
    }
    out.extend(service);
    out
}

/// `workroom doctor`.
pub fn main(args: &[String]) -> ExitCode {
    let (mut json_out, mut home, mut port) = (false, None, None);
    let usage = || crate::cmdline::usage("usage: workroom doctor [--json] [--home DIR] [--port N]");
    let mut words = crate::cmdline::Words::new(args);
    while let Some(w) = words.next() {
        match w {
            "--json" => json_out = true,
            "--home" => match words.value(w) {
                Ok(d) => home = Some(PathBuf::from(d)),
                Err(_) => return usage(),
            },
            "--port" => match words.value(w).map(|p| p.parse::<u16>()) {
                Ok(Ok(p)) => port = Some(p),
                Ok(Err(_)) => {
                    eprintln!("workroom doctor: --port takes a port number, 0 to 65535");
                    return ExitCode::from(crate::cmdline::CALLED_WRONGLY);
                }
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    let checks = Settings::load().and_then(|s| all(&s, home.as_deref(), port));
    let mut checks = match checks {
        Ok(c) => c,
        Err(why) => return crate::cmdline::failed("doctor", why),
    };
    let more = install_checks(&checks);
    if more.iter().any(|c| c.name == "port") {
        checks.retain(|c| c.name != "port");
    }
    checks.extend(more);
    let n = blocking(&checks);
    if json_out {
        println!("{:#}", crate::checks::list_json(&checks));
    } else {
        println!("workroom doctor\n");
        print!("{}", render(&checks));
        println!();
        match n {
            0 if commands_problem(&checks).is_some_and(commands_unknown) => println!(
                "Nothing was found that blocks agents, but whether Claude Code can run commands here is not known: see \
                 `commands` above."
            ),
            0 if commands_problem(&checks).is_some() => println!(
                "Claude Code can't run commands on this machine: see `commands` above. Nothing blocks the other agents."
            ),
            0 => println!("Nothing blocks Workroom on this machine."),
            1 => println!("1 problem blocks Workroom. Fix it and run `workroom doctor` again."),
            n => println!("{n} problems block Workroom. Fix them and run `workroom doctor` again."),
        }
    }
    if n == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
