//! The end of a turn: what the turn cost and how it went, where the task stands after it, and what follows. Its work
//! is brought back and committed by `keep_work`.

use super::keep_work::KeptWork;
use super::*;

/// How a turn ended, once its work was kept: what decides what follows it.
struct Settled {
    state: &'static str,
    outcome: String,
    stopped: bool,
    /// The agent lost its sign-in, and whether Workroom starts the turn again for it.
    sign_in_lost: bool,
    retry: bool,
    /// The program could not find the conversation the turn was to go on in.
    lost: bool,
    /// The account's usage limit refused the turn, which starts again whole where its agent had not begun. With the
    /// account's rest, kept before the turn was saved as ended.
    limit: Option<(
        super::rest::Limit,
        Option<super::rest::Rest>,
        Option<cut_before::Whole>,
    )>,
    /// The account's model server is off, which is what failed the turn.
    server_off: bool,
    /// What the agent is told in a turn of its own (`TurnEnd::follow_up`).
    follow_up: Option<String>,
}

impl Engine {
    /// The turn's program has ended: bring the work back, commit it, and say how it went. Returns what follows.
    pub(in crate::engine) fn finish(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        end: TurnEnd,
    ) -> TurnAfter {
        told::hold_if_told();
        *lock(&live.steerable) = None;
        self.steer_ended(live, ctx);
        let unit = lock(&live.turn).as_ref().and_then(|h| h.unit.clone());
        let again = self.finish_turn(live, ctx, end);
        if let Some(unit) = unit {
            forget_unit(&unit);
        }
        again
    }

