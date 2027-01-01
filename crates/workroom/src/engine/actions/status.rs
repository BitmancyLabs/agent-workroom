//! What a workflow is doing on a task, as the page shows it, and what is found again after a restart.

use super::*;

/// The tasks that wait for their items to end. `flow` is JSON, or `''` for a task no workflow ever ran on: a plain
/// `json_extract` fails the whole query on that, so it is asked only of JSON.
pub(in crate::engine) const WAITING_FOR_ITEMS: &str = "SELECT id FROM seen_tasks \
     WHERE CASE WHEN json_valid(flow) THEN json_extract(flow, '$.kids') END = 'waiting' \
     AND state NOT IN ('merged', 'done', 'discarded')";

/// The items whose workflow was doing something, or stood between two things (`between.rs`).
pub(in crate::engine) const AT_WORK: &str = "SELECT id, flow FROM seen_tasks \
     WHERE flow LIKE '%\"running\":{%' OR flow LIKE '%\"acts\":{%' OR flow LIKE '%\"ended\":%'";

impl Engine {
    /// At a start: a task whose row says its workflow was doing something when the last Workroom ended is left
    /// where it is, waiting for the person, but for a command that had not begun or may run again (`command_wait.rs`). A turn the workflow had started
    /// that the restart cut goes on by itself (`recover.rs`, after which this runs): the workflow waits for its end
    /// as it did, and carries out what follows it then. With `only`, that task alone, once its cut turn's work is
    /// back; without, every task but those whose work is still to come.
    ///
    /// `rows`: what [`AT_WORK`] found before anything ran beside them (`read_left`), or while the task was still in
    /// `bringing`. Read later, they would also hold what has begun since, which says the same of itself and was not cut.
    /// An item that says something else by now is left alone.
    pub(in crate::engine) fn flow_recover(&self, rows: &[Value], only: Option<i64>) {
        let not_now = |id: i64| only.map_or_else(|| self.bringing_back(id), |t| t != id);
        let rows = || {
            rows.iter()
                .filter(|t| !not_now(t["id"].as_i64().unwrap_or(0)))
        };
        let mut unread = Vec::new();
        for read in rows() {
            if self.between_cut(read, only.is_some()).is_none() {
                unread.push(read);
            }
        }
        for read in rows().filter(|t| Flow::of(t).0["running"].is_object()) {
            if unread.contains(&read) {
                continue;
            }
            let Some(now) = self.is_still(read, &["running"], only.is_some()) else {
                unread.push(read);
                continue;
            };
            let Some(task) = now else { continue };
            let flow = Flow::of(&task);
            let running = flow.0["running"].clone();
            let task_id = task["id"].as_i64().unwrap_or(0);
            // One of a step the item has left is not the start that was under way, and goes.
            self.drop_left_where(task_id, false);
            // So does a turn that waits in line for room: it is there still.
            if running["action"] == "start_agent"
                && (self.in_line(task_id)
                    || self.step_waits_behind(task_id)
                    || self
                        .author_session(task_id)
                        .is_ok_and(|s| self.goes_on_after_restart(s["id"].as_i64().unwrap_or(0))))
            {
                self.beside_kept(task_id);
                continue;
            }
            // A wait for one of the project's checks is nothing that ran: it goes on (`check_waits_again`).
            if flow.waits_for_check() {
                self.check_wait_kept(task_id);
                continue;
            }
            // A command that had not begun goes on too (`commands_again`), and one that ran is seen to.
            if flow.waits_for_command() {
                continue;
            }
            if running["action"] == "run_command" {
                self.command_cut(task_id, &task["step"], &running);
                continue;
            }
            let what = match running["action"].as_str().unwrap_or("") {
                "start_agent" => "a turn the workflow had started".to_string(),
                other => format!("the workflow's {other}"),
            };
            let why = format!(
                "Workroom was restarted while {what} ran. It was not run again. Move the item, choose an outcome or write to it to go on"
            );
            self.flow_put(task_id, |f| {
                f["waiting"] = json!("flagged");
                f["why"] = json!(why);
                f["running"] = Value::Null;
            });
            if running["action"] == "start_agent" {
                self.stopped_by_itself(task_id);
            }
            self.interrupted(task_id, &task["step"], &running, &why);
        }
        for read in unread {
            self.flow_recover_late(read.clone());
        }
    }

