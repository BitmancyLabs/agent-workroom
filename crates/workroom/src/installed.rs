//! How Workroom is installed for this user: which `workroom` PATH finds, and how its systemd user service is doing.
//!
//! It only looks and changes nothing. `workroom doctor` and `workroom service` both say what it finds, so it stands
//! below both (`doctor.rs`, `service.rs`) and uses neither.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fence::session::SYSTEMCTL;

use crate::checks::{check, Check, Status};

const LOGINCTL: &str = "/usr/bin/loginctl";

/// The `workroom` that PATH finds, by its real path.
pub fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("workroom"))
        .find(|p| p.is_file())
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
}

/// The folder of this user's own units: `$XDG_CONFIG_HOME/systemd/user`, else `~/.config/systemd/user`.
fn unit_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    set("XDG_CONFIG_HOME")
        .map(|d| PathBuf::from(d).join("systemd/user"))
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".config/systemd/user")))
}

pub fn unit_file(name: &str) -> Result<PathBuf, String> {
    Ok(unit_dir()
        .ok_or("HOME is not set, so there is no folder for user units")?
        .join(format!("{name}.service")))
}

/// Does this user's systemd manager answer?
pub fn manager_answers() -> Result<(), String> {
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() || !Path::new(SYSTEMCTL).exists() {
        return Err("there is no systemd user session here (XDG_RUNTIME_DIR is not set, or there is no systemctl)".into());
    }
    match crate::ask::ask(
        Path::new(SYSTEMCTL),
        &["--user", "is-system-running"],
        Duration::from_secs(10),
        &[],
        None,
    ) {
        Ok(p) => {
            let state = p.stdout.trim().to_string();
            if p.status.success()
                || ["degraded", "starting", "maintenance"].contains(&state.as_str())
            {
                Ok(())
            } else if state.is_empty() {
                Err(format!(
                    "this user's systemd manager does not answer: {}",
                    p.stderr.trim()
                ))
            } else {
                Err(format!("this user's systemd manager is {state}"))
            }
        }
        Err(e) => Err(format!("systemctl --user could not be asked: {e}")),
    }
}

/// One word from `systemctl --user VERB UNIT` (is-active, is-enabled), whatever its exit code.
pub fn state_of(verb: &str, unit: &str) -> String {
    crate::ask::ask(
        Path::new(SYSTEMCTL),
        &["--user", verb, "--", unit],
        Duration::from_secs(10),
        &[],
        None,
    )
    .map(|p| p.stdout.trim().to_string())
    .unwrap_or_default()
}

/// Is lingering on for this user, so that the user's systemd, and the service, runs while nobody is logged in?
/// logind keeps a file of that name for each user it is on for.
pub fn lingers(user: &str) -> bool {
    Path::new("/var/lib/systemd/linger").join(user).exists()
}

pub fn user_name() -> Option<String> {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| std::env::var("LOGNAME").ok().filter(|u| !u.is_empty()))
}

/// What to say about lingering, when it is off.
pub fn linger_lines() -> Vec<String> {
    vec![
        "Lingering is off for you, so the service stops when you log out and starts at your next login.".into(),
        "To keep it running while you are logged out, and start it at boot:".into(),
        format!(
            "  sudo {LOGINCTL} enable-linger {}",
            user_name().unwrap_or_else(|| "$USER".into())
        ),
    ]
}

/// What `status` and `doctor` say of the service: None when there is no unit file.
pub fn summary(name: &str) -> Option<Check> {
    let file = unit_file(name).ok()?;
    if !file.exists() {
        return None;
    }
    let unit = format!("{name}.service");
    let reach = manager_answers();
    let (active, enabled) = match &reach {
        Ok(()) => (state_of("is-active", &unit), state_of("is-enabled", &unit)),
        Err(_) => (String::new(), String::new()),
    };
    let lingering = user_name().is_some_and(|u| lingers(&u));
    let said = format!(
        "{unit}: {}{}{}",
        if active.is_empty() {
            "state unknown"
        } else {
            &active
        },
        if enabled.is_empty() {
            String::new()
        } else {
            format!(", {enabled}")
        },
        if lingering { ", lingering" } else { "" }
    );
    Some(match (&reach, active.as_str()) {
        (Err(why), _) => check(
            "service",
            Status::Warn,
            format!("{unit} is installed, but {why}"),
            vec![],
        ),
        (_, "active") if !lingering && enabled == "enabled" => {
            check("service", Status::Warn, said, linger_lines())
        }
        (_, "active" | "activating" | "reloading") => check("service", Status::Pass, said, vec![]),
        _ => check(
            "service",
            Status::Warn,
            said,
            vec![
                format!("See why: workroom service logs{}", name_flag(name)),
                format!("Start it: workroom service start{}", name_flag(name)),
            ],
        ),
    })
}

/// The words that name the service in a command, for one that is not called `workroom`.
pub fn name_flag(name: &str) -> String {
    if name == "workroom" {
        String::new()
    } else {
        format!(" --name {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_linger_fix_is_for_a_person_to_run() {
        let lines = linger_lines().join("\n");
        assert!(lines.contains("loginctl enable-linger"), "{lines}");
        assert!(lines.contains("sudo "), "{lines}");
    }
}
