//! What a tool of Workroom's own does for an agent outside its sandbox (a web request, a file made in its work copy)
//! is a request like any other: decided by the one gate ([`Engine::gate_permission`]) under the name of Claude Code's
//! own tool for it, or of the service's tool that is called (`services/`), so one rule, one card, one "always allow" and one kind of entry in the record hold for both. The
//! call waits here while the person decides.

use super::gate::{Asked, GateTurn, Looked};
use super::*;

/// The call a tool of Workroom's own came in with.
#[derive(Clone, Copy)]
pub(super) struct Called<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub turn_id: i64,
    pub caller: &'a proxy::Caller,
}

/// What the person is asked to allow.
pub(super) struct Wish {
    /// The name the rules go by: Claude Code's for a tool of its own like it, or a service's own tool
    /// (`mcp__ID__TOOL`).
    pub tool: String,
    /// It in a line, for the record and the notice.
    pub what: String,
    /// What the rules, the card and the record see.
    pub input: Value,
    /// What is looked at for the agent's sign-in.
    pub names: Looked,
    /// Why, in words, on the card; empty for nothing.
    pub description: String,
    /// It changes a file of the work copy, which a task that accepts edits allows.
    pub edit: bool,
    /// How an answer to the agent begins when it is not done: `Nothing was sent`.
    pub undone: &'static str,
}

impl Engine {
    /// Wait until it is allowed, by a rule or by the person: then the session it is done for. An error says why it is
    /// not done.
    pub(super) fn allowed(&self, called: &Called, wish: Wish) -> R<Arc<Live>> {
        self.allowed_by(called, wish).map(|(live, _)| live)
    }

    /// The same, and whether it was the person who allowed this very request.
    pub(super) fn allowed_by(&self, called: &Called, wish: Wish) -> R<(Arc<Live>, bool)> {
        let (sid, task_id, turn_id) = (called.sid, called.task_id, called.turn_id);
        let live = lock(&self.live)
            .get(&sid)
            .cloned()
            .ok_or_else(|| no(409, "no turn of yours is running"))?;
        let task = self.task(task_id)?;
        let rules = self.agent_in_turn(task_id, &live)?.rules;
        let turn = GateTurn {
            sid,
            task_id,
            turn_id,
            rules: &rules,
            mode: &task.mode,
            read_only: self.access_of(turn_id).read_only(),
        };
        let (to, answer) = sync_channel::<Value>(1);
        let (tool, undone) = (wish.tool, wish.undone);
        let asked = Asked {
            tool: tool.clone(),
            what: wish.what,
            names: wish.names,
            call: Value::Null,
            description: match wish.description {
                said if said.is_empty() => Value::Null,
                said => Value::String(said),
            },
            question: false,
            request_id: String::new(),
            shown_max: 6000,
            edits_accepted_here: wish.edit,
            pending: Pending::Workroom { to },
            input: wish.input,
        };
        // None until the gate decides it by itself: then whether it allowed it, and why.
        let decided = std::cell::RefCell::new(None);
        let asks = self.gate_permission(&live, &turn, asked, &|allowed, why| {
            *decided.borrow_mut() = Some((allowed, why.to_string()));
        });
        let by_person = asks.is_some();
        match (asks, decided.into_inner()) {
            (Some(perm_id), _) => {
                let handed = self
                    .wait_for_person(
                        &live,
                        called.caller,
                        (task_id, sid),
                        perm_id,
                        &tool,
                        &answer,
                    )
                    .map_err(|why| {
                        no(
                            409,
                            format!("{undone}: the person did not allow it in time ({why})."),
                        )
                    })?;
                if handed["allowed"] != true {
                    let why = handed["declined"].as_str().unwrap_or("");
                    return Err(no(403, format!("{undone}. {why}")));
                }
            }
            (None, Some((true, _))) => {}
            (None, refused) => {
                let why = refused.map(|(_, why)| why).unwrap_or_default();
                return Err(no(403, format!("{undone}. {why}")));
            }
        }
        // The person may have withdrawn "Before you start", or stopped the turn, while this waited.
        self.require_consent()?;
        if live.stop_asked.load(Ordering::SeqCst) {
            return Err(no(409, format!("{undone}: your turn was stopped.")));
        }
        Ok((live, by_person))
    }
}
