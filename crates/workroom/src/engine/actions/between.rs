//! Between two things: an item whose agent's turn has ended and whose workflow has not begun on that yet, and one that a
//! list of actions is at work on. Nothing runs on the item then that its row speaks of (`running`), and yet it does not
//! rest. A Workroom that ends in such a moment, short as it is, would leave the item standing in its step: nobody asked,
//! nothing coming.
//!
//! So the item's row says it, from the very write that ends what came before: the turn's end (`turn/finish.rs`), the
//! move, or the end of the wait. A start that finds it there says to the person that what was to follow was cut
//! ([`Engine::between_cut`]): a workflow's actions are not run again after a restart. A Workroom that is told to stop
//! lets the workflow come to rest first, which is a matter of milliseconds (`stopping.rs`).

use super::*;

/// The turn that has ended and that the step's `turn_end` list is to follow: its number.
const ENDED: &str = "ended";
/// A list of actions is at work, or is to begin at once: `trigger` and `since`. Whoever writes it holds the item
/// ([`Claim`]), and it is gone when the item is let go.
const ACTS: &str = "acts";
/// The items whose row says one of the two.
const ITEMS: &str = "SELECT id, state, step, workflow, workflow_sha, flow FROM seen_tasks \
     WHERE flow LIKE '%\"acts\":{%' OR flow LIKE '%\"ended\":%'";

/// Is there anything in the step's list for `trigger`?
pub(super) fn has_list(step: &Value, trigger: &str) -> bool {
    step["on"][trigger]
        .as_array()
        .is_some_and(|a| !a.is_empty())
}

/// The workflow is at work on the item from here on.
pub(super) fn acts(flow: &mut Value, trigger: &str) {
    flow[ACTS] = json!({"trigger": trigger, "since": now()});
}

fn forget(flow: &mut Value, what: &str) {
    if let Some(f) = flow.as_object_mut() {
        f.remove(what);
    }
}

impl Flow {
    /// The item was put into `step`, whose `enter` list is to run at once, if it has one.
    pub(in crate::engine) fn entering(mut self, step: &Value) -> Flow {
        if has_list(step, "enter") {
            acts(&mut self.0, "enter");
        }
        self
    }
}