    /// Returns what follows the turn: Workroom starts it again itself (the sign-in was lost in it, or its account's
    /// usage limit cut it and another account of `agent.fallback` takes it), it waits for its account's reset, or
    /// what follows any turn.
    pub(in crate::engine) fn finish_turn(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        mut end: TurnEnd,
    ) -> TurnAfter {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        // A turn cut before its answer: what its program wrote down until then.
        self.acp_records(ctx, &mut end);
        if live.open.is_none() {
            self.say_remote_settings(task_id, sid);
        }
        self.end_runs(task_id);
        let mut stopped = live.stop_asked.load(Ordering::SeqCst);
        let lingered = live.lingered.load(Ordering::SeqCst);
        let ending = format!("the end of a turn of task {task_id}");
        self.save(&ending, |c| {
            db::exec(
                c,
                "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                params![now(), ctx.turn_id],
            )
            .map(|_| ())
        });
        // The agent stopped on a rule's refusal and is told why in a turn of its own (`acp.rs`, `after_refusal`); any
        // other end starts the count again.
        let follow_up = end.follow_up.clone();
        if follow_up.is_none() {
            lock(&self.refusal_told).remove(&sid);
        }
        let result = end.result.as_ref();
        // The sandbox refused the program or ended before it started (its socket was gone, say): the agent did
        // nothing and used nothing, and the meter says so, so that no budget counts it as a turn.
        let never_started = !stopped
            && result.is_none()
            && end.count.used() == (None, None)
            && matches!(end.outcome, Some(Outcome::Fence(_)));
        let stopped_by = || {
            let early = lock(&live.ended_early).clone();
            early.unwrap_or_else(|| STOPPED_BY_PERSON.into())
        };
        let (ended_why, ended_kind) = self.ended_by(ctx.turn_id);
        stopped |= ended_why == STOPPED_BY_PERSON;
        let (mut state, mut outcome) = ended_as(ctx, &end, stopped.then(stopped_by), lingered);
        // The pause of its agent ended it: it is kept, to go on later. One that had its answer by then is done.
        let mut paused = !stopped && ended_kind == agent_pause::PAUSE && state != "done";
        // Workroom ended it itself: that is why it failed, whatever its program still said. The words may name what the
        // agent did, so nothing below reads them for a reason to start the turn again.
        let by_workroom =
            !stopped && !ended_why.is_empty() && (paused || ended_kind != agent_pause::PAUSE);
        if paused {
            let words = if self.is_side(task_id) {
                agent_stop::side_words(&ended_why)
            } else {
                agent_stop::stopped_words(&ended_why)
            };
            (state, outcome) = ("stopped", words);
        } else if by_workroom {
            (state, outcome) = ("failed", ended_why);
        }
        let failed = state == "failed" && !by_workroom;
        // Said plainly, with the program's own words under Details.
        let mut details = None;
        if failed && pi_part_missing(ctx, &end, &outcome) {
            details = Some(std::mem::replace(&mut outcome, pi_part_missing_words()));
        }
        // Where the conversation's own total stands now, for its next turn.
        let total = end.count.to_keep();
        // What the program reported and nothing else, for the meter, the turn's row, the record and the page alike,
        // however the turn ended. No cost reported is unknown, not 0; so is Claude Code's estimate on a model server of
        // the person's own.
        let reported = super::budgets::reported_of(ctx, &end);
        let cost = reported.cost_usd;
        // The sign-in was lost in this turn: once, Workroom starts the turn again by itself.
        let sign_in_lost = failed && SIGN_IN_LOST.iter().any(|w| outcome.contains(w));
        let retry = sign_in_lost && lock(&self.retried).insert(sid);
        let limit = (failed && !stopped && !sign_in_lost)
            .then(|| self.limit_of_turn(ctx, &end, &outcome))
            .flatten();
        if !retry {
            lock(&self.retried).remove(&sid);
        }
        let lost = failed
            && (end.stderr.contains("No conversation found")
                || outcome.contains("No conversation found"));
        // The model server of the person's own failed the turn: asked here, while the turn still runs for everybody
        // else, as the answer can take a while. A stop is then a stop, a message waits, and a start of Workroom finds
        // a turn that was cut.
        let may_be_off = failed
            && !(stopped || sign_in_lost || lost)
            && limit.is_none()
            && details.is_none()
            && failed_itself(ctx, &end, lingered);
        let mut server_off = may_be_off && self.its_server_is_off(live, ctx);
        if may_be_off && live.stop_asked.load(Ordering::SeqCst) {
            stopped = true;
            server_off = false;
            (state, outcome) = ended_as(ctx, &end, Some(stopped_by()), lingered);
        }
        if server_off {
            outcome.push_str(super::runs_as::SERVER_OFF);
        }
        lock(&live.turn).take();

        let KeptWork {
            commit,
            wrote,
            problem,
            follow_up: made_told,
        } = self.keep_work(live, ctx, state == "done");
        // A stop asked for while the work was kept (a command that writes files again) stops what would follow too.
        let made_told = made_told.filter(|_| !live.stop_asked.load(Ordering::SeqCst));
        let head_end = self.head_kept(live, ctx, &commit);
        self.keep_who_wrote(task_id, ctx.turn_id, wrote);
        if let Ok(agent) = self.agent_of_task(task_id) {
            self.keep_login_link(
                &self.home.join("login").join(format!("s{sid}")),
                &agent,
                live,
            );
        }
        // Work that could not be kept is the person's to look at first, and a stop meanwhile stops what would follow.
        server_off &= problem.is_none() && !live.stop_asked.load(Ordering::SeqCst);
        if let Some(text) = &problem {
            if state == "done" {
                state = "failed";
                outcome = text.clone();
            } else {
                outcome = format!("{outcome}; {text}");
            }
        }

        let mut outcome = self.once_kept(task_id, &outcome);

        let kept = paused.then(|| self.kept_after_pause(ctx, &end)).flatten();
        // From here until the end is saved the person's stop waits: one that came before it makes the stop theirs, and
        // the turn is not kept; one that comes after it finds the turn kept (`Engine::stop_running`).
        let early = paused.then(|| lock(&live.ended_early));
        if paused && live.stop_asked.load(Ordering::SeqCst) {
            (paused, stopped) = (false, true);
            outcome = STOPPED_BY_PERSON.into();
        }
        let kept = kept.filter(|_| paused);
        let limit = limit.map(|(l, rest)| (l, rest, self.whole_of(task_id, ctx.turn_id)));

        let followed = self.turn_is_followed(task_id, ctx.turn_id);
        let network = network_of(live);
        // A program that never started used nothing, which is known: the turn is not one whose cost is missing.
        let no_cost = if never_started {
            ""
        } else {
            reported.no_cost.as_str()
        };
        let metered = if never_started {
            crate::budgets::NOT_STARTED
        } else {
            state
        };
        // In one go: from here on a person can send the next message or discard the task.
        self.save(&ending, |c| {
            crate::budgets::turn_costs(c, ctx.turn_id, sid, cost)?;
            db::exec(
                c,
                "UPDATE turns SET state = ?1, outcome = ?2, commit_sha = ?3, no_cost = ?4, ended_ts = ?5 WHERE id = ?6",
                params![state, outcome, commit, no_cost, now(), ctx.turn_id],
            )?;
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle', \
                 no_cost = CASE WHEN ?1 = '' THEN no_cost ELSE ?1 END WHERE id = ?2",
                params![no_cost, sid],
            )?;
            if let Some(total) = total {
                db::exec(c, "UPDATE sessions SET agent_cost = ?1 WHERE id = ?2", params![total.text(), sid])?;
            }
            if lost {
                db::exec(c, "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE id = ?1", params![sid])?;
            }
            if followed {
                Self::turn_ended_in(c, task_id, ctx.turn_id)?;
            }
            if let Some(kept) = &kept {
                agent_stop::keep_in(c, kept)?;
            }
            cut_before::drop_in(c, task_id)?;
            crate::budgets::meter_end(c, ctx.turn_id, metered, &reported, now())
        });
        drop(early);
        // The turn is over and nothing that follows it has begun: a test holds it here to end Workroom in this moment.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_ENDED_HOLD"));
        if never_started {
            self.budget_give_back(task_id, ctx.turn_id, &ctx.allowed);
        }
        if state == "failed" && problem.is_none() {
            let mut said = json!({"text": format!("The turn failed: {outcome}"), "error": true});
            if let Some(details) = &details {
                said["warn"] = json!(true);
                said["output"] = json!(details);
            }
            self.emit(task_id, sid, "note", said);
        }
        if lost {
            self.emit(task_id, sid, "note", json!({"text": "The agent could not find its earlier conversation. The next prompt starts a new one in the same worktree."}));
        }
        // A program kept after a turn that failed after all (its work not brought out or not committed) is not
        // kept: the next turn starts afresh, as after any failed one. Nor is one of an agent that is paused by now.
        let its_agent_paused = || {
            let task = self.row("tasks", task_id);
            task.is_ok_and(|t| self.paused_on(&t, false).is_some())
        };
        let kept_ready = end.parked && state == "done" && !its_agent_paused();
        if end.parked && !kept_ready {
            self.warm_end(live);
        }
        self.note(
            task_id,
            "workroom",
            "turn.end",
            json!({
                "session": sid, "turn": ctx.turn_id, "role": ctx.role, "state": state, "outcome": clip_ends_clean(&outcome, 1500),
                // null with `no_cost` saying why, where the program reported no cost that Workroom keeps
                "cost_usd": cost, "no_cost": reported.no_cost, "num_turns": result.map(|r| r["num_turns"].clone()), "commit": commit, "network": network,
                // What the program itself reported for the turn, as the meter keeps it: null is "it did not say".
                "usage": reported.json(), "account": self.agent_id(task_id),
                "head_start": ctx.head, "head_end": head_end,
                "started_again": retry, "kept_ready": kept_ready,
                "told_refusal": follow_up.is_some() && state == "done" && !end.cut_off,
                "cut_off": end.cut_off,
            }),
        );
        if !commit.is_empty() {
            self.same_files_found(task_id);
        }
        // Who wrote the work, for what Workroom asks of it itself.
        if !ctx.access.keeps_nothing() {
            self.keep_writer(task_id, ctx.turn_id, !commit.is_empty());
        }
        if !never_started {
            self.plan_turn_ended(ctx);
        }
        if paused {
            return self.follows_pause(ctx, kept.is_some(), &outcome);
        }
        self.follows(
            ctx,
            Settled {
                state,
                outcome,
                stopped,
                sign_in_lost,
                retry,
                lost,
                limit,
                server_off,
                follow_up: follow_up.or(made_told),
            },
        )
    }

    /// The account's usage limit, where it refused the turn that failed: said by an event, else in the program's last
    /// words (Claude Code's only). The account's rest is kept here, while the turn still has its place: once the turn is
    /// saved as ended, the line may give that place to the next one on the same account.
    fn limit_of_turn(
        &self,
        ctx: &TurnCtx,
        end: &TurnEnd,
        outcome: &str,
    ) -> Option<(super::rest::Limit, Option<super::rest::Rest>)> {
        let limit = end.limit.clone().or_else(|| {
            super::rest::limit_in_words(ctx.kind, outcome).then(|| super::rest::Limit {
                kind: String::new(),
                until: None,
            })
        })?;
        let rest = self.rest_from(self.agent_id(ctx.task_id), &limit, ctx.plan_void);
        Some((limit, rest))
    }

    /// Where the turn left the task's branch, kept on the task and the turn.
    fn head_kept(&self, live: &Arc<Live>, ctx: &TurnCtx, commit: &str) -> String {
        let head_end = worktree::head(&ctx.worktree).unwrap_or_default();
        // The work copy now holds what the turn left the branch at, when the branch moved by nothing but this turn's
        // own commit. Otherwise it is not taken to hold any commit, and the next turn gets a new sandbox.
        if !ctx.access.keeps_nothing() {
            let own = crate::workflows::commit_of_turn(
                &ctx.head,
                &head_end,
                commit,
                worktree::parent(&ctx.worktree, &head_end).as_deref(),
            );
            *lock(&live.handed_from) = own.unwrap_or_default();
        }
        if !head_end.is_empty() {
            self.save(
                &format!("where turn {} left the branch", ctx.turn_id),
                |c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                        params![head_end, ctx.task_id],
                    )?;
                    // Where the turn left the branch: what the turn said at its end is about this commit.
                    db::exec(
                        c,
                        "UPDATE turns SET head_end = ?1 WHERE id = ?2",
                        params![head_end, ctx.turn_id],
                    )
                    .map(|_| ())
                },
            );
        }
        head_end
    }

    /// The turn, which the pause of its agent ended, as it waits to go on. None for one that is not kept: a side question,
    /// an answer in a team chat, and what another agent may take now, as Workroom asked for it itself.
    fn kept_after_pause(&self, ctx: &TurnCtx, end: &TurnEnd) -> Option<agent_stop::Kept> {
        if self.is_side(ctx.task_id)
            || self.answers_its_room(ctx.task_id, &ctx.by)
            || self.asked_anew(ctx)
        {
            return None;
        }
        // With no conversation of its own the agent was never given the message, or not in one it goes on in.
        let conversation = self
            .row("sessions", ctx.sid)
            .is_ok_and(|s| !s["agent_session"].as_str().unwrap_or("").is_empty());
        let whole = !end.init_seen || !conversation;
        let given = (ctx.prompt.as_str(), &ctx.extra);
        self.kept_turn(ctx.task_id, ctx.turn_id, whole.then_some(given))
            .map_err(|e| {
                eprintln!(
                    "workroom: turn {} of task {} is not kept for after the pause of its agent: {}",
                    ctx.turn_id, ctx.task_id, e.text
                );
            })
            .ok()
    }

    /// Whether what Workroom asked for with this turn is asked again at once: on a workflow of the person's own another
    /// agent may take it (`writer.rs`), and where none does it waits as any start does.
    fn asked_anew(&self, ctx: &TurnCtx) -> bool {
        ctx.extra.ask != writer::Ask::Nothing
            && self
                .row("tasks", ctx.task_id)
                .is_ok_and(|t| Self::on_own_workflow(&t))
    }

    /// What follows a turn that the pause of its agent stopped: nothing, until that agent is started again.
    fn follows_pause(&self, ctx: &TurnCtx, kept: bool, outcome: &str) -> TurnAfter {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        if !kept && self.asked_anew(ctx) {
            self.tell(
                task_id,
                sid,
                "You paused the agent that did what Workroom asked for here, which stopped this turn. Workroom asks for it again.",
            );
            return TurnAfter::Again {
                prompt: super::rest::asked(ctx).to_string(),
                by: ctx.by.clone(),
                extra: Box::new(composer::Extra {
                    ask: ctx.extra.ask,
                    for_person: ctx.extra.for_person,
                    ..Default::default()
                }),
            };
        }
        self.tell(task_id, sid, &format!("{outcome}."));
        self.set_task_for_sure(task_id, TaskState::Idle, &clip_ends_clean(outcome, 300));
        TurnAfter::Paused
    }

    /// What follows the turn, said on the task: it starts again, waits for its account's reset, or is done.
    fn follows(&self, ctx: &TurnCtx, settled: Settled) -> TurnAfter {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let Settled {
            state,
            outcome,
            stopped,
            sign_in_lost,
            retry,
            lost,
            limit,
            server_off,
            follow_up,
        } = settled;
        // What Workroom asked for itself is asked again at once where nobody is there to send it: once in a new
        // conversation, and once of another agent.
        if lost && !ctx.resume.is_empty() && ctx.extra.ask != writer::Ask::Nothing && !stopped {
            return TurnAfter::Again {
                prompt: ctx.prompt.clone(),
                by: ctx.by.clone(),
                extra: Box::default(),
            };
        }
        if sign_in_lost && !retry && self.ask_goes_on(ctx, Some(writer::SIGNED_OUT)) {
            return TurnAfter::Again {
                prompt: super::rest::asked(ctx).to_string(),
                by: ctx.by.clone(),
                extra: Box::new(composer::Extra {
                    ask: ctx.extra.ask,
                    not_writer: true,
                    ..Default::default()
                }),
            };
        }
        if retry {
            self.emit(task_id, sid, "note", json!({"text": "The agent lost its sign-in in this turn: another Claude session renewed it meanwhile, and an agent in a sandbox cannot renew. Workroom starts the turn again, once."}));
            return TurnAfter::Again {
                prompt: format!(
                    "Your last turn was cut off when the sign-in was renewed. {} The request was:\n\n{}",
                    ctx.access.goes_on(super::super::rest::NOTHING_LOST[1]),
                    ctx.prompt
                ),
                by: "workroom".into(),
                // What a side agent is comes with its question alone: without it a copy takes itself for the task's agent.
                extra: Box::new(composer::Extra {
                    preface: if self.is_side(task_id) {
                        ctx.extra.preface.clone()
                    } else {
                        String::new()
                    },
                    ..Default::default()
                }),
            };
        }
        if let Some(prompt) = follow_up.filter(|_| state == "done" && !stopped) {
            return TurnAfter::Again {
                prompt,
                by: "workroom".into(),
                extra: Box::default(),
            };
        }
        if let Some((limit, rest, whole)) = &limit {
            return self.follows_limit(ctx, limit, rest.as_ref(), whole.as_ref());
        }
        // A side question does not wait for its server: the person asks it again.
        if server_off && !self.is_side(task_id) {
            return self.follows_server_off(&self.with_words_of_turn(ctx));
        }
        if sign_in_lost {
            self.emit(task_id, sid, "note", json!({"text": "The agent could not sign in, twice. Run `claude` yourself once in a terminal to renew the sign-in, then send a follow-up.", "error": true}));
        }
        // A finished task that was asked something, and changed nothing, is finished still: nothing waits for the person.
        if state == "done" && self.nothing_since_merge(task_id) {
            self.stays_finished(ctx);
            return TurnAfter::Done;
        }
        self.set_task_for_sure(task_id, TaskState::Idle, &clip_ends_clean(&outcome, 300));
        TurnAfter::Done
    }

    /// What follows a turn that its account's usage limit cut.
    fn follows_limit(
        &self,
        ctx: &TurnCtx,
        limit: &super::rest::Limit,
        rest: Option<&super::rest::Rest>,
        whole: Option<&cut_before::Whole>,
    ) -> TurnAfter {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let ctx = &self.with_words_of_turn(ctx);
        let mut after = self.after_limit_of(ctx, whole);
        after.said = after.said.or(ctx.extra.said.clone());
        let (said, again) = self.rest_after(ctx, limit, rest, whole);
        // Another account of `agent.fallback` is free: the cut turn starts again now, on it, not at the reset.
        // Its start again at the reset stays until this one has begun (`begin_turn_with`): when the other
        // account refuses it after all, the turn still starts again at the reset.
        if again {
            if self.fallback_to(task_id).is_some() || self.ask_goes_on(ctx, None) {
                return TurnAfter::Again {
                    prompt: match whole {
                        Some(_) => ctx.prompt.clone(),
                        None => {
                            super::rest::again_prompt(super::rest::asked(ctx), true, ctx.access)
                        }
                    },
                    by: ctx.by.clone(),
                    extra: Box::new(after),
                };
            }
            self.emit(task_id, sid, "note", json!({"text": said, "error": true}));
            self.set_task_for_sure(task_id, TaskState::Idle, &clip_ends(&said, 300));
            return TurnAfter::WaitsForReset;
        }
        // Started again once already, and cut again: a failed turn, which the person goes on from.
        self.emit(task_id, sid, "note", json!({"text": said, "error": true}));
        self.set_task_for_sure(task_id, TaskState::Idle, &clip_ends(&said, 300));
        TurnAfter::Done
    }

    /// A finished task whose turn changed nothing goes back to finished.
    fn stays_finished(&self, ctx: &TurnCtx) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        // A message sent since this turn was saved has reopened it, and its turn uses the sandbox and the copy.
        if self
            .db(|c| super::super::as_its_turn_left_it(c, task_id))
            .is_ok_and(|left| !left)
        {
            return;
        }
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": "Nothing changed in this turn, so the task stays finished. Ask for a change and it reopens again."}),
        );
        // On a workflow of the person's own, the item goes back to the final step its message took it from.
        if let Err(e) = people::by(&ctx.person, || self.back_to_final(task_id)) {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("It stays in its step: {}", e.text), "error": true}),
            );
        }
        if self.set_task_for_sure(task_id, TaskState::Merged, "merged") {
            self.drop_live(sid, true);
            self.drop_task_copies(task_id);
            self.quiet_parts_end(task_id);
        }
    }

    /// Whether a task that was merged and reopened holds nothing beyond what was merged: no commit since it started again
    /// from the base, no merge under way, nothing left uncommitted but build output its commits leave out (a
    /// `__pycache__` a test run wrote: the same rule as tidying a merged task's worktree), and no message waiting.
    pub(super) fn nothing_since_merge(&self, task_id: i64) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let base = task["base_sha"].as_str().unwrap_or("");
        !task["merge_sha"].as_str().unwrap_or("").is_empty()
            && !base.is_empty()
            && worktree::head(wt).is_ok_and(|h| h == base)
            && worktree::merge_head(wt).is_none()
            && worktree::uncommitted_work(wt).is_ok_and(|n| n == 0)
            // A message that waits goes next, into a task that is open.
            && self.queued(task_id).is_ok_and(|q| q.is_empty())
    }
}

