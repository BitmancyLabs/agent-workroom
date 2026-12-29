//! The counting: the one place that adds up how work went. It reads the meter's turns, their tasks and the marks once
//! ([`load`]) and answers for whoever is asked about: an agent, a login, a workflow or one of its steps ([`Subject`]).
//!
//! How it counts:
//!
//! - A task counts for each subject that had a turn in it, once, and whole: the period picks tasks the subject worked
//!   on in it, not parts of them, so the numbers and the list of tasks under them always agree.
//! - What came back counts for the subject whose turn it is about, and only where that turn came to its own end: one
//!   that was cut, stopped, failed or refused is held against nobody. Its cost counts all the same.
//! - A cost nobody reported is not known, never 0. A task with even one turn whose use was not counted whole
//!   (`older`) is left out of every cost but `earlier`, which says what those turns reported, apart.
//! - Of a task given to several agents, the attempt that was kept is a task like any other, and one whose choice is open is
//!   an open task. An attempt that was not kept, or was discarded by itself before the choice, is no task here, and
//!   nothing that came of it is counted but what it cost, in the total and by itself (`not_kept`): it was compared, not
//!   dropped. That it was given beside others is a number of its own (`given`). The two of a trial of a suggestion are
//!   never tasks, nor given beside others ([`Role`]).
//! - No share, no score: the numbers, and what they are out of.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use super::{err, marks, versions, Version};

/// The most tasks one answer lists, the newest.
pub const MOST_TASKS: usize = 200;

/// Whose record it is. Agents and logins are those of one organization.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Agent {
        id: String,
        life: i64,
    },
    /// Work with no named agent, under the login it ran as.
    Login(String),
    /// Older turns nobody is named for.
    Unknown,
    Workflow(String),
    Step {
        workflow: String,
        step: String,
    },
}

/// What to tell subjects apart by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Agent,
    Workflow,
    Step,
}

impl By {
    pub fn parse(word: &str) -> Option<By> {
        Some(match word {
            "agent" => By::Agent,
            "workflow" => By::Workflow,
            "step" => By::Step,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Finished,
    Dropped,
    Open,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Outcome::Finished => "finished",
            Outcome::Dropped => "dropped",
            Outcome::Open => "open",
        }
    }
}

/// What a task is to the work it was made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Counted as a task: any task, and an attempt whose choice is open.
    Task,
    /// The attempt that was kept, of this piece of work (`tries.id`): counted as any task is.
    Kept(i64),
    /// An attempt that was not kept, and what became of its work.
    NotKept(i64, Choice),
    /// One of the two that only tried a suggestion.
    Trial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    /// It was discarded by itself, and the choice between the others is still to be made.
    Open,
    /// Another one was kept.
    Another,
    /// None was.
    None,
}

impl Role {
    pub(super) fn is_task(self) -> bool {
        matches!(self, Role::Task | Role::Kept(_))
    }
}

#[derive(Debug)]
pub(super) struct Turn {
    pub(super) id: i64,
    pub(super) started: i64,
    pub(super) ended: i64,
    pub(super) state: String,
    pub(super) org: String,
    account: String,
    kind: String,
    workflow: String,
    pub(super) step: String,
    model: String,
    pub(super) cost: Option<f64>,
    agent: Option<String>,
    life: i64,
    version: i64,
}

impl Turn {
    fn subject(&self, by: By) -> Subject {
        match (by, &self.agent) {
            (By::Workflow, _) => Subject::Workflow(self.workflow.clone()),
            (By::Step, _) => Subject::Step {
                workflow: self.workflow.clone(),
                step: self.step.clone(),
            },
            (By::Agent, None) => Subject::Unknown,
            (By::Agent, Some(id)) if id.is_empty() => Subject::Login(self.account.clone()),
            (By::Agent, Some(id)) => Subject::Agent {
                id: id.clone(),
                life: self.life,
            },
        }
    }
}

#[derive(Debug)]
pub(super) struct Mark {
    pub(super) id: i64,
    turn: i64,
    pub(super) ts: i64,
    pub(super) kind: String,
    pub(super) by: String,
    pub(super) step: String,
}