    /// An item that a start can't read again is seen to beside the open page, as soon as it can be read. Its workflow
    /// holds it until then. After that its messages, its items and its wait for a check are looked at again.
    fn flow_recover_late(&self, read: Value) {
        let Some(me) = self.me() else { return };
        let id = read["id"].as_i64().unwrap_or(0);
        let claim = self.flow_try_claim(id);
        let thread = std::thread::Builder::new().name(format!("flow-{id}"));
        let begun = thread.spawn(move || {
            me.flow_recover(&[read], Some(id));
            drop(claim);
            me.flow_recover_waiting(Some(id));
            me.check_waits_again(Some(id));
        });
        if let Err(e) = begun {
            self.unsaved.lost(&format!("task {id}"), &e.to_string());
        }
    }

    /// The item as it is now, where its flow says the same as in `was` under each of `keys`. The outer None: it can't
    /// be read now. Never with `here`, where this thread waits until it can.
    pub(super) fn is_still(&self, was: &Value, keys: &[&str], here: bool) -> Option<Option<Value>> {
        let what = format!("how things stand with task {}", was["id"]);
        let sql = format!("SELECT * FROM tasks WHERE id = {}", was["id"]);
        let was = Flow::of(was);
        let same = |now: &Value| keys.iter().all(|k| was.0[*k] == Flow::of(now).0[*k]);
        Some(self.waiting(here, &what, &sql)?.pop().filter(same))
    }

