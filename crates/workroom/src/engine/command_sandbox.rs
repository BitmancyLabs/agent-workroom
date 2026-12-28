//! The sandbox of a command that is no agent: the project's check (`check.rs`), its setup (`setup.rs`) and a workflow's
//! command (`actions/command.rs`). What all of them are shown is said here and nowhere else; each adds what is its own.
//!
//! Area: Checks.

use super::how_runs::open_path;
use super::*;

/// What a command gives for its sandbox, or for its run with none.
pub(super) struct CommandSandbox<'a> {
    /// The word for what it is.
    pub what: &'a str,
    /// The folder of this one run.
    pub dir: &'a Path,
    pub agent: &'a AgentEntry,
    /// It runs with no sandbox.
    pub open: bool,
    /// The agent's own (`fenced_path`), with what the command has in front of it.
    pub path: Option<String>,
    /// The variables it comes with. Of these Workroom sets only `PATH` anew.
    pub env: BTreeMap<String, String>,
    /// How much its copy may hold.
    pub limits: fence::copy::Limits,
    /// The most memory it may hold, as systemd reads it.
    pub memory_max: String,
}

impl Engine {
    /// The start that every such command has, in a folder made empty for it.
    pub(super) fn command_start(&self, of: CommandSandbox) -> Result<Start, String> {
        emptied(of.dir)?;
        let mut start = self.start_for(of.what, of.dir, of.open);
        start.scratch = self.scratch_root()?;
        // In memory all the same when a step gives its command something that can be a key (`Spec::gets_a_secret`).
        start.home_on_disk = true;
        start.limits = of.limits;
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            let links = entry::SYSTEM_LINKS.to_string();
            start.ro_binds.push((links.clone(), links));
        }
        start.ro_binds.extend(of.agent.tool_binds());
        start.ro_binds.extend(of.agent.extra_ro.iter().cloned());
        start.env = of.env;
        let path = if of.open {
            Some(open_path(of.path))
        } else {
            of.path
        };
        if let Some(path) = path {
            start.env.insert("PATH".into(), path);
        }
        // Where the project's downloaded Python packages are (`packages.rs`). A value the command came with stays.
        if let Some(dir) = self.packages_shown(of.agent) {
            for (name, value) in packages::env_for(&dir, true) {
                start.env.entry(name.into()).or_insert(value);
            }
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists()
        {
            start.scope = Some(Scope {
                unit: None,
                memory_max: of.memory_max,
                tasks_max: sandbox_room::TASKS_MAX,
                extra_props: Vec::new(),
            });
        }
        Ok(start)
    }
}

/// Start it; the error is why not, in words.
pub(super) fn begin(start: Start) -> Result<Session, String> {
    #[cfg(test)]
    command_sandbox_tests::note(&start);
    let place = match start.backend {
        Backend::None => "its own copy of the work",
        Backend::Bwrap => "the sandbox",
    };
    Session::start(start).map_err(|e| format!("{place} could not be made: {e}"))
}

/// The folder of a run, private and empty. What a run that Workroom's end cut off left behind goes first: a task's runs
/// take the same name each time (`a12` for task 12), and the sandbox refuses a folder that is not empty. Runs of one name
/// never overlap: the agent's stand in a line (`check_line.rs`), and a check's name is its own.
fn emptied(dir: &Path) -> Result<(), String> {
    if let Ok(top) = fence::sys::open_dir_readable(dir) {
        let _ = fence::remove::empty_dir(&top);
    }
    crate::fsutil::private_dir(dir)
}

/// The run is over, and what was to come back is back: its folder goes.
pub(super) fn cleared(fence: Session, dir: &Path) {
    let _ = fence.discard();
    let _ = std::fs::remove_dir(dir);
}
