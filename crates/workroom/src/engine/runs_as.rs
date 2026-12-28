//! A person moves a task to another of the agents its project offers: what it runs as from its next turn on. This is
//! the fix in place for a task whose agent was turned off or whose account was removed, and works for any task the
//! person wants another login on. A task is never moved by itself to another agent (`agent_of_task`); only this, by
//! the person, and `agent.fallback`, which the person set up, move it. What must be cleared with a move is decided in
//! `who_runs.rs`.

use super::who_runs::RunsAs;
use super::*;

/// The key of the task's kept facts (`workflow_kept`) that holds a move by the person until the next turn has begun,
/// so that the agent of that turn is told first that its conversation is new.
pub(super) const MOVED_KEY: &str = "runs_as_moved";

/// Words with which an agent program or its model service says that its account's allowance is used up. Copilot CLI:
/// "You have exceeded your monthly quota"; Claude Code: "You've hit your limit", "Credit balance is too low". A request's
/// rate ("Rate limit reached for requests") passes by itself, so it is not one of them.
const LIMIT: [&str; 3] = ["quota", "usage limit", "hit your limit"];
/// Those that say it has no money left: no wait helps, the person has to allow more.
const NO_MONEY: [&str; 6] = [
    "spending limit",
    "out of credits",
    "credit balance",
    "insufficient credits",
    "insufficient balance",
    "payment required",
];
/// Words with which they say that the account is not signed in, or that its sign-in is no longer taken.
const SIGN_IN: [&str; 10] = [
    "not signed in",
    "not logged in",
    "please log in",
    "please run /login",
    "authentication required",
    "failed to authenticate",
    "authentication_error",
    "oauth token",
    "invalid api key",
    "bad credentials",
];

/// What Workroom adds to the outcome of a turn that its model server failed by being off (`server_off.rs`).
pub(super) const SERVER_OFF: &str = "; its model server was off";

/// Why a failed turn's outcome says its account could do no more: `limit`, `sign_in`, `server`, or None for any other failure.
/// It only decides whether the page offers another agent, so any program's words are read, unlike a rest of the account
/// (`rest::limit_in_words`), which holds turns back.
pub(super) fn stopped_on(outcome: &str) -> Option<&'static str> {
    let low = outcome.to_lowercase().replace("disk quota", "");
    let says = |words: &[&str]| words.iter().any(|w| low.contains(w));
    if outcome.contains(SERVER_OFF) {
        Some("server")
    } else if says(&LIMIT) || no_money(outcome) {
        Some("limit")
    } else if says(&SIGN_IN) {
        Some("sign_in")
    } else {
        None
    }
}

/// Whether a failed turn's outcome says that its account has no money left.
pub(super) fn no_money(outcome: &str) -> bool {
    let low = outcome.to_lowercase();
    NO_MONEY.iter().any(|w| low.contains(w))
}

/// The named agent a step of the task's workflow put on it, when it is not the task's own: its file says what it runs
/// as, so the task cannot be moved meanwhile.
pub(super) fn step_agent(task: &Value) -> Option<Value> {
    let put = !task["own_agent"].as_str().unwrap_or("").is_empty();
    (put && actions::own_agent_of(task)["named_agent"] != task["named_agent"])
        .then(|| json!({"id": task["named_agent"], "name": task["agent_name"]}))
}

/// What the turns after the last one that ended well were asked, from a task's turns, newest first (`left_undone`).
fn undone_of(turns: &[Value]) -> Option<String> {
    let left: Vec<&Value> = turns.iter().take_while(|t| t["state"] != "done").collect();
    let asked = |t: &Value| t["asked"].as_str().unwrap_or("").trim().to_string();
    let mut said: Vec<String> = Vec::new();
    for t in left.iter().rev().filter(|t| t["by"] == "person") {
        let text = asked(t);
        if !text.is_empty() && !said.contains(&text) {
            said.push(text);
        }
    }
    if said.is_empty() {
        return left.first().map(|t| asked(t)).filter(|t| !t.is_empty());
    }
    Some(said.join("\n\n"))
}

