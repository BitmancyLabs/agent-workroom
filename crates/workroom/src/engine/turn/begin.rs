//! The start of a turn, [`Engine::begin_turn_with`]: `begin_turn_steps` is the list of its steps, in their order, and the
//! steps are below it. What the turn's thread then does is in `after`.
//!
//! What is held, and until when, is decided in `begin_turn_steps` alone, not in a step:
//!
//! - **the task's start** (`starting.rs`): the gate from before the first look at the task to the end of the function,
//!   but for the making of the sandbox. Whoever comes for the same task waits until then;
//! - **the turn's place** on the account and the machine (`turn_line.rs`): from when it is found to the end of the
//!   function, when the database counts the turn;
//! - **what was put on the item** ([`PutOn`]): given back on every way out on which no turn starts. A step that fails
//!   only says so, and `begin_turn_steps` gives back.

use super::*;
use crate::engine::combining::OnTheWay;
use crate::settings::sandbox_off::Runs;

/// What a turn is started with, as its caller asked for it.
#[derive(Clone, Copy)]
struct Asked<'a> {
    sid: i64,
    task_id: i64,
    text: &'a str,
    by: &'a str,
}

/// The item and its session as they were before this start put an agent or an account on the item. That, and the
/// conversation it clears, are given back when no turn starts after all (a budget or a resting account refuses it, say):
/// the next turn that does start finds the switch still to make, and its agent is told what it takes over.
struct PutOn<'a> {
    engine: &'a Engine,
    session: Value,
    task: Value,
    /// Something may have been put on the item, so there is something to give back.
    changed: bool,
    /// The account it was to go on with for the kept part of a plan (`moving.rs`).
    next: Option<String>,
}

impl PutOn<'_> {
    /// No turn starts, for the reason `why`: the item is as it was.
    fn give_back(&self, why: Refusal) -> Refusal {
        if self.changed {
            let task_id = self.task["id"].as_i64().unwrap_or(0);
            self.engine.agent_back(&self.task, Some(&self.session));
            let e = self.engine;
            e.save_once("an item given back", |c| moving::settled_in(c, task_id));
            let own = |a: &&str| e.is_its_own(&self.task, a, &why).unwrap_or(false);
            if let Some(next) = self.next.as_deref().filter(own) {
                e.pass_over(task_id, Some(next));
            }
        }
        why
    }
}

/// The agent and the account that take the turn, with the item as it is once they are on it.
struct Chosen {
    session: Value,
    task: Value,
    agent: AgentEntry,
    /// What the turn may do with the item's work.
    access: Access,
    /// The agent took the item over from another.
    switch: Option<actions::AgentSwitch>,
    /// The item moved to another account, as [`Engine::fallback_to`] gives it, and whether that is of another kind.
    moved: Option<super::rest::Moved>,
    other_kind: bool,
    /// The turn is something Workroom asks of whoever wrote the work (`writer.rs`).
    ask: Option<writer::ForAsk>,
    /// What its agent is told of files with two versions (`combining.rs`), and that, where the turn is for something else.
    told: Told,
    on_the_way: Option<OnTheWay>,
}

/// What came of writing the turn.
enum Written {
    Begun(budgets::BudgetPass, Box<Begun>),
    /// Its agent is paused, and nothing was written.
    Paused(agent_pause::Pause),
}

/// What the agent is told before the turn's message, as far as it is known before the turn is written.
struct ToldFirst {
    /// What the turn's caller gave.
    given: String,
    /// That files of the session's last turn were put back for a token.
    tokens: Option<String>,
    /// That the item moved to another account, with what was attached to the item.
    moved: Option<(String, composer::Extra)>,
}

fn keeps_unread(extra: &composer::Extra) -> bool {
    extra.has_row
        || extra.from_line
            && !extra.over_ask
            && extra.ask == writer::Ask::Nothing
            && (extra.after_limit.is_some() || extra.after_restart.is_some())
}

/// What a turn goes on from.
#[derive(Debug, PartialEq)]
struct GoesOnFrom {
    /// The agent's earlier conversation, by the program's own id for it; empty when the turn starts a new one.
    conversation: String,
    /// Where that conversation's total stood when its last turn was over; nothing for a new one.
    total: crate::budgets::Total,
}

/// Decide what the session's next turn goes on from.
fn goes_on_from(session: &Value) -> GoesOnFrom {
    let conversation = session["agent_session"].as_str().unwrap_or("").to_string();
    let total = if conversation.is_empty() {
        crate::budgets::Total::default()
    } else {
        crate::budgets::Total::read(session["agent_cost"].as_str().unwrap_or(""))
    };
    GoesOnFrom {
        conversation,
        total,
    }
}

/// Put together what the turn's agent is given besides its words, from the message as it left the line: what is attached,
/// and what is told before the message: a preface its caller gave, else what a switch of agent tells, after a move to
/// another account, after files put back for a token. It is part of the step that writes the turn, and so reads no database.
fn put_together(
    begun: &Begun,
    task: &Value,
    switch: &mut Option<actions::AgentSwitch>,
    first: &mut ToldFirst,
    extra: &mut composer::Extra,
) {
    // A waiting message goes as it was when it left the line, with what the person changed in it until then.
    if let Some(row) = &begun.taken {
        let stored = composer::Extra::stored_in(row);
        extra.images = stored.images;
        extra.files = stored.files;
        extra.docs = stored.docs;
        extra.ahead = stored.ahead;
    }
    if let Some((_, mut before)) = begun.before.clone() {
        // Its files come first, as its words do.
        std::mem::swap(&mut before.images, &mut extra.images);
        std::mem::swap(&mut before.files, &mut extra.files);
        std::mem::swap(&mut before.docs, &mut extra.docs);
        extra.add(before);
    }
    let title = task["title"].as_str().unwrap_or("");
    let prompt = task["prompt"].as_str().unwrap_or("");
    // A move by the person to another agent (`set_runs_as`) is told as a move by `agent.fallback` is: the
    // conversation is new. The agent has read nothing of the item either, so it is told what it is, with what was
    // attached to it, unless a step's agent is told that below.
    let taken_over = first.moved.take().map(|(told, mut attached)| {
        if switch.is_some() {
            return told;
        }
        // A turn that starts again whole may have them.
        attached.images.retain(|f| !extra.images.contains(f));
        attached.files.retain(|f| !extra.files.contains(f));
        let has = |d: &composer::Doc| {
            extra
                .docs
                .iter()
                .any(|e| (&e.name, &e.data) == (&d.name, &d.data))
        };
        attached.docs.retain(|d| !has(d));
        extra.add(attached);
        let item = actions::item_told(title, prompt, &begun.prompt);
        format!("{told}\n\n{item}")
    });
    if let Some(sw) = switch.as_mut() {
        sw.told_before(title, prompt, &begun.prompt);
    }
    // The agent's last turn had files put back for a token: it is told first, whoever starts this turn.
    extra.preface = preface_of(
        std::mem::take(&mut first.given),
        switch.as_ref().map(|sw| sw.told.as_str()),
        taken_over,
        first.tokens.take(),
    );
}

