//! A turn: one run of the agent program, from the prompt to the commit of what it wrote. Here: the row its start writes
//! (with the waiting message taken in) and what the parts share. The parts, in the turn's order: `begin` starts the
//! turn, step by step, `spawn` starts the program, `stream` reads what it says, `keep_work` brings the work back and
//! commits it, `finish` says how the turn went and what follows it, and `after`, the turn's thread, begins that.

use super::combining::{stays_open, Told};
use super::not_kept::{Tree, TOKENS_NOT_KEPT};
use super::*;
use std::sync::atomic::AtomicU64;

mod after;
mod begin;
pub(super) use begin::in_new_copy;
mod count;
mod finish;
mod keep_parts;
mod keep_work;
mod moving;
mod spawn;
mod stream;

pub(super) use count::Asking;
pub(super) use keep_work::holds_work;

/// The outcome of a turn that a person stopped; on a turn's `ended_why`, that they did while Workroom ended it too.
pub(super) const STOPPED_BY_PERSON: &str = "stopped by a person";

/// How often a running turn is looked at for `agent.quiet_minutes`.
const QUIET_LOOK_MS: u64 = 2000;

/// Whether a turn's program still runs, for the threads that look at the turn now and then (its sign-in, its quiet
/// time). Each waits on it in place of a sleep, so the program's end wakes them all at once: the turn's end is not
/// held up until each one's next look.
#[derive(Default)]
struct Watching {
    ended: Mutex<bool>,
    wake: std::sync::Condvar,
}

impl Watching {
    /// Wait `every`, or less when the program ends first. Whether it still runs.
    fn pause(&self, every: Duration) -> bool {
        let ended = lock(&self.ended);
        let (ended, _) = self
            .wake
            .wait_timeout_while(ended, every, |ended| !*ended)
            .unwrap_or_else(|e| e.into_inner());
        !*ended
    }

    /// The program has ended: every thread that waits is woken.
    fn end(&self) {
        *lock(&self.ended) = true;
        self.wake.notify_all();
    }
}

/// The id of Workroom's `initialize` control request to Claude Code, which it answers with its models and commands.
const OFFER_REQUEST: &str = "workroom-offer";
/// How much of a plan the person is shown with the request to start work on it.
pub(super) const PLAN_SHOWN: usize = 60_000;
/// After its answer Claude Code is asked how full the conversation is, measured as it measures it itself: against
/// the point where it compacts the conversation, which on a model with a 1M window is well before 1M.
const CONTEXT_REQUEST: &str = "workroom-context";
/// How long the turn waits for that answer before it closes the program's input anyway (an older program may not
/// answer at all).
const CONTEXT_WAIT_MS: u64 = 3000;

/// What follows a turn, as its end decided it.
pub(super) enum TurnAfter {
    /// What follows any turn: the check, the workflow, the team chat.
    Done,
    /// Workroom starts the turn again at once, with this prompt, by whom and with what.
    Again {
        prompt: String,
        by: String,
        extra: Box<composer::Extra>,
    },
    /// Its account's usage limit cut the turn, which starts again once the limit resets (`rest.rs`): what follows a
    /// turn follows that one.
    WaitsForReset,
    /// The person paused its agent, which stopped the turn (`agent_stop.rs`): it goes on once they start that agent again,
    /// and what follows a turn follows it then.
    Paused,
}

/// What a turn's agent is told before its message, first to last: that files of its last turn were put back for a
/// token, that the item moved to another account, then what its caller gave, or else what a switch of agent tells.
fn preface_of(
    given: String,
    switch: Option<&str>,
    moved: Option<String>,
    tokens: Option<String>,
) -> String {
    let base = if given.is_empty() {
        switch.unwrap_or("").to_string()
    } else {
        given
    };
    [tokens, moved, Some(base)]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What a turn's start writes to the database.
pub(super) struct TurnRow<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub prompt: &'a str,
    pub head: &'a str,
    pub access: Access,
    /// The waiting message the turn sends, which leaves the line as the turn is written.
    pub queued: Option<i64>,
    /// The person starts it (their message): an item whose workflow waits for them waits no more.
    pub by_person: bool,
    /// Who starts it (the record's actor) and who set that off (the record's principal; empty when nothing did).
    pub by: &'a str,
    pub principal: &'a str,
    /// Which person that is, or for whom it runs (`Engine::person_for`).
    pub person: &'a str,
    /// What was asked first, when the turn starts a cut one again with words around it; empty when the prompt is the
    /// request.
    pub request: &'a str,
    /// The turn is a step's or the person's own, which tells its agent what the person said and no agent was told
    /// (`actions/command_wait.rs`), unless a start of the step waits behind it still.
    pub tells_before: bool,
    /// What its agent is told of files with two versions (`combining.rs`).
    pub told_combine: Told,
    /// It waited behind what Workroom asks for itself, and takes its place (`Engine::start_instead`).
    pub over_ask: bool,
}

/// The words of a turn with what the person said before them, that no agent was told.
fn with_before(before: Option<&actions::Comment>, by: &str, prompt: &str) -> String {
    let Some((said, _)) = before else {
        return prompt.to_string();
    };
    // The words of a move or an outcome say themselves whose they are.
    let said = if by == "person" || actions::is_choice_told(said) {
        said.clone()
    } else {
        format!("The person wrote:\n\n{said}")
    };
    if rest::is_agent_command(prompt) {
        return format!("{prompt}\n\n{said}");
    }
    format!("{said}\n\n{prompt}")
}