#[derive(Debug)]
pub(super) struct Task {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) project: i64,
    project_name: String,
    outcome: Outcome,
    pub(super) role: Role,
    /// On a workflow of the person's own, whose steps can send work back.
    steps: bool,
    /// Its project has a check, so one can fail.
    checked: bool,
    /// Every turn of it, of whoever, was counted whole.
    pub(super) whole: bool,
    pub(super) turns: Vec<Turn>,
    pub(super) marks: Vec<Mark>,
}

/// All that can be counted.
pub struct Work(pub(super) Vec<Task>);

/// Read it. `since`: only tasks with a turn begun then or later (0: all of them), each with all its turns.
pub fn load(c: &Connection, since: i64) -> Result<Work, String> {
    let some = "(SELECT task_id FROM meter WHERE started_ts >= ?1)";
    let only = |column: &str| {
        if since > 0 {
            format!("{column} IN {some}")
        } else {
            // The same parameter either way.
            "?1 = ?1".to_string()
        }
    };
    let mut at: HashMap<i64, usize> = HashMap::new();
    let mut tasks: Vec<Task> = Vec::new();
    let mut ends: HashMap<(String, String), Outcome> = HashMap::new();
    let mut st = c
        .prepare(&format!(
            "SELECT t.id, t.title, t.project_id, p.name, t.state, t.workflow, t.workflow_sha, t.step, \
               p.check_command != '' OR p.check_ci != '', \
               COALESCE(y.id, 0), COALESCE(y.state, ''), COALESCE(y.kept_task, 0), \
               EXISTS (SELECT 1 FROM trials r WHERE r.try_id = y.id) \
             FROM seen_tasks t JOIN {} p ON p.id = t.project_id \
               LEFT JOIN attempts a ON a.task_id = t.id LEFT JOIN tries y ON y.id = a.try_id \
             WHERE p.kind != ?2 AND {}",
            crate::project_folder::ROWS,
            only("t.id")
        ))
        .map_err(err)?;
    let mut found = st.query(params![since, crate::rows::CHATS]).map_err(err)?;
    while let Some(r) = found.next().map_err(err)? {
        let id: i64 = r.get(0).map_err(err)?;
        let state: String = r.get(4).map_err(err)?;
        let workflow: String = r.get(5).map_err(err)?;
        let key = (r.get(6).map_err(err)?, r.get(7).map_err(err)?);
        let outcome = match state.as_str() {
            "merged" | "done" => Outcome::Finished,
            "discarded" => Outcome::Dropped,
            _ => match ends.get(&key) {
                Some(end) => *end,
                None => {
                    let end = end_of(c, &key.0, &key.1)?;
                    ends.insert(key, end);
                    end
                }
            },
        };
        let (of, choice): (i64, String) = (r.get(9).map_err(err)?, r.get(10).map_err(err)?);
        let role = match choice.as_str() {
            _ if r.get(12).map_err(err)? => Role::Trial,
            "kept" if r.get::<_, i64>(11).map_err(err)? == id => Role::Kept(of),
            "kept" => Role::NotKept(of, Choice::Another),
            "none" => Role::NotKept(of, Choice::None),
            "open" if state == "discarded" => Role::NotKept(of, Choice::Open),
            _ => Role::Task,
        };
        at.insert(id, tasks.len());
        tasks.push(Task {
            id,
            title: r.get(1).map_err(err)?,
            project: r.get(2).map_err(err)?,
            project_name: r.get(3).map_err(err)?,
            outcome,
            role,
            steps: workflow != crate::workflows::BUILTIN,
            checked: r.get(8).map_err(err)?,
            whole: true,
            turns: Vec::new(),
            marks: Vec::new(),
        });
    }
    let mut st = c
        .prepare(&format!(
            "SELECT task_id, turn_id, started_ts, state, CASE org WHEN '' THEN ?3 ELSE org END, account, kind, workflow, \
               step, model, cost_usd, agent, agent_life, agent_version, whole, ended_ts \
             FROM meter WHERE state != ?2 AND {} ORDER BY turn_id",
            only("task_id")
        ))
        .map_err(err)?;
    let mut found = st
        .query(params![
            since,
            crate::budgets::NOT_STARTED,
            crate::names::DEFAULT_ORG
        ])
        .map_err(err)?;
    while let Some(r) = found.next().map_err(err)? {
        let Some(task) = at
            .get(&r.get(0).map_err(err)?)
            .and_then(|i| tasks.get_mut(*i))
        else {
            continue;
        };
        task.whole &= r.get::<_, i64>(14).map_err(err)? != 0;
        task.turns.push(Turn {
            id: r.get(1).map_err(err)?,
            started: r.get(2).map_err(err)?,
            state: r.get(3).map_err(err)?,
            org: r.get(4).map_err(err)?,
            account: r.get(5).map_err(err)?,
            kind: r.get(6).map_err(err)?,
            workflow: r.get(7).map_err(err)?,
            step: r.get(8).map_err(err)?,
            model: r.get(9).map_err(err)?,
            cost: r.get(10).map_err(err)?,
            agent: r.get(11).map_err(err)?,
            life: r.get(12).map_err(err)?,
            version: r.get(13).map_err(err)?,
            ended: r.get(15).map_err(err)?,
        });
    }
    let mut st = c
        .prepare(&format!(
            "SELECT task_id, turn_id, kind, by, id, ts, step FROM work_marks WHERE {} ORDER BY id",
            only("task_id")
        ))
        .map_err(err)?;
    let mut found = st.query(params![since]).map_err(err)?;
    while let Some(r) = found.next().map_err(err)? {
        let Some(task) = at
            .get(&r.get(0).map_err(err)?)
            .and_then(|i| tasks.get_mut(*i))
        else {
            continue;
        };
        let kind: String = r.get(2).map_err(err)?;
        if kind == marks::UNMETERED {
            task.whole = false;
            continue;
        }
        task.marks.push(Mark {
            turn: r.get(1).map_err(err)?,
            kind,
            by: r.get(3).map_err(err)?,
            id: r.get(4).map_err(err)?,
            ts: r.get(5).map_err(err)?,
            step: r.get(6).map_err(err)?,
        });
    }
    tasks.retain(|t| !t.turns.is_empty());
    Ok(Work(tasks))
}

