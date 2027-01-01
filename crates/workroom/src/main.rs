//! `workroom`: the command line. `workroom start` serves the page that runs agents.

// First: its macro is used in the others.
#[macro_use]
mod test_hooks;

mod agent_files;
mod api;
mod ask;
mod backup;
mod budgets;
mod checks;
mod clock;
mod cmdline;
mod config_cli;
mod consent;
mod copy_size;
mod cron;
mod database;
mod db;
mod disk;
mod doctor;
mod engine;
mod first_project;
mod folders;
mod goals;
mod hooks;
mod https;
mod installed;
mod keys;
mod keys_cli;
mod look_back_cli;
mod machine_checks;
mod marks;
mod memory;
mod orgs;
mod page_reads;
mod password;
mod people;
mod pinned;
mod programs;
mod project_folder;
mod query;
mod record;
mod record_actions;
mod record_entry;
mod recorder;
mod rows;
mod run_check_cli;
mod runtimes;
mod said_index;
mod sandbox_tools;
mod service;
mod settings_checks;
mod setup;
mod signins;
mod task_cli;
mod task_state;
#[cfg(test)]
mod test_script;
mod tools_bridge;
mod track;
mod uid;
mod unseen;
mod usage_cli;
mod web;
mod workflows;
mod workspaces;
mod yaml;

use std::path::PathBuf;
use std::process::ExitCode;

// Crates of their own, named here so that every part reads them as `crate::settings` or `crate::paths`.
use basics::{fsutil, names, paths, words};
extern crate settings;

/// Where the data is: the folder named with `--home`, else the setting `home` (`WORKROOM_HOME`, then the settings
/// file), else `$XDG_DATA_HOME/workroom`, else `~/.local/share/workroom`.
pub fn home_folder(given: Option<String>) -> Result<PathBuf, String> {
    let settings = match given {
        // A folder given by hand needs nothing from the settings file, which may be the thing being mended.
        Some(_) => settings::Settings::load_from(None)?,
        None => settings::Settings::load()?,
    };
    settings::home_folder(given, &settings).ok_or(paths::NO_DATA_FOLDER.into())
}

/// What runs a command, with the words after its own.
type Run = fn(&[String]) -> ExitCode;

/// The commands: the word that names each, how the usage line shows it (none: it is not for a person to type), and
/// what runs it with the words after it. The usage line is made from this list, so no command is left out of it.
const COMMANDS: &[(&str, Option<&str>, Run)] = &[
    ("setup", Some("setup"), setup::main),
    ("start", Some("start"), api::main),
    ("task", Some("task COMMAND"), task_cli::main),
    ("doctor", Some("doctor"), doctor::main),
    ("service", Some("service COMMAND"), service::main),
    ("consent", Some("consent COMMAND"), consent::main),
    ("config", Some("config COMMAND"), config_cli::main),
    ("usage", Some("usage"), usage_cli::main),
    ("look-back", Some("look-back"), look_back_cli::main),
    ("password", Some("password COMMAND"), password::main), // leak-gate: allow subcommand name
    ("record", Some("record COMMAND"), record_main),
    ("database", Some("database COMMAND"), database::cli::main),
    (
        "wall-settings",
        Some("wall-settings [--home DIR]"),
        wall_settings,
    ),
    // The check the agent program asks before every tool call, inside the sandbox.
    ("wall-hook", None, wall_hook),
    // What Claude Code starts a tool program through, inside the sandbox (`agent::mcp::claude_config`).
    (agent::mcp::TOOL_START, None, tool_start),
    // What an agent with egress is started through, inside the sandbox: holds the Node debugger's port, then becomes
    // the agent (`fence::bwrap::Spec::hold_inspector`).
    (fence::bwrap::HOLD_PORTS, None, hold_ports),
    // Model only: the agent that is nothing but the model, inside the sandbox (docs/agents.md).
    ("chat-agent", None, chat_agent::main),
    // Workroom's run_check tool as a command, inside a task's sandbox (`run_check_cli.rs`).
    ("run-check", None, run_check_cli::main),
    // Workroom's own tools as a program, inside a task's sandbox, for an agent that takes no remote tools.
    ("workroom-tools", None, tools_bridge::main),
    // The same two for an agent with no sandbox, which is told where its session's socket is (`engine/no_sandbox.rs`).
    (RUN_CHECK_AT, None, |args| {
        at_socket(args, run_check_cli::main_at)
    }),
    (TOOLS_AT, None, |args| {
        at_socket(args, tools_bridge::main_at)
    }),
];

/// The words that name [`run_check_cli`] and [`tools_bridge`] with a socket as their first word.
pub(crate) const RUN_CHECK_AT: &str = "run-check-at";
pub(crate) const TOOLS_AT: &str = "workroom-tools-at";

fn at_socket(args: &[String], run: fn(&std::path::Path, &[String]) -> ExitCode) -> ExitCode {
    match args.split_first() {
        Some((sock, args)) => run(std::path::Path::new(sock), args),
        None => {
            eprintln!("workroom: this command is Workroom's own, for an agent's tools");
            ExitCode::from(2)
        }
    }
}