/// The first turn in a new copy of the task's folder is told first what is not in it (`new_copy.rs`). Not a command of the
/// agent's own, which would be none behind other words: the turn after it is.
fn tell_of_new_copy(
    c: &Connection,
    turn: i64,
    asked: Asked,
    extra: &mut composer::Extra,
) -> Result<(), String> {
    if super::super::rest::is_agent_command(asked.text) {
        return Ok(());
    }
    let sql = "UPDATE workflow_kept SET data = json_set(data, '$.turn', ?3) WHERE task_id = ?1 AND kind = ?2 \
               AND json_extract(data, '$.turn') IS NULL RETURNING json_extract(data, '$.told') AS told";
    let row = db::one(c, sql, params![asked.task_id, words_kept::NEW_COPY, turn])?;
    let told = row.as_ref().and_then(|r| r["told"].as_str());
    let all = told.into_iter().chain([extra.preface.as_str()]);
    extra.preface = all
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(())
}

/// What was told before the words that the person had said before the turn, ahead of what the turn itself is told.
fn with_told_before(begun: &Begun, preface: &str) -> String {
    match &begun.before {
        Some((_, before)) if !before.preface.is_empty() => {
            format!("{}\n\n{preface}", before.preface)
        }
        _ => preface.to_string(),
    }
}

/// What a turn that was cut is told of its work, and what in a new copy instead.
pub(in crate::engine) fn in_new_copy() -> [(&'static str, &'static str); 4] {
    let [committed, kept] = super::super::not_kept::ALL_KEPT;
    let [work, nothing] = super::super::rest::NOTHING_LOST;
    [
        (committed, ""),
        (kept, ""),
        (work, "Go on from where it is."),
        (nothing, "Go on from where you were."),
    ]
}

impl Engine {
    /// A turn whose prompt has files or images with it, or points at files of the work copy. Where a step's start is refused,
    /// what the person said for it stays with the item, so the refusal does not ask them to say it again (`words_kept.rs`).
    /// A message whose own turn is refused goes back to them: that one does.
    pub(in crate::engine) fn begin_turn_with(
        self: &Arc<Self>,
        sid: i64,
        text: &str,
        by: &str,
        extra: composer::Extra,
    ) -> R<i64> {
        let mut kept = None;
        if by.starts_with("workflow:") {
            let task_id = self.row("sessions", sid)?["task_id"].as_i64().unwrap_or(0);
            kept = match extra.apart {
                Some(_) => Some(self.goes_on_by(task_id)),
                None => self.goes_on_where_kept(task_id),
            };
        }
        if extra.has_row {
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_WAITED_TURN_HOLD"));
        }
        self.passing_over(sid, extra, |extra| {
            words_kept::with_words_kept(kept, || self.begin_turn_steps(sid, text, by, extra))
        })
    }