/// What a task that is neither merged nor discarded is, by the step it is in: a last step of its workflow ends it too.
fn end_of(c: &Connection, sha: &str, step: &str) -> Result<Outcome, String> {
    let parsed: Vec<String> = c
        .prepare_cached("SELECT parsed FROM workflow_versions WHERE sha = ?1 AND workflow != ?2")
        .map_err(err)?
        .query_map(params![sha, crate::workflows::BUILTIN], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let parsed: Value = parsed
        .first()
        .and_then(|p| serde_json::from_str(p).ok())
        .unwrap_or_default();
    let category = parsed["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["id"] == step && s["final"] == true)
        .and_then(|s| s["category"].as_str());
    Ok(match category {
        Some("done") => Outcome::Finished,
        Some("stopped") => Outcome::Dropped,
        _ => Outcome::Open,
    })
}

/// The part of a task that is counted: some of its turns. `alone`: all the turns the subject had in it.
struct Part<'a> {
    task: &'a Task,
    turns: Vec<&'a Turn>,
    alone: bool,
}

impl Part<'_> {
    fn last(&self) -> i64 {
        self.turns.iter().map(|t| t.started).max().unwrap_or(0)
    }

    fn marks(&self) -> impl Iterator<Item = &Mark> {
        self.task.marks.iter().filter(|m| {
            self.turns
                .iter()
                .any(|t| t.id == m.turn && (m.kind == marks::MESSAGE || t.state == "done"))
        })
    }

    fn sent_back(&self) -> usize {
        self.marks().filter(|m| m.kind != marks::MESSAGE).count()
    }

    fn messages(&self) -> usize {
        self.marks().filter(|m| m.kind == marks::MESSAGE).count()
    }

    fn cost(&self) -> Cost {
        let mut cost = Cost::default();
        self.turns.iter().for_each(|t| cost.add(t));
        cost
    }
}

/// What turns reported.
#[derive(Default, Clone, Copy)]
struct Cost {
    usd: Option<f64>,
    turns: usize,
    /// Turns that have ended and named no cost.
    unsaid: usize,
}