    /// The end of the last Workroom cut what the workflow did on the item (`was`): in the record, and on the item.
    pub(super) fn interrupted(&self, task_id: i64, step: &Value, was: &Value, why: &str) {
        self.note(
            task_id,
            "workroom",
            "workflow.interrupted",
            json!({"step": step, "was_running": was, "run_again": false, "principal": "workroom"}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("{why}."), "error": true, "workflow": {"waiting": "flagged", "step": step}}),
        );
    }

    /// At a start, after [`Self::flow_recover`]: what would have followed while Workroom was stopped, or as it
    /// stopped, and never did. A task that waits for its items, whose items have all ended (the last one ended just
    /// before the stop, before its maker was looked at), gets its `children_done`. An idle item with a message that
    /// wakes it (one that asks for an answer, or answers its own question) is started on it, after a message the person
    /// queued for it. Each is what the workflow or the message says should happen once; none of it was run before, so
    /// none of it is run again. With `only`, for that task alone, once its cut turn's work is back; without, for every
    /// task but those whose work is still to come. Each asks the item itself before it acts, so it may be done twice.
    pub(in crate::engine) fn flow_recover_waiting(&self, only: Option<i64>) {
        self.look("the waiting items", only.is_some(), move |me, sure| {
            me.waiting_goes_on(only, sure)
        });
    }

    fn waiting_goes_on(self: &Arc<Self>, only: Option<i64>, sure: bool) -> Option<()> {
        let me = self;
        let not_now = |id: i64| only.map_or_else(|| self.bringing_back(id), |t| t != id);
        let what = "the list of tasks that wait for their items";
        for p in self.waiting(sure, what, WAITING_FOR_ITEMS)? {
            let id = p["id"].as_i64().unwrap_or(0);
            if !not_now(id) && me.children_due(id) {
                let me = me.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("flow-{id}"))
                    .spawn(move || me.children_check(id));
            }
        }
        // A task whose blockers all ended meanwhile gets its `unblocked`, as above.
        self.unblocked_recover(&not_now, sure)?;
        // A message still open for an item that has ended (it ended while Workroom was stopped, or under a version
        // that left its messages open) is closed now, with why, as it is when an item ends: it would otherwise sit in
        // Needs you, where Release is refused, and a sender that asked would never hear.
        let open = self.waiting(
            sure,
            "the list of open messages",
            "SELECT to_task FROM messages WHERE state IN ('waiting', 'held') \
             UNION SELECT from_task AS to_task FROM crossings WHERE state = 'open'",
        )?;
        for m in open {
            self.messages_to_ended(m["to_task"].as_i64().unwrap_or(0));
        }
        // Then what follows a turn's end, in its order: a message the person queued goes first, and a waiting message
        // from another agent wakes the item only after it. An item whose last turn its account's usage limit cut is
        // left to the start of that turn again (`resume_tick`), as a turn's end leaves it: a turn started here would
        // take its place, and the cut request would never run again.
        let items = self.waiting(
            sure,
            "the list of tasks with a message that waits",
            "SELECT to_task AS id FROM messages WHERE state = 'waiting' UNION SELECT task_id AS id FROM queued \
             UNION SELECT id FROM seen_tasks WHERE update_after != '' OR flow LIKE '%\"after_update\":{%' ORDER BY id",
        )?;
        starting::side_by_side(items, |m| {
            let id = m["id"].as_i64().unwrap_or(0);
            if not_now(id) {
                return;
            }
            let cut = self
                .author_session(id)
                .is_ok_and(|s| self.waits_for_reset(s["id"].as_i64().unwrap_or(0)));
            if cut {
                return;
            }
            // An update may run a command of the project's for minutes (`made.rs`): the page opens meanwhile.
            if self.update_comes(id) && self.may_make(id) {
                let me = me.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("update-{id}"))
                    .spawn(move || {
                        me.send_queued(id);
                        me.messages_after_turn(id);
                    });
                return;
            }
            me.send_queued(id);
            me.messages_after_turn(id);
        });
        Some(())
    }

    /// Where a task stands in its workflow, for a card: whether it waits for the person and why, the words its
    /// step offers, and what the workflow is doing on it or did last.
    ///
    /// `acting`: whether its workflow was acting on it when `task` was read ([`Engine::with_acted_on`]). Asked only
    /// now, after the read, a task read in the middle of a move would count as at rest once the move has ended.
    pub(in crate::engine) fn flow_status(&self, task: &Value, acting: bool) -> Value {
        let flow = Flow::of(task);
        let own = Self::on_own_workflow(task);
        let open = !TaskState::is_closed(task);
        let step = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| step_of(&p, task["step"].as_str().unwrap_or("")).cloned())
            .unwrap_or(Value::Null);
        let offered: Vec<Value> = if own && open && step["final"] != json!(true) {
            words_of(&step)
                .into_iter()
                .map(|w| json!({"word": w, "to": step["outcomes"][w.as_str()]}))
                .collect()
        } else {
            Vec::new()
        };
        json!({
            // `starts`: an item that comes into the step starts its agent (a `start_agent` under `on: enter`), so
            // the page can say when the step it waits in starts nothing by itself.
            "step": {"id": step["id"], "name": step["name"], "category": step["category"], "final": step["final"],
                "agent": step["agent"], "starts": starts_on_enter(&step)},
            // The person is waited for: a wait_for_person asked, or the workflow could not go on by itself.
            "waiting": own && open && !flow.waiting().is_empty(),
            "needs_person": own && open && flow.waiting() == "flagged",
            // It came from outside and its first step has not run: `POST /api/tasks/N/release` lets it.
            "held": own && open && flow.waiting() == "held",
            "why": if own && open { flow.0["why"].clone() } else { json!("") },
            // A step's limit on tries brought it here: `why` says which, and what went wrong before (`limits.rs`).
            "limit": own && open && flow.0["limit"] == json!(true),
            "offered": offered,
            // The workflow is acting on it now: an agent it started, a command, or a list of actions. Not while its cut
            // turn is kept for the person to see to the folder (`flow_waits_for_folder`).
            "busy": acting || flow.0["running"].is_object() && flow.waiting() != "flagged",
            "running": flow.0["running"],
            "moves": flow.moves(),
            "last": flow.0["last"].as_array().cloned().unwrap_or_default(),
        })
    }

    /// The same for a task's own view, with its workflow, the item that made it and the items it made.
    pub(in crate::engine) fn flow_view(&self, task: &Value, acting: bool) -> Value {
        let mut v = self.flow_status(task, acting);
        let task_id = task["id"].as_i64().unwrap_or(0);
        v["id"] = task["workflow"].clone();
        v["sha"] = task["workflow_sha"].clone();
        v["builtin"] = json!(!Self::on_own_workflow(task));
        v["visits"] = visits_of(task);
        v["parent"] = match task["parent_id"].as_i64() {
            Some(0) | None => Value::Null,
            Some(p) => json!(p),
        };
        v["children"] = json!(self.children_of(task_id));
        // Who a message written to the item now goes to: its step's agent, else the item's own.
        v["reply_to"] = self.reply_to(task);
        // Who combines its work with newer work, or mends what its check found: whoever wrote it, or does it now.
        v["combines"] = self
            .combines_now(task)
            .or_else(|| self.who_combines(task, None))
            .map_or(Value::Null, |c| c.shown());
        // What the agent of the last finished turn said, without its outcome line.
        v["note"] = self.flow_kept(task_id, "note");
        // The last command a step of its workflow ran on it (the tests, say): what Review & finish shows under
        // "How it was tested", beside or instead of the project's own check. What the agent was told stays out.
        v["command"] = match self.flow_kept(task_id, "command") {
            c if c.is_object() && c["run"].is_array() => {
                json!({"step": c["step"], "head": c["head"], "result": c["result"], "run": c["run"], "exit_code": c["exit_code"],
                    "duration_ms": c["duration_ms"], "why": c["why"], "output": c["output"], "ts": c["ts"]})
            }
            _ => Value::Null,
        };
        // The reason the person gave with an outcome they chose or a move they made, until an agent has been told it.
        v["choice"] = match self.flow_kept(task_id, "choice") {
            c if c["message"].as_str().is_some_and(|m| !m.is_empty()) => c,
            _ => Value::Null,
        };
        // The steps of its version of the workflow, for the person's "move to": each with whether it takes an
        // item moved by hand.
        v["steps"] = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| p["steps"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|s| json!({"id": s["id"], "name": s["name"], "category": s["category"], "manual": s["manual"], "final": s["final"], "agent": s["agent"],
                "starts": starts_on_enter(s)}))
            .collect();
        // The person may run the step the item is in once more (`POST /api/tasks/N/move` with `again`): on a
        // workflow of their own, an open item, a step that is not final, nothing running, and not an item from
        // outside that waits to be let in (its step has not run; Let it in runs it).
        let open = !TaskState::is_closed(task);
        v["can_run_again"] = json!(
            Self::on_own_workflow(task)
                && open
                && v["held"] != json!(true)
                && v["step"]["final"] != json!(true)
                && v["step"]["id"].is_string()
                && v["busy"] != json!(true)
                && task["state"] != TaskState::Working
        );
        // The project's check runs beside the step's agent, or still does after the agent's word, and the person may end
        // it alone (`POST /api/tasks/N/check/stop`).
        let both = v["running"]["beside"].is_object() || v["running"]["said"].is_object();
        let runs = if self.step_waits_for(task_id, true) {
            self.quick_after_runs(task_id)
        } else {
            lock(&self.check_stops).contains_key(&task_id)
        };
        v["can_stop_check"] = json!(both && runs);
        v["limits"] = json!({"moves": MAX_AUTO_MOVES, "chain": MAX_CHAIN, "items_per_action": MAX_ITEMS_PER_ACTION,
            "children": MAX_CHILDREN, "item_depth": MAX_ITEM_DEPTH});
        v
    }
}
