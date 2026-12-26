//! Area: Accounts and agents.
//!
//! A named agent the person paused (docs/agents.md, "Pause an agent"): which agents that are, and whether a task's agent
//! is one of them. While one is paused no turn starts as it, in no project, chat or step of a workflow: the turn waits in
//! the line of turns (`turn_line.rs`), which asks here as it asks for a paused project, and a start asks here again when
//! its turn is written. What pressing Pause and Start again does is in `agent_stop.rs`.
//!
//! - **Kept in the database alone** (`agent_pauses`), not in the agent's file: that is copied to other computers. So a
//!   pause outlives a restart, a change of the file and the agent itself.
//! - **An agent is one life of an id** (`crate::track`): the agent made later under a removed one's id is another, and is
//!   not paused. A task holds the version of the file it runs with, which says whose it is. Where the start of a turn reads
//!   the file again, it is the agent the id names now. Where nothing says which one a task runs as, any pause of its id
//!   holds it.

use super::*;
use crate::track::{self, LIFE_UNKNOWN};

/// The end of a turn (`turns.ended_kind`) that Workroom ended because its agent was paused, to go on with it later; and in
/// the line (`turn_line.again`), a turn that goes on after that.
pub(super) const PAUSE: &str = "pause";
/// The same in the line, once the person has taken the task from that agent.
pub(super) const GIVEN: &str = "given";

/// What an agent is told first when a turn that its pause stopped goes on; and what the one is told that the person gave
/// the work to instead.
pub(super) const STARTED_AGAIN: &str =
    "The person paused you while you worked on your last turn, so that turn was stopped, and they have started you again now.";
pub(super) const GIVEN_TO_YOU: &str =
    "The person paused the agent that had this work, which stopped its last turn, and has given the work to you now.";

/// A named agent that is paused.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pause {
    pub(super) org: String,
    pub(super) agent: String,
    pub(super) life: i64,
    pub(super) name: String,
    pub(super) since: i64,
}

impl Pause {
    fn of(row: &Value) -> Pause {
        let text = |k: &str| row[k].as_str().unwrap_or("").to_string();
        Pause {
            org: text("org"),
            agent: text("agent"),
            life: row["life"].as_i64().unwrap_or(0),
            name: text("name"),
            since: row["since"].as_i64().unwrap_or(0),
        }
    }

    /// Why a turn of it waits, for a person.
    pub(super) fn why(&self) -> String {
        format!("You paused {} at {}", self.name, rest::when(self.since))
    }

    /// Whether an agent that `id` of `org` names is this one, in the life `life`.
    pub(super) fn is_of(&self, org: &str, id: &str, life: i64) -> bool {
        self.org == org && self.agent == id && (life == self.life || life == LIFE_UNKNOWN)
    }
}

/// Every paused agent, in the order they were paused.
pub(super) fn all(c: &Connection) -> Result<Vec<Pause>, String> {
    let rows = db::rows(
        c,
        "SELECT * FROM agent_pauses ORDER BY since, org, agent, life",
        [],
    )?;
    Ok(rows.iter().map(Pause::of).collect())
}

/// The pauses of an id, of whichever life.
fn of_id(c: &Connection, org: &str, agent: &str) -> Result<Vec<Pause>, String> {
    if agent.is_empty() {
        return Ok(Vec::new());
    }
    let rows = db::rows(
        c,
        "SELECT * FROM agent_pauses WHERE org = ?1 AND agent = ?2 ORDER BY life",
        params![org, agent],
    )?;
    Ok(rows.iter().map(Pause::of).collect())
}

/// The pause that holds the agent `who` names: a task's row, or the agent it was made to run as where a step has put
/// another on it.
pub(super) fn holds(c: &Connection, org: &str, who: &Value) -> Result<Option<Pause>, String> {
    let agent = who["named_agent"].as_str().unwrap_or("");
    let paused = of_id(c, org, agent)?;
    if paused.is_empty() {
        return Ok(None);
    }
    let life = track::version_of(c, org, agent, who)?.map_or(LIFE_UNKNOWN, |v| v.life);
    Ok(paused.into_iter().find(|p| p.is_of(org, agent, life)))
}

impl Engine {
    pub(super) fn agents_paused(&self) -> Vec<Pause> {
        self.db(all).unwrap_or_default()
    }

    /// The pause of the agent a task's row names, or of the one it was made to run as (`own`). A side question is held by
    /// the pause of its task's agent: what it copied of that one does not say which it is.
    pub(super) fn paused_on(&self, task: &Value, own: bool) -> Option<Pause> {
        let task = self.counted_on(task);
        let org = crate::budgets::org_of(&task);
        let who = who_runs::own_in(&task)
            .filter(|_| own)
            .map_or_else(|| task.clone(), |who| json!(who));
        self.db(|c| holds(c, &org, &who)).ok().flatten()
    }

    /// The pause of the agent an id names now, as the start of a turn that reads its file finds it. The file is looked at
    /// first: one made by hand in place of a removed one is another agent.
    pub(super) fn paused_by_file(&self, org: &str, agent: &str) -> Option<Pause> {
        let paused = self.db(|c| of_id(c, org, agent)).ok()?;
        if paused.is_empty() {
            return None;
        }
        if let Ok(a) = agents_page::named_agent(org, agent) {
            self.agent_file_now(org, &a);
        }
        let life = self.life_seen(org, agent, false).unwrap_or(LIFE_UNKNOWN);
        paused.into_iter().find(|p| p.is_of(org, agent, life))
    }

    /// The line found that this pause holds the task's turn, or that none does.
    pub(super) fn pause_found(&self, task_id: i64, pause: Option<Pause>) {
        let held = &mut lock(&self.paused_looks);
        match pause {
            Some(pause) => held.insert(task_id, pause),
            None => held.remove(&task_id),
        };
    }

    /// The pause that holds the turn of a task that waits in line, for whoever asks from below the line itself: as the
    /// line found it last, which knows the agent that takes the turn.
    pub(super) fn paused_in_line(&self, task_id: i64) -> Option<Pause> {
        let found = lock(&self.paused_looks).get(&task_id).cloned()?;
        (self.in_line(task_id) && self.agents_paused().contains(&found)).then_some(found)
    }

    /// The pause of the agent at work on the task, whose turn is let finish: nothing new is given to it.
    pub(super) fn paused_at_work(&self, task_id: i64) -> Option<Pause> {
        self.paused_on(&self.row("tasks", task_id).ok()?, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_is_of_one_life_and_of_one_organization_and_holds_what_nobody_can_tell_apart() {
        let p = Pause {
            org: "default".into(),
            agent: "careful".into(),
            life: 2,
            name: "Careful reviewer".into(),
            since: 0,
        };
        assert!(p.is_of("default", "careful", 2));
        assert!(!p.is_of("default", "careful", 3), "made later");
        assert!(!p.is_of("other", "careful", 2));
        assert!(!p.is_of("default", "quick", 2));
        assert!(p.is_of("default", "careful", LIFE_UNKNOWN));
        assert!(p.why().starts_with("You paused Careful reviewer at 19"));
    }
}
