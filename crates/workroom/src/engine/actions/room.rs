//! Room in a workflow: how many items it has under way, where its file sets a limit. Neither limit has a default, and
//! a workflow without them never comes through here.
//!
//! - `max_items: N` of a step: the workflow itself puts an item into the step only while fewer than N are in it.
//! - `stop_new_when_waiting: N` of a workflow: with N items or more waiting for a person, it begins nothing new.
//!
//! Both count the items of one project (and organization) on the workflow, whatever version of the file they follow,
//! and are read from the file as it is now: a limit that is changed counts at once, for every item.
//!
//! **The wait** is in the item's own row (`flow.room`), as the wait for the project's check is: no thread, no agent and
//! no list beside it, so a restart changes nothing about it. An item whose move waits stays in its step and is counted
//! there. One that has not begun is shown in its first step and not counted.
//!
//! **What a person does is never held**: a move, an outcome, letting an item in, making or starting a task. Nor is the
//! move their message to an item sets off at once; the moves after it are the workflow's own again.
//!
//! **Who goes** ([`walk`]): what the person let go first, then work already begun, then new items; the one that has
//! waited longest first in each. One that cannot go now (its project is paused, a turn runs in it) lets those behind it
//! pass. One that is let go has its place from that moment, though it is in the step only a little later: nobody passes
//! it in between. An item that was in the step before comes back at once, over the limit if need be: the step it was sent back
//! from would else fill up behind a full one.
//!
//! **Nothing waits for ever** ([`stuck`]): where items that wait for room can only wait for one another (two full steps
//! that feed each other, an item that waits for the items it made while they wait for its step), the one that has waited
//! longest goes over the limit. Items that wait for a person do not count as stuck: the person can act.

use super::*;
use std::cmp::Reverse;

/// The kind under which a person's message is kept that waits with its item (`workflow_kept`).
const ROOM_MESSAGE: &str = "room_message";

/// An item that is let go, until it has moved or stays where it is ([`Engine::room_go`]).
struct Going<'a>(&'a Engine, i64);

impl Drop for Going<'_> {
    fn drop(&mut self) {
        lock(&self.0.room_goes).remove(&self.1);
    }
}

/// The items of one project on one workflow: the project, the organization and the workflow's id.
type Group = (i64, String, String);
/// A step of theirs.
type Place = (Group, String);

/// An item that waits for room, or comes now.
#[derive(Clone, Debug)]
struct Want {
    id: i64,
    to: Place,
    /// `max_items` of the step, where it says one and this item does not come back to it.
    limit: Option<usize>,
    /// `stop_new_when_waiting`, for an item that has not begun.
    stop: Option<usize>,
    begins: bool,
    /// Higher: the person let it go first later.
    first: i64,
    /// Since when it waits, in milliseconds.
    at: i64,
    /// Nothing but room holds it.
    can_go: bool,
}

/// What the walk says of one of them.
#[derive(Clone, Debug, PartialEq)]
enum Verdict {
    Goes,
    /// It goes over the limit, as those that wait can only wait for one another.
    Over,
    /// There is room, and something else holds it.
    Held,
    /// The step is full: how many wait for it ahead of this one, and its limit.
    Step {
        ahead: usize,
        limit: usize,
    },
    /// Nothing new begins: how many wait to begin ahead of this one, how many items wait for a person, the limit.
    Start {
        ahead: usize,
        waiting: usize,
        stop: usize,
    },
}

/// The line, walked in its order: each that goes takes its place before the next is looked at.
fn walk(
    mut wants: Vec<Want>,
    mut inside: HashMap<Place, usize>,
    waiting: &HashMap<Group, usize>,
) -> Vec<(Want, Verdict)> {
    wants.sort_by_key(|w| (Reverse(w.first), w.begins, w.at, w.id));
    let mut for_step: HashMap<Place, usize> = HashMap::new();
    let mut to_start: HashMap<Group, usize> = HashMap::new();
    wants
        .into_iter()
        .map(|w| {
            let waits = waiting.get(&w.to.0).copied().unwrap_or(0);
            let there = inside.entry(w.to.clone()).or_default();
            let verdict = if let Some(stop) = w.stop.filter(|stop| waits >= *stop) {
                let line = to_start.entry(w.to.0.clone()).or_default();
                let ahead = *line;
                *line += 1;
                Verdict::Start {
                    ahead,
                    waiting: waits,
                    stop,
                }
            } else if let Some(limit) = w.limit.filter(|limit| *there >= *limit) {
                let line = for_step.entry(w.to.clone()).or_default();
                let ahead = *line;
                // One that cannot go lets the others pass, so it is not ahead of them.
                *line += usize::from(w.can_go);
                Verdict::Step { ahead, limit }
            } else if w.can_go {
                *there += 1;
                Verdict::Goes
            } else {
                Verdict::Held
            };
            (w, verdict)
        })
        .collect()
}

/// What an open item waits for, for the look at who waits for whom.
#[derive(Clone, Debug)]
enum Rests {
    /// It goes on by itself, or a person can act on it.
    Free,
    /// So many must leave the step before it can come in.
    Room(Place, usize),
    /// It goes on once all the items of one of these lists have ended.
    Others(Vec<Vec<i64>>),
}

/// The items that can only wait for one another: those that never go on, however the others do. An item that is not in
/// `items` is none of a workflow's here, and goes on or not by a person's hand.
fn stuck(items: &HashMap<i64, Rests>, inside: &HashMap<Place, Vec<i64>>) -> HashSet<i64> {
    let mut still: HashSet<i64> = items.keys().copied().collect();
    loop {
        let on: Vec<i64> = still
            .iter()
            .copied()
            .filter(|id| match &items[id] {
                Rests::Free => true,
                Rests::Room(place, leave) => {
                    let can = inside
                        .get(place)
                        .into_iter()
                        .flatten()
                        .filter(|i| !still.contains(i));
                    can.count() >= *leave
                }
                Rests::Others(ways) => ways.iter().any(|w| w.iter().all(|i| !still.contains(i))),
            })
            .collect();
        if on.is_empty() {
            return still;
        }
        for id in on {
            still.remove(&id);
        }
    }
}

