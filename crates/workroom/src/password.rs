//! The page's password, from the terminal. Without one the page answers only its own user on this machine; with one it
//! may also answer a browser elsewhere, once that browser has signed in.
//!
//! It is chosen either here, or in the browser: a start on another address with no password set prints a one-time
//! setup link, and the browser that opens it chooses the password (`api::Gate`).
//!
//! What a password is and how it is stored is `crates/signin`'s (`signin::password`), read here and by the rest of the
//! program as `crate::password`.
//!
//!   workroom password set | clear | status

use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

pub use basics::random::random;
pub use signin::password::*;

use crate::settings::{self, Settings};

/// `N` random bytes from the kernel in hexadecimal: a mark or a name no one can guess ahead.
pub fn random_hex<const N: usize>() -> Result<String, String> {
    random::<N>().map(|bytes| ledger::hex::hex(&bytes))
}

/// Read one line from the terminal without showing it, or from standard input when that is not a terminal.
pub(crate) fn read_secret(prompt: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.is_terminal() {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let was = rustix::termios::tcgetattr(&stdin)
            .map_err(|e| format!("cannot read the terminal: {e}"))?;
        let mut quiet = was.clone();
        quiet.local_modes.remove(rustix::termios::LocalModes::ECHO);
        rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &quiet)
            .map_err(|e| format!("cannot hide what is typed: {e}"))?;
        let read = stdin.lock().read_line(&mut line);
        let _ = rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &was);
        eprintln!();
        read.map_err(|e| format!("cannot read what was typed: {e}"))?;
    } else {
        stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("cannot read standard input: {e}"))?;
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

fn set(settings: &Settings) -> Result<String, String> {
    let path = file_for(settings.path.as_deref())
        .ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    let first = read_secret("New page password: ")?;
    acceptable(&first)?;
    if std::io::stdin().is_terminal() && read_secret("Again: ")? != first {
        return Err("the two passwords differ; nothing was saved".into());
    }
    choose(settings.path.as_deref(), &first)?;
    forget_sessions(settings.path.as_deref());
    Ok(format!(
        "page password saved in {}. Every browser that was signed in must sign in again.\n\
         To let other machines reach the page: `workroom start --host 0.0.0.0`, or `workroom config set host 0.0.0.0` \
         and start Workroom again.",
        path.display()
    ))
}

fn clear(settings: &Settings) -> Result<String, String> {
    let path = file_for(settings.path.as_deref())
        .ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok("no page password was set".into())
        }
        Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
    }
    forget_sessions(settings.path.as_deref());
    let mut out = "page password removed. Every browser that was signed in is signed out, and the page answers only \
                   this machine's own user."
        .to_string();
    if let Ok(addr) = settings::host(None, settings) {
        if !addr.is_loopback() {
            out.push_str(&format!(
                "\nThe setting host is {addr}: the next start prints a one-time link to choose a new password, or \
                 `workroom config unset host` keeps the page to this machine."
            ));
        }
    }
    Ok(out)
}

/// `workroom password`.
pub fn main(args: &[String]) -> ExitCode {
    let settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => return crate::cmdline::failed("password", why),
    };
    let done = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["set"] => set(&settings),
        ["clear"] => clear(&settings),
        ["status"] => {
            let at = file_for(settings.path.as_deref());
            Ok(match (is_set(settings.path.as_deref()), at) {
                (true, Some(p)) => format!("a page password is set ({})", p.display()),
                _ => {
                    "no page password is set: the page answers only this machine's own user".into()
                }
            })
        }
        _ => return crate::cmdline::usage("usage: workroom password set | clear | status"),
    };
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) => crate::cmdline::failed("password", why),
    }
}