    fn begin_turn_steps(
        self: &Arc<Self>,
        sid: i64,
        text: &str,
        by: &str,
        mut extra: composer::Extra,
    ) -> R<i64> {
        // Every run of an agent comes through here: a follow-up, a workflow's step, an update and a retry as well as a start.
        self.require_consent()?;
        // A session is one task's for good. The rest of its row is read under the lock.
        let task_id = self.row("sessions", sid)?["task_id"].as_i64().unwrap_or(0);
        // Whether it may start, decided under the lock: two requests that arrive together cannot both start a turn in
        // one task, and no turn starts in a task that was merged or discarded meanwhile.
        let one_at_a_time = self.starting.of(task_id);
        let text = &self.words_in_new_copy(task_id, text, &mut extra);
        let asked = Asked {
            sid,
            task_id,
            text,
            by,
        };
        let (task, role) = self.may_start(asked)?;
        // The item has left the step this turn of the line is of, since the line was looked at: another has its place
        // there, or it goes (`turn_behind.rs`). So with a cut turn that such a move dropped.
        if extra.has_row && !self.waits_for_reset(sid) {
            return Ok(turn_line::IN_LINE);
        }
        if !extra.step.is_empty() && extra.step != Self::step_of_turn(&task) {
            return Ok(turn_line::IN_LINE);
        }
        if self.ask_is_over(asked, &extra)? {
            return Ok(turn_line::IN_LINE);
        }
        // Workroom waits for the commands that run to end, to restart: no turn starts until it has. This one is kept and starts
        // then. Asked under the lock, before anything is put on the item, so nothing of it is half done. From here on
        // the turn counts as one that runs, for a Stop and for a restart asked for while its files are copied.
        // Marked before the restart is asked about: one asked for at the same moment either holds the turn back or
        // waits for it, and never misses it.
        let mut start = self.starting.start(task_id, one_at_a_time);
        // The person's own cut turn waits behind the start of a step: here only where that is held, or it stands in the line.
        let held = self.starts_no_turns();
        self.own_cut_behind(task_id, by, held)?;
        if held {
            self.side_never_waits(task_id, aside::RESTARTS)?;
            return self.hold_turn(sid, &task, text, by, &extra);
        }
        self.message_waits_still(task_id, extra.queued)?;
        // Git can't read the folder the turn would write to (`copy_unread.rs`). One that was cut, or held for a restart, is
        // kept as it is, and the next look asks again; its item waits for the person meanwhile.
        let unread = self.unread_for_turn(&task, extra.ask, by);
        let kept = keeps_unread(&extra);
        if kept {
            self.flow_waits_for_folder(task_id, unread.as_ref().map(|u| u.said()));
        }
        if let Some(unread) = unread {
            if !kept {
                return Err(self.unread_refused(task_id, by, &unread));
            }
            self.say_unread(task_id, &unread);
            return Ok(turn_line::IN_LINE);
        }
        // What Workroom asks for itself goes before a turn that a pause of its agent holds.
        if !extra.from_line && extra.ask != writer::Ask::Nothing {
            self.makes_way(task_id)?;
        }
        // The agent that takes it is paused: it waits for that agent, and nothing is put on the item for it. Asked at
        // three moments: here, once the agent is chosen, and in the step that writes the turn, as the files are copied
        // before that.
        if let Some(pause) = self.paused_next(&task, &extra, asked.steps_agent_takes_it(&extra)) {
            let preface = std::mem::take(&mut extra.preface);
            return self.waits_for_agent(start, asked, &pause, &preface, &extra);
        }
        // A model server of the person's own that is off: the turn then waits in line for it, or goes on elsewhere.
        // What it says counts until the turn has its place or stands in line.
        let server_known = self.servers_off.about_to_start();
        // A turn the person did not ask for leaves the part of a plan they keep for themselves (`kept_for_me.rs`): how much
        // is used is looked at again first. Theirs never waits for that.
        let asked_for = self.asked_for(task_id, by, &extra);
        start.apart(|| {
            self.ask_its_server(task_id, &extra);
            if !asked_for {
                self.plans_before(task_id, &extra, asked.steps_agent_takes_it(&extra));
            }
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SERVER_HOLD"));
        });

        // Who takes it. From here on, what is put on the item is given back on every way out without a turn.
        let mut put_on = self.before_the_choice(asked, &extra)?;
        let mut first = ToldFirst {
            given: std::mem::take(&mut extra.preface),
            // Read before this turn is written: it is about the session's last turn, which this one is not yet.
            tokens: self.tokens_note(sid),
            moved: None,
        };
        let mut chosen = self
            .choose_agent(asked, &extra, &mut put_on)
            .map_err(|e| put_on.give_back(e))?;
        extra.told_combine = chosen.told;
        if let Some(pause) = self.paused_on(&chosen.task, false) {
            put_on.give_back(no(409, ""));
            return self.waits_for_agent(start, asked, &pause, &first.given, &extra);
        }
        let plan_void = self.rest_void(&chosen.agent.id);
        let rests = self
            .limits_let_through(asked, &chosen, extra.from_line)
            .map_err(|e| put_on.give_back(e))?;

        // Its place on the account and the machine, kept until the turn is there, and asked for before the files are
        // copied: a turn there is no room for waits in line, and what was put on the item for it is given back.
        // One that leaves the rest of a plan to the person takes none, nor does one that waits for its account's reset.
        let model = chosen.task["model"].as_str().unwrap_or("");
        let kept = !asked_for && self.kept_back(&chosen.agent.id, model).is_some();
        let place = if kept || rests {
            None
        } else {
            self.place(
                task_id,
                &chosen.agent.id,
                !chosen.access.read_only(),
                &extra,
            )
            .map_err(|e| put_on.give_back(e))?
        };
        let Some(place) = place else {
            put_on.give_back(no(409, ""));
            self.side_never_waits(task_id, aside::SERVER_OFF)?;
            return self.wait_in_line(start, asked, &chosen, &first.given, &extra);
        };
        drop(server_known);

        // The sandbox, with the work copied in, which can take a minute: the lock is let go meanwhile, so that other
        // tasks go on. Whatever is about this task (another start, Finish, Discard, a move) and a restart wait for it
        // still (`starting.rs`).
        let (live, head) = start
            .apart(|| self.make_sandbox(asked, &chosen))
            .map_err(|e| put_on.give_back(e))?;

        // The first turn of a task begun from an earlier message of another goes on in that conversation's copy.
        let from_there = self
            .begin_from_there(&chosen.task, &mut chosen.session, &chosen.agent)
            .map_err(|e| put_on.give_back(e))?;

        // That the person moved the item, which its next turn is told where this one does not run after all.
        let moved = self.flow_kept(task_id, runs_as::MOVED_KEY);
        // The turn is written, with the lock held again until the end.
        let (budget, begun) = match self
            .write_turn(asked, &mut chosen, &head, &mut first, &mut extra)
            .map_err(|e| put_on.give_back(e))?
        {
            Written::Begun(budget, begun) => (budget, *begun),
            // Its agent was paused while the files were copied.
            Written::Paused(pause) => {
                drop(place);
                put_on.give_back(no(409, ""));
                return self.waits_for_agent(start, asked, &pause, &first.given, &extra);
            }
        };
        // Said of this start alone: the turn, started again later, is no message and in no line.
        extra.message = false;
        extra.from_line = false;
        let on_the_way = chosen.on_the_way.take();
        if let Some(two) = &on_the_way {
            extra.to_combine = two.words.clone();
        }
        // The turn is there and its program is not: a test holds it here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_WRITTEN_HOLD"));
        // Stopped before it was there: its thread reads this before it would start the program.
        if start.written() {
            live.stop_asked.store(true, Ordering::SeqCst);
        }
        // It takes over from a turn its account's limit cut, which then does not start again; but for one that is no turn
        // of the item's step: the step's own still does, and only the start again of this one goes.
        if chosen.ask.as_ref().is_some_and(|a| a.stays) {
            self.ask_taken_up(task_id);
        } else {
            self.drop_resume(task_id);
        }
        self.waits_no_more(task_id, begun.answered);
        self.note_cut(begun.turn_id, &chosen.session, &chosen.task, &chosen.agent);

        // What its agent is told, and what the item and the record say of who takes it.
        // The conversation shows a message that stands between other words as the person wrote it.
        let taken = begun.taken.as_ref().and_then(|t| t["text"].as_str());
        let own = extra.ahead.as_ref().map(|_| taken.unwrap_or(text));
        let asked = Asked {
            text: &begun.prompt,
            ..asked
        };
        self.tell_first(asked, &chosen, &live, &mut extra);
        extra.preface = with_told_before(&begun, &extra.preface);
        if let Some(told) = self.told_of_beginning(task_id, from_there, asked.text) {
            extra.preface = format!("{told}\n\n{}", extra.preface);
        }
        self.say_who_took_it(asked, &chosen);
        // Said of this start alone too: started again, the turn goes on in the conversation it has now.
        if std::mem::take(&mut extra.fresh) {
            self.tell(task_id, sid, actions::ENDED_LONG_AGO);
        }
        if let Some(ask) = &chosen.ask {
            self.ask_kept(task_id, begun.turn_id, &extra, ask);
        }
        let handed = self.hand_messages(task_id, begun.turn_id, &mut extra);
        let same_files =
            self.same_files_for_turn(task_id, chosen.access.keeps_nothing(), &mut extra);
        let mut ctx = Self::turn_ctx(asked, role, &chosen, &begun, head, extra, &live);
        ctx.plan_void = plan_void;
        self.say_begun(&ctx, own);
        if let Some(two) = &on_the_way {
            let note = two.note(&self.speaker(task_id), chosen.told);
            self.emit(task_id, sid, "note", note);
        }

        // It runs. What it may need for its first test run is copied meanwhile, begun before it, so that its end finds it.
        self.copy_ahead(&ctx, self.disk_floor());
        if let Err(e) = self.run_on_a_thread(&live, &ctx, &chosen.agent) {
            self.drop_ahead(task_id);
            if let Some(before) = &begun.before {
                self.said_before_back(task_id, before);
            }
            self.take_turn_back(&live, &ctx, begun.taken.as_ref());
            self.flow_keep(task_id, runs_as::MOVED_KEY, &moved);
            put_on.give_back(no(500, ""));
            return Err(no(500, format!("the turn could not be started: {e}")));
        }
        // What the budgets let through is used and said now that the turn runs.
        self.budget_passed(&budget);
        self.messages_told(task_id, ctx.turn_id, &handed);
        self.same_files_told(task_id, &same_files);
        Ok(ctx.turn_id)
    }