/// An item that is to come into a step now, or to begin.
struct Coming<'a> {
    task: &'a Value,
    to: &'a str,
    begins: bool,
    /// It is counted in the step already: an item that rests in its first step and is to begin there.
    inside: bool,
    /// It comes to rest in its first step, where nothing begins by itself: `stop_new_when_waiting` is no matter.
    rests: bool,
}

/// How the items stand, for one look.
struct Look {
    line: Vec<(Want, Verdict)>,
    inside: HashMap<Place, Vec<i64>>,
    /// The items that wait for a person, where that was asked.
    yours: HashSet<i64>,
}

impl Look {
    fn of(&self, id: i64) -> Option<&Verdict> {
        self.line.iter().find(|(w, _)| w.id == id).map(|(_, v)| v)
    }
}

fn group_of(task: &Value) -> Group {
    let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
    let org = Some(text("org"))
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| crate::orgs::DEFAULT.into());
    (
        task["project_id"].as_i64().unwrap_or(0),
        org,
        text("workflow"),
    )
}

fn number(v: &Value) -> Option<usize> {
    v.as_u64().filter(|n| *n > 0).map(|n| n as usize)
}

/// `max_items` of a step in a workflow's stored form.
fn limit_of(workflow: &Value, step: &str) -> Option<usize> {
    step_of(workflow, step).and_then(|s| number(&s["max_items"]))
}

fn stop_of(workflow: &Value) -> Option<usize> {
    number(&workflow["stop_new_when_waiting"])
}

/// Did the person put the item away? It takes no place in a step then, and does not count as waiting for them.
fn is_archived(task: &Value) -> bool {
    task["archived_ts"].as_i64().unwrap_or(0) > 0
}

/// Is the item in its step, as a limit counts it? Not one that waits to be let in, starts after others, waits for room
/// to begin, or is in the archive.
fn counts_in_step(task: &Value) -> bool {
    let (flow, wait) = (Flow::of(task), task_facts::room_wait(task));
    !(is_archived(task)
        || flow.waiting_for_person() == "held"
        || flow.starts_after()
        || wait["begins"] == json!(true) && wait["inside"] != json!(true))
}

/// Has the item's workflow begun, or its agent?
fn has_begun(task: &Value) -> bool {
    let came: i64 = visits_of(task)
        .as_object()
        .map_or(0, |v| v.values().filter_map(Value::as_i64).sum());
    task["state"] != TaskState::New
        || came > 1
        || Flow::of(task).0["last"]
            .as_array()
            .is_some_and(|l| !l.is_empty())
}

/// The clock in milliseconds: two items that begin to wait in one second keep their order.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn items(n: usize) -> String {
    format!("{n} item{}", if n == 1 { "" } else { "s" })
}