impl Cost {
    fn add(&mut self, t: &Turn) {
        self.turns += 1;
        match t.cost {
            Some(usd) => *self.usd.get_or_insert(0.0) += usd,
            None if t.state != "running" => self.unsaid += 1,
            None => {}
        }
    }

    fn plus(&mut self, more: Cost) {
        if let Some(usd) = more.usd {
            *self.usd.get_or_insert(0.0) += usd;
        }
        self.turns += more.turns;
        self.unsaid += more.unsaid;
    }
}

fn parts<'a>(work: &'a Work, pick: impl Fn(&Turn) -> bool, since: i64) -> Vec<Part<'a>> {
    work.0
        .iter()
        .filter_map(|task| {
            let turns: Vec<&Turn> = task.turns.iter().filter(|t| pick(t)).collect();
            let part = Part {
                task,
                turns,
                alone: true,
            };
            (!part.turns.is_empty() && part.last() >= since).then_some(part)
        })
        .collect()
}

/// How often some parts of tasks were given beside others, each piece of work once, also where one agent had two of its
/// attempts: `times` where one of the attempts was kept, `kept` where it was one of these, and `none` where none was.
fn given(parts: &[Part]) -> Value {
    let (mut times, mut kept, mut none) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for p in parts {
        match p.task.role {
            Role::Kept(of) => {
                times.insert(of);
                kept.insert(of);
            }
            Role::NotKept(of, Choice::Another) => {
                times.insert(of);
            }
            Role::NotKept(of, Choice::None) => {
                none.insert(of);
            }
            Role::NotKept(_, Choice::Open) | Role::Task | Role::Trial => {}
        }
    }
    json!({"times": times.len(), "kept": kept.len(), "none": none.len()})
}

/// What the attempts that were not kept cost, and the trials of suggestions: a part of the total. Null without any.
fn not_kept(parts: &[Part]) -> Value {
    let beside = parts.iter().filter(|p| !p.task.role.is_task());
    let (mut cost, mut trials, mut attempts) = (Cost::default(), 0, 0);
    for p in beside {
        match p.task.role {
            Role::Trial => trials += 1,
            _ => attempts += 1,
        }
        if p.task.whole {
            cost.plus(p.cost());
        }
    }
    if trials + attempts == 0 {
        return Value::Null;
    }
    json!({"usd": cost.usd, "turns": cost.turns, "turns_without_cost": cost.unsaid, "attempts": attempts,
        "trials": trials})
}