/// Whether a turn that failed did so by its agent's program, which ran, was asked, and ended by itself, with no answer
/// of its model that ended it: only then can the model server be the reason.
fn failed_itself(ctx: &TurnCtx, end: &TurnEnd, lingered: bool) -> bool {
    // One that ran on after its result was ended by Workroom.
    let ran = lingered || matches!(end.outcome, Some(Outcome::Program(_)));
    ran && !end.answered
        && !end.cut_off
        && (ctx.kind.protocol() != Protocol::Acp || end.acp.has_prompted())
}

/// How the turn went, as its state and the words for it. `stopped`: those of a turn that was stopped.
fn ended_as(
    ctx: &TurnCtx,
    end: &TurnEnd,
    stopped: Option<String>,
    lingered: bool,
) -> (&'static str, String) {
    let result = end.result.as_ref();
    let is_error = result.is_some_and(|r| r["is_error"].as_bool().unwrap_or(false));
    // A program kept ready after its answer has not ended: its turn went as one that ended well does.
    let ok = result.is_some()
        && !is_error
        && (end.outcome == Some(Outcome::Program(0)) || lingered || end.parked);
    if let Some(by) = stopped {
        ("stopped", by)
    } else if ok && lingered {
        (
            "done",
            "finished (the program kept running after its result and was ended)".to_string(),
        )
    } else if ok {
        ("done", "finished".to_string())
    } else {
        ("failed", failed_why(ctx, end))
    }
}

