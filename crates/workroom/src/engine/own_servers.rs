//! Area: Accounts and agents.
//!
//! The model servers of the person's own, and which of them are off now, as they were last found. What waits for one that
//! is off, and when it is asked again, is `server_off.rs`'s.
//!
//! This is kept in memory alone: after a start of Workroom, the first turn that is to start asks.

use agent::server::ModelServer;

use super::model_server::Stands;
use super::*;

/// A server that is off.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Gone {
    pub(super) since: i64,
    pub(super) loading: bool,
    /// How often the clock has asked it, and when it asks next.
    looks: u32,
    next: i64,
    /// A thread asks it now.
    asked: bool,
}

/// How long the clock waits before it asks again, after `looks` looks.
fn pause(looks: u32) -> i64 {
    match looks {
        0 => 15,
        1 => 30,
        _ => 60,
    }
}

/// The servers that are off, by their address: two accounts on one server find it off together.
#[derive(Default)]
pub(super) struct ServersOff(Mutex<HashMap<String, Gone>>);

impl ServersOff {
    pub(super) fn of(&self, server: &str) -> Option<Gone> {
        lock(&self.0).get(server).cloned()
    }

    /// Keep how the server stands, as it was found at `now`. Whether it is off. A silent one stays as it was.
    pub(super) fn found(&self, server: &str, stands: Stands, now: i64) -> bool {
        let mut off = lock(&self.0);
        let loading = match stands {
            Stands::Answers => {
                off.remove(server);
                return false;
            }
            Stands::Silent => {
                if let Some(gone) = off.get_mut(server) {
                    gone.asked = false;
                }
                return off.contains_key(server);
            }
            Stands::Off => false,
            Stands::Loading => true,
        };
        off.entry(server.to_string())
            .and_modify(|gone| (gone.loading, gone.asked) = (loading, false))
            .or_insert(Gone {
                since: now,
                loading,
                looks: 0,
                next: now + pause(0),
                asked: false,
            });
        true
    }

    /// The servers to ask now, each marked as being asked. One of which `waited_for` says that nothing waits for it is
    /// forgotten: the next start asks it anyway.
    pub(super) fn due(&self, now: i64, waited_for: impl Fn(&str) -> bool) -> Vec<String> {
        let mut off = lock(&self.0);
        off.retain(|server, gone| gone.asked || waited_for(server));
        off.iter_mut()
            .filter(|(_, gone)| !gone.asked && gone.next <= now)
            .map(|(server, gone)| {
                gone.looks += 1;
                gone.next = now + pause(gone.looks);
                gone.asked = true;
                server.clone()
            })
            .collect()
    }
}

impl Engine {
    /// The model server of the person's own that an account runs on; none for a sign-in or a provider's key.
    pub(super) fn own_server(&self, account: &str) -> Option<ModelServer> {
        let agents = self.agents();
        let agent = budgets::agent_of_account(&agents, account)?;
        let server = agent.server.clone().filter(|s| s.key.is_none())?;
        // "Model only" never reaches one that isn't bridged: its start is refused, whether the server is there or not.
        (agent.kind != AgentKind::Model || server.bridged()).then_some(server)
    }

    /// Whether an account's model server was found off, for what comes next.
    pub(super) fn server_off(&self, account: &str) -> bool {
        self.gone(account).is_some()
    }

    pub(super) fn gone(&self, account: &str) -> Option<Gone> {
        self.servers_off.of(&self.own_server(account)?.base_url())
    }

    /// Whether a turn of the task on this account waits in line while the account's server is off. A team chat's agent
    /// does not: who speaks when is the chat's to say, and the others go on without it.
    pub(super) fn waits_for_server(&self, task_id: i64, account: &str) -> bool {
        self.server_off(account) && !self.in_a_team(task_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_asked_again_after_15_30_and_then_every_60_seconds_while_a_turn_waits() {
        let off = ServersOff::default();
        let (a, waits) = ("http://a", |_: &str| true);
        assert!(!off.found(a, Stands::Answers, 100) && !off.found(a, Stands::Silent, 100));
        assert!(off.found(a, Stands::Off, 100));
        let mut asked = Vec::new();
        for now in 100..400 {
            for server in off.due(now, waits) {
                asked.push(now - 100);
                assert!(off.due(now + 1000, waits).is_empty(), "asked already");
                // One that says nothing stays off, and so does one that loads.
                let stands = [Stands::Silent, Stands::Loading][asked.len() % 2];
                assert!(off.found(&server, stands, now));
            }
        }
        assert_eq!(asked, [15, 45, 105, 165, 225, 285]);
        // How long it is off counts from the first time.
        assert_eq!(off.of(a).map(|g| (g.since, g.loading)), Some((100, true)));
        // Nothing waits for it any more: it is asked no more, and forgotten.
        assert!(off.due(10_000, |_| false).is_empty() && off.of(a).is_none());
        // Back: nothing is kept of it.
        off.found(a, Stands::Loading, 5);
        assert!(!off.found(a, Stands::Answers, 6) && off.of(a).is_none());
    }
}
