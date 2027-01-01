//! The agent that wrote an item's work sees to it when Workroom itself asks for something: to combine it with newer
//! work of the project, or to mend what the project's check found.
//!
//! An item on a workflow of the person's own goes through several agents: one plans it, one writes it, one only reads
//! it. When Workroom then has something to ask about the work, the item often rests in a step of nobody's, and the one
//! who knows every line is neither the item's own agent nor the one that ran last. (A failed check of such an item goes
//! back when the person says so, or by its workflow, which names the agent.) [`Engine::who_combines`] is the one
//! place that decides who is asked:
//!
//! - **the writer**: the agent of the last turn that changed the work ([`WROTE`]), with its own model and account, in
//!   its own conversation where that is there still, so that it doesn't read everything again;
//! - where the writer cannot run now (its file is gone, its account rests or is signed out), **the agent of the item's
//!   step**, or the item's own agent where the step names none or only reads. That is said in one line.
//!
//! Such a turn may change the work whatever the step says of its own agent's access. It is no turn of the step where
//! somebody else than the step's agent takes it, nor when it combines: the item stays where it was
//! (`flow_turn_end`). An item on the built-in workflow has one agent, and nothing here is about it.

use super::combining::Told;
use super::*;

/// The key of the item's kept facts (`workflow_kept`) that says who wrote its work, and in which conversation.
pub(super) const WROTE: &str = "wrote";
/// The key that says what Workroom asked in the item's newest turn of that kind.
const ASKED: &str = "workroom_asked";
/// The key that names the conversations in which a turn tried things in a copy (`access: try`), each until its agent is
/// told that they are gone.
const TRIED_IN: &str = "tried_in";
/// The key that says on which account a stopped turn goes on ([`Engine::keep_on_account`]).
const STAYS_ON: &str = "stays_on";
/// How long after its last turn an agent that comes back to an item goes on in its conversation, in seconds. Model
/// services keep what they read of a conversation for an hour at most; after that, all of it is read and paid again.
const GOES_ON_SECS: i64 = 3600;
/// Why the writer is passed over once its turn ended for it.
pub(super) const SIGNED_OUT: &str = "its account is not signed in any more";

/// What Workroom asks an agent for by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Ask {
    /// Nothing of its own: a person's message, a step's start, a message of another agent.
    #[default]
    Nothing,
    /// To combine the work with newer work of the project.
    Combine,
    /// To mend what the project's check found.
    Mend,
}

impl Ask {
    pub(super) fn word(self) -> &'static str {
        match self {
            Ask::Nothing => "",
            Ask::Combine => "combine",
            Ask::Mend => "mend",
        }
    }

    pub(super) fn of(word: &str) -> Ask {
        match word {
            "combine" => Ask::Combine,
            "mend" => Ask::Mend,
            _ => Ask::Nothing,
        }
    }
}

/// Who is asked, and why it is not the one who wrote the work.
#[derive(Debug, PartialEq)]
pub(super) struct Combines {
    /// A named agent's id; empty for the item's own agent where that is none.
    agent: String,
    /// What a person calls it.
    pub name: String,
    /// Whose it is: `writer`, `step` or `item`.
    of: &'static str,
    /// The writer's name and why it cannot run now, where another one is asked for that reason.
    instead: Option<(String, String)>,
}

impl Combines {
    /// For the page.
    pub(super) fn shown(&self) -> Value {
        json!({"agent": self.agent, "name": self.name, "of": self.of,
            "instead_of": self.instead.as_ref().map(|(name, _)| name), "why": self.instead.as_ref().map(|(_, why)| why)})
    }

    /// The one line that says why it is not the writer.
    fn instead_said(&self) -> Option<String> {
        self.instead.as_ref().map(|(name, why)| {
            format!(
                "{name} wrote this work and cannot take this turn: {why}. {} takes it instead.",
                self.name
            )
        })
    }
}

/// The agent chosen for something Workroom asks.
pub(super) struct ForAsk {
    pub switch: Option<actions::AgentSwitch>,
    /// Said on the item once the turn has begun.
    pub instead: Option<String>,
    /// The turn is not one of the item's step.
    pub stays: bool,
    /// The one who wrote the work takes it.
    pub writer: bool,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// Whether the start of a turn puts the agent of the item's step on it, or the item's own where the step names none: when
/// no step's action starts it (a person's message, Workroom's own request), or it was `cut` and starts again. A step's
/// own turn has its agent on the item since the step started it.
pub(super) fn put_anew(by: &str, cut: bool) -> bool {
    by == "person" || by == "workroom" || cut
}

/// What the start of a turn takes its agent from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
    /// The item's row, as it is.
    Row,
    /// What is kept of the agent the item was made to run as, where a step has put another on it.
    Own,
    /// The agent's file, as it is now.
    File,
}

