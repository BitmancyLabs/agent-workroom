//! The shell that runs a command the person wrote for a project (its check and prepare step, `run_check`, its setup,
//! and the command after Finish): bash where the machine has it, else `/bin/sh`.
//!
//! These ran with `/bin/sh` before, which is dash on Debian and Ubuntu. Bash is used as it is, but for one thing:
//! there `set -e` holds inside `$(...)`, as in dash. Without it a check that failed there would go on, and pass.
//! What differs from sh is in docs/architecture.md. How each part of a command ended, and not only its last, is
//! `parts/`.

use super::parts::Followed;
use super::*;

/// By their whole paths: a sandbox shows the machine's `/usr`, but has a PATH of its own.
const BASH: [&str; 2] = ["/usr/bin/bash", "/bin/bash"];

/// The bash option that makes `set -e` hold inside `$(...)`.
const ERREXIT: &str = "inherit_errexit";
/// How it is turned on, before the command ([`with_option`]).
pub(super) const OPTION: &str = "shopt -s inherit_errexit 2>/dev/null || :; ";
/// How what follows a command's parts ends, which stands between the two ([`Followed::before`]).
const FOLLOWS: &str = "' DEBUG; ";

/// What bash printed, without what stands before the command on its first line: bash prints that line when it cannot
/// read the command.
pub(super) fn without_ours(said: &str) -> String {
    let mut out = String::new();
    for line in said.split_inclusive('\n') {
        let Some((before, rest)) = line.split_once(OPTION) else {
            out.push_str(line);
            continue;
        };
        let traps = rest.starts_with("exec ") && rest.contains("_workroom");
        let command = rest.split_once(FOLLOWS).filter(|_| traps);
        out.extend([before, command.map_or(rest, |(_, command)| command)]);
    }
    out
}

/// The shell that runs `command`, and what it is given after `-c`.
pub(super) fn line(command: &str) -> (&'static str, String) {
    match first_there(&BASH) {
        Some(bash) => (bash, with_option(ERREXIT, command)),
        None => ("/bin/sh", command.to_string()),
    }
}

/// The whole command line that runs `command`.
pub(super) fn argv(command: &str) -> Vec<OsString> {
    let (shell, line) = line(command);
    vec![shell.into(), "-c".into(), line.into()]
}

/// The same, with the end of each part of `command` made known ([`parts`]): what runs it, and what reads that.
pub(super) fn followed(command: &str) -> (Followed, Vec<OsString>) {
    let bash = first_there(&BASH).is_some();
    let followed = Followed::new(command, bash);
    let argv = argv(&format!("{}{command}", followed.before()));
    (followed, argv)
}

/// The same for a command run outside a sandbox, whose parts' ends are written to the file that the variable `file`
/// names there: the shell, its line, and what reads that.
pub(super) fn followed_to(command: &str, file: &str) -> (Followed, &'static str, String) {
    let bash = first_there(&BASH).is_some();
    let followed = Followed::to(command, bash, &format!(">\"${file}\""));
    let (shell, line) = line(&format!("{}{command}", followed.before()));
    (followed, shell, line)
}

/// What reads how the parts of `command` ended when an earlier [`followed_to`] ran it, by the mark kept from then.
pub(super) fn followed_before(command: &str, mark: Option<String>) -> Followed {
    Followed::to(command, first_there(&BASH).is_some(), "").marked(mark)
}

fn first_there(paths: &[&'static str]) -> Option<&'static str> {
    paths.iter().copied().find(|p| Path::new(p).is_file())
}

/// `command` with a bash option on. A bash that does not know the option (`inherit_errexit` came with 4.4) runs the
/// command without it; given as `-O`, it would refuse to run anything. On the command's own first line, so the line
/// numbers bash names stay the command's.
fn with_option(option: &str, command: &str) -> String {
    format!("shopt -s {option} 2>/dev/null || :; {command}")
}

/// Why bash itself ended a command with 127, where that was not a program it could not find: an unset variable under
/// `set -u`, or `${NAME:?...}`. Read from the last line of `output` that says either
/// (`/usr/bin/bash: line 1: NAME: unbound variable`).
pub(super) fn stopped_at(output: &str) -> Option<&str> {
    for line in output.lines().rev().map(str::trim_end) {
        if line.ends_with("not found") || line.ends_with("No such file or directory") {
            return None;
        }
        let said = line
            .split_once(": line ")
            .and_then(|(_, rest)| rest.split_once(": "))
            .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if let Some((_, said)) = said {
            return Some(said);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How `line` ended under `shell`, and both of its outputs, stdout first.
    fn run(shell: &str, line: &str) -> (Option<i32>, String) {
        let out = Command::new(shell)
            .args(["-c", line])
            .env_clear()
            .output()
            .expect("the shell starts");
        let said = [out.stdout, out.stderr].concat();
        (
            out.status.code(),
            String::from_utf8_lossy(&said).into_owned(),
        )
    }

    fn run_as_a_project_does(command: &str) -> (Option<i32>, String) {
        let (shell, line) = line(command);
        run(shell, &line)
    }

    fn no_bash() -> bool {
        let none = first_there(&BASH).is_none();
        if none {
            eprintln!("NOT RUN: there is no bash on this machine");
        }
        none
    }

    #[test]
    fn a_command_that_needs_bash_runs() {
        if no_bash() {
            return;
        }
        let pipefail = run_as_a_project_does("set -o pipefail; false | true");
        assert_eq!(pipefail, (Some(1), String::new()));
        let test = run_as_a_project_does("[[ abc == a* ]] && echo yes");
        assert_eq!(test, (Some(0), "yes\n".into()));
    }

    #[test]
    fn the_first_bash_there_is_used_and_none_leaves_sh() {
        assert_eq!(first_there(&["/nowhere/bash", "/bin/sh"]), Some("/bin/sh"));
        assert_eq!(first_there(&["/nowhere/bash", "/nowhere/else"]), None);
    }

    #[test]
    fn a_failure_inside_a_substitution_stops_a_command_under_set_e() {
        assert_eq!(
            run_as_a_project_does("set -e; x=$(false; echo hi); echo went on"),
            (Some(1), String::new())
        );
    }

    #[test]
    fn a_bash_that_does_not_know_the_option_runs_the_command() {
        let Some(bash) = first_there(&BASH) else {
            return;
        };
        let line = with_option("no_such_option", "echo ran $?; exit 3");
        assert_eq!(run(bash, &line), (Some(3), "ran 0\n".into()));
    }

    #[test]
    fn a_127_that_is_no_missing_program_is_told_from_one_that_is() {
        if no_bash() {
            return;
        }
        let why = |command: &str| {
            let (code, said) = run_as_a_project_does(command);
            assert_eq!(code, Some(127), "{said}");
            stopped_at(&said).map(str::to_string)
        };
        let unset = Some("nope: unbound variable".to_string());
        assert_eq!(why("set -u; echo $nope"), unset);
        assert_eq!(why("no-such-program; set -u; echo $nope"), unset);
        assert_eq!(why("echo ${nope:?set it}"), Some("nope: set it".into()));
        assert_eq!(why("no-such-program"), None);
        assert_eq!(why("./no-such-program"), None);
        assert_eq!(why("exec no-such-program"), None);
        assert_eq!(stopped_at("a program's own words\n"), None);
    }
}