impl Engine {
    /// Whether the step the item is in says what follows a turn of its agent, and the turn is one of the step's.
    pub(in crate::engine) fn turn_is_followed(&self, task_id: i64, turn_id: i64) -> bool {
        self.row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t) && self.step_listens(&t, "turn_end"))
            && self.asked_in(task_id, turn_id)["stays"] != json!(true)
    }

    /// With the write that ends the turn: what follows it is still to come.
    pub(in crate::engine) fn turn_ended_in(
        c: &Connection,
        task_id: i64,
        turn_id: i64,
    ) -> Result<(), String> {
        flow_put_in(c, task_id, |f| f[ENDED] = json!(turn_id))
    }

    /// The step's list has the turn now, or nothing follows it: it starts again.
    pub(in crate::engine) fn turn_was_followed(&self, task_id: i64, turn_id: i64) {
        self.flow_put(task_id, |f| followed(f, turn_id));
        self.turn_is_taken_up(turn_id);
    }

    /// The item's row, for what goes to its agent by itself (a waiting message, another agent's): refused while its
    /// workflow acts on it or its command waits, and while the end of its agent's turn is still to be followed, since either may leave it
    /// waiting for the person. The end of that looks again at what waits (`let_go`, `follow_up`); after a turn that
    /// its account's limit cut, the turn started again takes it.
    ///
    /// The row and whether the workflow holds the item are read as one moment ([`Engine::with_acted_on`]). A row read
    /// first, with the question after it, may be from before the workflow asked the person, while the workflow is
    /// done with the item by the time of the question.
    pub(in crate::engine) fn row_at_rest(&self, task_id: i64) -> R<Value> {
        self.row_at_rest_when(task_id, || ())
    }

    /// The same. `row_read` is called each time the row has been read: a test lets something happen there.
    fn row_at_rest_when(&self, task_id: i64, mut row_read: impl FnMut()) -> R<Value> {
        loop {
            let ends = self.turn_to_follow(task_id);
            let (task, acted_on) = self.with_acted_on(|| {
                let task = self.row("tasks", task_id);
                row_read();
                task
            })?;
            // Other items' workflows began and ended at every read, which says nothing of this one.
            if acted_on.unsteady {
                continue;
            }
            if ends || acted_on.has(&task) || Flow::of(&task).waits_for_command() {
                return Err(no(409, self.busy_words(task_id)));
            }
            return Ok(task);
        }
    }

    /// The item is let go: no list is at work on it. Written only where the row says that one is.
    pub(super) fn acts_no_more(&self, task_id: i64) {
        let says = self
            .row("tasks", task_id)
            .is_ok_and(|t| Flow::of(&t).0[ACTS].is_object());
        if says {
            self.flow_put(task_id, |f| forget(f, ACTS));
        }
    }

    /// A message of the person's is about to set off what the step says of one. The caller holds the item.
    pub(in crate::engine) fn message_begins(&self, task_id: i64) {
        self.flow_put(task_id, |f| acts(f, "comment"));
    }

    /// Wait until every workflow has come to rest, and what follows each turn that is over has begun (its start again, its
    /// check, the bell), but no longer than `at_most`. An agent it is starting has begun its turn by then, which a stop
    /// does not lose. One that runs a command is not waited for: that may take minutes.
    pub(in crate::engine) fn let_workflows_rest(&self, at_most: Duration) {
        let until = std::time::Instant::now() + at_most;
        let at_work = |t: &Value| {
            let flow = Flow::of(t);
            !flow.0[ENDED].is_null() || flow.0["running"]["action"] != "run_command"
        };
        let busy = || {
            self.db(|c| db::rows(c, ITEMS, []))
                .is_ok_and(|items| items.iter().any(at_work))
        };
        let to_follow = || {
            let held: Vec<i64> = lock(&self.following).keys().copied().collect();
            let over = |t: &i64| matches!(self.running_session(*t), Ok(None));
            held.iter().any(over)
        };
        while (busy() || to_follow()) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// At a start, before the look at what ran (`flow_recover`): an item the last Workroom left between two things
    /// waits for the person, with why. Not one that had come to rest when Workroom ended, or that goes on by itself.
    /// `read`: the item as it was read, which says it of itself still. None where it can't be read now (`is_still`).
    pub(super) fn between_cut(&self, read: &Value, here: bool) -> Option<()> {
        let says = |flow: &Flow| flow.0[ACTS].is_object() || !flow.0[ENDED].is_null();
        if says(&Flow::of(read)) {
            let Some(task) = self.is_still(read, &[ACTS, ENDED], here)? else {
                return Some(());
            };
            let task_id = task["id"].as_i64().unwrap_or(0);
            let flow = Flow::of(&task);
            let was = if flow.0[ENDED].is_null() {
                flow.0[ACTS].clone()
            } else {
                json!({ "turn": flow.0[ENDED] })
            };
            let goes_on = self.author_session(task_id).is_ok_and(|s| {
                let sid = s["id"].as_i64().unwrap_or(0);
                self.goes_on_after_restart(sid) || self.waits_for_reset(sid)
            });
            let why = if TaskState::is_closed(&task) || goes_on {
                None
            } else {
                cut_words(&flow)
            };
            self.flow_put(task_id, |f| {
                forget(f, ACTS);
                forget(f, ENDED);
                if let Some(why) = &why {
                    f["waiting"] = json!("flagged");
                    f["why"] = json!(why);
                    f["running"] = Value::Null;
                }
            });
            if let Some(why) = why {
                self.interrupted(task_id, &task["step"], &was, &why);
            }
        }
        Some(())
    }
}

/// What the row says of the turn that ended is over, if it is this one.
pub(super) fn followed(flow: &mut Value, turn_id: i64) {
    if flow[ENDED] == json!(turn_id) {
        forget(flow, ENDED);
    }
}