/// The step an item is in and how often it came there: another word once it has moved, or runs the step again.
pub(super) fn visit_of(task: &Value) -> String {
    let step = text(task, "step");
    let visits: Value = serde_json::from_str(text(task, "visits")).unwrap_or_default();
    format!("{step}/{}", visits[step].as_i64().unwrap_or(0))
}

/// The columns of `resume_after_limit`: all of a turn that is to start again.
const AGAIN: &str = "session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, why, held, extra, person_id";

/// Where the row of a turn Workroom asked for keeps the one of the step's that waited before it.
const BEHIND: &str = "behind";

/// Whether a row of `resume_after_limit` is of a turn Workroom asked for, and the row of the step's it keeps.
pub(super) fn ask_and_behind(row: &Value) -> (bool, Value) {
    let kept: Value = serde_json::from_str(text(row, "extra")).unwrap_or(Value::Null);
    let ask = composer::Extra::from_stored(&kept).ask != Ask::Nothing;
    (ask, kept[BEHIND].clone())
}

impl Engine {
    /// Ask for something of Workroom's own, in the item's one session, as a turn like any other. Whoever wrote the work
    /// takes it ([`Engine::who_combines`]). `for_person`: it comes of what the person pressed.
    pub(super) fn ask_writer(
        self: &Arc<Self>,
        task_id: i64,
        words: &str,
        ask: Ask,
        for_person: bool,
    ) -> R<i64> {
        let session = self.author_session(task_id)?;
        let extra = composer::Extra {
            ask,
            for_person,
            ..Default::default()
        };
        self.begin_turn_with(
            session["id"].as_i64().unwrap_or(0),
            words,
            "workroom",
            extra,
        )
    }