/// The same for a message that waited while the person said more: `ahead` of it is what they had said by then.
fn said_around(said: &str, ahead: &str, message: &str) -> String {
    let split = said.strip_prefix(ahead).map(|since| (ahead, since));
    let (ahead, since) = split.unwrap_or(("", said));
    let whole = format!("{ahead}\n\n{message}\n\n{}", since.trim_start());
    whole.trim().to_string()
}

/// A turn that was written: its id, its number in its session, the turns allowed past a budget that it used, and
/// the waiting message it sends as it was when it left the line.
pub(super) struct Begun {
    pub turn_id: i64,
    pub turn_no: i64,
    pub allowed: Vec<i64>,
    pub person: String,
    pub taken: Option<Value>,
    /// What the person said before, which goes ahead of the turn's words and is kept for no other turn.
    pub before: Option<actions::Comment>,
    /// The turn's words with that.
    pub prompt: String,
    /// The item waited for the person (its workflow asked them, or stopped), and the person's turn ended that.
    pub answered: bool,
}

/// Write a turn's start: the waiting message it sends taken out of the line, the turns it uses of those allowed past
/// a budget, the turn, its session running and the task working. One SQL transaction: a step that fails part-way
/// writes none of it, so no session is left running, and no task working, with no turn's thread behind it (every
/// later message would be refused as if a turn ran). `None` when the waiting message is not there any more.
#[cfg(test)]
pub(super) fn begin_in_db(
    c: &Connection,
    row: &TurnRow,
    take_allowed: impl FnOnce(&Connection) -> Result<Vec<i64>, String>,
) -> Result<Option<Begun>, String> {
    // It reads the waiting message and then writes: it takes the write lock first (db::write_tx says why).
    let tx = db::write_tx(c)?;
    let begun = begin_in(&tx, row, take_allowed)?;
    tx.commit().map_err(|e| format!("database: {e}"))?;
    Ok(begun)
}

/// The same, within a step of the caller's, which writes nothing where this gives no turn.
fn begin_in(
    tx: &Connection,
    row: &TurnRow,
    take_allowed: impl FnOnce(&Connection) -> Result<Vec<i64>, String>,
) -> Result<Option<Begun>, String> {
    // The waiting message is sent with its words and attachments as they are when it leaves the line: an edit made
    // after it was picked to go is what goes, not lost.
    let taken = match row.queued {
        Some(q) => match composer::take_queued(tx, q)? {
            None => return Ok(None),
            taken => taken,
        },
        None => None,
    };
    let prompt = taken
        .as_ref()
        .and_then(|t| t["text"].as_str())
        .unwrap_or(row.prompt);
    // The turn does what a waiting request to combine asks for: that ends here, with the start's own row.
    if row.over_ask {
        turn_behind::drop_in(tx, row.task_id, turn_behind::is_steps_start)?;
    }
    if row.over_ask || row.told_combine == Told::OnTheWay {
        turn_behind::drop_in(tx, row.task_id, turn_behind::asks_to_combine)?;
    }
    // They are for the step's start, where one waits still, and go with the turn that carries it.
    let before = match row.tells_before && !turn_behind::start_waits_in(tx, row.task_id)? {
        true => actions::take_said_before(tx, row.task_id)?,
        false => None,
    };
    let ahead = taken.as_ref().map(|t| composer::Extra::stored_in(t).ahead);
    let prompt = &match (&before, ahead) {
        (Some((said, _)), Some(Some(ahead))) => said_around(said, &ahead, prompt),
        _ => with_before(before.as_ref(), row.by, prompt),
    };
    let allowed = take_allowed(tx)?;
    let turn_id = db::insert(
        tx,
        "INSERT INTO turns (session_id, prompt, state, started_ts, head_start, read_only, by, principal, request, person_id, tries, told_combine) \
         VALUES (?1, ?2, 'running', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![row.sid, prompt, now(), row.head, row.access.keeps_nothing(), row.by, row.principal,
            if row.request.is_empty() { prompt } else { row.request }, row.person, row.access.tries(), row.told_combine as i64],
    )?;
    db::exec(
        tx,
        "UPDATE sessions SET state = 'running' WHERE id = ?1",
        params![row.sid],
    )?;
    // It waits in line no more, and the messages kept when it was taken out of the line go after this turn.
    // What the person said is told: what they say from here on is newer than those (`Extra::ahead`).
    db::exec(
        tx,
        "DELETE FROM turn_line WHERE task_id = ?1",
        params![row.task_id],
    )?;
    db::exec(
        tx,
        "UPDATE queued SET held = 0, extra = CASE WHEN ?2 AND extra LIKE '%\"ahead\":\"%' \
         THEN json_set(extra, '$.ahead', '') ELSE extra END WHERE task_id = ?1",
        params![row.task_id, before.is_some()],
    )?;
    super::task_state(tx, row.task_id, TaskState::Working, "")?;
    let answered = row.by_person && answer_wait(tx, row.task_id)?;
    let n = db::one(
        tx,
        "SELECT COUNT(*) AS n FROM turns WHERE session_id = ?1",
        params![row.sid],
    )?;
    Ok(Some(Begun {
        turn_id,
        turn_no: n.map_or(1, |n| n["n"].as_i64().unwrap_or(1)),
        allowed,
        person: row.person.to_string(),
        taken,
        before,
        prompt: prompt.clone(),
        answered,
    }))
}

