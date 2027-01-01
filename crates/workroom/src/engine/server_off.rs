//! Area: Turns.
//!
//! A model server of the person's own that is off: work that needs it waits, and goes on by itself once it answers.
//!
//! A server at home is restarted for another model, its computer sleeps, its tunnel falls. A turn that starts then, or
//! runs then, can only fail, and nothing of that is the agent's or the person's to repair. So Workroom asks the server
//! itself ([`model_server::stands`]):
//!
//! - **Before a turn starts** on an account with such a server ([`Engine::ask_its_server`]): while it is off, the turn
//!   takes no place and waits in the line of turns (`turn_line.rs`), which says why, survives a restart and is the
//!   person's to change, as for any turn there.
//! - **After a turn failed** on it ([`Engine::its_server_is_off`]): when the server is off then, that is what cut the
//!   turn. It is asked before the turn's end is written, and only where the agent's own program ran and failed. The
//!   turn starts again with the request as it first was, from the same line. One request runs [`MOST_RUNS`] times at
//!   most: a request that itself brings the server down is then left to the person.
//! - **Until it is back** the clock asks it again, after 15 seconds, 30 seconds and then every minute, and only while a
//!   turn waits for it ([`Engine::server_tick`]). Of the accounts where a person said work may go on
//!   (`agent.fallback`) only those on a model server of their own take it meanwhile: a server that is off must not send
//!   private work to a provider, or spend there.
//!
//! Off is: nothing listens at its address, it ends the connection without an answer (a tunnel whose other end is gone),
//! or it says that it can't serve yet (502, 503 while it loads its model, 504). Any other answer is a server that is
//! there, also one that refuses the password or doesn't know the model: waiting helps with neither. One that says
//! nothing at all in time counts as off only where the request's last turn failed on it, or where it was off already: it
//! may only be busy.
//!
//! Which servers are off is kept in `own_servers.rs`.

use agent::server::ModelServer;

use super::model_server::{self, Stands};
use super::rest::{self, AfterLimit};
use super::turn::TurnAfter;
use super::*;

/// How often one request runs in all, when its server is off each time it failed.
pub(super) const MOST_RUNS: u32 = 3;
/// How often a server that says nothing is asked after a failed turn, before that counts as off.
const SILENT_ASKS: u32 = 3;

/// What the agent is told when the turn its model server cut starts again: on that server, or on another account that the
/// person or `agent.fallback` gave the task meanwhile.
fn again_prompt(request: &str, access: Access) -> String {
    if rest::is_agent_command(request) {
        return request.trim().to_string();
    }
    let on = access.goes_on("Nothing of the work is lost: go on from where it is.");
    format!("Your last turn was cut off because its model server stopped answering. {on} The request was:\n\n{request}")
}

/// What the person is told of a turn that the server of `name` cut and that starts again.
fn cut_words(name: &str, access: Access) -> String {
    let work = if access.tries() {
        "The item's work is as it was, and what the agent had tried in its copy is gone"
    } else {
        "Nothing of the work is lost"
    };
    format!(
        "The model server of {name} stopped answering, which cut this turn. {work}: Workroom starts the turn again by \
         itself once the server answers."
    )
}

impl Engine {
    /// Before a turn starts: ask the model server of the account it would run on how it stands, so that the turn waits
    /// when that is off. Takes as long as the server takes, a few seconds at most: call it with the task's gate let go.
    pub(super) fn ask_its_server(&self, task_id: i64, extra: &composer::Extra) {
        let Some(server) = self
            .account_for(task_id, extra)
            .and_then(|account| self.own_server(&account))
        else {
            return;
        };
        let stands = match model_server::stands(&server) {
            // The last turn failed on it, and it says nothing still.
            Stands::Silent if extra.server_cuts > 0 => Stands::Off,
            stands => stands,
        };
        self.server_found(&server, stands);
    }

    /// Keep how a server was found. Whether it is off. What waited for one that is back starts.
    fn server_found(&self, server: &ModelServer, stands: Stands) -> bool {
        let at = server.base_url();
        let was = self.servers_off.of(&at).is_some();
        let off = self.servers_off.found(&at, stands, crate::clock::clock());
        if was && !off {
            self.line_changed();
            self.line_soon();
        }
        off
    }

    /// Why a turn of the line can't start yet: the server of the account it would run on is off, and no account of
    /// `agent.fallback` takes over.
    pub(super) fn server_holds(&self, task_id: i64, extra: &composer::Extra) -> Option<String> {
        let account = self.account_for(task_id, extra)?;
        let gone = self.gone(&account)?;
        if self.fallback_from(&account, task_id).is_some() {
            return None;
        }
        Some(format!(
            "the model server of {} {} (since {})",
            self.account_name(&account),
            if gone.loading {
                "is still loading its model"
            } else {
                "doesn't answer"
            },
            rest::when(gone.since)
        ))
    }