    /// Who combines an item's work with newer work where the two clash, and mends what its check found. The one place
    /// that decides it: for an update, for a failed check, and for the page and the line of finished work, which say it
    /// beforehand. None for an item with one agent, which does it. `passed` is why the writer is passed over although
    /// nothing is known against it here: it was tried just now.
    ///
    /// Where nobody can run, it is the writer: its start says what is in the way.
    pub(super) fn who_combines(&self, task: &Value, passed: Option<&str>) -> Option<Combines> {
        if !Self::on_own_workflow(task) {
            return None;
        }
        let own = actions::own_agent_of(task);
        let own_kind = text(&own, "kind");
        let other = |id: &str, name: &str, of: &'static str| Combines {
            agent: id.to_string(),
            name: self.called(task, id, name, own_kind),
            of,
            instead: None,
        };
        let mut others = Vec::new();
        let step = self.step_now(task);
        if !text(&step, "agent").is_empty() && step["access"] != crate::workflows::ACCESS_READ {
            others.push(other(text(&step, "agent"), "", "step"));
        }
        others.push(other(
            text(&own, "named_agent"),
            text(&own, "agent_name"),
            "item",
        ));
        let wrote = self.flow_kept(task["id"].as_i64().unwrap_or(0), WROTE);
        if !wrote.is_object() {
            return others.into_iter().next();
        }
        let writer = other(text(&wrote, "agent"), text(&wrote, "name"), "writer");
        let why = passed
            .map(str::to_string)
            .or_else(|| self.cannot_run(task, &writer.agent, own_kind));
        let Some(why) = why else {
            return Some(writer);
        };
        // The step's agent would take it and is paused: it waits, and goes no further on for that pause. It waits for the
        // writer where that one is paused too.
        let org = self.org_of_task(task["id"].as_i64().unwrap_or(0));
        let paused = |o: &Combines| self.paused_by_file(&org, &o.agent).is_some();
        if others[0].of == "step" && others[0].agent != writer.agent && paused(&others[0]) {
            if paused(&writer) {
                return Some(writer);
            }
            let mut waits = others.swap_remove(0);
            waits.instead = Some((writer.name, why));
            return Some(waits);
        }
        let free = others.into_iter().find(|o| {
            o.agent != writer.agent && self.cannot_run(task, &o.agent, own_kind).is_none()
        });
        Some(match free {
            Some(mut free) => {
                free.instead = Some((writer.name, why));
                free
            }
            None => writer,
        })
    }

    /// The agent that combines the item's two versions now, where a turn that is for something else does it on the way
    /// (`combining.rs`), whoever wrote the work.
    pub(super) fn combines_now(&self, task: &Value) -> Option<Combines> {
        let task_id = task["id"].as_i64()?;
        if !Self::on_own_workflow(task) || !self.combining(task_id) {
            return None;
        }
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND t.state = 'running' AND t.told_combine = ?2",
                params![task_id, Told::OnTheWay as i64],
            )
        })
        .ok()??;
        Some(Combines {
            agent: text(task, "named_agent").to_string(),
            name: self.speaker(task_id),
            of: "step",
            instead: None,
        })
    }

    /// The step the item is in, as its workflow has it; null where that cannot be read.
    pub(super) fn step_now(&self, task: &Value) -> Value {
        self.version(text(task, "workflow_sha"))
            .ok()
            .and_then(|p| task_facts::step_of(&p, text(task, "step")).cloned())
            .unwrap_or(Value::Null)
    }

    /// The account a turn of the item would run on now, with the time it rests until, where that one rests and the settings
    /// name no other to go on with. What Workroom `asks` for goes to whoever combines, any other turn to the agent of the
    /// step: the item may still have the other of the two on it, from its last turn.
    pub(super) fn would_rest(
        &self,
        task_id: i64,
        extra: &composer::Extra,
    ) -> Option<(String, i64)> {
        let account = self.account_for(task_id, extra)?;
        let (until, _) = self.resting(&account)?;
        self.fallback_from(&account, task_id)
            .is_none()
            .then_some((account, until))
    }

    /// The account a turn of the item would run on now, before any other takes over for it.
    pub(super) fn account_for(&self, task_id: i64, extra: &composer::Extra) -> Option<String> {
        self.agent_next(task_id, extra, false)
            .map(|(account, _)| account)
    }

    /// The account and the model a turn of the item would run on now, with the account that takes over where the first
    /// can run nothing. The model is empty where it is not known. `anew`: its start puts its agent on the item again
    /// ([`put_anew`]).
    pub(super) fn runs_next(
        &self,
        task_id: i64,
        extra: &composer::Extra,
        anew: bool,
    ) -> Option<(String, String)> {
        let (account, model) = self.agent_next(task_id, extra, anew)?;
        if self.can_run(&account) {
            return Some((account, model));
        }
        Some(match self.fallback_from(&account, task_id) {
            Some(other) => (other, String::new()),
            None => (account, model),
        })
    }

    /// Where such a turn goes on when the kept part of a plan would hold it: one answer for the line, a step and the start.
    pub(super) fn goes_on_next(
        &self,
        task_id: i64,
        extra: &composer::Extra,
        anew: bool,
    ) -> Option<rest::Moved> {
        let (own, model) = self.agent_next(task_id, extra, anew)?;
        self.kept_goes_on(task_id, &own, &model)
    }

    /// Ask how much is used of its account's plan and, where that holds it, of the next ones' up to a free one. No lock is held.
    pub(super) fn plans_before(&self, task_id: i64, extra: &composer::Extra, anew: bool) {
        let Some((account, model)) = self.runs_next(task_id, extra, anew) else {
            return;
        };
        self.look_at_plan(&account, &model);
        let past = self.agents().kept_goes_on && self.kept_back(&account, &model).is_some();
        let others = past.then(|| self.fallbacks(&account, task_id, |a| self.can_run(a)));
        let _ = others.flatten().into_iter().flatten().find(|next| {
            self.look_at_plan(next, "");
            self.kept_back(next, "").is_none()
        });
    }

    /// Whether the turn that a step is about to start goes on so, in a new conversation: its agent is told more then.
    pub(super) fn step_goes_on(&self, task_id: i64, by: &str) -> bool {
        let on = self.agents().kept_goes_on;
        if !on || kept_for_me::asked_by_person(by, &acting::acting_for().unwrap_or_default()) {
            return false;
        }
        let extra = composer::Extra::default();
        self.plans_before(task_id, &extra, false);
        self.goes_on_next(task_id, &extra, false).is_some()
    }

    fn agent_next(
        &self,
        task_id: i64,
        extra: &composer::Extra,
        anew: bool,
    ) -> Option<(String, String)> {
        let task = self.row("tasks", task_id).ok()?;
        let next = self.next_agent(&task, extra, anew);
        Some(next.unwrap_or_else(|| (self.agent_id(task_id), text(&task, "model").to_string())))
    }

    /// Whether a turn of the line that a pause stopped goes on with another agent than it had, as after a move.
    pub(super) fn other_takes(&self, task_id: i64, row: &Value) -> bool {
        let task = self.row("tasks", task_id).unwrap_or_default();
        let extra = composer::Extra::stored_in(row);
        let (takes, _) = self.who_next(&task, &extra, turn_behind::anew_in(row));
        let sql = "SELECT 1 FROM meter WHERE turn_id = ?1 AND agent != ?2";
        let had = self.db(|c| db::one(c, sql, params![row["stopped"].as_i64(), takes]));
        row["again"] == agent_pause::PAUSE && matches!(had, Ok(Some(_)))
    }

    /// The named agent that takes the item's next turn (empty for none), and where the start takes it from. `anew` as in
    /// [`Engine::runs_next`].
    fn who_next(&self, task: &Value, extra: &composer::Extra, anew: bool) -> (String, Comes) {
        let on_it = text(task, "named_agent").to_string();
        if !Self::on_own_workflow(task) {
            return (on_it, Comes::Row);
        }
        let named = if extra.ask == Ask::Nothing {
            text(&self.step_now(task), "agent").to_string()
        } else {
            match self.who_combines(task, extra.not_writer.then_some(SIGNED_OUT)) {
                Some(who) => who.agent,
                None => return (on_it, Comes::Row),
            }
        };
        if named.is_empty() {
            // The item's own agent, where the step names none, stays as the item keeps it.
            let own = text(&actions::own_agent_of(task), "named_agent").to_string();
            let from = if own == on_it { Comes::Row } else { Comes::Own };
            return (own, from);
        }
        let from = if named == on_it && !anew {
            Comes::Row
        } else {
            Comes::File
        };
        (named, from)
    }

    /// The pause that holds the item's next turn: that of the agent which takes it, whoever is on the item now. A pause
    /// gives nothing to another agent, but for what Workroom asks for itself ([`Engine::who_combines`]).
    pub(super) fn paused_next(
        &self,
        task: &Value,
        extra: &composer::Extra,
        anew: bool,
    ) -> Option<agent_pause::Pause> {
        let (next, from) = self.who_next(task, extra, anew);
        if next.is_empty() {
            return None;
        }
        match from {
            Comes::Row => self.paused_on(task, false),
            Comes::Own => self.paused_on(task, true),
            Comes::File => {
                self.paused_by_file(&self.org_of_task(task["id"].as_i64().unwrap_or(0)), &next)
            }
        }
    }

    /// The item stays on the account it is on although its agent's file names another by now: a turn that a pause stopped
    /// goes on in its conversation, which is that account's. For as long as the item is in the step it was in then.
    pub(super) fn keep_on_account(&self, task: &Value) {
        let kept =
            json!({"agent": task["named_agent"], "kind": task["kind"], "step": visit_of(task)});
        self.flow_keep(task["id"].as_i64().unwrap_or(0), STAYS_ON, &kept);
    }

    pub(super) fn stays_on(&self, task: &Value, agent: &str) -> bool {
        let kept = self.flow_kept(task["id"].as_i64().unwrap_or(0), STAYS_ON);
        !agent.is_empty()
            && kept["agent"] == agent
            && kept["kind"] == task["kind"]
            && kept["step"] == visit_of(task)
    }

    /// The account and the model of the agent that takes the item's next turn, where the start does not take them as the
    /// item has them now: that is another agent, or with `anew` the same one, read from its file (`put_step_agent`).
    fn next_agent(
        &self,
        task: &Value,
        extra: &composer::Extra,
        anew: bool,
    ) -> Option<(String, String)> {
        let (next, from) = self.who_next(task, extra, anew);
        if from == Comes::Row {
            return None;
        }
        let own = actions::own_agent_of(task);
        let same = next == text(task, "named_agent");
        let (kind, model) = if next.is_empty() {
            (text(&own, "kind").to_string(), text(&own, "model").into())
        } else {
            let org = self.org_of_task(task["id"].as_i64().unwrap_or(0));
            let agent = agents_page::named_agent(&org, &next).ok()?;
            (agent.runs_as().to_string(), agent.model)
        };
        let dir = self.dir_of(task);
        let agent = self.agent_of_kind(&dir, &kind)?;
        // It stays on the account `agent.fallback` moved it to, and in another program with the model it has there.
        // Nor does a stopped turn leave the account its conversation is on.
        if same
            && (self.moved_by_fallback(&dir, text(task, "kind"), &kind)
                || self.stays_on(task, &next))
        {
            let on = self.agent_of_kind(&dir, text(task, "kind"))?;
            return (who_runs::program_of(&on) == who_runs::program_of(&agent))
                .then_some((on.id, model));
        }
        Some((agent.id, model))
    }

    /// What a person calls the agent `id`: its name as its file has it now, else as it was, else its account's.
    fn called(&self, task: &Value, id: &str, was: &str, own_kind: &str) -> String {
        if !id.is_empty() {
            let org = self.org_of_task(task["id"].as_i64().unwrap_or(0));
            return agents_page::named_agent(&org, id)
                .map(|a| a.name)
                .ok()
                .or_else(|| Some(was.to_string()))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| id.to_string());
        }
        self.agent_of_kind(&self.dir_of(task), own_kind)
            .map_or_else(
                || "The item's agent".to_string(),
                |a| self.account_name(&a.id),
            )
    }

    fn dir_of(&self, task: &Value) -> String {
        self.project(task["project_id"].as_i64().unwrap_or(0))
            .map(|p| p.folder().to_string())
            .unwrap_or_default()
    }

    /// Why the agent `id` (empty: the item's own) cannot take a turn on the item now, as far as that is known before it
    /// is tried.
    fn cannot_run(&self, task: &Value, id: &str, own_kind: &str) -> Option<String> {
        let org = self.org_of_task(task["id"].as_i64().unwrap_or(0));
        let dir = self.dir_of(task);
        let paused = self.paused_by_file(&org, id);
        if let Some(pause) = paused {
            return Some(format!("you paused it at {}", rest::when(pause.since)));
        }
        let kind = if id.is_empty() {
            own_kind.to_string()
        } else {
            let Ok(a) = agents_page::named_agent(&org, id) else {
                return Some("it is not one of the organization's agents any more".into());
            };
            if let Err(why) = a.check_here(&self.agents()) {
                return Some(why);
            }
            a.runs_as().to_string()
        };
        let Some(account) = self.agent_of_kind(&dir, &kind) else {
            return Some("this project's tasks cannot run its account any more".into());
        };
        if let Some((until, _)) = self.resting(&account.id) {
            let moves = self
                .fallback_from(&account.id, task["id"].as_i64().unwrap_or(0))
                .is_some();
            return (!moves).then(|| {
                format!(
                    "its account {} rests until {} after its usage limit",
                    self.account_name(&account.id),
                    rest::when(until)
                )
            });
        }
        self.account_stop(task["id"].as_i64().unwrap_or(0))
            // While its model server is off it can still be asked: that waits for the server.
            .filter(|stop| stop["account"] == account.id.as_str() && stop["why"] != "server")
            .map(|stop| {
                format!(
                    "its account {} {}",
                    self.account_name(&account.id),
                    if stop["why"] == "limit" {
                        "has reached its usage limit"
                    } else {
                        "is not signed in"
                    }
                )
            })
    }

    /// What Workroom asked in this turn, which could not be done on its account (it rests, or is not signed in), can be
    /// asked of another agent at once. `passed` as in [`Engine::who_combines`].
    pub(super) fn ask_goes_on(&self, ctx: &TurnCtx, passed: Option<&str>) -> bool {
        ctx.extra.ask != Ask::Nothing
            && !ctx.extra.not_writer
            && (passed.is_none()
                || self.asked_in(ctx.task_id, ctx.turn_id)["writer"] == json!(true))
            && self
                .row("tasks", ctx.task_id)
                .ok()
                .and_then(|t| self.who_combines(&t, passed))
                .is_some_and(|c| c.instead.is_some())
    }

    /// Before a turn Workroom asks for: put on the item the agent that is to take it. As `agent_for_turn`, what it puts
    /// there is given back by the caller when no turn starts. None for an item with one agent, which takes it.
    pub(super) fn agent_for_ask(
        &self,
        task: &Value,
        session: &Value,
        message: &str,
        extra: &composer::Extra,
    ) -> R<Option<ForAsk>> {
        let passed = extra.not_writer.then_some(SIGNED_OUT);
        let Some(mut who) = self.who_combines(task, passed) else {
            return Ok(None);
        };
        let put = |who: &Combines| {
            self.put_step_agent(task, &json!({"id": task["step"], "agent": who.agent}))
        };
        let mut there = put(&who);
        if let (Err(why), "writer") = (&there, who.of) {
            // Known only now that it was tried.
            self.agent_back(task, Some(session));
            let why = why.rsplit("cannot be used: ").next().unwrap_or(why);
            if let Some(other) = self
                .who_combines(task, Some(why))
                .filter(|o| o.of != "writer")
            {
                who = other;
                there = put(&who);
            }
        }
        let there = there.map_err(|why| no(409, why))?;
        let sid = session["id"].as_i64().unwrap_or(0);
        let step = self.step_now(task);
        let steps_agent = match text(&step, "agent") {
            "" => text(&actions::own_agent_of(task), "named_agent").to_string(),
            id => id.to_string(),
        };
        let steps_own = steps_agent == who.agent && step["access"] != crate::workflows::ACCESS_READ;
        let switch = if there.switched {
            Some(self.switch_on(task, sid, message, &there, who.of)?)
        } else {
            None
        };
        Ok(Some(ForAsk {
            switch,
            instead: who.instead_said(),
            stays: extra.ask == Ask::Combine || !steps_own,
            writer: who.of == "writer",
        }))
    }

    /// The writer goes on in the conversation it wrote the work in, where the account it runs as now is the one that
    /// has it and the program is the same. Asked once the account is settled. Says whether it does.
    pub(super) fn writer_goes_on(&self, task_id: i64, sid: i64) -> R<bool> {
        let wrote = self.flow_kept(task_id, WROTE);
        let conversation = text(&wrote, "conversation");
        let task = self.row("tasks", task_id)?;
        let account = self.agent_id(task_id);
        if conversation.is_empty()
            || text(&wrote, "agent") != text(&task, "named_agent")
            || text(&wrote, "account") != account
            || text(&wrote, "program") != text(&task, "runs_program")
        {
            return Ok(false);
        }
        self.take_up_conversation(sid, conversation, text(&wrote, "cost"), &account)?;
        Ok(true)
    }

    /// The step's own agent has the item again after another agent's turn, as when a review sent it back: where it wrote
    /// the work, a short while ago, it goes on in the conversation it wrote it in and doesn't read everything again. Not
    /// in a step that only reads, or that wants a new conversation (`conversation: new`). Asked with that agent on the
    /// item already. Says whether it does.
    pub(super) fn comes_back(&self, task_id: i64, sid: i64) -> R<bool> {
        let step = self.step_now(&self.row("tasks", task_id)?);
        let ended = self.flow_kept(task_id, WROTE)["ts"].as_i64().unwrap_or(0);
        if step["access"] == crate::workflows::ACCESS_READ
            || step["conversation"] == crate::workflows::CONVERSATION_NEW
            || crate::clock::clock() - ended > GOES_ON_SECS
        {
            return Ok(false);
        }
        // Its account rests, so the turn will go on with the next one of `agent.fallback`. Where the item was moved to
        // that one before and the work was written there, it goes back there now, in that conversation; else the turn's
        // start moves it, in a new one.
        if let Some(moved) = self.fallback_to(task_id) {
            if text(&self.flow_kept(task_id, WROTE), "account") != moved.to {
                return Ok(false);
            }
            self.fall_back(task_id, &moved.to)?;
        }
        self.writer_goes_on(task_id, sid)
    }

    /// A step starts the agent that ran last on the item, and the last turn of its conversation ended too long ago to go
    /// on in it ([`GOES_ON_SECS`]). Counted from the end of that turn, whatever it did. As today where the conversation is
    /// new anyway, where the turn moves to another account, and in a step that only reads or tries things.
    pub(super) fn ended_long_ago(&self, task_id: i64, sid: i64, access: Access) -> R<bool> {
        let session = self.row("sessions", sid)?;
        let new = text(&session, "agent_session").is_empty();
        if new || access.keeps_nothing() || self.fallback_to(task_id).is_some() {
            return Ok(false);
        }
        let sql = "SELECT MAX(ended_ts) AS ended FROM turns WHERE session_id = ?1";
        let last = self.db(|c| db::one(c, sql, params![sid]))?;
        let ended = last.and_then(|r| r["ended"].as_i64()).unwrap_or(0);
        Ok(ended > 0 && crate::clock::clock() - ended > GOES_ON_SECS)
    }

    /// The agent on the item now had turns of it before. The one that wrote the work ([`WROTE`]) is known by its id,
    /// whatever it is called by now; another only by the name its turns are shown with.
    pub(super) fn was_here(&self, task_id: i64) -> R<bool> {
        let (wrote, task) = (self.flow_kept(task_id, WROTE), self.row("tasks", task_id)?);
        let wrote_it = wrote.is_object() && text(&wrote, "agent") == text(&task, "named_agent");
        let sql = "SELECT id FROM events WHERE task_id = ?1 AND kind = 'prompt' AND json_extract(data, '$.agent') = ?2 LIMIT 1";
        let name = self.speaker(task_id);
        let had = self.db(|c| db::one(c, sql, params![task_id, name]))?;
        Ok(wrote_it || had.is_some())
    }

    /// The turn `turn_id` has begun, on something Workroom asked for.
    pub(super) fn ask_kept(&self, task_id: i64, turn_id: i64, extra: &composer::Extra, f: &ForAsk) {
        self.flow_keep(
            task_id,
            ASKED,
            &json!({"turn": turn_id, "ask": extra.ask.word(), "not_writer": extra.not_writer, "stays": f.stays, "writer": f.writer}),
        );
    }

    /// The same, for a start again of that turn, with whether its words asked to combine and what the person said in it.
    pub(super) fn ask_of(&self, task_id: i64, turn_id: i64) -> composer::Extra {
        let kept = self.asked_in(task_id, turn_id);
        let turn = self.row("turns", turn_id).unwrap_or(Value::Null);
        let told = composer::Extra::from_stored(&self.told_of_person(task_id, turn_id));
        composer::Extra {
            ask: Ask::of(text(&kept, "ask")),
            not_writer: kept["not_writer"] == json!(true),
            told_combine: if turn["told_combine"] == json!(Told::Asked as i64) {
                Told::Asked
            } else {
                Told::Nothing
            },
            said: told.said,
            heard: told.heard,
            ..Default::default()
        }
    }

    /// What Workroom asked for in this turn; null where it asked for nothing of its own.
    pub(super) fn asked_in(&self, task_id: i64, turn_id: i64) -> Value {
        let kept = self.flow_kept(task_id, ASKED);
        if kept["turn"] == json!(turn_id) {
            kept
        } else {
            Value::Null
        }
    }

    /// What is kept with the start again of a turn (`extra`), before its row is written over the item's one row for
    /// that: where Workroom asked for something with the turn, a turn of the step that waits to start again goes behind
    /// it, and is there again once this one has begun. Any other says which step it is of (`turn_behind::step_of_cut`).
    pub(super) fn with_the_steps_behind(&self, task_id: i64, extra: String) -> String {
        let mut kept: Value = serde_json::from_str(&extra).unwrap_or(Value::Null);
        if composer::Extra::from_stored(&kept).ask == Ask::Nothing {
            let step = self
                .row("tasks", task_id)
                .map_or(String::new(), |t| Self::step_of_turn(&t));
            if step.is_empty() {
                return extra;
            }
            kept["step"] = json!(step);
            return kept.to_string();
        }
        let waits = self.db(|c| {
            db::one(
                c,
                &format!("SELECT {AGAIN} FROM resume_after_limit WHERE task_id = ?1"),
                params![task_id],
            )
        });
        let Ok(Some(waits)) = waits else {
            return extra;
        };
        let (ask, behind) = ask_and_behind(&waits);
        let behind = if ask { behind } else { waits };
        if !behind.is_null() {
            kept[BEHIND] = behind;
        }
        kept.to_string()
    }

    /// A turn that is none of the item's step has begun, or waits in line for room, or was given up. Where it is one that
    /// was to start again, it does so no more. A turn of the step that waits to start again still does, and counts the
    /// turns until now as nobody's going on.
    pub(super) fn ask_taken_up(&self, task_id: i64) {
        let _ = self.db(|c| {
            let row = db::one(
                c,
                "SELECT extra FROM resume_after_limit WHERE task_id = ?1",
                params![task_id],
            )?;
            let Some(row) = row else {
                return Ok(0);
            };
            let (ask, behind) = ask_and_behind(&row);
            if ask && behind.is_null() {
                return db::exec(
                    c,
                    "DELETE FROM resume_after_limit WHERE task_id = ?1",
                    params![task_id],
                );
            }
            if ask {
                let from = AGAIN
                    .split(", ")
                    .map(|k| format!("json_extract(?1, '$.{k}')"))
                    .collect::<Vec<_>>()
                    .join(", ");
                db::exec(
                    c,
                    &format!("INSERT OR REPLACE INTO resume_after_limit ({AGAIN}) SELECT {from}"),
                    params![behind.to_string()],
                )?;
            }
            db::exec(
                c,
                "UPDATE resume_after_limit SET cut_turn = (SELECT COALESCE(MAX(id), 0) FROM turns) WHERE task_id = ?1",
                params![task_id],
            )
        });
    }

    /// Whether something Workroom asked for, which is no turn of the item's step, runs on the item or waits for room.
    pub(super) fn asks_now(&self, task_id: i64) -> bool {
        let waits = self.db(|c| {
            db::one(
                c,
                "SELECT extra FROM turn_line WHERE task_id = ?1 AND how = 'turn'",
                params![task_id],
            )
        });
        if let Ok(Some(row)) = waits {
            return composer::Extra::stored_in(&row).ask != Ask::Nothing;
        }
        let runs = self.db(|c| {
            db::one(
                c,
                "SELECT t.id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 AND t.state = 'running'",
                params![task_id],
            )
        });
        let Ok(Some(turn)) = runs else {
            return false;
        };
        self.asked_in(task_id, turn["id"].as_i64().unwrap_or(0))["stays"] == json!(true)
    }

    /// A turn of the item has ended. The agent that changed the work with it is its writer from now on; one that
    /// combined it in the writer's place is not. The writer's conversation is kept as it stands after each of its turns.
    pub(super) fn keep_writer(&self, task_id: i64, turn_id: i64, changed: bool) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if !Self::on_own_workflow(&task) {
            return;
        }
        let Ok(session) = self.author_session(task_id) else {
            return;
        };
        let before = self.flow_kept(task_id, WROTE);
        let same = before.is_object() && text(&before, "agent") == text(&task, "named_agent");
        let stood_in =
            before.is_object() && !same && self.asked_in(task_id, turn_id)["ask"] == "combine";
        if !same && (!changed || stood_in) {
            return;
        }
        let (step, turn) = if changed {
            (task["step"].clone(), json!(turn_id))
        } else {
            (before["step"].clone(), before["turn"].clone())
        };
        self.flow_keep(
            task_id,
            WROTE,
            &json!({"agent": task["named_agent"], "name": task["agent_name"], "account": self.agent_id(task_id),
                "program": task["runs_program"], "step": step, "turn": turn,
                "conversation": session["agent_session"], "cost": session["agent_cost"], "ts": crate::clock::clock()}),
        );
    }

    /// Conversations of the item had with this account are gone: the writer does not go on in one.
    pub(super) fn forget_writers_conversation(&self, task_id: i64, account: &str) {
        let mut wrote = self.flow_kept(task_id, WROTE);
        if wrote.is_object() && text(&wrote, "account") == account {
            wrote["conversation"] = json!("");
            wrote["cost"] = json!("");
            self.flow_keep(task_id, WROTE, &wrote);
        }
    }

    /// A turn that tried things has ended: its conversation tells of files that are not in the item's work.
    pub(super) fn keep_tried_in(&self, task_id: i64, sid: i64) {
        let session = self.row("sessions", sid).unwrap_or(Value::Null);
        let conversation = text(&session, "agent_session");
        if conversation.is_empty() {
            return;
        }
        let mut tried = self.flow_kept(task_id, TRIED_IN);
        if !tried.is_object() {
            tried = json!({});
        }
        tried[conversation] = json!(true);
        self.flow_keep(task_id, TRIED_IN, &tried);
    }

    /// Did an earlier turn try things in `conversation`, and has its agent not been told since that they are gone? Asked
    /// as it is told, so that it is told once.
    pub(super) fn tried_before(&self, task_id: i64, conversation: &str) -> bool {
        let mut tried = self.flow_kept(task_id, TRIED_IN);
        let had = tried
            .as_object_mut()
            .is_some_and(|t| t.remove(conversation).is_some());
        if had {
            self.flow_keep(task_id, TRIED_IN, &tried);
        }
        had
    }
}