/// The person wrote to an item whose workflow waits for them (a step asked them, or the workflow stopped): their
/// message is their answer, and the item goes on from it, as "write to it to go on" says. It waits for them no more,
/// so what waits behind it (a message they queued during this turn, another agent's question) goes on too. An item
/// held until the person lets it in stays held: only Let it in does that. Says whether it waited.
fn answer_wait(c: &Connection, task_id: i64) -> Result<bool, String> {
    let Some(task) = db::one(c, "SELECT flow FROM tasks WHERE id = ?1", params![task_id])? else {
        return Ok(false);
    };
    let mut flow = match task["flow"]
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
    {
        Some(f) if f.is_object() => f,
        _ => return Ok(false),
    };
    if !matches!(flow["waiting"].as_str(), Some("asked" | "flagged")) {
        return Ok(false);
    }
    flow["waiting"] = json!("");
    flow["why"] = json!("");
    db::exec(
        c,
        "UPDATE tasks SET flow = ?1 WHERE id = ?2",
        params![flow.to_string(), task_id],
    )?;
    Ok(true)
}

/// What an agent said last in a turn: the program's result, its model's last message, unless that is empty or only
/// blanks; then the last words the model wrote in the turn (`said`, kept as they came), which may be empty too.
pub(in crate::engine) fn said_of(result: Option<&Value>, said: &str) -> String {
    match result.and_then(|r| r["result"].as_str()) {
        Some(r) if !r.trim().is_empty() => r.to_string(),
        _ => said.to_string(),
    }
}

impl Engine {
    /// What a turn waits for once its prompt is with the agent and before a word of the model's comes, for the line
    /// under the conversation: the agent summarising its conversation (`compact`), a model server of the person's own
    /// (`server`), or the model (`model`). That is all Workroom knows of that wait: on a long conversation the model
    /// takes all of it in first, which on a model of one's own can take minutes.
    pub(in crate::engine) fn waiting_on(&self, task_id: i64, prompt: &str) -> &'static str {
        if is_compact(prompt) {
            "compact"
        } else if self
            .agent_of_task(task_id)
            .is_ok_and(|a| a.server.as_ref().is_some_and(|s| s.key.is_none()))
        {
            "server"
        } else {
            "model"
        }
    }

    pub(super) fn begin_turn(self: &Arc<Self>, sid: i64, text: &str, by: &str) -> R<i64> {
        self.begin_turn_with(sid, text, by, composer::Extra::default())
    }

    /// A turn that cannot go on for a reason of Workroom's own: its program is ended and the session is left in a
    /// state the person can go on from. Its end is tried until it is saved, or once where somebody waits (`waited_for`).
    pub(super) fn abandon_turn(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        why: &str,
        waited_for: bool,
    ) {
        self.take_sign_in_out(live, ctx);
        if let Some(h) = lock(&live.turn).take() {
            live.end_program(&h.child);
            if let Some(unit) = &h.unit {
                kill_unit(unit);
            }
        }
        lock(&live.fence).stop();
        let why = &self.once_kept(ctx.task_id, why);
        let end = |c: &Connection| {
            db::exec(
                c,
                "UPDATE turns SET state = 'failed', outcome = ?1, ended_ts = ?2 WHERE id = ?3 AND state = 'running'",
                params![why, now(), ctx.turn_id],
            )?;
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle' WHERE id = ?1",
                params![ctx.sid],
            )?;
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                params![now(), ctx.turn_id],
            )?;
            cut_before::drop_in(c, ctx.task_id)?;
            // What was counted while it ran stands.
            crate::budgets::meter_cut_in(c, ctx.turn_id, "failed", now())
        };
        let what = format!("the end of a turn of task {}", ctx.task_id);
        if waited_for {
            self.save_once(&what, end);
        } else {
            self.save(&what, end);
        }
        self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("The turn failed: {why}. The agent's processes were ended; send a follow-up to go on."), "error": true}));
        let reported = self
            .db(|c| crate::budgets::meter_of(c, ctx.turn_id))
            .unwrap_or_default();
        self.note(
            ctx.task_id,
            "workroom",
            "turn.end",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "role": ctx.role, "state": "failed", "outcome": why,
                "usage": reported.json()}),
        );
        if waited_for {
            self.set_task(ctx.task_id, TaskState::Idle, why);
        } else {
            self.set_task_for_sure(ctx.task_id, TaskState::Idle, why);
        }
        // Nothing follows this turn now. Where its row says that its workflow was to, it says so still: the next start
        // tells the person (`between_cut`).
        self.turn_is_taken_up(ctx.turn_id);
        if !waited_for {
            self.plan_turn_ended(ctx);
        }
        // What waited for this turn to end (`children_done`, which does not run over a turn) looks again: no turn's end
        // (`flow_turn_end`) will.
        self.children_soon(ctx.task_id);
    }

    /// Workroom ends the turn that runs, for a reason of its own (`why`, in words for the person). The turn then failed,
    /// and nothing starts it again by itself. The reason is on the turn's row (`turns.ended_why`) before the program is
    /// ended, so a Workroom that ends before the turn's end is saved finds it there (`recover.rs`). Says whether it was
    /// ended for this: one that a person stopped, or its step (`ended_early.rs`), is ended already.
    ///
    /// `kind` is what kind of end that is (`turns.ended_kind`): empty for a turn that failed, [`agent_pause::PAUSE`] for one
    /// that is kept, to go on once its agent is started again (`agent_stop.rs`).
    pub(super) fn end_by_workroom(
        &self,
        live: &Arc<Live>,
        turn_id: i64,
        why: &str,
        kind: &str,
    ) -> bool {
        let why = &*redact(why);
        let stopped = {
            // As in `end_turn`: where the person stops it too, whoever comes first or last, the stop is theirs.
            let early = lock(&live.ended_early);
            let stopped = live.stop_asked.load(Ordering::SeqCst);
            // Ended already, for its step or for another reason of Workroom's: that one stands.
            if stopped && early.is_some() || !stopped && !self.ended_by(turn_id).0.is_empty() {
                return false;
            }
            let (kept, kind) = if stopped {
                (STOPPED_BY_PERSON, "")
            } else {
                (why, kind)
            };
            self.save("why Workroom ended a turn", |c| {
                db::exec(
                    c,
                    "UPDATE turns SET ended_why = ?1, ended_kind = ?2 WHERE id = ?3 AND state = 'running'",
                    params![kept, kind, turn_id],
                )
                .map(|_| ())
            });
            if !stopped {
                // The turn's thread reads it before it starts the program, as it reads a stop.
                *lock(&live.ended_for) = Some(why.to_string());
            }
            stopped
        };
        if !stopped {
            // What is written to it from here on waits for the next turn.
            *lock(&live.steerable) = None;
            self.note(
                live.task_id,
                "workroom",
                "turn.ended_by_workroom",
                json!({"session": live.sid, "turn": turn_id, "why": why}),
            );
            end_at_once(live);
        }
        // The program is being ended and the turn's end is not saved: a test holds it here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_ENDING_HOLD"));
        !stopped
    }

    /// Why Workroom ended the turn itself, and what kind of end that is ([`Engine::end_by_workroom`]); empty where it did
    /// not.
    fn ended_by(&self, turn_id: i64) -> (String, String) {
        self.turn(turn_id)
            .map(|t| (t.ended_why, t.ended_kind))
            .unwrap_or_default()
    }
}

