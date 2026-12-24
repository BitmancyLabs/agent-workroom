//! How what works on a task runs: in the sandbox, or with none where the person chose that (`settings::sandbox_off`).
//!
//! It is asked before each start, of [`SandboxOff::answer`]: of a turn, a check, the project's setup, a workflow's
//! command and what an agent runs with `run_check`. It is never answered for any other reason: a sandbox that cannot be
//! made refuses the start. A task's checks and commands run as its agent does, since they run what the agent wrote: an
//! account whose API key only the sandbox keeps from the agent has them in the sandbox too. What Workroom does for a
//! project and for no task (its ready-made build) is always in the sandbox.
//!
//! Area: Accounts and agents.

use super::*;
use crate::settings::sandbox_off::{Began, Held, Runs, SandboxOff, AGENT_SANDBOX, SANDBOX_OFF};
use crate::settings::Settings;

/// The right by which something runs with no sandbox. Made by [`Engine::with_no_sandbox`] and at a turn's start only.
#[derive(Debug, Clone)]
pub(super) struct NoSandbox {
    pub task_id: i64,
    pub began: Began,
}

/// Who began the work, by who starts the turn and what set that off (`acting.rs`); none where Workroom itself goes on
/// with what was there: it sends a failed check back, or starts a cut turn again.
fn began_by(by: &str, principal: &str) -> Option<Began> {
    if by == "person" || principal == "person" {
        Some(Began::Person)
    } else if by == "workroom" && principal.is_empty() {
        None
    } else {
        Some(Began::ByItself)
    }
}

/// The PATH of a program with no sandbox: `named`, as the sandbox would have it, without the system's folders, and then
/// the person's own, where a command in their terminal finds its programs.
pub(super) fn open_path(named: Option<String>) -> String {
    let named = named.unwrap_or_default();
    let named = named.trim_end_matches(entry::FENCED_PATH);
    format!("{named}{}", std::env::var("PATH").unwrap_or_default())
}

impl Engine {
    /// What may run with no sandbox now: the settings' word, held to the organizations of this computer.
    fn sandbox_off(&self) -> SandboxOff {
        crate::orgs::sandbox_off_here(self.agents().sandbox_off.clone())
    }

    /// How the agent of a task runs.
    pub(super) fn agent_runs(&self, task_id: i64, agent: &AgentEntry, began: Began) -> R<Runs> {
        let task = self.task(task_id)?;
        let project = self.project(task.project_id)?;
        Ok(match self.sandbox_off().answer(project.folder(), began) {
            Runs::Open
                if agent
                    .server
                    .as_ref()
                    .is_some_and(|s| s.secret_header().is_some()) =>
            {
                Runs::Held(Held::Key)
            }
            Runs::Open if !self.parts_of(together::whose_parts(&task))?.is_empty() => {
                Runs::Held(Held::Several)
            }
            how => how,
        })
    }

    /// Who began the work of the task that `by` starts now: a turn, a check or a command. Where Workroom goes on with what was
    /// there, it is whoever began the turns before it; where nobody is known to have, nobody was there.
    pub(super) fn began(&self, task_id: i64, by: &str) -> Began {
        let principal = acting::acting_for().unwrap_or_default();
        began_by(by, &principal)
            .or_else(|| {
                let before = self.db(|c| {
                    db::one(
                        c,
                        "SELECT t.by, t.principal FROM turns t JOIN sessions s ON s.id = t.session_id \
                         WHERE s.task_id = ?1 AND NOT (t.by = 'workroom' AND t.principal = '') ORDER BY t.id DESC LIMIT 1",
                        params![task_id],
                    )
                });
                let before = before.ok().flatten()?;
                began_by(before["by"].as_str()?, before["principal"].as_str()?)
            })
            .unwrap_or(Began::ByItself)
    }

    /// The right by which what `by` starts now for a task runs with no sandbox, if it does.
    pub(super) fn with_no_sandbox(&self, task_id: i64, by: &str) -> Option<NoSandbox> {
        let agent = self.agent_of_task(task_id).ok()?;
        let began = self.began(task_id, by);
        (self.agent_runs(task_id, &agent, began).ok()? == Runs::Open)
            .then_some(NoSandbox { task_id, began })
    }

    /// Why what runs by this right may do so no longer, if it may not: the settings, or an organization, changed since.
    pub(super) fn no_longer(&self, by: &NoSandbox) -> Option<&'static str> {
        let agent = self.agent_of_task(by.task_id).ok()?;
        match self.agent_runs(by.task_id, &agent, by.began).ok()? {
            Runs::Open => None,
            Runs::Held(why) => Some(why.why()),
            Runs::Sandboxed => Some("its project's agents run in a sandbox again"),
        }
    }

    /// Does the task's agent work with no sandbox: as it runs now, or as it would on the person's next message.
    pub(super) fn has_no_sandbox(&self, task_id: i64) -> bool {
        let running = lock(&self.live)
            .values()
            .find(|live| live.task_id == task_id && lock(&live.turn).is_some())
            .map(|live| live.open.is_some());
        running.unwrap_or_else(|| self.with_no_sandbox(task_id, "person").is_some())
    }

    /// What a session is started with: in the sandbox, or with none.
    pub(super) fn start_for(&self, what: &str, dir: &Path, no_sandbox: bool) -> Start {
        let backend = if no_sandbox {
            Backend::None
        } else {
            Backend::Bwrap
        };
        let mut start = Start::new(backend, what, dir, &self.cfg.fence_bin);
        start.chosen = no_sandbox
            .then(|| {
                fence::none::Chosen::new(
                    "no sandbox for this project's agents (agent.sandbox = off)",
                )
            })
            .flatten();
        start
    }
}

/// Why a word that asks for no sandbox is not used as it stands, for the page: the row of `key` in the settings, or with
/// `dir` in that project's.
pub(super) fn not_as_set(s: &Settings, key: &str, dir: Option<&str>) -> Option<&'static str> {
    let set = s.sandbox_off();
    let here = crate::orgs::sandbox_off_here(set.clone());
    match key {
        SANDBOX_OFF if here != set => Some(
            "An organization on this computer allows less, and its limit holds for the whole computer.",
        ),
        AGENT_SANDBOX => match SandboxOff::answer(&here, dir.unwrap_or_default(), Began::Person) {
            Runs::Held(Held::Organization) => Some(
                "The sandbox stays on: an organization on this computer requires it, for the whole computer.",
            ),
            Runs::Held(_) => Some(
                "The sandbox stays on: this computer does not let agents work without one. That is Working without a sandbox, \
                 in Settings.",
            ),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_persons_own_start_is_a_persons() {
        for (by, principal, began) in [
            ("person", "", Some(Began::Person)),
            ("person", "message:3", Some(Began::Person)),
            ("workflow:o/w", "person", Some(Began::Person)),
            ("room:2", "person", Some(Began::Person)),
            ("workroom", "", None),
            ("workroom", "message:3", Some(Began::ByItself)),
            ("workflow:o/w", "schedule:o/w", Some(Began::ByItself)),
            ("workflow:o/w", "", Some(Began::ByItself)),
            ("", "", Some(Began::ByItself)),
        ] {
            assert_eq!(began_by(by, principal), began, "{by} for {principal}");
        }
    }
}