/// The numbers of some parts of tasks.
fn numbers(parts: &[Part]) -> Value {
    let tasks: Vec<&Part> = parts.iter().filter(|p| p.task.role.is_task()).collect();
    let outcomes = |o: Outcome| tasks.iter().filter(|p| p.task.outcome == o).count();
    let marked = |kind: &str, by: Option<&str>| {
        tasks
            .iter()
            .flat_map(|p| p.marks())
            .filter(|m| m.kind == kind && by.is_none_or(|by| m.by == by))
            .count()
    };
    let (mut cost, mut earlier) = (Cost::default(), Cost::default());
    let mut earlier_tasks = 0;
    // For the cost of each finished task: what finished and dropped tasks cost, where all of it is known.
    let (mut spent, mut finished, mut dropped, mut left_out) = (0.0, 0usize, 0usize, 0usize);
    for p in parts {
        let own = p.cost();
        if !p.task.whole {
            earlier.plus(own);
            earlier_tasks += 1;
        } else {
            cost.plus(own);
        }
        if p.task.outcome == Outcome::Open || !p.task.role.is_task() {
            continue;
        }
        match own.usd {
            Some(usd) if p.task.whole && p.alone && own.unsaid == 0 => {
                spent += usd;
                if p.task.outcome == Outcome::Finished {
                    finished += 1;
                } else {
                    dropped += 1;
                }
            }
            _ => left_out += 1,
        }
    }
    let cut = parts
        .iter()
        .flat_map(|p| &p.turns)
        .filter(|t| !["done", "running"].contains(&t.state.as_str()))
        .count();
    json!({
        "tasks": tasks.len(),
        "finished": outcomes(Outcome::Finished),
        "dropped": outcomes(Outcome::Dropped),
        "open": outcomes(Outcome::Open),
        "sent_back": {
            "times": tasks.iter().map(|p| p.sent_back()).sum::<usize>(),
            "tasks": tasks.iter().filter(|p| p.sent_back() > 0).count(),
            "by_agent": marked(marks::RETURNED, Some(marks::BY_AGENT)),
            "by_person": marked(marks::RETURNED, Some(marks::BY_PERSON)),
            "by_workflow": marked(marks::RETURNED, Some(marks::BY_WORKFLOW)),
            "check": marked(marks::CHECK, None),
            "reopened": marked(marks::REOPENED, None),
        },
        "follow_ups": marked(marks::MESSAGE, None),
        "given": given(parts),
        "turns": cost.turns + earlier.turns,
        "turns_cut": cut,
        "cost": {
            "usd": cost.usd,
            "turns": cost.turns,
            "turns_without_cost": cost.unsaid,
            "each_finished": (finished > 0).then(|| spent / finished as f64),
            "each_finished_of": {"finished": finished, "dropped": dropped, "left_out": left_out},
            "not_kept": not_kept(parts),
            "earlier": (earlier_tasks > 0).then(|| json!({
                "usd": earlier.usd, "turns": earlier.turns, "turns_without_cost": earlier.unsaid, "tasks": earlier_tasks,
            })),
        },
        // What cannot happen in this work is not a number of it.
        "has_steps": tasks.iter().any(|p| p.task.steps),
        "has_check": tasks.iter().any(|p| p.task.checked || p.marks().any(|m| m.kind == marks::CHECK)),
    })
}

/// The short numbers of everyone an organization has work of, for a list: `subject` and what a line needs.
pub fn all(work: &Work, org: &str, by: By, since: i64) -> Vec<(Subject, Value)> {
    let mut found: BTreeMap<Subject, Vec<Part>> = BTreeMap::new();
    for task in &work.0 {
        let mut mine: BTreeMap<Subject, Vec<&Turn>> = BTreeMap::new();
        for t in task.turns.iter().filter(|t| t.org == org) {
            mine.entry(t.subject(by)).or_default().push(t);
        }
        for (subject, turns) in mine {
            let part = Part {
                task,
                turns,
                alone: true,
            };
            if part.last() >= since {
                found.entry(subject).or_default().push(part);
            }
        }
    }
    found
        .into_iter()
        .map(|(subject, parts)| {
            let n = numbers(&parts);
            let short = json!({
                "tasks": n["tasks"], "finished": n["finished"], "dropped": n["dropped"], "open": n["open"],
                // Tasks, as the numbers it stands beside: how often is in the whole record.
                "sent_back": n["sent_back"]["tasks"], "follow_ups": n["follow_ups"],
                "last_ts": parts.iter().map(Part::last).max(),
            });
            (subject, short)
        })
        .collect()
}

/// The whole record of one: its numbers, those of each program and model it ran as, and the tasks behind them.
pub fn record(work: &Work, org: &str, by: By, who: &Subject, since: i64) -> Value {
    let mut parts = parts(work, |t| t.org == org && t.subject(by) == *who, since);
    parts.sort_by_key(|p| std::cmp::Reverse((p.last(), p.task.id)));
    let models: BTreeSet<(String, String)> = parts
        .iter()
        .flat_map(|p| p.turns.iter().map(|t| (t.kind.clone(), t.model.clone())))
        .collect();
    let mut by_model: Vec<(i64, Value)> = models
        .into_iter()
        .map(|(kind, model)| {
            let of: Vec<Part> = parts
                .iter()
                .filter_map(|p| {
                    let turns: Vec<&Turn> = p
                        .turns
                        .iter()
                        .copied()
                        .filter(|t| t.kind == kind && t.model == model)
                        .collect();
                    (!turns.is_empty()).then_some(Part {
                        task: p.task,
                        alone: turns.len() == p.turns.len(),
                        turns,
                    })
                })
                .collect();
            let last = of.iter().map(Part::last).max().unwrap_or(0);
            let mixed = of
                .iter()
                .filter(|p| !p.alone && p.task.role.is_task())
                .count();
            (
                last,
                json!({"kind": kind, "model": model, "last_ts": last, "tasks_of_several": mixed, "numbers": numbers(&of)}),
            )
        })
        .collect();
    by_model.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
    let tasks: Vec<Value> = parts
        .iter()
        .filter(|p| p.task.role.is_task())
        .take(MOST_TASKS)
        .map(|p| {
            let cost = p.cost();
            json!({
                "id": p.task.id, "title": p.task.title, "project_id": p.task.project, "project": p.task.project_name,
                "outcome": p.task.outcome.word(), "last_ts": p.last(), "turns": p.turns.len(),
                "sent_back": p.sent_back(), "follow_ups": p.messages(),
                "cost_usd": cost.usd, "turns_without_cost": cost.unsaid, "cost_whole": p.task.whole,
            })
        })
        .collect();
    json!({
        "numbers": numbers(&parts),
        "by_model": by_model.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "tasks": tasks,
    })
}