/// A prompt that is the agent's own command to summarise its conversation (`/compact`, with or without words for the
/// summary), which Claude Code and Pi's adapter both take: the model reads the whole conversation to write it.
pub(in crate::engine) fn is_compact(prompt: &str) -> bool {
    let p = prompt.trim();
    p == "/compact"
        || p.strip_prefix("/compact")
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// Close the program's input so it ends; one that stays anyway is ended after a grace period.
fn close_input(live: &Arc<Live>) {
    if let Some(input) = turn_input(live) {
        close_turn_input(live, input);
    }
}

/// The running turn's program: its input, the program and its scope.
type TurnInput = (
    Arc<Mutex<Option<ChildStdin>>>,
    Arc<Mutex<Child>>,
    Option<String>,
);

fn turn_input(live: &Live) -> Option<TurnInput> {
    lock(&live.turn)
        .as_ref()
        .map(|h| (h.stdin.clone(), h.child.clone(), h.unit.clone()))
}

/// End the running turn's program now, as a stop does, without waiting for it to finish what it is doing. From a
/// thread of its own, so that no lock the caller holds is waited on.
pub(super) fn end_at_once(live: &Arc<Live>) {
    let Some((_, child, unit)) = turn_input(live) else {
        return;
    };
    let live = live.clone();
    std::thread::spawn(move || {
        live.end_program(&child);
        if let Some(unit) = &unit {
            kill_unit(unit);
        }
    });
}

/// Close one turn's program input. Given the turn's own handles, so that a late close never reaches the next turn.
fn close_turn_input(live: &Arc<Live>, (stdin, child, unit): TurnInput) {
    match stdin.try_lock() {
        // Closed already: the turn is ending.
        Ok(pipe) if pipe.is_none() => return,
        Ok(mut pipe) => *pipe = None,
        Err(_) => {}
    }
    let live = live.clone();
    std::thread::spawn(move || {
        for _ in 0..(RESULT_GRACE_MS / 50) {
            std::thread::sleep(Duration::from_millis(50));
            if !matches!(lock(&child).try_wait(), Ok(None)) {
                return;
            }
        }
        live.lingered.store(true, Ordering::SeqCst);
        live.end_program(&child);
        if let Some(unit) = &unit {
            kill_unit(unit);
        }
        lock(&live.fence).stop();
    });
}

/// What the agent is told before its next prompt when its last turn's files were put back for holding something
/// shaped like a sign-in token: which ones, and that they are as they were. Without it the agent goes on as if its
/// change were there (it saw the token's text replaced wherever it printed it, so it cannot see the cause). It is
/// read from the outcome of the session's last turn, however that turn ended: one a person stopped has its files
/// put back too. A turn whose program never started (the meter's `not_started`) is passed over: its agent was
/// never told, so the note waits for the next turn that runs.
fn tokens_note_of(c: &Connection, sid: i64) -> Result<Option<String>, String> {
    let last = db::one(
        c,
        &format!(
            "SELECT t.outcome FROM turns t LEFT JOIN meter m ON m.turn_id = t.id WHERE t.session_id = ?1 \
             AND COALESCE(m.state, '') != '{}' ORDER BY t.id DESC LIMIT 1",
            crate::budgets::NOT_STARTED
        ),
        params![sid],
    )?;
    let outcome = last
        .as_ref()
        .and_then(|l| l["outcome"].as_str())
        .unwrap_or("");
    let Some(files) = outcome.split(TOKENS_NOT_KEPT).nth(1) else {
        return Ok(None);
    };
    let files = files
        .trim_start_matches(':')
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    Ok(Some(format!(
        "Your last turn's changes to these files were not kept: {files}. Each held text shaped like a sign-in \
         token (a key or token the program would sign in with), which Workroom never keeps or shows: where you \
         printed it you saw it replaced. The line and the public beginning of that text are named here, never the \
         text. The files are back as they were before that turn, and the rest of that \
         turn's work is kept. Make the change to them again without such text; a test that needs a token-shaped \
         value can build it at run time from pieces that are not one on any line."
    )))
}

/// The model Claude Code is told with `--model`, if any: the task's, unless the account's server is asked for its
/// one model. Such an account names that model in `ANTHROPIC_MODEL` and every name Claude Code maps its own model
/// words to (`agent::server::ModelServer::env`), and `--model` would win over them all: a full model name, or a
/// word with no such variable, would be sent to the server as it is.
fn model_flag<'a>(server: Option<&agent::server::ModelServer>, model: &'a str) -> Option<&'a str> {
    let one_model = server.is_some_and(|s| !s.model.is_empty());
    (!model.is_empty() && !one_model).then_some(model)
}