/// Why the item waits for the person, or none where it had come to rest, or its row says what ran or what it waits for.
fn cut_words(flow: &Flow) -> Option<String> {
    let runs = &flow.0["running"];
    // A wait for one of the project's checks goes on, with the word its agent said before it.
    if task_facts::is_check(&runs["action"]) {
        return None;
    }
    let what = if !flow.0[ENDED].is_null() {
        "right after its agent's turn had ended, before the workflow went on from it"
    } else if runs.is_object() || !flow.waiting().is_empty() || flow.0["room"].is_object() {
        return None;
    } else {
        "while the workflow was at work on this item"
    };
    Some(format!(
        "Workroom ended {what}. What was to follow was not carried out, and is not by itself after a restart. Move the item, choose an outcome or write to it to go on"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_item_between_two_things_was_cut() {
        let cut = |flow: Value| cut_words(&Flow(flow)).is_some();
        let acts = json!({"trigger": "enter", "since": 1});
        assert!(cut(json!({ "acts": acts })));
        assert!(cut(json!({"acts": acts, "running": null, "waiting": ""})));
        // Its turn had ended, whoever had started it.
        assert!(cut(json!({"ended": 4})));
        assert!(cut(
            json!({"ended": 4, "running": {"action": "start_agent"}})
        ));
        // It had come to rest, or its row says what comes.
        assert!(!cut(json!({"acts": acts, "waiting": "asked"})));
        assert!(!cut(json!({"acts": acts, "room": {"to": "test"}})));
        for action in ["start_agent", "run_command", "run_check", "run_quick_check"] {
            assert!(!cut(json!({"acts": acts, "running": {"action": action}})));
        }
        for action in ["run_check", "run_quick_check"] {
            assert!(!cut(json!({"ended": 4, "running": {"action": action}})));
        }
    }

    /// An item at rest whose turn 4 has just ended.
    fn turn_just_ended(e: &Engine) -> i64 {
        e.db(|c| {
            let project = project_folder::for_a_test(c, "p", "/tmp/no-such-project")?;
            let task = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                params![project],
            )?;
            Engine::turn_ended_in(c, task, 4)?;
            Ok(task)
        })
        .ok()
        .unwrap()
    }

    /// What goes to an item's agent by itself must not go between its turn's end and what the workflow does then.
    #[test]
    fn an_item_is_at_rest_once_what_follows_its_turn_is_done() {
        let dir = testdir::TestDir::new("wr", "between-at-rest");
        let e = crate::engine::tests::engine_in(&dir, "");
        let task = turn_just_ended(&e);
        let asked = |row: R<Value>| {
            let row = row.ok().unwrap();
            assert_eq!(Flow::of(&row).waiting_for_person(), "asked");
            e.flow_put(task, |f| f["waiting"] = json!(""));
        };
        let ask = || {
            let held = e.flow_claim(task).ok().unwrap();
            e.flow_put(task, |f| f["waiting"] = json!("asked"));
            drop(held);
        };
        // The turn's thread has not come to the workflow yet.
        let turn = e.to_follow(task, 4);
        assert!(e.row_at_rest(task).is_err());
        e.turn_was_followed(task, 3);
        assert!(e.row_at_rest(task).is_err(), "another turn was followed");
        e.turn_was_followed(task, 4);
        assert!(e.row_at_rest(task).is_ok());
        drop(turn);
        // The workflow acts on it.
        let held = e.flow_claim(task).ok().unwrap();
        assert!(e.row_at_rest(task).is_err());
        drop(held);
        // The workflow takes the item, asks the person and lets it go, all of it after the row was read: what is
        // given is the row with the question.
        let mut reads = 0;
        asked(e.row_at_rest_when(task, || {
            reads += 1;
            if reads == 1 {
                ask();
            }
        }));
        // The same where the turn was still to be followed when the look began.
        let turn = e.to_follow(task, 5);
        let mut reads = 0;
        let row = e.row_at_rest_when(task, || {
            reads += 1;
            if reads == STEADY_TRIES {
                e.turn_was_followed(task, 5);
            }
            if reads < STEADY_TRIES {
                ask();
            }
        });
        assert!(row.is_err(), "refused by what was asked before the row");
        asked(e.row_at_rest(task));
        drop(turn);
        // A turn's thread that ends by a fault holds nothing back.
        let turn = e.to_follow(task, 6);
        assert!(e.row_at_rest(task).is_err());
        drop(turn);
        assert!(e.row_at_rest(task).is_ok());
        // Other items' workflows are never still for as long as one look takes: that holds nothing back either.
        let mut reads = 0;
        let row = e.row_at_rest_when(task, || {
            reads += 1;
            if reads < 2 * STEADY_TRIES {
                drop(e.flow_claim(task + 1).ok().unwrap());
            }
        });
        assert!(row.is_ok());
    }

    /// An item taken off its workflow while its turn ran: nothing takes the turn's end up, and a later start must not
    /// take it for cut.
    #[test]
    fn a_turn_that_nothing_takes_up_leaves_no_mark() {
        let dir = testdir::TestDir::new("wr", "between-no-mark");
        let e = crate::engine::tests::engine_in(&dir, "");
        let task = turn_just_ended(&e);
        let mark = || Flow::of(&e.row("tasks", task).ok().unwrap()).0[ENDED].clone();
        // Another turn's end is not this one's.
        e.turn_was_followed(task, 3);
        assert_eq!(mark(), json!(4));
        e.flow_turn_end(task, 4, "", crate::workflows::Silence::default());
        assert_eq!(mark(), Value::Null);
    }

    #[test]
    fn a_step_with_no_list_has_nothing_to_be_cut() {
        let put = |step: Value| Flow(json!({})).entering(&step).0["acts"].clone();
        assert_eq!(put(json!({"id": "todo"})), Value::Null);
        assert_eq!(put(json!({"id": "todo", "on": {"enter": []}})), Value::Null);
        let acts = put(json!({"id": "build", "on": {"enter": ["start_agent"]}}));
        assert_eq!(acts["trigger"], json!("enter"));
    }
}