/// When an agent's instructions, notes, model, login, tools or mode changed, newest first, with what changed; and the numbers of
/// all its work before and after the latest change. A task with turns on both sides says nothing of either: it is in
/// neither, and counted. So is one with a turn of which it is not known what file it ran with.
pub fn changes(
    c: &Connection,
    work: &Work,
    org: &str,
    id: &str,
    life: i64,
) -> Result<Value, String> {
    let all: Vec<Version> = versions(c, org, id)?
        .into_iter()
        .filter(|v| v.life == life && !v.ended())
        .collect();
    let mut changed: Vec<(&Version, Vec<Value>)> = all
        .windows(2)
        .map(|two| (&two[1], differences(&two[0], &two[1])))
        .filter(|(_, what)| !what.is_empty())
        .collect();
    changed.reverse();
    let around = changed.first().map(|(latest, _)| {
        // Its file changed only then: what ran before that ran with an earlier one.
        let side = |t: &Turn| {
            if t.started < latest.ts || (t.version != 0 && t.version < latest.id) {
                Some(false)
            } else {
                (t.version != 0).then_some(true)
            }
        };
        let who = Subject::Agent {
            id: id.into(),
            life,
        };
        let (mut before, mut after, mut both) = (Vec::new(), Vec::new(), 0);
        for p in parts(work, |t| t.org == org && t.subject(By::Agent) == who, 0) {
            let sides: Vec<Option<bool>> = p.turns.iter().map(|t| side(t)).collect();
            if sides.iter().all(|s| *s == Some(false)) {
                before.push(p);
            } else if sides.iter().all(|s| *s == Some(true)) {
                after.push(p);
            } else if p.task.role.is_task() {
                both += 1;
            }
        }
        json!({"ts": latest.ts, "before": numbers(&before), "after": numbers(&after), "tasks_on_both_sides": both})
    });
    Ok(json!({
        "dates": changed.iter().map(|(v, what)| json!({"ts": v.ts, "what": what})).collect::<Vec<_>>(),
        "latest": around,
    }))
}

/// What differs between two versions of a file, each by its word, with what it was and is where that is short.
fn differences(was: &Version, is: &Version) -> Vec<Value> {
    let read = |v: &Version| serde_json::from_str::<Value>(&v.said).unwrap_or_default();
    let (mut was, is) = (read(was), read(is));
    // A version whose file nobody saw says nothing to compare.
    if was["kind"].is_null() || is["kind"].is_null() {
        return Vec::new();
    }
    // One kept before the mode was looked at says nothing of it.
    if was["mode"].is_null() {
        was["mode"] = is["mode"].clone();
    }
    [
        "instructions",
        "notes",
        "skills",
        "kind",
        "account",
        "model",
        "effort",
        "mode",
        "tools",
    ]
    .into_iter()
    .filter(|k| was[*k] != is[*k])
    .map(|k| {
        if ["instructions", "notes", "skills"].contains(&k) {
            json!({"what": k})
        } else {
            json!({"what": k, "from": was[k], "to": is[k]})
        }
    })
    .collect()
}