#[cfg(test)]
mod tests {
    use super::Watching;
    use super::{begin_in_db, with_before, TurnRow};
    use super::{model_flag, said_of};
    use super::{tokens_note_of, TOKENS_NOT_KEPT};
    use crate::engine::{combining::Told, composer, turn_behind, Access};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn a_result_with_no_model_turn_is_not_the_answer_to_a_prompt_of_words() {
        use super::stream::is_placeholder_result;
        let r = |turns: i64, text: &str, error: bool| serde_json::json!({"type": "result", "subtype": "success", "is_error": error, "num_turns": turns, "result": text});
        // What Claude Code sent on resuming a stopped conversation, before the model had answered the prompt.
        assert!(is_placeholder_result(
            &r(0, "", false),
            "where did we leave off?"
        ));
        assert!(is_placeholder_result(
            &r(0, " \n", false),
            "Review the week."
        ));
        // The model answered, the result has words, it is an error, or the prompt is one of Claude Code's commands.
        assert!(!is_placeholder_result(
            &r(1, "", false),
            "where did we leave off?"
        ));
        assert!(!is_placeholder_result(&r(0, "Compacted.", false), "hi"));
        assert!(!is_placeholder_result(&r(0, "", true), "hi"));
        assert!(!is_placeholder_result(&r(0, "", false), "/compact"));
        assert!(!is_placeholder_result(
            &serde_json::json!({"type": "result", "subtype": "success", "result": ""}),
            "hi"
        ));
    }

    #[test]
    fn an_empty_result_falls_back_to_the_last_words_of_the_turn() {
        let said = "Found it.\n\nOUTCOME: done";
        let r = |text: &str| serde_json::json!({"type": "result", "result": text});
        assert_eq!(said_of(Some(&r("")), said), said);
        assert_eq!(said_of(Some(&r(" \n\t")), said), said);
        assert_eq!(
            said_of(Some(&serde_json::json!({"type": "result"})), said),
            said
        );
        assert_eq!(said_of(None, said), said);
        assert_eq!(
            said_of(Some(&r("OUTCOME: blocked")), said),
            "OUTCOME: blocked"
        );
        assert_eq!(said_of(Some(&r("")), ""), "");
    }

    #[test]
    fn a_turns_watchers_are_woken_by_its_end_and_not_at_their_next_look() {
        let watching = Arc::new(Watching::default());
        let looks = Arc::new(AtomicUsize::new(0));
        let (w, n) = (watching.clone(), looks.clone());
        let watcher = std::thread::spawn(move || {
            while w.pause(Duration::from_secs(30)) {
                n.fetch_add(1, Ordering::SeqCst);
            }
        });
        std::thread::sleep(Duration::from_millis(50));
        let started = std::time::Instant::now();
        watching.end();
        watcher.join().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(25),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(
            looks.load(Ordering::SeqCst),
            0,
            "no look is taken once it ended"
        );
        assert!(
            !watching.pause(Duration::from_secs(30)),
            "and a later wait returns at once"
        );
    }