/// Why a turn failed, with what the program reported and wrote.
fn failed_why(ctx: &TurnCtx, end: &TurnEnd) -> String {
    let reported_error = end
        .result
        .as_ref()
        .filter(|r| r["is_error"].as_bool().unwrap_or(false));
    let ended = || match &end.outcome {
        Some(Outcome::Fence(why)) => format!("the sandbox did not start the agent: {why}"),
        Some(Outcome::Program(code)) => format!("the agent program ended with code {code}"),
        Some(Outcome::Killed(signal)) => {
            format!("the agent program was ended by signal {signal}")
        }
        Some(Outcome::Unrecorded(code)) => {
            format!("the sandbox ended with code {code} and no record of the program")
        }
        None => "the agent program could not be waited for".to_string(),
    };
    let mut why = match &end.error {
        // It was gone when it was written to: how it ended is the reason, and comes first.
        Some(e) if e.starts_with(NOT_WRITTEN) => format!("{} ({e})", ended()),
        Some(e) => e.clone(),
        None => ended(),
    };
    if let Some(r) = reported_error {
        why.push_str(&format!(
            "; it reported: {}",
            clip_ends(
                r["result"]
                    .as_str()
                    .unwrap_or(r["subtype"].as_str().unwrap_or("an error")),
                600
            )
        ));
    }
    if !end.stderr.trim().is_empty() {
        why.push_str(&format!(
            "; it wrote: {}",
            clip_ends(end.stderr.trim(), 1200)
        ));
    }
    if let Some(said) = bridge_named(&why, &ctx.server_url) {
        why.push_str(&said);
    }
    why
}