/// How `workroom` is used, as a wrong call prints it.
fn usage_line() -> String {
    let shown: Vec<&str> = COMMANDS.iter().filter_map(|c| c.1).collect();
    format!("usage: workroom --version | {}", shown.join(" | "))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Shown in a task's sandbox as `run-check`, it is that command and nothing else.
    if run_check_cli::called_so(std::env::args().next().as_deref()) {
        return run_check_cli::main(&args);
    }
    if tools_bridge::called_so(std::env::args().next().as_deref()) {
        return tools_bridge::main(&args);
    }
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("workroom {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(word) => match COMMANDS.iter().find(|c| c.0 == word) {
            Some((_, _, run)) => run(&args[1..]),
            None => cmdline::usage(&usage_line()),
        },
        None => cmdline::usage(&usage_line()),
    }
}

fn record_main(args: &[String]) -> ExitCode {
    let out = record::run(args, &mut std::io::stdin().lock());
    print!("{}", out.stdout);
    eprint!("{}", out.stderr);
    ExitCode::from(out.code)
}

fn wall_hook(args: &[String]) -> ExitCode {
    let (code, why) = agent::wall::hook_main(args, &mut std::io::stdin().lock());
    if !why.is_empty() {
        eprintln!("{why}");
    }
    ExitCode::from(code)
}

/// `tool-start -- PROGRAM WORDS...`: become PROGRAM, held to the list of system calls that a sandbox with no opening has.
/// A list that cannot be made or applied ends this with 70: the tool is not started without it.
fn tool_start(args: &[String]) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let [dashes, program, words @ ..] = args else {
        return cmdline::usage("usage: workroom tool-start -- PROGRAM WORDS...");
    };
    if dashes != "--" {
        return cmdline::usage("usage: workroom tool-start -- PROGRAM WORDS...");
    }
    let held = fence::seccomp::filter(fence::seccomp::Opening::None)
        .and_then(|filter| fence::sys::hold_to(&filter));
    if let Err(why) = held {
        eprintln!("workroom: the tool {program} was not started, because it could not be held to the sandbox's list of system calls: {why}");
        return ExitCode::from(70);
    }
    let why = std::process::Command::new(program).args(words).exec();
    eprintln!("workroom: the tool {program} could not be started: {why}");
    ExitCode::from(127)
}

/// `hold-ports -- PROGRAM WORDS...`: hold the Node debugger's port (`fence::bwrap::INSPECTOR_PORT`) on the fence's
/// loopback, then become PROGRAM. A Node runtime's inspector, which a command can ask to open with `SIGUSR1`, is then
/// refused the port. It stops the signal-only path; it rests on the agent not passing the inherited socket on to the
/// programs it runs (see `fence::sys::hold_port` for what it does and does not guarantee). A port that cannot be held
/// ends this with 70: the agent is not started with the port open (docs/architecture.md).
fn hold_ports(args: &[String]) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let [dashes, program, words @ ..] = args else {
        return cmdline::usage("usage: workroom hold-ports -- PROGRAM WORDS...");
    };
    if dashes != "--" {
        return cmdline::usage("usage: workroom hold-ports -- PROGRAM WORDS...");
    }
    if let Err(why) = fence::sys::hold_port(fence::bwrap::INSPECTOR_PORT) {
        eprintln!(
            "workroom: the agent {program} was not started, because the debugger port {} could not be held: {why}",
            fence::bwrap::INSPECTOR_PORT
        );
        return ExitCode::from(70);
    }
    let why = std::process::Command::new(program).args(words).exec();
    eprintln!("workroom: the agent {program} could not be started: {why}");
    ExitCode::from(127)
}

/// Print the settings that every sandbox shows the agent program, for whoever wants to read them.
fn wall_settings(args: &[String]) -> ExitCode {
    const USAGE: &str = "usage: workroom wall-settings [--home DIR]";
    let mut given = None;
    let mut words = cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match (word, words.value(word)) {
            ("--home", Ok(dir)) if given.is_none() => given = Some(dir),
            _ => return cmdline::usage(USAGE),
        }
    }
    let made = home_folder(given)
        .and_then(|h| std::path::absolute(&h).map_err(|e| e.to_string()))
        .map(|h| std::fs::canonicalize(&h).unwrap_or(h))
        .and_then(|h| agent::wall::settings(&h));
    match made {
        Ok(v) => {
            println!("{v:#}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_line_names_every_command_a_person_types_in_its_order() {
        assert_eq!(
            usage_line(),
            "usage: workroom --version | setup | start | task COMMAND | doctor | service COMMAND | consent COMMAND | config COMMAND | usage | look-back | password COMMAND | record COMMAND | database COMMAND | wall-settings [--home DIR]"
        );
        let names: Vec<&str> = COMMANDS.iter().map(|c| c.0).collect();
        for (i, name) in names.iter().enumerate() {
            assert!(!names[..i].contains(name), "{name} is in the list twice");
        }
    }
}