    /// Whether the model server of a turn that failed is off, so that this is what failed it. A server that says
    /// nothing is asked [`SILENT_ASKS`] times, which takes some seconds; a stop meanwhile ends the asking.
    pub(super) fn its_server_is_off(&self, live: &Live, ctx: &TurnCtx) -> bool {
        if self.in_a_team(ctx.task_id) {
            return false;
        }
        let Some(server) = self.own_server(&self.agent_id(ctx.task_id)) else {
            return false;
        };
        for _ in 0..SILENT_ASKS {
            if live.stop_asked.load(Ordering::SeqCst) {
                return false;
            }
            let stands = model_server::stands(&server);
            if stands != Stands::Silent {
                return self.server_found(&server, stands);
            }
        }
        self.server_found(&server, Stands::Off)
    }

    /// What follows a turn that its model server failed by being off, said on the task.
    pub(super) fn follows_server_off(&self, ctx: &TurnCtx) -> TurnAfter {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let account = self.agent_id(task_id);
        let runs = ctx.extra.server_cuts + 1;
        let again = runs < MOST_RUNS;
        self.note(
            task_id,
            "workroom",
            "turn.server_off",
            json!({"account": account, "session": sid, "turn": ctx.turn_id, "runs": runs, "starts_again": again}),
        );
        let name = self.account_name(&account);
        if !again {
            let said = format!(
                "The model server of {name} was off again when this turn failed. That was so {MOST_RUNS} times in a row \
                 for this request, which may itself bring the server down, so Workroom does not start it again. Look at \
                 the server, then send a message to go on, or give the task another account."
            );
            let said = self.once_kept(task_id, &said);
            self.tell_failed(task_id, sid, &said);
            self.set_task_for_sure(task_id, TaskState::Idle, &clip_ends(&said, 300));
            return TurnAfter::Done;
        }
        self.tell(task_id, sid, &cut_words(&name, ctx.access));
        let (chain, hop) = self.chain_of(ctx.turn_id);
        let mut extra = composer::Extra {
            after_restart: Some(AfterLimit { chain, hop }),
            server_cuts: runs,
            request: rest::asked(ctx).to_string(),
            said: ctx.extra.said.clone(),
            heard: ctx.extra.heard.clone(),
            ..Default::default()
        };
        // The program never came to a conversation that holds what was attached: it goes with the request again.
        let none_yet = self
            .row("sessions", sid)
            .is_ok_and(|s| s["agent_session"].as_str().unwrap_or("").is_empty());
        if none_yet {
            extra.images = ctx.extra.images.clone();
            extra.files = ctx.extra.files.clone();
            extra.docs = ctx.extra.docs.clone();
        }
        TurnAfter::Again {
            prompt: again_prompt(rest::asked(ctx), ctx.access),
            by: ctx.by.clone(),
            extra: Box::new(extra),
        }
    }

    /// Ask the servers that are off again, those that are due, while a turn waits for them.
    pub(super) fn server_tick(self: &Arc<Self>, now: i64) {
        let waiting: HashMap<String, ModelServer> = self
            .accounts_in_line()
            .into_iter()
            .filter_map(|account| self.own_server(&account))
            .map(|s| (s.base_url(), s))
            .collect();
        for at in self
            .servers_off
            .due(now, |server| waiting.contains_key(server))
        {
            let Some(server) = waiting.get(&at).cloned() else {
                continue;
            };
            let me = self.clone();
            let asked = std::thread::Builder::new()
                .name("server-off".into())
                .spawn(move || {
                    let stands = model_server::stands(&server);
                    me.server_found(&server, stands);
                });
            if asked.is_err() {
                self.servers_off.found(&at, Stands::Silent, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_goes_again_as_it_was_and_a_command_bare() {
        assert_eq!(again_prompt(" /compact ", Access::Tries), "/compact");
        let again = again_prompt("fix it", Access::Writes);
        assert!(again.starts_with("Your last turn was cut off") && again.ends_with("\n\nfix it"));
    }

    #[test]
    fn a_cut_turn_that_tried_things_is_not_said_to_have_lost_nothing() {
        for access in [Access::Writes, Access::Reads] {
            assert!(cut_words("Mine", access).contains("Nothing of the work is lost"));
        }
        let said = cut_words("Mine", Access::Tries);
        assert!(!said.contains("Nothing of the work is lost"), "{said}");
        assert!(
            said.contains("The item's work is as it was")
                && said.contains("tried in its copy is gone"),
            "{said}"
        );
    }
}
