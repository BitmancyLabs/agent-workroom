//! The turn's thread: it runs the turn to its end, and then what follows a turn: its start again, the check, the
//! workflow, the messages that wait.

use super::*;

const STARTED_ONCE_MORE: &str = "The agent's program ended right at its start, before it had read the message, and did not say why. It is started once more. Nothing is lost.";

/// Whether the turn's program ended by itself with not a line on either output. It had not read its prompt then: Claude
/// Code answers what it offers ahead of it, and an ACP agent is sent it only once its conversation is open. That of an ACP
/// agent kept ready is open from the start: it may have worked on the prompt, which is not sent twice. What a program said
/// would be the reason, and what follows goes by it (`finish.rs`); without a word there is only another try.
fn ended_unasked(end: &TurnEnd) -> bool {
    // A reason of Workroom's own is another end.
    let gone = end
        .error
        .as_ref()
        .is_none_or(|why| why.starts_with(NOT_WRITTEN) || why.starts_with(acp::NOT_OPENED));
    gone && !end.heard
        && end.acp.never_opened()
        && end.stderr.trim().is_empty()
        && matches!(end.outcome, Some(Outcome::Program(_)))
}

impl Engine {
    /// Run the turn on a thread of its own. An error when there is no thread: then nothing of the turn ran.
    pub(super) fn run_on_a_thread(
        self: &Arc<Self>,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        agent: &AgentEntry,
    ) -> std::io::Result<()> {
        let me = self.clone();
        let runs_as = who_runs::RunsAs::of("", agent);
        let (live, ctx) = (live.clone(), ctx.clone());
        // The task is not at rest until what follows this turn has begun, also where the turn itself has ended.
        let follows = self.following(ctx.task_id);
        let to_follow = self.to_follow(ctx.task_id, ctx.turn_id);
        std::thread::Builder::new()
            .name(format!("turn-{}", ctx.turn_id))
            .spawn(move || {
                let (_follows, _to_follow) = (follows, to_follow);
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    me.run_and_follow_up(&live, &ctx, &runs_as)
                }));
                if ran.is_err() {
                    let why = "Workroom hit a fault of its own in this turn";
                    me.abandon_turn(&live, &ctx, why, false);
                    me.room_turn_lost(ctx.task_id, ctx.turn_id, why);
                }
                // The place it had is free: the next turn that waits in line for it starts.
                me.line_soon();
            })
            .map(|_| ())
    }

    /// Run the turn's program to its end, bring its work back, and begin what follows.
    fn run_and_follow_up(
        self: &Arc<Self>,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        runs_as: &who_runs::RunsAs,
    ) {
        let mut end = self.drive(live, ctx);
        // Nobody has read the prompt, and no words say why: the program is started once more, in the same turn.
        if ended_unasked(&end)
            && lock(&live.ended_early).is_none()
            && !live.stop_asked.load(Ordering::SeqCst)
            && self.ended_by(ctx.turn_id).0.is_empty()
        {
            self.tell(ctx.task_id, ctx.sid, STARTED_ONCE_MORE);
            self.note(ctx.task_id, "workroom", "work.problem", json!({"session": ctx.sid, "turn": ctx.turn_id,
                "what": "the agent's program ended at its start without a word, and was started once more", "outcome": format!("{:?}", end.outcome), "why": end.error}));
            end = self.drive(live, ctx);
        }
        // What the agent said last, for the task's workflow: an outcome is read from it. The program's
        // result is its model's last message; when that was empty (a local model often ends a turn
        // with an empty message after its answer and its outcome line), the last words the model wrote
        // in the turn are what it said.
        let said = said_of(end.result.as_ref(), &end.said);
        let silence = end.parts.silence();
        // As this turn's end decided it, not as the database says a moment later: a person's
        // message in between must not make the cut turn's end read as a finished one's.
        let after = self.finish(live, ctx, end);
        self.who_after_turn(ctx.task_id, runs_as);
        self.follow_up(ctx, after, &said, silence);
    }

    /// Begin what follows the turn, as its end decided it (`after`).
    fn follow_up(
        self: &Arc<Self>,
        ctx: &TurnCtx,
        after: TurnAfter,
        said: &str,
        silence: crate::workflows::Silence,
    ) {
        // Nothing follows the answer to a side question: no check, no workflow, no message and no bell.
        if self.is_side(ctx.task_id) {
            if let TurnAfter::Again { prompt, by, extra } = after {
                self.start_again(ctx, &prompt, &by, *extra);
            }
            return;
        }
        let mut trial_tells = false;
        match after {
            TurnAfter::Again { prompt, by, extra } => {
                self.turn_was_followed(ctx.task_id, ctx.turn_id);
                self.start_again(ctx, &prompt, &by, *extra);
            }
            // Cut by the account's usage limit: the turn starts again once the limit resets, and what
            // follows a turn (the check, the workflow, waiting messages) follows that one.
            TurnAfter::WaitsForReset => {
                self.turn_was_followed(ctx.task_id, ctx.turn_id);
                return;
            }
            TurnAfter::Paused => {
                self.turn_was_followed(ctx.task_id, ctx.turn_id);
                self.room_answer_paused(ctx.task_id, ctx.turn_id);
                return;
            }
            TurnAfter::Done => {
                // The project's check, on what this turn committed.
                // Where an update from the base is made next, the check is of what that makes.
                if !self.update_comes(ctx.task_id) {
                    self.check_after_turn(ctx.task_id);
                }
                // The task that makes a quick check from the person's sentences: what it made is tried.
                trial_tells = self.own_words_after_turn(ctx.task_id);
                // The task reads as at rest here, and its workflow has not begun: a test holds it in this moment.
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_FOLLOW_HOLD"));
                // Where the person stopped it, nothing of the task's that waited behind it goes on, and its step waits for
                // them as after any Stop.
                let by_person = |t: Value| t["state"] == "stopped" && !ended_early::is_so(&t);
                if self.row("turns", ctx.turn_id).is_ok_and(by_person) {
                    self.stop_takes_behind(ctx.task_id, ctx.turn_id);
                }
                // The task's workflow, when its step says what follows a turn.
                self.flow_turn_end(ctx.task_id, ctx.turn_id, said, silence);
                // A team chat's agent: its answer goes into the room, and the next one speaks.
                self.room_turn_end(ctx.task_id, ctx.turn_id, said);
            }
        }
        // A turn that waited behind this one, as its agent was paused, has its place in the line now.
        self.come_up(ctx.task_id, true);
        // A message the person wrote while this turn ran goes now.
        self.send_queued(ctx.task_id);
        // Else a message from another agent that waits and asks for an answer starts the next turn.
        self.messages_after_turn(ctx.task_id);
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_NOTICE_HOLD"));
        // When nothing more runs on the item now, the bell says it waits for the person (or failed). Not where they hear
        // that from the trial of the quick check it made.
        if !trial_tells {
            self.notice_after_turn(ctx.task_id, ctx.turn_id, said);
        }
    }

    /// Start the turn again at once, for whoever set it off. Where that cannot be, the item and all that waits for its
    /// turn are told.
    fn start_again(
        self: &Arc<Self>,
        ctx: &TurnCtx,
        prompt: &str,
        by: &str,
        mut extra: composer::Extra,
    ) {
        // An agent that took this turn over from another, and never got as far as a
        // conversation to go on in, is told again what it takes over: the retry starts a new one.
        let new_conversation = self
            .row("sessions", ctx.sid)
            .is_ok_and(|s| s["agent_session"].as_str().unwrap_or("").is_empty());
        if new_conversation && extra.preface.is_empty() {
            extra.preface = ctx.switch_told.clone();
        }
        extra.front = true;
        // It is still the same that Workroom asks for, of the same agent.
        if extra.ask == writer::Ask::Nothing {
            extra.ask = ctx.extra.ask;
            extra.not_writer = ctx.extra.not_writer;
            extra.for_person = ctx.extra.for_person;
        }
        // Its agent is told anew where it was not for combining; a message is still one, whoever starts it again.
        extra.told_combine = ctx.extra.told_combine;
        let start = || self.begin_turn_with(ctx.sid, prompt, by, extra);
        let started = people::by(&ctx.person, || match &ctx.principal {
            Some(p) => acting::with_principal(p, start),
            None => start(),
        });
        if let Err(e) = started {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("The turn could not be started again: {}", e.text), "error": true}));
            self.set_task_for_sure(ctx.task_id, TaskState::Idle, &e.text);
            // No turn runs now, and none ends to look: the items it made may have ended meanwhile.
            self.children_soon(ctx.task_id);
            // A team chat waiting for this agent's answer is told none comes, and goes on.
            self.room_turn_lost(
                ctx.task_id,
                ctx.turn_id,
                &format!("it could not be started again: {}", e.text),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_that_said_nothing_at_all_is_started_once_more() {
        let gone = |error: Option<&str>| TurnEnd {
            error: error.map(str::to_string),
            outcome: Some(Outcome::Program(1)),
            ..TurnEnd::default()
        };
        // The message went into its input before it ended, or did not; an ACP agent opened no conversation.
        let broken = format!("{NOT_WRITTEN}: Broken pipe (os error 32)");
        let not_opened = format!("{}: it ended", acp::NOT_OPENED);
        for error in [None, Some(broken.as_str()), Some(not_opened.as_str())] {
            assert!(ended_unasked(&gone(error)), "{error:?}");
        }
        // It said something, on either output; Workroom ended it; the sandbox refused it; something else ended it.
        let mut others = [
            gone(None),
            gone(Some("a line longer than 16 MiB")),
            gone(None),
            gone(None),
            gone(None),
        ];
        others[0].heard = true;
        others[2].stderr = "No conversation found".into();
        others[3].outcome = Some(Outcome::Fence("no room".into()));
        others[4].outcome = Some(Outcome::Killed(9));
        for end in others {
            assert!(!ended_unasked(&end), "{:?} {:?}", end.error, end.outcome);
        }
    }
}