    /// The session and its task, as the database has them now.
    fn session_and_task(&self, asked: Asked) -> R<(Value, Value)> {
        Ok((
            self.row("sessions", asked.sid)?,
            self.row("tasks", asked.task_id)?,
        ))
    }

    /// Whether a turn may start in the task at all. Gives the task, and the session's role. Asked under the lock on
    /// the task's start.
    fn may_start(&self, asked: Asked) -> R<(Value, String)> {
        let task_id = asked.task_id;
        let (s, task) = self.session_and_task(asked)?;
        self.has_a_program(task_id)?;
        if TaskState::is_closed(&task) {
            return Err(no(
                409,
                format!(
                    "this task is {}",
                    task["state"].as_str().unwrap_or("closed")
                ),
            ));
        }
        self.not_given_up(task_id)?;
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        // A paused or archived project starts no turn: not the person's, its workflow's, its coordinator's, nor one
        // Workroom starts again by itself.
        if let Some(why) = self.task_held(task_id) {
            return Err(no(409, why));
        }
        // Every session is its task's own. One an earlier version made for its built-in review (role `reviewer`)
        // is kept as history and takes no turn.
        let role = s["role"].as_str().unwrap_or("author").to_string();
        if role != "author" {
            return Err(no(
                409,
                "this session is a review that an earlier version of Workroom ran; it is kept to read and is not continued",
            ));
        }
        Ok((task, role))
    }

    /// What a turn that waited is asked, where the task got a new copy (`new_copy.rs`) after that was read and before the turn
    /// has the item's start: with no word that its work is there. Asked under that lock.
    fn words_in_new_copy(&self, task_id: i64, text: &str, extra: &mut composer::Extra) -> String {
        let waited = extra.has_row || extra.from_line;
        let kept = waited.then(|| self.flow_kept(task_id, words_kept::NEW_COPY));
        if !kept.is_some_and(|k| k.is_object() && k["turn"].is_null()) {
            return text.to_string();
        }
        let as_it_is = |words: &str| {
            let words = words.to_string();
            in_new_copy()
                .iter()
                .fold(words, |words, (said, now)| words.replace(said, now))
        };
        extra.preface = as_it_is(&extra.preface);
        as_it_is(text)
    }

    /// Whether the turn is a request to combine two versions that waited, and that are combined by now: it goes without
    /// starting an agent, and what waits behind it comes up. Asked under the lock on the task's start.
    fn ask_is_over(&self, asked: Asked, extra: &composer::Extra) -> R<bool> {
        let task_id = asked.task_id;
        // Where it waited: one that was asked for just now did not.
        let from = match (extra.from_line, extra.has_row) {
            (true, _) => "turn_line",
            (_, true) => "resume_after_limit",
            _ => return Ok(false),
        };
        let new_copy = self.flow_kept(task_id, words_kept::NEW_COPY);
        let anew = new_copy.is_object() && new_copy["turn"].is_null();
        // Not one that goes on at once with a turn that just ended, nor one a restart cut, but in a new copy: of that one
        // a plain task keeps only what its agent was told.
        let asked_to = anew && extra.told_combine == Told::Asked;
        if !(extra.ask == writer::Ask::Combine || asked_to)
            || (extra.front && !anew)
            || made::asks_about_made(asked.text)
            || self.combining(task_id)
        {
            return Ok(false);
        }
        // What the person wrote since it waits was to go after that turn: it goes now. Not what they wrote before, while
        // another turn ran.
        self.db(|c| {
            let sql = format!(
                "UPDATE queued SET rest = 1 WHERE task_id = ?1 \
                 AND created_ts >= (SELECT since FROM {from} WHERE task_id = ?1)"
            );
            db::exec(c, &sql, params![task_id])
        })?;
        self.leave_line(task_id);
        self.ask_taken_up(task_id);
        let words = if anew {
            "The two versions of its files are not in the new copy, so no agent was asked to combine them. Press Update again."
        } else {
            "The two versions of its files are combined by now, so no agent was asked for that."
        };
        self.tell(task_id, asked.sid, words);
        Ok(true)
    }

