//! The clock: one thread that looks every few seconds at everything that is due by the time alone, for as long as the
//! engine lives. What each look does is in the file of the part it belongs to; here is only their order.

use super::*;
use crate::clock::{clock, test_clock};

impl Engine {
    /// Start the thread that looks at the clock. It ends when the engine does.
    pub(super) fn start_schedules(self: &Arc<Self>) {
        // The time until its first look counts from here, not from when the engine began: what a start does before
        // (recovering turns, workflows and rooms) is not the thread's lateness.
        self.clock_seen.stamp(now());
        // Beside it, on a thread that waits for nothing: whether a part that new work needs is stuck (`health.rs`).
        self.start_held_watch(health::HELD_LOOK_EVERY);
        // A unit test sets by hand what a look finds, and one between two of its steps would act on half of that. It calls
        // the part that it is about; that the looks come by themselves is for the flow tests.
        if cfg!(test) {
            return;
        }
        let me = Arc::downgrade(self);
        // Whether "Before you start" was not accepted at the last look; before the first, at this start.
        let mut unaccepted = self.require_consent().is_err();
        let _ = std::thread::Builder::new()
            .name("schedules".into())
            .spawn(move || loop {
                std::thread::sleep(test_clock::tick());
                let Some(engine) = me.upgrade() else {
                    return;
                };
                let seen = &engine.clock_seen;
                seen.begin(now());
                // Each part says it got on when it ends: a look that is slow (the daily tidy of many worktrees) is
                // not taken for a stuck one, while one part that hangs still is.
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let accepted_now =
                        std::mem::replace(&mut unaccepted, engine.require_consent().is_err())
                            && !unaccepted;
                    // What a choice between attempts left to do: before a cut turn of one that was not kept goes on.
                    engine.settle_tries();
                    seen.stamp(now());
                    // A turn that its account's usage limit cut starts again once the limit has reset, unless its item has
                    // left the step it is of.
                    engine.left_go();
                    engine.say_not_started(engine.resume_tick(clock()));
                    engine.say_put_off(clock());
                    seen.stamp(now());
                    // Model servers that turns wait for: whether they answer again, on threads of their own.
                    engine.server_tick(clock());
                    seen.stamp(now());
                    // What else waited for the acceptance and has no look of its own: the team chats' lines, and the
                    // agents another agent's message wakes. After the cut turns, whose place they would take.
                    if accepted_now {
                        engine.rooms_in_line();
                        engine.flow_recover_waiting(None);
                        seen.stamp(now());
                    }
                    // Turns with no sandbox where that is no longer let through.
                    engine.open_tick();
                    seen.stamp(now());
                    // How much is used of the plans whose rest the person keeps, while turns wait for that, on threads of
                    // their own.
                    engine.plans_look();
                    // What failed online in finished work, which its agent gets: before the line's look has GitHub
                    // asked again, as only one of the two is at a project's pull requests.
                    engine.online_failures_go();
                    // Turns that wait for room: a limit may have changed, or memory come free, with no turn ending.
                    engine.line_soon();
                    // Work that was combined at Finish, where its workflow says what follows: only here, since the end of
                    // a turn holds its task until the line is looked at.
                    engine.combined_go_on();
                    // Tasks that start after others: what held one back may be over, or Workroom has just started.
                    engine.after_soon();
                    // Items that wait for room in their workflow: a person may have answered one, or changed a limit.
                    engine.room_soon();
                    // News that waits because its coordinator was started as often as it may be in a day.
                    engine.leads_tick();
                    seen.stamp(now());
                    // Merged tasks' worktrees and branches, once a day.
                    engine.tidy_tick(now());
                    seen.stamp(now());
                    // Build folders moved out of a task's copy, once their day is over or their task has ended.
                    engine.forget_set_aside(now());
                    seen.stamp(now());
                    // What Workroom can build again, where the disk is short of room, on a thread of its own.
                    engine.disk_room_tick(now());
                    seen.stamp(now());
                    test_clock::fail_if_asked();
                    engine.schedules_tick(clock());
                    seen.stamp(now());
                    // The daily backup, on the same clock (which the flow check can move).
                    engine.backup_tick(clock());
                    seen.stamp(now());
                    // Once for an installation: lines agents had sent again go, and their space with them.
                    engine.space_tick(now());
                    seen.stamp(now());
                    // The index of what was said: built, or brought up to date, on a thread of its own.
                    engine.said_index_tick(now());
                    seen.stamp(now());
                    // Items that stand still: in a step longer than it allows, or since a Finish ended without their work.
                    engine.stand_still_tick(clock());
                    seen.stamp(now());
                    // "Always allow" answers for a project whose days are over.
                    engine.lapse_tick(clock());
                    // Accounts whose sign-in ends soon, asked on a thread of its own.
                    engine.sign_ins_tick(clock());
                    seen.stamp(now());
                    // Tasks whose maker has looked and left them, or has gone quiet: they are the person's now.
                    engine.moves_tick();
                    seen.stamp(now());
                    // The build of a project whose base branch has moved, on a thread of its own.
                    engine.ready_tick(|e, id| e.after_finish_holds(id, e.after_finish_runs()));
                }));
                seen.end(now(), ran.is_ok());
                if ran.is_err() {
                    eprintln!("workroom: a look at the schedules failed; the next one is tried");
                }
            });
    }

    /// Items whose Finish ended without their work, and whose workflow had something to do meanwhile; then those that
    /// stayed in a step with a time limit longer than it allows.
    fn stand_still_tick(self: &Arc<Self>, now: i64) {
        self.after_finish_look();
        self.stall_tick(now);
    }
}