impl Engine {
    /// Whether the step the item is in names an agent, which the start of a turn puts on it whoever is on it now.
    pub(super) fn step_names_agent(&self, row: &Value) -> bool {
        let text = |key: &str| row[key].as_str().unwrap_or("");
        Self::on_own_workflow(row)
            && self.version(text("workflow_sha")).is_ok_and(|parsed| {
                task_facts::step_of(&parsed, text("step"))
                    .is_some_and(|s| s["agent"].as_str().is_some_and(|a| !a.is_empty()))
            })
    }

    /// The person takes the task from its paused agent: the turn that the pause stopped goes on with whoever has the task
    /// then, and is told that, and not that the person started it again.
    fn stopped_given(&self, task_id: i64) -> R<()> {
        let told = params![
            task_id,
            agent_pause::PAUSE,
            agent_pause::GIVEN,
            agent_pause::STARTED_AGAIN,
            agent_pause::GIVEN_TO_YOU
        ];
        self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET again = ?3, prompt = replace(prompt, ?4, ?5) WHERE task_id = ?1 AND again = ?2",
                told,
            )?;
            db::exec(
                c,
                "UPDATE turn_behind SET turn = json_set(turn, '$.again', ?3, '$.prompt', \
                 replace(json_extract(turn, '$.prompt'), ?4, ?5)) WHERE task_id = ?1 AND json_extract(turn, '$.again') = ?2",
                told,
            )
        })?;
        Ok(())
    }

    /// The person took the task from its agent, which is paused: what went with that one.
    fn said_left(&self, task_id: i64, name: &str, to: &str) {
        self.happened(
            "person",
            "task.runs_as",
            &subject(task_id),
            json!({"from": name, "to": to, "without_agent": name}),
        );
        self.tell(
            task_id,
            0,
            &format!(
                "You took this task from {name}, which is paused. {name}'s instructions, notes and skills went with it, and so did \
                 its tools and its limits on them: the task goes on by your project's rules alone."
            ),
        );
    }

    /// `POST /api/tasks/N/runs-as` with `{"runs_as": WORD}`: the task runs as that agent from its next turn: a kind's
    /// word (its own default login) or an account's id, of those its project offers. Refused while a turn runs, for a
    /// task that is finished or thrown away, and while a step of its workflow has put a named agent of its own on it
    /// (that agent's file says what it runs as). The conversation so far stays with the agent that had it: the next
    /// turn begins a new one in the same work, and its agent is told so first. To another kind of program, the
    /// task's model and thinking level, which name the first program's, go back to the new one's defaults.
    ///
    /// With `"go_on": true` the agent it moved to is given at once what the first one left undone (`left_undone`),
    /// so that a task stopped by a used-up account does not wait for the person to write their request again.
    ///
    /// While the task's named agent is paused (`agent_pause.rs`) the task leaves that agent with the move, and goes on: also
    /// where `runs_as` is the account it runs on already, whose conversation it then keeps.
    pub fn set_runs_as(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        let want = body["runs_as"]
            .as_str()
            .map(str::trim)
            .ok_or_else(|| {
                no(
                    400,
                    "runs_as is the word of an agent this task's project offers",
                )
            })?
            .to_string();
        let task = self.task(task_id)?;
        if task.is_closed() {
            return Err(no(
                409,
                "this task is finished: start a new one to run it as another agent",
            ));
        }
        self.not_an_attempt(task_id, "given to another agent")?;
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn of this task is running: stop it, or wait for it to end, then choose who runs it",
            ));
        }
        let row = self.row("tasks", task_id)?;
        if let Some(step) = step_agent(&row) {
            return Err(no(
                409,
                format!(
                    "the step this item is in has its own agent, {}: what it runs as is set in its file, on the Agents page",
                    step["name"].as_str().filter(|n| !n.is_empty()).or(step["id"].as_str()).unwrap_or("")
                ),
            ));
        }
        self.not_while_flowing(task_id)?;
        let paused = self.paused_on(&row, true);
        if let Some(pause) = paused.as_ref().filter(|_| self.step_names_agent(&row)) {
            return Err(no(
                409,
                format!(
                    "the step this item is in has its own agent, {}, which you paused: start it again on the Agents page, or move \
                     the item to another step",
                    pause.name
                ),
            ));
        }
        let project = self.row("projects", task.project_id)?;
        let dir = project.folder().to_string();
        let Some(agent) = self.agent_of_kind(&dir, &want) else {
            let offered: Vec<String> = self
                .agents_offered(&dir)
                .iter()
                .filter(|a| self.chat_may_use(&task, &a.id).is_ok())
                .map(|a| self.account_name(&a.id))
                .collect();
            return Err(no(
                400,
                format!(
                    "this task's project can run {}, not {want:?}",
                    crate::words::or_list(&offered.iter().map(String::as_str).collect::<Vec<_>>())
                ),
            ));
        };
        self.chat_may_use(&task, &agent.id)?;
        self.parts_allow(task_id, &agent)?;
        // The project's own agent is kept as empty, as a new task keeps it: the task runs whatever the project runs.
        let kind = if agent.id == self.agent_for(&dir).id {
            String::new()
        } else {
            want.clone()
        };
        let from_agent = self.agent_of_kind(&dir, &task.kind);
        let from = from_agent
            .as_ref()
            .map_or_else(|| task.kind.clone(), |a| a.id.clone());
        let same = kind == task.kind && from_agent.is_some();
        // Its agent is paused: the task goes on without that one, on the account chosen, which may be the one it has.
        let row = match &paused {
            Some(pause) => {
                self.stopped_given(task_id)?;
                self.leave_agent(&row)?;
                self.said_left(task_id, &pause.name, &agent.id);
                if same {
                    self.line_moved(task_id, &agent.id);
                }
                self.row("tasks", task_id)?
            }
            None => row,
        };
        if same {
            return self.task_view(task_id);
        }
        // To an agent that may change no file, the task's mode and the one kept of its own agent ask at least.
        let free = task.mode == "accept-edits"
            || who_runs::own_in(&row).is_some_and(|own| own["mode"] == "accept-edits");
        let mode = (free && agent.rules.edits == agent::rules::Answer::Deny).then_some("ask");
        // Its workflow gives it back to the agent the person chose, not to the one before.
        let to = RunsAs::of(&kind, &agent);
        let other_kind = self.run_task_as(&row, &to, (true, true), mode)?;
        // An agent that is the first to work on the task takes nothing over.
        let begun = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 LIMIT 1",
                    params![task_id],
                )
            })?
            .is_some();
        // What the first agent left undone, read before the move is kept: it is asked of the one it moves to.
        // A cut turn that waits in line for its account's model server goes on from there: it is asked already.
        let in_line = self.turn_in_line(task_id);
        let undone = if body["go_on"] == true && !in_line {
            self.left_undone(task_id)?
        } else {
            None
        };
        if begun {
            self.flow_keep(task_id, MOVED_KEY, &json!({"from": from, "to": agent.id}));
        }
        self.happened(
            "person",
            "task.runs_as",
            &subject(task_id),
            json!({"from": from, "to": agent.id, "kind": kind, "model_reset": other_kind, "goes_on": undone.is_some() || in_line,
                "mode": mode}),
        );
        let to_name = self.account_name(&agent.id);
        let reset = if other_kind {
            " It is another agent program, so the model and thinking level are its own defaults."
        } else {
            ""
        };
        let ask = if mode.is_some() {
            " Your rules do not let it change files without asking, so it asks first."
        } else {
            ""
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You moved this task to {to_name}. {}{reset}{ask}",
                    if !begun { "It starts there." } else if undone.is_some() || in_line { "It goes on there now, in a new conversation in the same work." } else { "Its next turn starts a new conversation in the same work." }),
                "runs_as": {"from": from, "to": agent.id}}),
        );
        if let Some(request) = undone {
            let s = self.author_session(task_id)?;
            self.begin_turn_with(
                s["id"].as_i64().unwrap_or(0),
                &request,
                "person",
                composer::Extra {
                    message: true,
                    ..Default::default()
                },
            )?;
        }
        // Where it waits in line for room, it waits for the room of the account it has now.
        self.line_moved(task_id, &agent.id);
        self.task_view(task_id)
    }

    /// What was asked since the last turn that ended well: the person's own messages, in order, each once; else, when
    /// only Workroom asked (a failed check it sent back), the newest of those. None when the last turn ended well, or
    /// none ran.
    fn left_undone(&self, task_id: i64) -> R<Option<String>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT t.state, t.by, CASE WHEN t.request = '' THEN t.prompt ELSE t.request END AS asked \
                 FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' ORDER BY t.id DESC LIMIT 50",
                params![task_id],
            )
        })?;
        Ok(undone_of(&rows))
    }

    /// The task stopped because the account it runs as can do no more by itself: its limit is used up (`limit`), it
    /// is not signed in (`sign_in`), or its model server failed the turn by being off (`server`). The page offers the switch to another agent or account there. `until` is when the
    /// account's rest ends, where the program said. None once the task was moved, or while it can go on.
    pub(crate) fn account_stop(&self, task_id: i64) -> Option<Value> {
        let row = self.row("tasks", task_id).ok()?;
        if row["state"] != TaskState::Idle || !self.flow_kept(task_id, MOVED_KEY).is_null() {
            return None;
        }
        let last = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT t.state, t.outcome FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1 AND s.role = 'author' ORDER BY t.id DESC LIMIT 1",
                    params![task_id],
                )
            })
            .ok()
            .flatten()?;
        if last["state"] != "failed" {
            return None;
        }
        let agent = self.agent_of_task(task_id).ok()?;
        let rests = self.resting(&agent.id);
        let why = if rests.is_some() {
            "limit"
        } else {
            stopped_on(last["outcome"].as_str().unwrap_or(""))?
        };
        // Its server is back, and the turn only waits for room now: nothing holds the account any more.
        if why == "server" && self.turn_in_line(task_id) && !self.server_off(&agent.id) {
            return None;
        }
        Some(
            json!({"why": why, "account": agent.id, "name": self.account_name(&agent.id), "until": rests.map(|r| r.0)}),
        )
    }

    /// What the agent of a turn after a move by the person is told first, and the move, until a turn has begun.
    pub(super) fn moved_told(&self, task_id: i64) -> Option<String> {
        let moved = self.flow_kept(task_id, MOVED_KEY);
        let (from, to) = (moved["from"].as_str()?, moved["to"].as_str()?);
        Some(format!(
            "The person moved this item from {} to you ({}). The conversation so far stayed with {}: this is a new one, \
             in the same work. Look at what is there before you go on.",
            self.account_name(from),
            self.account_name(to),
            self.account_name(from)
        ))
    }

    /// A turn has begun after a move: its agent was told, and the next turn is not.
    pub(super) fn moved_said(&self, task_id: i64) {
        self.flow_keep(task_id, MOVED_KEY, &Value::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_used_up_account_and_a_lost_sign_in_are_told_from_other_failures() {
        for (words, why) in [
            ("GitHub Copilot CLI sent an error as its reply; nothing was done; it reported: Error: You have exceeded your monthly quota (Request ID: 1)", Some("limit")),
            ("the agent program ended with code 1; it reported: You've hit your limit", Some("limit")),
            ("it reported: Credit balance is too low", Some("limit")),
            ("the agent is not signed in: Authentication required", Some("sign_in")),
            ("it reported: Invalid API key · Please run /login", Some("sign_in")),
            ("it reported: Error: Rate limit reached for requests", None),
            ("it reported: Error: context length limit reached", None),
            ("it wrote: write failed: Disk quota exceeded", None),
            ("the agent program ended with code 1", None),
            ("the agent program ended with code 1; its model server was off", Some("server")),
        ] {
            assert_eq!(stopped_on(words), why, "{words}");
        }
    }

    #[test]
    fn what_was_left_undone_is_the_persons_words_since_the_last_good_turn() {
        let t =
            |state: &str, by: &str, asked: &str| json!({"state": state, "by": by, "asked": asked});
        // Newest first, as they are read.
        let turns = [
            t("failed", "workroom", "The check failed"),
            t("failed", "person", "and this"),
            t("failed", "person", "do it"),
            t("failed", "person", "do it"),
            t("done", "person", "long done"),
        ];
        assert_eq!(undone_of(&turns).as_deref(), Some("do it\n\nand this"));
        assert_eq!(undone_of(&turns[..1]).as_deref(), Some("The check failed"));
        assert_eq!(undone_of(&turns[4..]), None);
        assert_eq!(undone_of(&[]), None);
    }
}