/// Did Pi (or its adapter) end before a conversation opened because a module it needs is not there? `why` is what the
/// programs said ([`failed_why`]): the adapter reports only that Pi ended, and Pi's own words are on standard error.
fn pi_part_missing(ctx: &TurnCtx, end: &TurnEnd, why: &str) -> bool {
    let not_opened = match &end.error {
        Some(e) => e.starts_with(super::acp::NOT_OPENED),
        None => !end.init_seen && matches!(end.outcome, Some(Outcome::Program(_))),
    };
    ctx.kind == AgentKind::Pi
        && end.acp.never_opened()
        && not_opened
        && agent::pi::says_part_missing(why)
}

/// What the person is told then. No "; " in it: a failed turn's line stops at the first one.
fn pi_part_missing_words() -> String {
    format!(
        "Pi could not start, because a part of its install is missing. Install Pi again with `{}`, then send a \
         follow-up. If you start Pi with a launcher of your own, install that launcher's packages again too",
        AgentKind::Pi.install_steps()[0]
    )
}

/// The places the turn's program reached or tried to, and how often each was let through or not.
fn network_of(live: &Live) -> BTreeMap<String, Value> {
    live.egress
        .as_ref()
        .map(|e| e.summary())
        .unwrap_or_default()
        .into_iter()
        .map(|(place, (passed, refused))| {
            (
                place,
                json!({"passed": passed, "refused_or_failed": refused}),
            )
        })
        .collect()
}