    /// A waiting message the turn is to send (`queued`) must wait still: one the person took back meanwhile starts
    /// nothing, and nothing is changed for it. Asked before anything is put on the item; the message leaves the line
    /// with the turn's own step ([`Engine::write_turn`]).
    fn message_waits_still(&self, task_id: i64, queued: Option<i64>) -> R<()> {
        let Some(q) = queued else {
            return Ok(());
        };
        let waits = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM queued WHERE id = ?1 AND task_id = ?2",
                params![q, task_id],
            )
        })?;
        match waits {
            Some(_) => Ok(()),
            None => Err(no(404, "that message is not waiting any more")),
        }
    }

    /// The item as it is before an agent is chosen for the turn, to give back what the choice puts on it.
    fn before_the_choice(&self, asked: Asked, extra: &composer::Extra) -> R<PutOn<'_>> {
        // First, the settings may run it with another program than its model and its conversation are of: that is no
        // move of this turn's, and stays when the turn does not start.
        self.settle_programs(Some(asked.task_id));
        let (session, task) = self.session_and_task(asked)?;
        let changed = asked.steps_agent_takes_it(extra) && Self::on_own_workflow(&task);
        Ok(PutOn {
            engine: self,
            session,
            task,
            changed,
            next: None,
        })
    }

    /// Choose the agent and the account that take the turn, and put them on the item. `put_on` is told when there is
    /// something to give back. That the agent took the turn is said only once the turn is there
    /// ([`Engine::say_who_took_it`]).
    fn choose_agent(&self, asked: Asked, extra: &composer::Extra, put_on: &mut PutOn) -> R<Chosen> {
        let task_id = asked.task_id;
        let (mut session, mut task) = (put_on.session.clone(), put_on.task.clone());
        let mut switch = None;
        // Workroom asks for something itself: whoever wrote the work takes it, not the agent of the step.
        let mut ask = None;
        if extra.ask != writer::Ask::Nothing {
            ask = self.agent_for_ask(&task, &session, asked.text, extra)?;
        }
        if let Some(ask) = &mut ask {
            switch = ask.switch.take();
            (session, task) = self.session_and_task(asked)?;
        } else if asked.steps_agent_takes_it(extra) {
            switch = self.agent_for_turn(&task, asked.sid, asked.text)?;
            (session, task) = self.session_and_task(asked)?;
        }
        if extra.fresh {
            put_on.changed = true;
            self.fresh_conversation(task_id, asked.sid)
                .map_err(|e| no(500, e))?;
            (session, task) = self.session_and_task(asked)?;
        }
        // The item's account rests after its usage limit: where the person listed accounts to go on with
        // (`agent.fallback`), the item moves to the next one free, in a new conversation; held work too (`kept_goes_on`).
        // The move is made here, and given back with the rest when no turn starts; it is said once the turn is there.
        let held = !self.asked_for(task_id, asked.by, extra);
        let next = held.then(|| self.goes_on_next(task_id, extra, false));
        put_on.next = next.iter().flatten().next().map(|m| m.to.clone());
        let mut moved = next.flatten().or_else(|| self.fallback_to(task_id));
        let mut other_kind = false;
        if let Some(super::rest::Moved { to, .. }) = &moved {
            put_on.changed = true;
            self.before_move(&put_on.task, &put_on.session, to)?;
            other_kind = self.fall_back(task_id, to)?;
            (session, task) = self.session_and_task(asked)?;
        }
        // The account is settled: where it is the one the work was written with, its conversation is there still.
        if switch.is_some() || put_on.next.is_some() {
            let goes_on = match &ask {
                Some(a) => a.writer && self.writer_goes_on(task_id, asked.sid)?,
                None => self.comes_back(task_id, asked.sid)?,
            };
            if goes_on {
                if let Some(sw) = &mut switch {
                    sw.goes_on(&self.agent_id(task_id));
                }
                match &mut moved {
                    // Each move for the kept part is said, also one back.
                    Some(m) if put_on.next.is_some() => m.back = true,
                    // Its conversation is on the account the item was moved to: that was said when it moved, and nothing
                    // of it is new.
                    _ => (moved, other_kind) = (None, false),
                }
                (session, task) = self.session_and_task(asked)?;
            }
        }
        // Decided once, here, for the whole turn: a step whose `access` is `read` gives its agent the work to read
        // and nothing to change, and one that says `try` a copy to try things in, of which nothing is kept. It holds for
        // every turn that starts while the task is in the step, whoever starts it (the workflow, or a person's message),
        // and whatever the item's step was when the turn began to wait, or was cut.
        // What Workroom asks for changes the work, whatever the step lets its own agent do.
        let access = match ask {
            Some(_) => Access::Writes,
            None => self.step_access(&task)?,
        };
        // Before the agent's folders are bound: each version of such a file is one of them.
        let told = Self::told_of(asked.by, asked.text, access, extra);
        let on_the_way = self.told_on_the_way(task_id, told)?;
        // Before every turn: the settings' folder is bound by its path each time the program starts.
        write_wall(&self.home).map_err(|e| no(500, e))?;
        let agent = self.task_agent_for(task_id, access.keeps_nothing())?;
        agent.check_tools(&self.home).map_err(|e| no(409, e))?;
        if access.tries()
            && self.agent_runs(task_id, &agent, self.began(task_id, asked.by))? == Runs::Open
        {
            return Err(no(409, access::NEEDS_SANDBOX));
        }
        Ok(Chosen {
            session,
            task,
            agent,
            access,
            switch,
            moved,
            other_kind,
            ask,
            told,
            on_the_way,
        })
    }

    fn line_budget(&self, chosen: &Chosen, by: &str, from_line: bool) -> R<budgets::BudgetPass> {
        let id = chosen.task["id"].as_i64().unwrap_or(0);
        let prev = from_line.then(|| self.line_again_why(id)).flatten();
        self.budget_gate(&chosen.task, &chosen.agent, by, prev.as_deref())
    }

    /// The person's limits, before anything is made for the turn: a budget that is used up refuses it here, and so does
    /// an account resting after its usage limit, saying until when. Not a turn that a workflow starts: that one waits for
    /// the reset in the line, which is what this says.
    fn limits_let_through(&self, asked: Asked, chosen: &Chosen, from_line: bool) -> R<bool> {
        self.line_budget(chosen, asked.by, from_line)?;
        if asked.by.starts_with("workflow:") {
            return Ok(self.resting(&chosen.agent.id).is_some());
        }
        self.rest_gate(asked.task_id, &chosen.agent.id)?;
        Ok(false)
    }

    /// There is no room for the turn: it waits in line, and its `start` ends here.
    fn wait_in_line(
        &self,
        start: super::starting::Starting,
        asked: Asked,
        chosen: &Chosen,
        preface: &str,
        extra: &composer::Extra,
    ) -> R<i64> {
        self.own_cut_behind(asked.task_id, asked.by, true)?;
        // One that waits for room on the next account is still a turn of its own: the line works out where it may go.
        let own = chosen.moved.as_ref().filter(|m| m.kept.is_some());
        self.line_up(&turn_line::Waiting {
            sid: asked.sid,
            task_id: asked.task_id,
            prompt: asked.text,
            by: asked.by,
            preface,
            extra,
            account: own.map_or(&chosen.agent.id, |m| &m.from),
            access: chosen.access,
        })?;
        self.waits_from_here(start, asked)
    }

    /// The start ends with the turn in line.
    fn waits_from_here(&self, start: super::starting::Starting, asked: Asked) -> R<i64> {
        // Stopped while it was on its way here: it does not wait in line either.
        let stopped = start.written();
        drop(start);
        if stopped {
            self.out_of_line(asked.task_id)?;
        }
        Ok(turn_line::IN_LINE)
    }

    /// The turn's agent is paused: the turn waits in line until the person starts that agent again. A side question does
    /// not wait, nor does an answer in a team chat, whose room asks the agent again then (`rooms.rs`).
    fn waits_for_agent(
        &self,
        start: super::starting::Starting,
        asked: Asked,
        pause: &agent_pause::Pause,
        preface: &str,
        extra: &composer::Extra,
    ) -> R<i64> {
        let task = self.row("tasks", asked.task_id)?;
        if self.is_side(asked.task_id) || asked.by.starts_with(rooms::BY) {
            return Err(no(
                409,
                format!(
                    "Nothing was started: {}. Ask again after you start {} again.",
                    pause.why(),
                    pause.name
                ),
            ));
        }
        let anew = asked.steps_agent_takes_it(extra);
        let account = self
            .runs_next(asked.task_id, extra, anew)
            .map_or_else(|| self.agent_id(asked.task_id), |(account, _)| account);
        let access = if extra.ask == writer::Ask::Nothing {
            self.step_access(&task)?
        } else {
            Access::Writes
        };
        self.own_cut_behind(asked.task_id, asked.by, true)?;
        self.line_up(&turn_line::Waiting {
            sid: asked.sid,
            task_id: asked.task_id,
            prompt: asked.text,
            by: asked.by,
            preface,
            extra,
            account: &account,
            access,
        })?;
        self.waits_from_here(start, asked)
    }

    /// Make the turn's sandbox, with the work copied in. Gives it, and the commit the turn starts on. About this task
    /// alone: it runs with the lock let go.
    fn make_sandbox(&self, asked: Asked, chosen: &Chosen) -> R<(Arc<Live>, String)> {
        let Asked { sid, task_id, .. } = asked;
        let Chosen { task, agent, .. } = chosen;
        let live = self.live_for(sid, task, chosen.access, self.began(task_id, asked.by))?;
        *lock(&live.ended_for) = None;
        *lock(&live.ended_early) = None;
        live.stop_asked.store(false, Ordering::SeqCst);
        live.lingered.store(false, Ordering::SeqCst);
        live.plan_approved.store(false, Ordering::SeqCst);
        lock(&live.refused).clear();
        let login = self.home.join("login").join(format!("s{sid}"));
        self.keep_login_link(&login, agent, &live);
        let replaced = self
            .write_pi_files(&login, agent, &live)
            .map_err(|e| no(500, format!("Pi's settings could not be written: {e}")))?;
        if self.drop_agent_settings(&login, agent, task_id, sid) | replaced {
            // A program kept ready since the last turn may have read the settings file the agent wrote: it ends,
            // and this turn starts the program afresh without it.
            super::warm::end_kept(&live);
        }
        // The commit the turn starts on: the one its work copy holds, which is what the agent sees. What the turn
        // says at its end is about the work from here on.
        let head = lock(&live.handed_from).clone();
        // The repository's view, at that commit, for git in the sandbox.
        self.git_view_to(sid, task, &live, &head);
        self.git_views_of_parts(sid, &live);
        Ok((live, head))
    }

    /// Write the turn: its session running, the task working and the waiting message it sends out of the line, in one
    /// step, so that nothing reading the task between them sees a turn running in an idle task, or the message
    /// nowhere. What its agent is told is put together in that step ([`put_together`]), and kept with a turn that has no
    /// conversation yet (`cut_before.rs`). Gives what the budgets let through, which is used and said only once the turn runs.
    fn write_turn(
        &self,
        asked: Asked,
        chosen: &mut Chosen,
        head: &str,
        first: &mut ToldFirst,
        extra: &mut composer::Extra,
    ) -> R<Written> {
        // Asked again, now that the lock is held until the turn is there: its project may have been paused while the
        // files were copied, and another task's turn may have used up a budget.
        if let Some(why) = self.task_held(asked.task_id) {
            return Err(no(409, why));
        }
        let budget = self.line_budget(chosen, asked.by, extra.from_line)?;
        let principal = acting::acting_for().unwrap_or_default();
        let person = self.person_for(asked.by, &principal, asked.task_id);
        // In the line, or held back for a restart.
        let waited = extra.from_line || extra.after_restart.is_some() && !extra.front;
        let request = extra.request.clone();
        // A fallback in the same turn tells of the person's move already.
        let moved = chosen.moved.as_ref().map(Self::fallback_told);
        first.moved = moved
            .or_else(|| self.moved_told(asked.task_id))
            .map(|told| (told, self.task_attached(asked.task_id)));
        let row = TurnRow {
            sid: asked.sid,
            task_id: asked.task_id,
            prompt: asked.text,
            head,
            access: chosen.access,
            queued: extra.queued,
            // A turn that is none of the step's answers nothing the step waits for, whoever asked for it.
            by_person: asked.by == "person" && !chosen.ask.as_ref().is_some_and(|a| a.stays),
            by: asked.by,
            principal: &principal,
            person: &person,
            request: &request,
            // Not one that is none of the step's, nor a command of the agent's own (`/compact`), which would be none
            // behind other words. But a step may have one for its prompt: where its turn waited, what the person said for it
            // is kept apart from it, and goes after it.
            tells_before: !chosen.ask.as_ref().is_some_and(|a| a.stays)
                && (!super::super::rest::is_agent_command(asked.text)
                    || waited && asked.by.starts_with("workflow:")),
            told_combine: extra.told_combine,
            over_ask: extra.over_ask,
        };
        // With the turn: whether its agent is paused, and its row of the meter, which says whose turn it is. So a pause that
        // comes in the same moment either keeps the turn from being written, or finds it there.
        let counted = self.counted_on(&chosen.task);
        let org = crate::budgets::org_of(&counted);
        let metered = Self::meter_row(&counted, &chosen.agent, asked.by);
        let mut paused = None;
        let begun = self.db(|c| {
            // It reads and then writes: it takes the write lock first (db::write_tx says why).
            let tx = db::write_tx(c)?;
            paused = agent_pause::holds(&tx, &org, &counted)?;
            if paused.is_some() {
                return Ok(None);
            }
            let begun = begin_in(&tx, &row, |c| budget.take_allowed(c))?;
            if let Some(begun) = &begun {
                metered(&tx, begun.turn_id)?;
                moving::settled_in(&tx, asked.task_id)?;
                // With the turn: between two writes `resume_tick` would take it for one the person went on without.
                Self::own_behind(&tx, asked.task_id, asked.by, &chosen.agent.id)?;
                put_together(begun, &chosen.task, &mut chosen.switch, first, extra);
                tell_of_new_copy(&tx, begun.turn_id, asked, extra)?;
                // One kept whole by a Workroom that did not keep them apart goes on as such a one.
                if asked.by.starts_with("workflow:") && (extra.said.is_some() || !extra.whole) {
                    let had = extra.said.take().flatten().map(|said| *said);
                    let own = extra.apart.clone();
                    let own = own.and_then(|a| actions::in_order(a.chose, a.said));
                    let all = [had, begun.before.clone(), own].into_iter().flatten();
                    extra.said = Some(all.reduce(actions::said_since).map(Box::new));
                }
                let ids = (asked.task_id, begun.turn_id);
                if extra.said.as_ref().is_some_and(Option::is_some) || !extra.heard.is_empty() {
                    let all = extra.stored_whole();
                    let said = json!({"said": all["said"], "heard": all["heard"]});
                    cut_before::keep_in(&tx, ids, cut_before::TOLD, &[], said)?;
                }
                if goes_on_from(&chosen.session).conversation.is_empty() {
                    let mut whole = extra.stored_whole();
                    whole["preface"] = json!(with_told_before(begun, &extra.preface));
                    // Its new conversation is there, and is said of this start alone.
                    whole["fresh"] = Value::Null;
                    cut_before::keep_in(&tx, ids, cut_before::KEPT, &extra.woken, whole)?;
                    // That the item was moved is told with it.
                    actions::flow_keep_in(&tx, asked.task_id, runs_as::MOVED_KEY, &Value::Null)?;
                }
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(begun)
        })?;
        match (begun, paused) {
            (_, Some(pause)) => Ok(Written::Paused(pause)),
            (Some(begun), None) => Ok(Written::Begun(budget, Box::new(begun))),
            (None, None) => Err(no(404, "that message is not waiting any more")),
        }
    }

    /// The turn is there, and ended the item's wait for the person where it `answered` them.
    fn waits_no_more(&self, task_id: i64, answered: bool) {
        if answered {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": "You wrote to the item: its workflow goes on from your message.", "workflow": {"waiting": ""}}),
            );
        }
    }

    /// What was attached is put where the agent finds it, and it is told where that is and what it may do there, ahead of
    /// what was put together for it as the turn was written ([`put_together`]).
    fn tell_first(&self, asked: Asked, chosen: &Chosen, live: &Live, extra: &mut composer::Extra) {
        let task_id = asked.task_id;
        let conversation = goes_on_from(&chosen.session).conversation;
        said_in_turn::tell_again(extra, asked.text, &conversation);
        // The item's files from earlier messages are put back first, so that each has the name it had.
        let there = self.files_back(task_id, asked.sid, live);
        // Attached files that are neither text nor pictures go into the work copy the agent sees, now that the turn
        // is there: the message names where.
        let with_it = self.save_attached(task_id, asked.sid, live, extra);
        self.marks_now(task_id, extra);
        // A command of the agent's own (`/compact`) takes the words after it as its own: it is told nothing.
        if super::super::rest::is_agent_command(asked.text) {
            extra.folders = String::new();
            return;
        }
        let cut = extra.after_limit.is_some() || extra.after_restart.is_some();
        extra.folders = [
            self.folders_told(&chosen.task, &live.shares),
            composer::item_files::line_of(&there, &with_it, &conversation, cut),
        ]
        .into_iter()
        .filter(|told| !told.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        // Said again in each turn: an agent spoken to over the Agent Client Protocol is told where it runs only as its
        // conversation begins, which may have been in a step that writes. Claude Code's own prompt says the first of the
        // two each time (`spawn.rs`).
        let told = if chosen.access.tries() && chosen.agent.kind != AgentKind::Claude {
            access::TOLD_TRIES
        } else if !chosen.access.keeps_nothing() && self.tried_before(task_id, &conversation) {
            access::TOLD_TRIED_IS_GONE
        } else {
            return;
        };
        extra.preface = [told, &extra.preface]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
    }

    /// The agent that takes the item over from another is said, on the item and in the record, as is a move to another
    /// account.
    fn say_who_took_it(&self, asked: Asked, chosen: &Chosen) {
        if let Some(why) = chosen.ask.as_ref().and_then(|a| a.instead.as_deref()) {
            self.tell(asked.task_id, asked.sid, why);
        }
        if let Some(sw) = &chosen.switch {
            self.agent_switch_said(asked.task_id, asked.sid, sw);
        }
        if let Some(m) = &chosen.moved {
            self.fallback_said(asked.task_id, asked.sid, m, chosen.other_kind);
        }
        self.moved_said(asked.task_id);
    }

    /// Messages from other agents: those a wake took for this turn, and those that wait for the item, told before
    /// what started the turn. They are the turn's, with their chain, before it can run; that they were given is
    /// recorded once it has started, and they wait again if it does not.
    fn hand_messages(
        &self,
        task_id: i64,
        turn_id: i64,
        extra: &mut composer::Extra,
    ) -> Vec<(Value, &'static str)> {
        let handed = self.messages_for_turn(task_id, turn_id, extra);
        // A start again after its account's usage limit goes on along the cut turn's chain of messages, so the hop
        // count of what it sends holds.
        if let Some(a) = extra
            .after_limit
            .as_ref()
            .or(extra.after_restart.as_ref())
            .filter(|a| a.chain > 0)
        {
            self.resume_chain(turn_id, a.chain, a.hop);
        }
        handed
    }

    /// Everything the turn's thread needs to know of it.
    fn turn_ctx(
        asked: Asked,
        role: String,
        chosen: &Chosen,
        begun: &Begun,
        head: String,
        mut extra: composer::Extra,
        live: &Live,
    ) -> TurnCtx {
        let Chosen {
            task,
            agent,
            access,
            ..
        } = chosen;
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        extra.mentions = composer::mentions_in(asked.text, &worktree);
        let from = goes_on_from(&chosen.session);
        TurnCtx {
            rules: agent.rules.clone(),
            sid: asked.sid,
            task_id: asked.task_id,
            turn_id: begun.turn_id,
            turn_no: begun.turn_no,
            role,
            prompt: asked.text.to_string(),
            resume: from.conversation,
            total_before: from.total,
            kind: agent.kind,
            account: agent.id.clone(),
            own_server: agent.server.is_some(),
            no_price: super::budgets::no_price(agent),
            server_url: agent
                .server
                .as_ref()
                .map(|s| s.base_url())
                .unwrap_or_default(),
            model: task["model"].as_str().unwrap_or("").to_string(),
            effort: task["effort"].as_str().unwrap_or("").to_string(),
            // A turn that only reads accepts no edit without asking: it accepts none at all. Nor does it plan first:
            // plan mode holds back changes until the person approves a plan, and in a turn that may change nothing
            // that plan could not be carried out. Its agent reads and reports, as the step asks. The task keeps its
            // own mode, for the next step that writes. One that tries things changes files, so the task's mode holds.
            mode: match task["mode"].as_str().unwrap_or("ask") {
                "accept-edits" | "plan" if access.read_only() => "ask".to_string(),
                mode => mode.to_string(),
            },
            access: *access,
            head,
            worktree,
            extra,
            open: live.open.clone(),
            shares: live.shares.clone(),
            parts: lock(&live.parts).clone(),
            allowed: begun.allowed.clone(),
            switch_told: chosen
                .switch
                .as_ref()
                .map(|sw| sw.told.clone())
                .unwrap_or_default(),
            by: asked.by.to_string(),
            person: begun.person.clone(),
            principal: acting::acting_for(),
            plan_void: 0,
        }
    }

    /// Say that the turn begins: its prompt in the conversation and in the record, and the task working.
    fn say_begun(&self, ctx: &TurnCtx, own: Option<&str>) {
        let attached = ctx.extra.shown();
        // Who answers it, as the person reads it: the conversation names the turn's words after it.
        let mut said = json!({"text": own.unwrap_or(&ctx.prompt), "by": ctx.by, "role": ctx.role, "turn": ctx.turn_id, "attachments": attached,
            "mentions": ctx.extra.mentions, "agent": self.speaker(ctx.task_id)});
        ctx.extra.show_marks(&mut said);
        self.emit(ctx.task_id, ctx.sid, "prompt", said);
        let mut entry = json!({"session": ctx.sid, "turn": ctx.turn_id, "role": ctx.role, "resumes": ctx.resume, "text": clip_clean(&ctx.prompt, 2000), "head": ctx.head,
            "attachments": attached, "mentions": ctx.extra.mentions, "model": ctx.model, "effort": ctx.effort, "mode": ctx.mode,
            "after_limit": ctx.extra.after_limit.is_some(),
            "after_restart": ctx.extra.after_restart.is_some() && ctx.extra.server_cuts == 0 && !ctx.extra.after_pause,
            "server_cuts": ctx.extra.server_cuts});
        if ctx.extra.after_pause {
            entry["after_pause"] = json!(true);
        }
        ctx.extra.count_marks(&mut entry);
        self.note(ctx.task_id, &ctx.by, "prompt.send", entry);
        // The task was set working with the turn (`begin_in_db`); pages hear it here, after the prompt.
        self.emit(
            ctx.task_id,
            0,
            "state",
            json!({"state": TaskState::Working.as_str(), "note": ""}),
        );
    }

    /// The turn was written, and its thread could not be started: what it took is given back, but for what was put on
    /// the item ([`PutOn`]).
    fn take_turn_back(&self, live: &Arc<Live>, ctx: &TurnCtx, taken: Option<&Value>) {
        self.messages_back(ctx.turn_id);
        self.save_once("what the next turn is told of its new copy", |c| {
            let sql = "UPDATE workflow_kept SET data = json_remove(data, '$.turn') WHERE task_id = ?1 AND kind = ?2 \
                       AND json_extract(data, '$.turn') = ?3";
            let new_copy = params![ctx.task_id, words_kept::NEW_COPY, ctx.turn_id];
            db::exec(c, sql, new_copy).map(|_| ())
        });
        // The waiting message it was to send is put back in the line, where what sent it finds it and gives it
        // back to the person: it is not lost with a turn that never ran.
        if let Some(row) = taken {
            if let Err(why) = self.db(|c| composer::queued_back(c, row)) {
                eprintln!(
                    "workroom: a waiting message could not be put back: {}",
                    why.text
                );
            }
        }
        // Who asked for it waits, and so does every other start: its end is tried once.
        self.abandon_turn(live, ctx, "the turn's thread could not be started", true);
        // A turn that never ran uses no turn a person allowed past a budget.
        if let Err(why) = self.db(|c| budgets::untake_allowed(c, &ctx.allowed)) {
            eprintln!(
                "workroom: the turns allowed past a budget that a turn never started took could not be given back: {}",
                why.text
            );
        }
    }
}