    /// A database with one idle task (1), its idle session (1), and a message (7) that waits in it.
    fn one_task_waiting() -> rusqlite::Connection {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        c.execute_batch(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 'T', 'p', 'idle', 1);
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'idle', 1);
             INSERT INTO queued (id, task_id, text, extra, created_ts, pos) VALUES (7, 1, 'as written', '{}', 1, 1);",
        )
        .unwrap();
        c
    }

    fn count(c: &rusqlite::Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn waiting_row(queued: Option<i64>) -> TurnRow<'static> {
        TurnRow {
            sid: 1,
            task_id: 1,
            prompt: "as written",
            head: "",
            access: Access::Writes,
            queued,
            by_person: false,
            by: "workroom",
            principal: "",
            person: "",
            request: "",
            tells_before: true,
            told_combine: Told::Nothing,
            over_ask: false,
        }
    }

    /// The person's own message on an item its workflow stopped, or whose step asked them: the item waits for them no
    /// more, so a message they queue during that turn goes when it ends. A turn the workflow or a message starts
    /// leaves the wait as it is, and so does any turn on an item held until it is let in.
    #[test]
    fn a_persons_turn_ends_the_wait_for_them() {
        let c = one_task_waiting();
        let flow = |c: &rusqlite::Connection| -> serde_json::Value {
            let text: String = c
                .query_row("SELECT flow FROM tasks WHERE id = 1", [], |r| r.get(0))
                .unwrap();
            serde_json::from_str(&text).unwrap()
        };
        let set = |c: &rusqlite::Connection, waiting: &str| {
            c.execute_batch(&format!(
                "UPDATE tasks SET state = 'idle', flow = '{{\"waiting\": \"{waiting}\", \"why\": \"the check failed\", \"moves\": 2}}' WHERE id = 1;
                 UPDATE sessions SET state = 'idle';"
            ))
            .unwrap();
        };
        let person = TurnRow {
            by_person: true,
            ..waiting_row(None)
        };
        for waiting in ["flagged", "asked"] {
            set(&c, waiting);
            let begun = begin_in_db(&c, &waiting_row(None), |_| Ok(Vec::new()))
                .unwrap()
                .unwrap();
            assert!(!begun.answered);
            assert_eq!(flow(&c)["waiting"], waiting, "not the person's turn");
            set(&c, waiting);
            let begun = begin_in_db(&c, &person, |_| Ok(Vec::new()))
                .unwrap()
                .unwrap();
            assert!(begun.answered);
            let f = flow(&c);
            assert_eq!(
                (f["waiting"].as_str(), f["why"].as_str()),
                (Some(""), Some(""))
            );
            assert_eq!(f["moves"], 2, "the rest of where it stands is kept");
        }
        set(&c, "held");
        let begun = begin_in_db(&c, &person, |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert!(!begun.answered);
        assert_eq!(flow(&c)["waiting"], "held");
        // An item that waits for no one is not said to have.
        c.execute_batch("UPDATE tasks SET flow = '{}' WHERE id = 1;")
            .unwrap();
        assert!(
            !begin_in_db(&c, &person, |_| Ok(Vec::new()))
                .unwrap()
                .unwrap()
                .answered
        );
    }

    #[test]
    fn a_waiting_message_goes_as_it_is_when_its_turn_is_written() {
        let c = one_task_waiting();
        // The person changes the message after it was picked to go, before its turn is written.
        c.execute_batch(
            "UPDATE queued SET text = 'as changed', extra = '{\"files\": [{\"name\": \"a.txt\", \"text\": \"x\"}]}' WHERE id = 7;",
        )
        .unwrap();
        let begun = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        let taken = begun.taken.unwrap();
        assert_eq!(taken["text"], "as changed");
        assert_eq!(
            crate::engine::composer::Extra::stored_in(&taken).files,
            vec![("a.txt".to_string(), "x".to_string())]
        );
        let prompt: String = c
            .query_row("SELECT prompt FROM turns", [], |r| r.get(0))
            .unwrap();
        assert_eq!(prompt, "as changed");
    }

    #[test]
    fn a_message_put_back_waits_as_it_did_and_where_it_did() {
        use crate::engine::composer::{queued_back, take_queued};
        let c = one_task_waiting();
        c.execute_batch(
            "INSERT INTO queued (id, task_id, text, extra, now, created_ts, pos) VALUES (8, 1, 'next', '{}', 1, 5, 2);",
        )
        .unwrap();
        let all = |c: &rusqlite::Connection| {
            crate::db::rows(c, "SELECT * FROM queued ORDER BY id", []).unwrap()
        };
        let before = all(&c);
        // A turn took the message, and its thread could not be started: the message is put back.
        let begun = begin_in_db(&c, &waiting_row(Some(8)), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert_eq!(all(&c).len(), 1);
        queued_back(&c, begun.taken.as_ref().unwrap()).unwrap();
        assert_eq!(all(&c), before);
        // What sent it finds it there, to give it back to the person.
        assert_eq!(take_queued(&c, 8).unwrap().unwrap()["text"], "next");
    }

    /// What a stopped wait of a command left to tell: taken by the turn that is written, and by no other.
    #[test]
    fn what_was_said_before_goes_with_one_turn_that_begins() {
        let c = one_task_waiting();
        c.execute_batch(
            r#"INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (1, 'said_before', '{"text": "make it blue", "extra": "{\"files\": [{\"name\": \"a.txt\", \"text\": \"one\"}]}"}', 1);"#,
        )
        .unwrap();
        let kept = || {
            count(
                &c,
                "SELECT COUNT(*) FROM workflow_kept WHERE kind = 'said_before'",
            )
        };
        // One that is not to tell it, and one that is not written after all, leave it.
        let other = TurnRow {
            tells_before: false,
            ..waiting_row(None)
        };
        let begun = begin_in_db(&c, &other, |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert!(begun.before.is_none() && kept() == 1);
        assert!(begin_in_db(&c, &waiting_row(Some(7)), |_| Err("over budget".into())).is_err());
        assert_eq!(kept(), 1);
        let begun = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        let (_, extra) = begun.before.unwrap();
        assert_eq!(extra.files, [("a.txt".to_string(), "one".to_string())]);
        let prompt: String = c
            .query_row(
                "SELECT prompt FROM turns ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            prompt, "The person wrote:\n\nmake it blue\n\nas written",
            "a turn that is not the person's own says whose words they are"
        );
        assert_eq!(kept(), 0);
        let next = begin_in_db(&c, &waiting_row(None), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert!(next.before.is_none(), "told once");
    }

    /// They go with the turn that carries the step's start: one that begins before it leaves them.
    #[test]
    fn what_was_said_before_waits_for_the_steps_start_behind() {
        let c = one_task_waiting();
        c.execute_batch(
            r#"INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (1, 'said_before', '{"text": "make it blue"}', 1);
               INSERT INTO turn_behind (task_id, stopped, step, turn) VALUES (1, 0, 'go/1', '{"how": "turn", "stopped": 0, "again": "", "extra": "{}"}');"#,
        )
        .unwrap();
        let begin = || {
            begin_in_db(&c, &waiting_row(None), |_| Ok(Vec::new()))
                .unwrap()
                .unwrap()
                .before
        };
        assert!(begin().is_none(), "the step's start waits still");
        c.execute_batch("UPDATE turn_behind SET turn = json_set(turn, '$.again', 'pause')")
            .unwrap();
        assert!(begin().is_some(), "a turn that was cut is no start");
    }

    #[test]
    fn what_was_said_before_stands_where_the_agent_reads_it_as_the_persons() {
        let told = |said: &str, prompt: &str| {
            let said = (said.to_string(), composer::Extra::default());
            with_before(Some(&said), "workflow:o/w", prompt)
        };
        assert_eq!(told("blue", "go"), "The person wrote:\n\nblue\n\ngo");
        assert_eq!(
            told("The person chose ok: blue", "go"),
            "The person chose ok: blue\n\ngo"
        );
        // A command of the agent's own stays first, or it would be none.
        assert_eq!(
            told("blue", "/review now"),
            "/review now\n\nThe person wrote:\n\nblue"
        );
    }

    /// A step's start that takes the place of a waiting request to combine ends that one's row, and its own behind it, in
    /// the write that begins its turn: a start that fails there leaves both, and what the person said for the step.
    #[test]
    fn a_start_that_takes_a_requests_place_ends_it_as_it_begins() {
        let c = one_task_waiting();
        c.execute_batch(
            r#"INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by,
                   principal, extra, again, chain, hop)
                 VALUES (1, 1, 1, 1, 'turn', 'claude', 0, 'Combine.', '', '', 'workroom', '', '{"ask": "combine"}', '', 0, 0);
               INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (1, 'said_before', '{"text": "make it blue"}', 1);"#,
        )
        .unwrap();
        let start = serde_json::json!({"how": "turn", "stopped": 0, "again": "", "extra": "{}", "prompt": "Work."});
        turn_behind::put_behind_in(&c, 1, &start).unwrap();
        let row = || TurnRow {
            prompt: "Work.",
            told_combine: Told::OnTheWay,
            over_ask: true,
            ..waiting_row(None)
        };
        let waits = || {
            count(
                &c,
                "SELECT (SELECT COUNT(*) FROM turn_line) * 10 + (SELECT COUNT(*) FROM turn_behind)",
            )
        };
        assert!(begin_in_db(&c, &row(), |_| Err("over budget".into())).is_err());
        assert_eq!(waits(), 11, "nothing is lost with a start that fails");
        let begun = begin_in_db(&c, &row(), |_| Ok(Vec::new()))
            .unwrap()
            .unwrap();
        assert_eq!(waits(), 0, "and neither begins a second time");
        assert_eq!(begun.prompt, "The person wrote:\n\nmake it blue\n\nWork.");
        assert_eq!(count(&c, "SELECT told_combine FROM turns"), 2);
    }

    /// A message that waited while the person said more stands between what they said before it and since. Once that is
    /// told, the same words said again are newer than a message that waits still.
    #[test]
    fn a_message_that_waited_is_told_where_it_was_said() {
        let c = one_task_waiting();
        c.execute_batch(
            r#"UPDATE queued SET text = 'two', extra = '{"ahead": "one"}' WHERE id = 7;
               INSERT INTO queued (id, task_id, text, extra, created_ts, pos) VALUES (8, 1, 'four', '{"ahead":"one\n\nthree"}', 1, 2);"#,
        )
        .unwrap();
        for (id, told) in [
            (7, "one\n\ntwo\n\nthree\n\nfive"),
            (8, "four\n\none\n\nthree\n\nfive"),
        ] {
            c.execute_batch(
                r#"INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (1, 'said_before', '{"text": "one\n\nthree\n\nfive"}', 1);"#,
            )
            .unwrap();
            let begun = begin_in_db(&c, &waiting_row(Some(id)), |_| Ok(Vec::new()))
                .unwrap()
                .unwrap();
            assert_eq!(begun.prompt, told);
        }
    }

    /// Each closed state ends the round it was of. That it was dropped is remembered (`words_kept::untold`).
    #[test]
    fn a_closed_item_keeps_nothing_said_before() {
        use crate::task_state::TaskState;
        for state in [TaskState::Merged, TaskState::Done, TaskState::Discarded] {
            let c = one_task_waiting();
            c.execute_batch(
                r#"INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (1, 'said_before', '{"text": "a"}', 1),
                 (1, 'choice', '{"message": "b"}', 1), (1, 'note', '{"text": "c"}', 1);"#,
            )
            .unwrap();
            super::super::task_state(&c, 1, state, "").unwrap();
            let left = "SELECT COUNT(*) FROM workflow_kept WHERE kind != 'said_dropped'";
            assert_eq!(count(&c, left), 1);
        }
    }

    #[test]
    fn a_turn_start_that_fails_part_way_writes_none_of_it() {
        let c = one_task_waiting();
        // The last write of the step fails, as a full disk would fail it.
        c.execute_batch(
            "CREATE TRIGGER no_more BEFORE UPDATE OF state ON tasks BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        )
        .unwrap();
        let failed = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()));
        assert!(failed.is_err_and(|e| e.contains("disk full")));
        // No turn, no running session (which would refuse every later message), and the message waits still.
        assert_eq!(count(&c, "SELECT COUNT(*) FROM turns"), 0);
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM sessions WHERE state = 'running'"),
            0
        );
        assert_eq!(count(&c, "SELECT COUNT(*) FROM queued WHERE id = 7"), 1);
        // Without the failure it is all written, and the message has left the line.
        c.execute_batch("DROP TRIGGER no_more;").unwrap();
        let begun = begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(vec![3]))
            .unwrap()
            .unwrap();
        assert_eq!((begun.turn_no, begun.allowed), (1, vec![3]));
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM turns WHERE state = 'running'"),
            1
        );
        assert_eq!(count(&c, "SELECT COUNT(*) FROM queued"), 0);
        // A message that is not waiting any more starts no turn.
        assert!(begin_in_db(&c, &waiting_row(Some(7)), |_| Ok(Vec::new()))
            .unwrap()
            .is_none());
    }

    #[test]
    fn an_allowed_turn_a_turn_that_never_ran_took_is_given_back() {
        let c = one_task_waiting();
        c.execute_batch(
            "INSERT INTO budget_allowed (id, budget, period_start, item, turns, used, ts) VALUES (3, 'b', 0, 0, 1, 0, 1);",
        )
        .unwrap();
        let take = |c: &rusqlite::Connection| {
            c.execute("UPDATE budget_allowed SET used = used + 1 WHERE id = 3", [])
                .map(|_| vec![3])
                .map_err(|e| e.to_string())
        };
        let begun = begin_in_db(&c, &waiting_row(None), take).unwrap().unwrap();
        assert_eq!(begun.allowed, vec![3]);
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 1);
        // Its thread could not be started: the turn it allowed is there to use again.
        crate::engine::budgets::untake_allowed(&c, &begun.allowed).unwrap();
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 0);
        // Never below none.
        crate::engine::budgets::untake_allowed(&c, &begun.allowed).unwrap();
        assert_eq!(count(&c, "SELECT used FROM budget_allowed WHERE id = 3"), 0);
    }

    #[test]
    fn what_the_agent_is_told_first_is_in_its_order() {
        use super::preface_of;
        let s = |x: &str| Some(x.to_string());
        assert_eq!(preface_of(String::new(), None, None, None), "");
        assert_eq!(
            preface_of(String::new(), Some("switch"), None, None),
            "switch"
        );
        // A preface its caller gave stands in place of the switch's.
        assert_eq!(
            preface_of("given".into(), Some("switch"), None, None),
            "given"
        );
        assert_eq!(
            preface_of(String::new(), Some("switch"), s("moved"), s("tokens")),
            "tokens\n\nmoved\n\nswitch"
        );
        assert_eq!(
            preface_of(String::new(), Some(""), s("moved"), None),
            "moved"
        );
    }

    /// A database with one session's turns, each `(state, outcome)`, oldest first.
    fn turns_of(turns: &[(&str, &str)]) -> rusqlite::Connection {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        for (state, outcome) in turns {
            c.execute(
                "INSERT INTO turns (session_id, prompt, state, outcome, started_ts) VALUES (1, 'p', ?1, ?2, 1)",
                rusqlite::params![state, outcome],
            )
            .unwrap();
        }
        c
    }

    #[test]
    fn the_agent_is_told_of_files_put_back_for_a_token_however_its_turn_ended() {
        let put_back = format!("{TOKENS_NOT_KEPT}: leak.txt, b.txt; more");
        // A turn that failed for it, and one a person stopped while it ran: both had the files put back.
        for outcome in [put_back.clone(), format!("stopped by a person; {put_back}")] {
            let state = if outcome.starts_with("stopped") {
                "stopped"
            } else {
                "failed"
            };
            let note = tokens_note_of(&turns_of(&[("done", "finished"), (state, &outcome)]), 1)
                .unwrap()
                .unwrap_or_default();
            assert!(
                note.starts_with(
                    "Your last turn's changes to these files were not kept: leak.txt, b.txt."
                ),
                "{state}: {note:?}"
            );
        }
        // Said once: the turn after it has its own outcome.
        let after = turns_of(&[("failed", &put_back), ("done", "finished")]);
        assert_eq!(tokens_note_of(&after, 1).unwrap(), None);
        // Unless that turn's program never started: its agent heard nothing, so the note waits for one that runs.
        let refused = turns_of(&[
            ("failed", &put_back),
            ("failed", "the sandbox did not start the agent: refused"),
        ]);
        refused
            .execute(
                "INSERT INTO meter (turn_id, started_ts, state, task_id) VALUES (2, 1, ?1, 1)",
                [crate::budgets::NOT_STARTED],
            )
            .unwrap();
        assert!(tokens_note_of(&refused, 1)
            .unwrap()
            .is_some_and(|n| n.contains("not kept: leak.txt, b.txt.")));
        assert_eq!(tokens_note_of(&turns_of(&[]), 1).unwrap(), None);
    }

    #[test]
    fn a_server_that_is_asked_for_its_one_model_is_not_told_another() {
        use agent::server::ModelServer;
        let local = ModelServer::parse("http://127.0.0.1:8010", "qwen3-coder").unwrap();
        // Whatever the task or its named agent says, the server's own model is asked for.
        for chosen in ["claude-sonnet-4-5", "fable", "opus", ""] {
            assert_eq!(model_flag(Some(&local), chosen), None, "{chosen}");
        }
        // A key account that names its model is the same; one that names none leaves the choice to the task.
        let keyed = ModelServer::keyed("anthropic", "", "", "claude-sonnet-4-5").unwrap();
        assert_eq!(model_flag(Some(&keyed), "opus"), None);
        let open = ModelServer::keyed("anthropic", "", "", "").unwrap();
        assert_eq!(model_flag(Some(&open), "opus"), Some("opus"));
        // With a sign-in, the task's model as before.
        assert_eq!(model_flag(None, "opus"), Some("opus"));
        assert_eq!(model_flag(None, ""), None);
    }
}