/// What to add to a failed turn's words that name the sandbox's bridge as where the model server is: on a
/// model server of the person's own, Claude Code says to check "your inference gateway (127.0.0.1:8080)", which
/// is the bridge inside the sandbox, not the server. None when the words do not name it or the turn had no
/// server of its own.
fn bridge_named(said: &str, server_url: &str) -> Option<String> {
    let bridge = fence::bwrap::SANDBOX_PROXY_URL.trim_start_matches("http://");
    (!server_url.is_empty() && said.contains(bridge)).then(|| {
        format!(
            ". {bridge} is the sandbox's own way out to your model server: the server is {server_url}, and its log says more"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_that_misses_a_part_of_its_install_is_told_from_other_failures() {
        let pi = TurnCtx {
            kind: AgentKind::Pi,
            ..TurnCtx::for_tests()
        };
        let missing = "[pi 12] Error: Failed to load extension: Cannot find module 'jiti'";
        let ended = |error: &str, stderr: &str| TurnEnd {
            error: Some(error.into()),
            stderr: stderr.into(),
            init_seen: true,
            ..TurnEnd::default()
        };
        let not_opened = format!(
            "{}: Internal error: pi process exited",
            super::super::acp::NOT_OPENED
        );
        let is = |ctx: &TurnCtx, end: &TurnEnd| pi_part_missing(ctx, end, &failed_why(ctx, end));
        assert!(is(&pi, &ended(&not_opened, missing)));
        // The adapter itself misses one: it ends before it answers anything.
        let adapter = TurnEnd {
            outcome: Some(Outcome::Program(1)),
            stderr: "Error [ERR_MODULE_NOT_FOUND]: Cannot find package 'zod' imported from x"
                .into(),
            ..TurnEnd::default()
        };
        assert!(is(&pi, &adapter));
        // Another reason, another failure with such words beside it, and another agent.
        assert!(!is(&pi, &ended(&not_opened, "[pi 12] out of memory")));
        assert!(!is(&pi, &ended("the agent is not signed in: no", missing)));
        assert!(!is(&TurnCtx::for_tests(), &ended(&not_opened, missing)));
        let words = pi_part_missing_words();
        assert!(
            words.contains("npm install -g @earendil-works/pi-coding-agent pi-acp")
                && !words.contains("; "),
            "{words}"
        );
    }

    #[test]
    fn a_program_that_was_gone_when_written_to_says_how_it_ended() {
        let gone = |outcome| TurnEnd {
            error: Some(format!("{NOT_WRITTEN}: Broken pipe (os error 32)")),
            outcome: Some(outcome),
            ..TurnEnd::default()
        };
        let why = |outcome| failed_why(&TurnCtx::for_tests(), &gone(outcome));
        assert_eq!(
            why(Outcome::Fence("no room for its folders".into())),
            "the sandbox did not start the agent: no room for its folders (could not write to the agent: Broken pipe (os error 32))"
        );
        assert!(why(Outcome::Killed(9)).starts_with("the agent program was ended by signal 9 ("));
        // Another error is the reason itself.
        let other = TurnEnd {
            error: Some("the agent sent nothing for 5 minutes".into()),
            ..gone(Outcome::Killed(15))
        };
        let why = failed_why(&TurnCtx::for_tests(), &other);
        assert_eq!(why, "the agent sent nothing for 5 minutes");
    }

    #[test]
    fn a_failed_turn_that_names_the_bridge_is_told_the_real_server() {
        let said = "the agent program ended with code 1; it reported: API Error: 500 Jinja Exception · check your inference gateway (127.0.0.1:8080)";
        let told = bridge_named(said, "http://127.0.0.1:8010").unwrap();
        assert!(
            told.contains("the server is http://127.0.0.1:8010"),
            "{told}"
        );
        assert!(
            told.contains("127.0.0.1:8080 is the sandbox's own way out"),
            "{told}"
        );
        // On a sign-in, or when the words do not name the bridge, nothing is added.
        assert_eq!(bridge_named(said, ""), None);
        assert_eq!(
            bridge_named("API Error: 500", "http://127.0.0.1:8010"),
            None
        );
    }
}