impl Engine {
    /// The open items on workflows of the person's own, those in the archive too: an archived one goes on as before.
    fn flow_items(&self) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT id, project_id, org, workflow, workflow_sha, step, visits, state, flow, parent_id, head_sha, \
                 base_sha, archived_ts FROM seen_tasks WHERE state NOT IN ('merged', 'done', 'discarded') \
                 AND workflow NOT IN ('', 'simple') ORDER BY id",
                [],
            )
        })
        .unwrap_or_default()
    }

    /// The workflow an item's limits are read from: its file as it is now, else (it is gone, or cannot be used) the
    /// version the item follows.
    fn limits_now(&self, task: &Value) -> Value {
        let (_, org, id) = group_of(task);
        crate::orgs::root()
            .and_then(|root| crate::workflows::load(&root, &org, &id))
            .and_then(|l| l.usable().ok().map(|w| w.json()))
            .or_else(|| {
                self.version(task["workflow_sha"].as_str().unwrap_or(""))
                    .ok()
            })
            .unwrap_or(Value::Null)
    }

    /// The person finished the item, and its work waits to go into the project or goes in now, or waits online for
    /// somebody to merge it. Not what a check that failed there sends back.
    fn is_finishing(&self, task_id: i64) -> bool {
        self.in_finish_line(task_id)
            || self.finish_combining(task_id)
            || (self.pull_waits(task_id) && self.online_failure(task_id).is_none())
    }

    /// Does anything of the item go on now, or by itself soon: a turn, a wait for one, its workflow, its check, its
    /// Finish?
    fn is_busy_now(&self, task: &Value) -> bool {
        let id = task["id"].as_i64().unwrap_or(0);
        let resumes = || {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT 1 AS n FROM resume_after_limit WHERE task_id = ?1",
                    params![id],
                )
            })
            .is_ok_and(|r| r.is_some())
        };
        !matches!(self.running_session(id), Ok(None))
            || self.in_line(id)
            || lock(&self.flowing).contains(&id)
            || lock(&self.following).contains_key(&id)
            || lock(&self.bringing).contains_key(&id)
            || lock(&self.checking).contains_key(&id)
            || self.quick_after_runs(id)
            || Flow::of(task).0["running"].is_object()
            || self.is_finishing(id)
            || resumes()
    }

    /// Does the item wait for a person, as `stop_new_when_waiting` counts it? The one place that says so. Its agent asks
    /// something; its workflow asked, or stopped; it is done, and its work waits for Finish; or it has begun, and rests
    /// where nothing goes on by itself. An item that has not begun, waits for room or was not let in is none of them.
    fn waits_for_you(&self, task: &Value) -> bool {
        let id = task["id"].as_i64().unwrap_or(0);
        let flow = Flow::of(task);
        if is_archived(task)
            || flow.waiting_for_person() == "held"
            || flow.starts_after()
            || (task_facts::waits_for_room(task) && !self.left_finish_line(id))
        {
            return false;
        }
        let asks = self.db(|c| {
            db::one(
                c,
                "SELECT 1 AS n FROM permissions WHERE task_id = ?1 AND state = 'pending' \
                 UNION SELECT 1 AS n FROM shares WHERE task_id = ?1 AND state = 'asked'",
                params![id],
            )
        });
        if asks.is_ok_and(|r| r.is_some()) {
            return true;
        }
        if self.is_busy_now(task) {
            return false;
        }
        if !flow.waiting_for_person().is_empty() {
            return true;
        }
        if !has_begun(task) {
            return false;
        }
        let ended = self.ended_in_flow(task, &mut HashMap::new());
        if !ended.is_null() {
            return ended["category"] == "done" && ended["changed"] == json!(true);
        }
        let waits_for_items = flow.waits_for_items() && self.step_listens(task, "children_done");
        let waits_for_blockers = || {
            self.step_listens(task, "unblocked")
                && self
                    .blockers_of(id)
                    .iter()
                    .any(|b| b["ended"] != json!(true))
        };
        !waits_for_items && !waits_for_blockers()
    }

    /// Why something else than room keeps an item that waits for it from going on now. `mine`: its workflow is held by
    /// who asks.
    fn room_held(&self, task_id: i64, begins: bool, mine: bool) -> Option<String> {
        if let Some(why) = self.task_held(task_id) {
            return Some(why);
        }
        if begins && self.require_consent().is_err() {
            return Some("“Before you start” waits for you to read it".into());
        }
        if self.turn_to_follow(task_id)
            || !matches!(self.running_session(task_id), Ok(None))
            || self.in_line(task_id)
            || lock(&self.bringing).contains_key(&task_id)
        {
            return Some("its last turn has not ended yet".into());
        }
        // The person finished it as it is: its workflow does nothing more with it, unless it does not go in.
        if self.is_finishing(task_id) {
            return Some("it is in line to finish".into());
        }
        // One that is let go is acted on for that, and nothing else holds it: its place in the step is taken.
        (!mine
            && lock(&self.flowing).contains(&task_id)
            && !lock(&self.room_goes).contains(&task_id))
        .then(|| "its workflow is acting on it".into())
    }

    /// Everything that waits for room, walked, with one that comes now where there is one. `mine`: an item whose
    /// workflow the caller holds. Hold `step_room` from here to the move, where one follows.
    fn room_look(&self, coming: Option<Coming>, mine: i64) -> Look {
        let rows = self.flow_items();
        let new_id = coming
            .as_ref()
            .map_or(0, |c| c.task["id"].as_i64().unwrap_or(0));
        let mut limits: HashMap<(Group, String), Value> = HashMap::new();
        let mut wants = Vec::new();
        let mut want = |task: &Value, wait: &Value, can_go: bool| {
            let group = group_of(task);
            // A workflow whose file is gone has the limits of each item's own version.
            let sha = task["workflow_sha"].as_str().unwrap_or("").to_string();
            let now = limits
                .entry((group.clone(), sha))
                .or_insert_with(|| self.limits_now(task));
            let to = wait["to"].as_str().unwrap_or("").to_string();
            let begins = wait["begins"] == json!(true);
            let back = !begins && visits_of(task)[to.as_str()].as_i64().unwrap_or(0) > 0;
            let counted = back || wait["inside"] == json!(true);
            wants.push(Want {
                id: task["id"].as_i64().unwrap_or(0),
                limit: limit_of(now, &to).filter(|_| !counted),
                // One that comes to rest in its first step begins nothing there.
                stop: stop_of(now).filter(|_| begins && wait["rests"] != json!(true)),
                to: (group, to),
                begins,
                first: wait["first"].as_i64().unwrap_or(0),
                at: wait["at"].as_i64().unwrap_or(0),
                can_go,
            });
        };
        let mut inside: HashMap<Place, Vec<i64>> = HashMap::new();
        for t in &rows {
            let id = t["id"].as_i64().unwrap_or(0);
            let new_here = id == new_id && coming.as_ref().is_some_and(|c| c.begins && !c.inside);
            if counts_in_step(t) && !new_here {
                let step = t["step"].as_str().unwrap_or("").to_string();
                inside.entry((group_of(t), step)).or_default().push(id);
            }
            let wait = task_facts::room_wait(t);
            if wait.is_object() && id != new_id {
                let can_go = self
                    .room_held(id, wait["begins"] == json!(true), id == mine)
                    .is_none();
                want(t, &wait, can_go);
            }
        }
        if let Some(c) = &coming {
            // One that waited for the same step already keeps its place in the line.
            let mut wait = task_facts::room_wait(c.task);
            if wait["to"] != c.to {
                wait = json!({"to": c.to, "at": now_ms()});
            }
            wait["begins"] = json!(c.begins);
            wait["inside"] = json!(c.inside);
            wait["rests"] = json!(c.rests);
            want(c.task, &wait, true);
        }
        let mut yours = HashSet::new();
        let groups: HashSet<&Group> = wants
            .iter()
            .filter(|w| w.stop.is_some())
            .map(|w| &w.to.0)
            .collect();
        for t in &rows {
            if t["id"] != new_id && groups.contains(&group_of(t)) && self.waits_for_you(t) {
                yours.insert(t["id"].as_i64().unwrap_or(0));
            }
        }
        let mut waiting: HashMap<Group, usize> = HashMap::new();
        for t in &rows {
            if yours.contains(&t["id"].as_i64().unwrap_or(0)) {
                *waiting.entry(group_of(t)).or_default() += 1;
            }
        }
        let counts = inside.iter().map(|(p, ids)| (p.clone(), ids.len()));
        let mut line = walk(wants, counts.collect(), &waiting);
        self.let_one_over(&rows, &mut line, &inside, mine);
        Look {
            line,
            inside,
            yours,
        }
    }

    /// Where items of the line can only wait for one another, the one that has waited longest goes: one at each look.
    /// `mine`: an item whose workflow the caller holds.
    fn let_one_over(
        &self,
        rows: &[Value],
        line: &mut [(Want, Verdict)],
        inside: &HashMap<Place, Vec<i64>>,
        mine: i64,
    ) {
        if !line.iter().any(|(_, v)| matches!(v, Verdict::Step { .. })) {
            return;
        }
        let blocked = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT from_task, to_task FROM links WHERE kind = 'blocks'",
                    [],
                )
            })
            .unwrap_or_default();
        // A task that is not among the rows has ended, or is on the built-in workflow, where a person acts.
        let open: HashSet<i64> = rows
            .iter()
            .filter(|t| !self.has_ended(t))
            .filter_map(|t| t["id"].as_i64())
            .collect();
        let blockers = |id: i64| -> Vec<i64> {
            blocked
                .iter()
                .filter(|l| l["to_task"] == id)
                .filter_map(|l| l["from_task"].as_i64())
                .filter(|b| open.contains(b))
                .collect()
        };
        let rests = |t: &Value| -> Rests {
            let id = t["id"].as_i64().unwrap_or(0);
            let flow = Flow::of(t);
            // The one that is let go now is held by who asks: that is not something going on in it.
            if (id != mine && self.is_busy_now(t)) || !flow.waiting_for_person().is_empty() {
                return Rests::Free;
            }
            if let Some((w, v)) = line.iter().find(|(w, _)| w.id == id) {
                let there = inside.get(&w.to).map_or(0, Vec::len);
                return match v {
                    Verdict::Step { limit, .. } if there >= *limit => {
                        Rests::Room(w.to.clone(), there - limit + 1)
                    }
                    _ => Rests::Free,
                };
            }
            if flow.starts_after() {
                return Rests::Others(vec![blockers(id)]);
            }
            let mut ways = Vec::new();
            if flow.waits_for_items() && self.step_listens(t, "children_done") {
                let children = rows
                    .iter()
                    .filter(|c| c["parent_id"] == id)
                    .filter_map(|c| c["id"].as_i64())
                    .filter(|c| open.contains(c));
                ways.push(children.collect());
            }
            if self.step_listens(t, "unblocked") && !blockers(id).is_empty() {
                ways.push(blockers(id));
            }
            if ways.is_empty() {
                Rests::Free
            } else {
                Rests::Others(ways)
            }
        };
        let states: HashMap<i64, Rests> = rows
            .iter()
            .map(|t| (t["id"].as_i64().unwrap_or(0), rests(t)))
            .collect();
        let still = stuck(&states, inside);
        let longest = line
            .iter_mut()
            .filter(|(w, v)| matches!(v, Verdict::Step { .. }) && w.can_go && still.contains(&w.id))
            .min_by_key(|(w, _)| (w.at, w.id));
        if let Some((_, verdict)) = longest {
            *verdict = Verdict::Over;
        }
    }

    // ------------------------------------------------------------------ holding an item

    /// Does the workflow of the item limit how many may be in the step now?
    pub(super) fn has_item_limit(&self, task: &Value, step: &str) -> bool {
        limit_of(&self.limits_now(task), step).is_some()
    }

    /// The workflow moves the item into the step `to` (`wanted`, or where a limit on its tries sent it instead): is
    /// there room? False: its move waits for it, written in its row. The caller holds `step_room` until the item is moved.
    pub(super) fn room_to_enter(
        &self,
        at: &At,
        task: &Value,
        (to, wanted, word): (&str, &str, &str),
        no_try: bool,
        chain: &mut Chain,
    ) -> bool {
        let look = self.room_look(
            Some(Coming {
                task,
                to,
                begins: false,
                inside: false,
                rests: false,
            }),
            at.task_id,
        );
        if matches!(look.of(at.task_id), Some(Verdict::Goes) | None) {
            return true;
        }
        let was = task_facts::room_wait(task);
        let kept = was["to"] == to;
        let mut wait = json!({
            "begins": false, "trigger": at.trigger, "to": to, "wanted": wanted, "word": word,
            "since": now(), "at": now_ms(), "first": 0, "principal": chain.cause.principal, "by": chain.cause.by,
            "moves": chain.moves, "no_try": no_try, "about": chain.about.as_ref().map(|(head, looked)| json!([head, looked])),
            "command": chain.command, "told_check": chain.told_check,
        });
        if kept {
            for k in ["since", "at", "first"] {
                wait[k] = was[k].clone();
            }
        }
        // The person's message that set this off is still to be told to an agent: it waits as well, with what is attached.
        // Beside the row, which every view of the task reads.
        self.takes_room_message(task, chain);
        if let Some((text, extra)) = &chain.comment {
            let said = json!({"at": wait["at"], "text": text, "extra": extra.stored_whole()});
            self.flow_keep(at.task_id, ROOM_MESSAGE, &said);
        }
        self.room_put(at.task_id, wait);
        if !kept {
            let why = match look.of(at.task_id) {
                Some(Verdict::Step { limit, .. }) => {
                    format!("at most {} may be there at once", items(*limit))
                }
                _ => "there is no room there now".into(),
            };
            self.note(
                at.task_id,
                &at.actor,
                "workflow.room",
                json!({"what": "waits for room", "step": at.step_id(), "to": to, "word": word, "trigger": at.trigger, "why": why,
                    "principal": chain.cause.principal, "by": chain.cause.by, "workflow": at.workflow, "workflow_sha": at.sha}),
            );
            self.tell(
                at.task_id,
                0,
                &format!(
                    "Waits for room in {}: {why}. It goes there by itself.",
                    at.name_of(to)
                ),
            );
        }
        self.flow_state(at.task_id);
        false
    }

    /// The item goes nowhere else meanwhile, and asks nobody: the wait is all that its row says.
    fn room_put(&self, task_id: i64, mut wait: Value) {
        // Who is at hand now, for when it goes on (`room_go`).
        wait[people::FIELD] = json!(people::at_hand());
        self.flow_put(task_id, |f| {
            let was = std::mem::replace(f, Value::Null);
            *f = Flow(was).rested().0;
            f["room"] = wait;
        });
    }

    /// New work is to begin by itself in the item: may it? False: it waits, and begins by itself. What a person sets off
    /// always begins. `trigger` is what begins it: `enter`, `unblocked`, or `start` (its agent, started as by hand, by
    /// `by`). `inside`: it rests in its first step already.
    pub(super) fn room_to_begin(
        &self,
        task_id: i64,
        trigger: &str,
        cause: &Cause,
        by: &str,
        inside: bool,
    ) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return true;
        };
        // One that waited for other tasks does so no more.
        let begins = |e: &Self| {
            if Flow::of(&task).starts_after() {
                e.flow_put(task_id, |f| {
                    f["after"] = Value::Null;
                    between::acts(f, trigger);
                });
            }
            true
        };
        if cause.principal == "person" || !Self::on_own_workflow(&task) || has_begun(&task) {
            return begins(self);
        }
        let step = task["step"].as_str().unwrap_or("").to_string();
        let limits = self.limits_now(&task);
        if limit_of(&limits, &step).is_none() && stop_of(&limits).is_none() {
            return begins(self);
        }
        let rests = trigger == "enter" && !self.step_listens(&task, "enter");
        let _one = lock(&self.step_room);
        let look = self.room_look(
            Some(Coming {
                task: &task,
                to: &step,
                begins: true,
                inside,
                rests,
            }),
            task_id,
        );
        let why = match look.of(task_id) {
            Some(Verdict::Step { limit, .. }) => {
                format!("at most {} may be in its step at once", items(*limit))
            }
            Some(Verdict::Start { waiting, stop, .. }) => format!(
                "{} wait{} for you, and nothing new starts while {stop} or more do",
                items(*waiting),
                if *waiting == 1 { "s" } else { "" }
            ),
            Some(Verdict::Over | Verdict::Held) => "there is no room for it now".into(),
            Some(Verdict::Goes) | None => return begins(self),
        };
        self.room_put(
            task_id,
            json!({"begins": true, "trigger": trigger, "to": step, "since": now(), "at": now_ms(), "first": 0,
                "principal": cause.principal, "by": cause.by, "actor": by, "inside": inside, "rests": rests}),
        );
        let (_, org, workflow) = group_of(&task);
        self.note(
            task_id,
            &actor_of(&org, &workflow),
            "workflow.room",
            json!({"what": "waits for room", "step": step, "begins": true, "trigger": trigger, "why": why,
                "principal": cause.principal, "by": cause.by, "workflow": workflow, "workflow_sha": task["workflow_sha"]}),
        );
        self.tell(
            task_id,
            0,
            &format!("Waits to start: {why}. It starts by itself."),
        );
        self.flow_state(task_id);
        false
    }

    // ------------------------------------------------------------------ letting it go

    fn waiting_for_room(&self) -> Vec<Value> {
        let mut rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, state, workflow, flow FROM seen_tasks WHERE flow LIKE '%\"room\":{%' \
                     AND state NOT IN ('merged', 'done', 'discarded')",
                    [],
                )
            })
            .unwrap_or_default();
        rows.retain(task_facts::waits_for_room);
        rows
    }

    /// Let go what there is room for now, in threads of its own. Asked wherever an item may have left a step or stopped
    /// waiting for a person, and with every look of the clock: that finds what no other moment did.
    pub(in crate::engine) fn room_soon(&self) {
        let Some(me) = self.me().filter(|me| !me.waiting_for_room().is_empty()) else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("flow-room".into())
            .spawn(move || {
                let look = {
                    let _one = lock(&me.step_room);
                    me.room_look(None, 0)
                };
                for (w, v) in look.line {
                    if matches!(v, Verdict::Goes | Verdict::Over) {
                        let me = me.clone();
                        let _ = std::thread::Builder::new()
                            .name(format!("flow-{}", w.id))
                            .spawn(move || me.room_go(w.id));
                    }
                }
            });
    }

    /// Let one item go, when there is still room now that nothing else can act on it.
    fn room_go(self: &Arc<Self>, task_id: i64) {
        // Taken and marked under one lock: who looks at the line finds it waiting still, or on its way.
        let one = lock(&self.step_room);
        let Some(claim) = self.flow_try_claim(task_id) else {
            return;
        };
        let over = match self.room_look(None, task_id).of(task_id) {
            Some(Verdict::Goes) => false,
            Some(Verdict::Over) => true,
            _ => return,
        };
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let wait = task_facts::room_wait(&task);
        // What comes to the step next must find its place taken. One that begins is in its step from here on. One that
        // moves is marked until it is there; it looks again, in `flow_enter`.
        let going = if wait["begins"] == json!(true) {
            self.flow_put(task_id, |f| {
                no_room_wait(f);
                between::acts(f, "enter");
            });
            None
        } else {
            lock(&self.room_goes).insert(task_id);
            Some(Going(self, task_id))
        };
        drop(one);
        // A test holds it here, on its way, to see that nobody passes it.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_ROOM_HOLD"));
        // What the person set off goes on as theirs, however long it waited (one from before that was kept says nobody).
        let person = wait[people::FIELD].as_str().unwrap_or("").to_string();
        if wait["begins"] == json!(true) {
            let cause = Cause::event(
                wait["principal"].as_str().unwrap_or("").to_string(),
                wait["by"].as_str().unwrap_or(""),
            );
            if let Err(e) = people::by(&person, || self.room_begin(claim, &task, cause, over)) {
                self.begin_refused(task_id, &e);
            }
            return;
        }
        people::by(&person, || self.room_move(&task, &wait, over));
        drop(going);
        self.flow_done(claim);
        // The turn that brought it here told the person nothing: they hear now, where it has come to them.
        self.notice_after_wait(
            task_id,
            format!("room-{}", wait["at"]),
            "It had waited for room in its workflow.",
        );
    }

    /// The person's message that waits with the item, which no agent was told yet. One kept with an earlier wait is over. It
    /// stays kept until the item has moved ([`Self::room_message_over`]).
    pub(in crate::engine) fn room_message(&self, task: &Value) -> Option<Comment> {
        let wait = task_facts::room_wait(task);
        let kept = self.flow_kept(task["id"].as_i64()?, ROOM_MESSAGE);
        let text = kept["text"]
            .as_str()
            .filter(|_| wait.is_object() && kept["at"] == wait["at"])?;
        let mut extra = composer::Extra::from_stored(&kept["extra"]);
        // What Workroom tells of an item that the message reopened.
        extra.preface = kept["extra"]["preface"].as_str().unwrap_or("").to_string();
        Some((text.to_string(), extra))
    }

    /// The wait of `task`, as its row was, ends or begins anew: its message goes on with the list, before one the person
    /// wrote since.
    pub(super) fn takes_room_message(&self, task: &Value, chain: &mut Chain) {
        if let Some(said) = self.room_message(task) {
            chain.comment = Some(match chain.comment.take() {
                Some(since) => said_since(said, since),
                None => said,
            });
        }
    }

    /// The item has moved: its message goes with the move, or is over.
    pub(in crate::engine) fn room_message_over(&self, task_id: i64) {
        self.flow_keep(task_id, ROOM_MESSAGE, &json!({}));
    }

    /// The move that waited, made as it would have been then. The caller holds the item.
    fn room_move(self: &Arc<Self>, task: &Value, wait: &Value, over: bool) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let (workflow, sha) = (text(&task["workflow"]), text(&task["workflow_sha"]));
        let Ok(parsed) = self.version(&sha) else {
            return self.flow_stuck(
                task_id,
                "the version of the workflow this task follows is not in the database",
            );
        };
        let Some(step) = step_of(&parsed, &text(&task["step"])).cloned() else {
            return self.flow_stuck(task_id, "the step it is in is not in its workflow");
        };
        let at = At {
            task_id,
            actor: actor_of(&self.org_of_task(task_id), &workflow),
            workflow,
            sha,
            parsed,
            step,
            trigger: text(&wait["trigger"]),
        };
        let mut chain = Chain::new(Cause::event(text(&wait["principal"]), &text(&wait["by"])));
        chain.moves = wait["moves"].as_u64().unwrap_or(0) as usize;
        chain.no_try = wait["no_try"] == json!(true);
        chain.command = wait["command"].as_str().map(str::to_string);
        chain.told_check = wait["told_check"] == json!(true);
        chain.over = over;
        // The outcome that moves it is about one commit: what was changed while it waited was never looked at.
        chain.about = wait["about"][0].as_str().map(|head| {
            let looked = [BY_COMMAND, BY_CHECK, BY_QUICK_CHECK]
                .into_iter()
                .find(|l| wait["about"][1] == *l);
            (head.to_string(), looked.unwrap_or(BY_AGENT))
        });
        if let Some(why) = self.flow_stale(&at, &chain) {
            return self.flow_flag(&at, &mut chain, &why);
        }
        match self.flow_enter(
            &at,
            &text(&wait["wanted"]),
            &text(&wait["word"]),
            &mut chain,
        ) {
            Ok(true) => {
                chain.about = None;
                self.flow_chain(task_id, "enter", chain);
            }
            Ok(false) => {}
            Err(why) => self.flow_flag(&at, &mut chain, &why),
        }
    }

    /// The item begins, as it would have when it began to wait: by itself, or as the person starts it now (`cause`).
    fn room_begin(self: &Arc<Self>, claim: Claim, task: &Value, cause: Cause, over: bool) -> R<()> {
        let task_id = claim.task_id;
        let wait = task_facts::room_wait(task);
        self.flow_put(task_id, |f| {
            no_room_wait(f);
            between::acts(f, wait["trigger"].as_str().unwrap_or("enter"));
        });
        // Its time in the step counts from here (`stall.rs`).
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET step_ts = ?1 WHERE id = ?2",
                params![now(), task_id],
            )
        });
        let (_, org, workflow) = group_of(task);
        self.note(
            task_id,
            &actor_of(&org, &workflow),
            "workflow.room",
            json!({"what": "begins", "step": task["step"], "begins": true, "trigger": wait["trigger"], "over": over,
                "principal": cause.principal, "by": cause.by, "workflow": workflow, "workflow_sha": task["workflow_sha"]}),
        );
        self.flow_state(task_id);
        match wait["trigger"].as_str() {
            Some("start") => {
                drop(claim);
                let by = if cause.principal == "person" {
                    "person"
                } else {
                    wait["actor"].as_str().unwrap_or("person")
                };
                let principal = cause.principal.clone();
                with_principal(&principal, || -> R<()> {
                    if cause.by == starts::HERE || !self.flow_begins(task_id, by)? {
                        self.begin_task_as(task_id, by)?;
                    }
                    Ok(())
                })?;
            }
            Some("unblocked") => {
                let me = self.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("flow-{task_id}"))
                    .spawn(people::carried(move || me.unblocked_run(claim)));
            }
            _ => self.flow_arrived(claim, cause),
        }
        Ok(())
    }

    /// Its start, which had waited, was refused: said where it was not yet, and to the project's coordinator.
    fn begin_refused(&self, task_id: i64, e: &Refusal) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        if task.state != TaskState::New.as_str() {
            return;
        }
        if !task.note.starts_with("the start failed") {
            self.start_failed(task_id, 0, e);
        }
        self.lead_news(
            task_id,
            "failed",
            &format!(
                "there is room for it now, and it could not start: {}",
                e.text
            ),
        );
    }

    /// A task is started. One that waits to begin does so now, when it is the person who starts it (`by`), and goes on
    /// waiting for anyone else; for anyone else, new work waits where its workflow says so. `how`: `start`, or
    /// [`starts::HERE`]. None: nothing of this holds
    /// it, and it starts as any other.
    pub(in crate::engine) fn room_before_start(
        self: &Arc<Self>,
        task_id: i64,
        by: &str,
        how: &str,
    ) -> Option<R<()>> {
        let task = self.row("tasks", task_id).ok()?;
        let waits = task_facts::room_wait(&task)["begins"] == json!(true);
        if by != "person" {
            if waits {
                return Some(Ok(()));
            }
            let flow = Flow::of(&task);
            if task["state"] != TaskState::New
                || !flow.waiting_for_person().is_empty()
                || flow.starts_after()
            {
                return None;
            }
            let _claim = self.flow_try_claim(task_id)?;
            let principal = acting::acting_for().unwrap_or_else(|| by.to_string());
            let cause = Cause::event(principal, "start");
            let goes = self.room_to_begin(task_id, "start", &cause, by, true);
            return (!goes).then_some(Ok(()));
        }
        if !waits {
            return None;
        }
        Some((|| {
            self.require_consent()?;
            let claim = self.flow_claim(task_id)?;
            let task = self.row("tasks", task_id)?;
            if !task_facts::waits_for_room(&task) {
                return Ok(());
            }
            self.room_begin(claim, &task, Cause::person(how), false)
        })())
    }

    /// The person lets an item that waits for room go first. False: it waits for none.
    pub(in crate::engine) fn room_first(&self, task_id: i64) -> R<bool> {
        let _one = lock(&self.step_room);
        let task = self.row("tasks", task_id)?;
        if !task_facts::waits_for_room(&task) {
            return Ok(false);
        }
        let last = self
            .waiting_for_room()
            .iter()
            .filter_map(|t| task_facts::room_wait(t)["first"].as_i64())
            .max()
            .unwrap_or(0);
        self.rec(
            "person",
            "workflow.room",
            &subject(task_id),
            json!({"what": "goes first", "principal": "person"}),
        )
        .map_err(|e| no(500, e))?;
        self.flow_put(task_id, |f| {
            if f["room"].is_object() {
                f["room"]["first"] = json!(last + 1);
            }
        });
        self.flow_state(task_id);
        self.room_soon();
        Ok(true)
    }

    // ------------------------------------------------------------------ how it reads

    /// How many items of a project are in each step of a workflow, as a limit counts them, by the step's id.
    pub(in crate::engine) fn in_steps(
        &self,
        project_id: i64,
        org: &str,
        workflow: &str,
    ) -> HashMap<String, i64> {
        let group: Group = (project_id, org.to_string(), workflow.to_string());
        let mut out = HashMap::new();
        for t in self.flow_items() {
            if group_of(&t) == group && counts_in_step(&t) {
                *out.entry(t["step"].as_str().unwrap_or("").to_string())
                    .or_default() += 1;
            }
        }
        out
    }

    /// Every item that waits for room, by its id, as a task shows a wait (`line`): `for` is `step` (a full step) or
    /// `start` (nothing new begins). One that the person finished shows how that stands instead.
    pub(in crate::engine) fn room_waits_view(&self) -> HashMap<i64, Value> {
        let rows = self.waiting_for_room();
        if rows.is_empty() {
            return HashMap::new();
        }
        let look = self.room_look(None, 0);
        let mut out = HashMap::new();
        for (w, verdict) in &look.line {
            // One with a turn under way (the person wrote to it) shows that. It keeps its place for when the turn ends.
            let row = self.row("tasks", w.id).ok();
            let Some(task) = row.filter(|t| t["state"] != TaskState::Working) else {
                continue;
            };
            if self.is_finishing(w.id) || self.left_finish_line(w.id) {
                continue;
            }
            let wait = task_facts::room_wait(&task);
            let name = self
                .version(task["workflow_sha"].as_str().unwrap_or(""))
                .ok()
                .and_then(|p| {
                    step_of(&p, &w.to.1).and_then(|s| s["name"].as_str().map(str::to_string))
                })
                .unwrap_or_else(|| w.to.1.clone());
            let (what, ahead, words, why) = match verdict {
                Verdict::Step { ahead, limit } => {
                    let there = look.inside.get(&w.to).cloned().unwrap_or_default();
                    let asks = |id: &i64| {
                        look.yours.contains(id)
                            || self.row("tasks", *id).is_ok_and(|t| self.waits_for_you(&t))
                    };
                    let mut why = format!("At most {} may be there at once.", items(*limit));
                    if there.iter().all(asks) {
                        why.push_str(if there.len() == 1 {
                            " It waits for you."
                        } else {
                            " Each of them waits for you."
                        });
                    }
                    let words = format!(
                        "Waiting for room in {name}: {}",
                        task_facts::place_words(*ahead)
                    );
                    ("step", *ahead, words, why)
                }
                Verdict::Start {
                    ahead,
                    waiting,
                    stop,
                } => (
                    "start",
                    *ahead,
                    format!("Waiting to start: {}", task_facts::place_words(*ahead)),
                    format!(
                        "{} wait{} for you, and nothing new starts while {stop} or more do.",
                        items(*waiting),
                        if *waiting == 1 { "s" } else { "" }
                    ),
                ),
                Verdict::Goes | Verdict::Over | Verdict::Held => {
                    let words = if w.begins {
                        "Starts by itself soon".to_string()
                    } else {
                        format!("Goes to {name} by itself soon")
                    };
                    let why = self
                        .room_held(w.id, w.begins, false)
                        .map_or_else(|| "There is room for it.".to_string(), |w| format!("{w}."));
                    (if w.begins { "start" } else { "step" }, 0, words, why)
                }
            };
            out.insert(
                w.id,
                json!({"ahead": ahead, "for": what, "words": words, "why": why, "since": wait["since"], "begins": w.begins}),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(step: &str) -> Place {
        ((1, "default".into(), "flow".into()), step.into())
    }

    /// One that waits to come into `step` (limit 2) since `at`.
    fn want(id: i64, step: &str, at: i64) -> Want {
        Want {
            id,
            to: place(step),
            limit: Some(2),
            stop: None,
            begins: false,
            first: 0,
            at,
            can_go: true,
        }
    }

    fn said(wants: Vec<Want>, inside: &[(&str, usize)], waiting: usize) -> Vec<(i64, Verdict)> {
        walk(
            wants,
            inside.iter().map(|(s, n)| (place(s), *n)).collect(),
            &HashMap::from([(place("").0, waiting)]),
        )
        .into_iter()
        .map(|(w, v)| (w.id, v))
        .collect()
    }

    fn full(ahead: usize) -> Verdict {
        Verdict::Step { ahead, limit: 2 }
    }

    #[test]
    fn the_line_goes_by_what_was_let_first_then_begun_then_new_and_the_longest_wait() {
        let new = Want {
            begins: true,
            ..want(1, "build", 10)
        };
        let first = Want {
            first: 1,
            begins: true,
            ..want(5, "build", 90)
        };
        let later_first = Want {
            first: 2,
            ..want(6, "build", 95)
        };
        assert_eq!(
            said(
                vec![
                    new,
                    want(2, "build", 30),
                    want(3, "build", 20),
                    first,
                    later_first
                ],
                &[("build", 1)],
                0
            ),
            [
                (6, Verdict::Goes),
                (5, full(0)),
                (3, full(1)),
                (2, full(2)),
                (1, full(3))
            ]
        );
    }

    #[test]
    fn two_that_want_the_last_place_get_it_one_after_the_other() {
        let two = vec![want(1, "build", 5), want(2, "build", 5)];
        assert_eq!(
            said(two, &[("build", 1)], 0),
            [(1, Verdict::Goes), (2, full(0))]
        );
    }

    #[test]
    fn one_that_cannot_go_lets_those_behind_it_pass_and_another_step_is_no_matter() {
        let paused = |at| Want {
            can_go: false,
            ..want(1, "build", at)
        };
        assert_eq!(
            said(
                vec![paused(1), want(2, "build", 2), want(3, "test", 3)],
                &[("build", 1)],
                0
            ),
            [(1, Verdict::Held), (2, Verdict::Goes), (3, Verdict::Goes)]
        );
        // In a full step it is ahead of nobody.
        assert_eq!(
            said(vec![paused(1), want(2, "build", 2)], &[("build", 2)], 0),
            [(1, full(0)), (2, full(0))]
        );
    }

    #[test]
    fn a_step_that_is_over_its_limit_takes_nothing_but_what_comes_back() {
        // One that was there before has no limit to keep (`room_look`).
        let back = Want {
            limit: None,
            ..want(2, "build", 9)
        };
        assert_eq!(
            said(vec![want(1, "build", 1), back], &[("build", 4)], 0),
            [(1, full(0)), (2, Verdict::Goes)]
        );
    }

    #[test]
    fn nothing_new_begins_while_too_many_wait_and_what_has_begun_goes_on() {
        let new = |id, at| Want {
            begins: true,
            stop: Some(5),
            ..want(id, "build", at)
        };
        let start = |ahead| Verdict::Start {
            ahead,
            waiting: 5,
            stop: 5,
        };
        let line = || vec![new(1, 1), new(2, 2), want(3, "build", 9)];
        assert_eq!(
            said(line(), &[], 5),
            [(3, Verdict::Goes), (1, start(0)), (2, start(1))]
        );
        // Fewer wait: the step's own limit is what is left, and one reason is said at a time.
        assert_eq!(
            said(line(), &[], 4),
            [(3, Verdict::Goes), (1, Verdict::Goes), (2, full(0))]
        );
    }

    fn stands(items: Vec<(i64, Rests)>, inside: &[(&str, &[i64])]) -> Vec<i64> {
        let mut still: Vec<i64> = stuck(
            &items.into_iter().collect(),
            &inside
                .iter()
                .map(|(s, ids)| (place(s), ids.to_vec()))
                .collect(),
        )
        .into_iter()
        .collect();
        still.sort_unstable();
        still
    }

    #[test]
    fn full_steps_that_feed_each_other_are_stuck_and_a_person_or_a_turn_unsticks_them() {
        let room = |s: &str| Rests::Room(place(s), 1);
        let inside: &[(&str, &[i64])] = &[("a", &[1]), ("b", &[2]), ("c", &[3])];
        // A ring of two, and of three.
        assert_eq!(
            stands(vec![(1, room("b")), (2, room("a"))], &inside[..2]),
            [1, 2]
        );
        let ring = |last| vec![(1, room("b")), (2, room("c")), (3, last)];
        assert_eq!(stands(ring(room("a")), inside), [1, 2, 3]);
        assert_eq!(stands(ring(Rests::Free), inside), [0; 0]);
        // One of two in the step can leave: enough at the limit, too few when it is one over.
        let two: &[(&str, &[i64])] = &[("a", &[1]), ("b", &[2, 3])];
        let over = |leave| {
            vec![
                (1, Rests::Room(place("b"), leave)),
                (2, room("a")),
                (3, Rests::Free),
            ]
        };
        assert_eq!(stands(over(1), two), [0; 0]);
        assert_eq!(stands(over(2), two), [1, 2]);
    }

    #[test]
    fn an_item_that_waits_for_others_that_need_its_step_is_stuck_with_them() {
        let room = || Rests::Room(place("a"), 1);
        let inside: &[(&str, &[i64])] = &[("a", &[1])];
        let waits = |on: &[&[i64]]| Rests::Others(on.iter().map(|w| w.to_vec()).collect());
        assert_eq!(
            stands(
                vec![(1, waits(&[&[2, 3]])), (2, room()), (3, Rests::Free)],
                inside
            ),
            [1, 2]
        );
        // It goes on by another way, or by a task that is on no workflow of its own.
        assert_eq!(
            stands(vec![(1, waits(&[&[2], &[9]])), (2, room())], inside),
            [0; 0]
        );
    }

    #[test]
    fn what_is_in_a_step_is_what_is_there_to_work_on() {
        let task = |flow: Value, state: &str| json!({"workflow": "flow", "state": state, "flow": flow.to_string(), "visits": "{\"a\":1}"});
        for (flow, counts) in [
            (json!({}), true),
            (json!({"waiting": "asked"}), true),
            (json!({"waiting": "flagged"}), true),
            (json!({"running": {"action": "run_check"}}), true),
            (json!({"room": {"begins": false, "to": "b"}}), true),
            (json!({"room": {"begins": true, "inside": true}}), true),
            (json!({"room": {"begins": true, "inside": false}}), false),
            (json!({"waiting": "held"}), false),
            (json!({"after": true}), false),
        ] {
            assert_eq!(counts_in_step(&task(flow.clone(), "new")), counts, "{flow}");
        }
        let mut put_away = task(json!({"waiting": "asked"}), "idle");
        put_away["archived_ts"] = json!(5);
        assert!(!counts_in_step(&put_away));
        // Once its agent has a turn, it has begun, whoever started it.
        assert!(counts_in_step(&task(
            json!({"room": {"begins": true}}),
            "idle"
        )));
        assert!(!has_begun(&task(json!({}), "new")));
        assert!(has_begun(&task(json!({}), "idle")));
        assert!(has_begun(&task(json!({"last": [{}]}), "new")));
        let mut moved = task(json!({}), "new");
        moved["visits"] = json!("{\"a\":1,\"b\":1}");
        assert!(has_begun(&moved));
    }
}