impl Asked<'_> {
    /// Whose turn it is, when no step's action starts it (a person's message, Workroom's own request): the agent of the
    /// step the item is in, or the item's own where the step names none. The agent a step before put on the item does
    /// not take it, and does not go on in its conversation. Nor does one that combined the item's work while a turn of
    /// the step waited to start again.
    fn steps_agent_takes_it(&self, extra: &composer::Extra) -> bool {
        let cut = extra.after_limit.is_some() || extra.after_restart.is_some();
        writer::put_anew(self.by, cut || extra.anew)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_goes_on_from_the_conversation_and_its_total_or_from_nothing() {
        let total = crate::budgets::Total {
            cost: Some(0.25),
            tokens: None,
        };
        let kept = total.text();
        let on = goes_on_from(&json!({"agent_session": "abc", "agent_cost": kept}));
        assert_eq!((on.conversation.as_str(), on.total), ("abc", total));
        // A new conversation counts from nothing, whatever total an earlier one left.
        for session in [
            json!({"agent_session": "", "agent_cost": kept}),
            json!({"agent_session": null, "agent_cost": kept}),
            json!({}),
        ] {
            let new = goes_on_from(&session);
            assert_eq!(new.conversation, "");
            assert_eq!(new.total, crate::budgets::Total::default());
        }
    }
}
