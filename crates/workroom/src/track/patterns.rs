//! What work that came back cost: counted by fixed rules, with no model, from `meter`, `work_marks`, `permissions`,
//! `checks` and the `workflow` events beside a return. Both `GET /api/track-record?by=pattern` and `workroom look-back`
//! call [`answer`]. Of the same turns it says what their agents waited for ([`super::waits`]).

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use super::count::{self, Mark, Turn};
use super::turn_times::{self, Down};
use super::{err, marks, waits};

pub const DEFAULT_DAYS: i64 = 14;
const MOST_EXAMPLES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pattern {
    Check,
    ReturnedByAgent,
    ReturnedByPerson,
}

impl Pattern {
    pub const ALL: [Pattern; 3] = [
        Pattern::Check,
        Pattern::ReturnedByAgent,
        Pattern::ReturnedByPerson,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Pattern::Check => "check",
            Pattern::ReturnedByAgent => "returned_by_agent",
            Pattern::ReturnedByPerson => "returned_by_person",
        }
    }
}

pub fn parse_days(word: &str) -> Result<i64, String> {
    word.parse()
        .ok()
        .filter(|d| (1..=36_500).contains(d))
        .ok_or_else(|| "days is a whole number of days, 1 or more".into())
}

#[derive(Default)]
struct Facts {
    still: HashMap<i64, Vec<(i64, i64)>>,
    prompt_event: HashMap<i64, i64>,
    passed_checks: HashMap<i64, Vec<(i64, i64)>>,
    outcome_from: HashMap<i64, String>,
}

impl Facts {
    /// The times a turn waited for a person's answer.
    fn still(&self, turn: i64) -> &[(i64, i64)] {
        self.still.get(&turn).map_or(&[][..], Vec::as_slice)
    }

    fn load(c: &Connection, since: i64, work: &count::Work) -> Result<Facts, String> {
        let only = |col: &str| {
            if since > 0 {
                format!("{col} IN (SELECT task_id FROM meter WHERE started_ts >= ?1)")
            } else {
                "?1 = ?1".into()
            }
        };
        let mut f = Facts::default();
        let mut st = c
            .prepare(&format!(
                "SELECT turn_id, asked_ts, answered_ts FROM permissions WHERE {}",
                only("task_id")
            ))
            .map_err(err)?;
        for row in st
            .query_map(params![since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(err)?
        {
            let (turn, a, b) = row.map_err(err)?;
            f.still.entry(turn).or_default().push((a, b));
        }
        let mut st = c
            .prepare(&format!(
                "SELECT json_extract(data, '$.turn'), MIN(id) FROM events \
                 WHERE kind = 'prompt' AND json_extract(data, '$.turn') > 0 AND {} \
                 GROUP BY json_extract(data, '$.turn')",
                only("task_id")
            ))
            .map_err(err)?;
        for row in st
            .query_map(params![since], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(err)?
        {
            let (turn, ev) = row.map_err(err)?;
            f.prompt_event.insert(turn, ev);
        }
        let mut st = c
            .prepare(&format!(
                "SELECT k.task_id, k.ended_ts, COALESCE((SELECT MIN(e.id) FROM events e \
                   WHERE e.task_id = k.task_id AND e.kind = 'check' AND json_extract(e.data, '$.check') = k.id \
                     AND json_extract(e.data, '$.state') = 'passed'), 0) \
                 FROM checks k WHERE k.state = 'passed' AND k.ended_ts > 0 AND {} ORDER BY k.task_id, k.ended_ts, k.id",
                only("k.task_id")
            ))
            .map_err(err)?;
        for row in st
            .query_map(params![since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(err)?
        {
            let (task, ended, ev) = row.map_err(err)?;
            f.passed_checks.entry(task).or_default().push((ended, ev));
        }
        // A return with `by = agent` can come from a check beside the reader, or a command on `turn_end`.
        let mut from_st = c
            .prepare_cached(
                "SELECT json_extract(data, '$.from') FROM events \
                 WHERE kind = 'workflow' AND task_id = ?1 AND id < ?2 \
                   AND id > COALESCE((SELECT MAX(id) FROM events WHERE kind = 'note' AND task_id = ?1 \
                     AND id < ?2 AND json_type(data, '$.moved') = 'object'), 0) \
                   AND json_extract(data, '$.action') = 'use_outcome' \
                   AND COALESCE(json_extract(data, '$.result'), 'followed') NOT IN ('waiting', 'stale', 'no outcome') \
                 ORDER BY id DESC LIMIT 1",
            )
            .map_err(err)?;
        for task in work.0.iter().filter(|t| t.role.is_task()) {
            for m in task
                .marks
                .iter()
                .filter(|m| m.kind == marks::RETURNED && m.by == marks::BY_AGENT)
            {
                if let Some(from) = from_st
                    .query_row(params![task.id, m.id], |r| r.get::<_, Option<String>>(0))
                    .optional()
                    .map_err(err)?
                    .flatten()
                {
                    f.outcome_from.insert(m.id, from);
                }
            }
        }
        Ok(f)
    }
}

fn classify(mark: &Mark, outcome_from: &HashMap<i64, String>) -> Option<Pattern> {
    match mark.kind.as_str() {
        marks::MESSAGE => None,
        marks::CHECK => Some(Pattern::Check),
        marks::REOPENED => Some(Pattern::ReturnedByPerson),
        marks::RETURNED => match mark.by.as_str() {
            marks::BY_PERSON => Some(Pattern::ReturnedByPerson),
            marks::BY_WORKFLOW => Some(Pattern::Check),
            marks::BY_AGENT
                if matches!(
                    outcome_from.get(&mark.id).map(String::as_str),
                    Some("check" | "command")
                ) =>
            {
                Some(Pattern::Check)
            }
            _ => Some(Pattern::ReturnedByAgent),
        },
        _ => None,
    }
}

fn began_after(turn: &Turn, turn_ev: Option<i64>, mark: &Mark) -> bool {
    match turn_ev {
        Some(ev) if mark.id > 0 && mark.kind == marks::MESSAGE => ev >= mark.id,
        Some(ev) if mark.id > 0 => ev > mark.id,
        _ => turn.started > mark.ts,
    }
}

fn passed_after(check: (i64, i64), mark: &Mark) -> bool {
    if check.1 > 0 && mark.id > 0 {
        check.1 > mark.id
    } else {
        check.0 > mark.ts
    }
}

fn passed_before_turn(check: (i64, i64), turn: &Turn, turn_ev: Option<i64>) -> bool {
    match turn_ev {
        Some(ev) if check.1 > 0 => check.1 < ev,
        _ => check.0 < turn.started,
    }
}

#[derive(Default)]
struct Totals {
    times: usize,
    turns: usize,
    seconds: i64,
    usd: Option<f64>,
    unsaid: usize,
    running: usize,
    by_task: BTreeMap<i64, (String, i64, i64)>,
}

impl Totals {
    fn add_turn(&mut self, secs: i64, turn: &Turn, whole: bool) {
        self.turns += 1;
        self.seconds += secs;
        if turn.state == "running" {
            self.running += 1;
        }
        match turn.cost {
            Some(usd) if whole => *self.usd.get_or_insert(0.0) += usd,
            None if turn.state != "running" => self.unsaid += 1,
            _ => {}
        }
    }
}

/// From when to when a turn went.
fn bounds(
    c: &Connection,
    task_id: i64,
    turn: &Turn,
    downs: &[Down],
    now: i64,
) -> Result<(i64, i64), String> {
    turn_times::turn_bounds(
        turn.started,
        turn.ended,
        turn.state == "running",
        now,
        downs,
        |start| turn_times::last_event_before(c, task_id, start),
    )
}

fn turn_seconds(
    c: &Connection,
    task_id: i64,
    turn: &Turn,
    facts: &Facts,
    downs: &[Down],
    now: i64,
) -> Result<i64, String> {
    let (from, to) = bounds(c, task_id, turn, downs, now)?;
    Ok(turn_times::working_seconds(from, to, facts.still(turn.id)))
}

/// Count what work that came back cost for one organization. `org_of` returns each task's current organization so a
/// task whose project moved elsewhere keeps its number alone.
pub fn answer(
    c: &Connection,
    org: &str,
    days: Option<i64>,
    now: i64,
    counting: bool,
    downs: &[Down],
    org_of: impl Fn(i64) -> Option<String>,
) -> Result<Value, String> {
    let since = days.map_or(0, |d| now - d * 86_400);
    let work = count::load(c, since)?;
    let facts = Facts::load(c, since, &work)?;
    let (mut of, mut without_all_costs, mut all) = (0usize, 0usize, Totals::default());
    let mut by_pattern: BTreeMap<Pattern, Totals> = Pattern::ALL
        .into_iter()
        .map(|p| (p, Totals::default()))
        .collect();
    let mut waits = waits::Waits::default();

    for task in work.0.iter().filter(|t| t.role.is_task()) {
        let turns: Vec<&Turn> = task.turns.iter().filter(|t| t.org == org).collect();
        if turns.is_empty() || turns.iter().map(|t| t.started).max().unwrap_or(0) < since {
            continue;
        }
        of += 1;
        without_all_costs += usize::from(!task.whole);
        for t in &turns {
            all.add_turn(
                turn_seconds(c, task.id, t, &facts, downs, now)?,
                t,
                task.whole,
            );
        }
        count_task(c, task, &turns, &facts, downs, now, &mut by_pattern)?;
        // All its turns, also those of another organization: a call belongs to the one it lies in.
        let all = task.turns.iter().map(|t| {
            let (from, to) = bounds(c, task.id, t, downs, now)?;
            Ok((t, from, to))
        });
        let all: Vec<_> = all.collect::<Result<_, String>>()?;
        waits.add_task(c, task, &all, org, |turn| facts.still(turn))?;
    }

    let mut patterns: Vec<(Pattern, Totals)> = by_pattern.into_iter().collect();
    patterns.sort_by_key(|(p, t)| (std::cmp::Reverse(t.seconds), *p));
    let patterns: Vec<Value> = patterns
        .into_iter()
        .map(|(pattern, t)| pattern_json(pattern, t, &all, of, org, &org_of))
        .collect();
    Ok(json!({
        "org": org, "days": days, "counting": counting, "tasks": of,
        "turns": all.turns, "seconds": all.seconds, "usd": all.usd,
        "turns_without_cost": all.unsaid, "tasks_without_all_costs": without_all_costs,
        "running_turns": all.running, "patterns": patterns,
        "waits": waits.told(all.seconds, org, &org_of),
    }))
}

fn count_task(
    c: &Connection,
    task: &count::Task,
    turns: &[&Turn],
    facts: &Facts,
    downs: &[Down],
    now: i64,
    by_pattern: &mut BTreeMap<Pattern, Totals>,
) -> Result<(), String> {
    // The first message right after `reopened` with no turn between them is the reopening message itself
    // (a prompt event or a separate comment note), not a new wish.
    let marks: Vec<&Mark> = task
        .marks
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            if m.kind != marks::MESSAGE {
                return true;
            }
            let Some(prev) = i.checked_sub(1).and_then(|j| task.marks.get(j)) else {
                return true;
            };
            if prev.kind != marks::REOPENED {
                return true;
            }
            turns.iter().any(|t| {
                let ev = facts.prompt_event.get(&t.id).copied();
                began_after(t, ev, prev) && !began_after(t, ev, m)
            })
        })
        .map(|(_, m)| m)
        .collect();
    let (mut starts, mut floor) = (Vec::with_capacity(marks.len()), 0);
    for m in &marks {
        let pos = turns[floor..]
            .iter()
            .position(|t| began_after(t, facts.prompt_event.get(&t.id).copied(), m))
            .map_or(turns.len(), |i| floor + i);
        starts.push(pos);
        floor = pos;
    }
    let passed = facts
        .passed_checks
        .get(&task.id)
        .map_or(&[][..], Vec::as_slice);
    for (i, mark) in marks.iter().enumerate() {
        let Some(pattern) = classify(mark, &facts.outcome_from) else {
            continue;
        };
        let (gap_start, gap_end) = (starts[i], starts.get(i + 1).copied().unwrap_or(turns.len()));
        // Adjacent marks of the same pattern with no turn begun between them are one time.
        if gap_start == gap_end
            && marks
                .get(i + 1)
                .is_some_and(|n| classify(n, &facts.outcome_from) == Some(pattern))
        {
            continue;
        }
        let tot = by_pattern.entry(pattern).or_default();
        tot.times += 1;
        tot.by_task
            .entry(task.id)
            .or_insert_with(|| (task.title.clone(), task.project, 0));
        let first_pass = (pattern == Pattern::Check)
            .then(|| passed.iter().copied().find(|&c| passed_after(c, mark)))
            .flatten();
        for t in &turns[gap_start..gap_end] {
            if first_pass
                .is_some_and(|ck| passed_before_turn(ck, t, facts.prompt_event.get(&t.id).copied()))
            {
                break;
            }
            let secs = turn_seconds(c, task.id, t, facts, downs, now)?;
            tot.add_turn(secs, t, task.whole);
            if let Some(entry) = tot.by_task.get_mut(&task.id) {
                entry.2 += secs;
            }
            if matches!(
                pattern,
                Pattern::ReturnedByAgent | Pattern::ReturnedByPerson
            ) && !mark.step.is_empty()
                && t.step == mark.step
                && t.state == "done"
            {
                break;
            }
        }
    }
    Ok(())
}

/// The costliest of some tasks (id: title, project, seconds); one that went to another organization by its number alone.
pub(super) fn examples(
    by_task: BTreeMap<i64, (String, i64, i64)>,
    org: &str,
    org_of: &impl Fn(i64) -> Option<String>,
) -> Vec<Value> {
    let mut ex: Vec<_> = by_task.into_iter().collect();
    ex.sort_by_key(|(id, (_, _, s))| (std::cmp::Reverse(*s), *id));
    ex.into_iter()
        .take(MOST_EXAMPLES)
        .map(|(id, (title, pid, _))| {
            if org_of(id).as_deref() == Some(org) {
                json!({"id": id, "title": title, "project_id": pid})
            } else {
                json!({"id": id, "title": "", "project_id": Value::Null, "elsewhere": true})
            }
        })
        .collect()
}

fn pattern_json(
    pattern: Pattern,
    t: Totals,
    all: &Totals,
    of: usize,
    org: &str,
    org_of: &impl Fn(i64) -> Option<String>,
) -> Value {
    let task_count = t.by_task.len();
    let examples = examples(t.by_task, org, org_of);
    let share_seconds = (all.seconds > 0).then(|| t.seconds as f64 / all.seconds as f64);
    let share_usd = match (t.usd, all.usd) {
        (Some(u), Some(total)) if total > 0.0 => Some(u / total),
        _ => None,
    };
    json!({
        "pattern": pattern.word(), "tasks": task_count, "of": of, "times": t.times,
        "turns": t.turns, "seconds": t.seconds, "usd": t.usd,
        "turns_without_cost": t.unsaid, "running_turns": t.running,
        "share_seconds": share_seconds, "share_usd": share_usd, "examples": examples,
    })
}

#[cfg(test)]
pub(super) use tests::Db;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    pub(crate) struct Db {
        pub c: Connection,
        turn: i64,
        pub ev: i64,
    }

    impl Db {
        pub fn new() -> Db {
            let c = Connection::open_in_memory().unwrap();
            c.execute_batch(db::SCHEMA).unwrap();
            db::migrate(&c).unwrap();
            db::tries::bring_up(&c).unwrap();
            c.execute_batch(
                "INSERT INTO folders (id, name, path, base_branch, check_command) VALUES (1, 'a', '/a', 'main', 'make check');
                 INSERT INTO projects (id, name, main_folder, created_ts, kind) VALUES (1, 'App', 1, 1, '');",
            ).unwrap();
            Db { c, turn: 0, ev: 0 }
        }
        pub fn task(&self, id: i64, title: &str) {
            self.c.execute(
                "INSERT INTO tasks (id, project_id, title, prompt, state, workflow, step, created_ts) VALUES (?1, 1, ?2, '', 'running', 'ship', 'build', 1)",
                params![id, title],
            ).unwrap();
            self.c.execute("INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (?1, ?1, 'maker', 'claude', 'idle', 1)", params![id]).unwrap();
        }
        pub fn turn(
            &mut self,
            task: i64,
            step: &str,
            state: &str,
            (s, e): (i64, i64),
            cost: Option<f64>,
            whole: i64,
        ) -> i64 {
            self.turn += 1;
            let id = self.turn;
            self.c.execute(
                "INSERT INTO meter (turn_id, started_ts, ended_ts, state, task_id, project_id, org, account, kind, workflow, step, cost_usd, agent, whole) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, 'default', 'a', 'claude', 'ship', ?6, ?7, 'b', ?8)",
                params![id, s, e, state, task, step, cost, whole],
            ).unwrap();
            self.c.execute(
                "INSERT INTO turns (id, session_id, prompt, state, started_ts, ended_ts) VALUES (?1, ?2, '', ?3, ?4, ?5)",
                params![id, task, state, s, e],
            ).unwrap();
            self.event(task, task, s, "prompt", &json!({"turn": id}));
            id
        }
        pub fn event(&mut self, task: i64, session: i64, ts: i64, kind: &str, data: &Value) {
            self.ev += 1;
            self.c.execute(
                "INSERT INTO events (id, ts, task_id, session_id, kind, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![self.ev, ts, task, session, kind, data.to_string()],
            ).unwrap();
        }
        fn mark(&mut self, task: i64, turn: i64, ts: i64, kind: &str, by: &str, step: &str) -> i64 {
            self.ev += 1;
            let id = self.ev;
            self.c.execute(
                "INSERT INTO work_marks (id, task_id, turn_id, ts, kind, by, step) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, task, turn, ts, kind, by, step],
            ).unwrap();
            id
        }
        fn workflow_from(&mut self, task: i64, ts: i64, from: &str) {
            self.ev += 1;
            self.c.execute(
                "INSERT INTO events (id, ts, task_id, session_id, kind, data) VALUES (?1, ?2, ?3, ?3, 'workflow', ?4)",
                params![self.ev, ts, task, json!({"action": "use_outcome", "result": "followed", "from": from}).to_string()],
            ).unwrap();
        }
        fn passed_check(&mut self, task: i64, ended_ts: i64) {
            self.ev += 1;
            let cid = self.ev;
            self.c.execute(
                "INSERT INTO checks (id, task_id, head, command, state, started_ts, ended_ts) VALUES (?1, ?2, 'h', 'cmd', 'passed', ?3, ?3)",
                params![cid, task, ended_ts],
            ).unwrap();
            self.c.execute(
                "INSERT INTO events (id, ts, task_id, session_id, kind, data) VALUES (?1, ?2, ?3, ?3, 'check', ?4)",
                params![self.ev, ended_ts, task, json!({"check": cid, "state": "passed"}).to_string()],
            ).unwrap();
        }
    }

    fn pat<'a>(ans: &'a Value, name: &str) -> &'a Value {
        ans["patterns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["pattern"] == name)
            .unwrap()
    }

    #[test]
    fn counts_agent_return_check_beside_and_stops_at_pass_or_message() {
        let mut d = Db::new();
        // Task 1: build, read (returns), build (waits 20s), read (stopped: ends nothing), read (done: ends it), notes.
        d.task(1, "One");
        let b1 = d.turn(1, "build", "done", (100, 110), Some(1.0), 1);
        d.turn(1, "review", "done", (110, 120), Some(0.5), 1);
        d.mark(1, b1, 120, marks::RETURNED, marks::BY_AGENT, "review");
        let b2 = d.turn(1, "build", "done", (120, 170), Some(2.0), 1);
        d.c.execute("INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts, answered_ts) VALUES (1, 1, ?1, 'r', 't', '', 'allow', 130, 150)", params![b2]).unwrap();
        d.turn(1, "review", "stopped", (170, 180), Some(0.25), 1);
        d.turn(1, "review", "done", (180, 190), None, 1);
        d.turn(1, "notes", "done", (190, 200), Some(0.5), 1);

        // Task 2: check fails (two check marks merged -> 1 time), repair, check passes, later combine turn excluded.
        d.task(2, "Two");
        let t2 = d.turn(2, "build", "done", (100, 120), Some(1.0), 1);
        d.mark(2, t2, 120, marks::CHECK, marks::BY_WORKFLOW, "");
        d.workflow_from(2, 120, "check");
        d.mark(2, t2, 120, marks::RETURNED, marks::BY_AGENT, "review");
        d.turn(2, "build", "done", (120, 160), Some(3.0), 1);
        d.passed_check(2, 160);
        d.turn(2, "build", "done", (170, 200), Some(1.0), 1);

        // Task 3: check + agent return with no turn between (later gets the turn); message stops person return; running turn.
        d.task(3, "Three");
        let t3 = d.turn(3, "build", "done", (100, 110), Some(1.0), 0); // not whole: dollars left out
        d.mark(3, t3, 110, marks::CHECK, marks::BY_WORKFLOW, "");
        d.mark(3, t3, 110, marks::RETURNED, marks::BY_PERSON, "accept");
        d.turn(3, "build", "done", (110, 115), Some(5.0), 0);
        d.mark(3, t3, 115, marks::MESSAGE, marks::BY_PERSON, "");
        d.turn(3, "build", "running", (120, 0), None, 0);

        // Task 4: mark with no turn after it; plus an unkept attempt and a trial that must not count.
        d.task(4, "Four");
        let t4 = d.turn(4, "build", "done", (100, 110), None, 1);
        d.mark(4, t4, 110, marks::REOPENED, marks::BY_PERSON, "");
        d.task(5, "Trial");
        d.turn(5, "build", "done", (100, 150), Some(9.0), 1);
        let call = json!({"id": 1, "name": "Bash", "input": {"command": "make"}});
        d.event(5, 5, 110, "tool", &call);
        d.c.execute_batch(
            "INSERT INTO tries (id, project_id, title, state, created_ts) VALUES (1, 1, 't', 'open', 1);
             INSERT INTO trials (try_id, suggestion, org, agent, agent_name, kind, action, note, was, text, from_task) VALUES (1, 1, 'default', 'b', 'B', 'note', 'add', 'n', '', 't', 1);
             INSERT INTO attempts (task_id, try_id, place) VALUES (5, 1, 1);",
        )
        .unwrap();

        let ans = answer(&d.c, "default", Some(14), 250, false, &[], |id| {
            Some(if id == 2 { "other" } else { "default" }.into())
        })
        .unwrap();
        assert_eq!(ans["tasks"], 4);
        assert_eq!(ans["tasks_without_all_costs"], 1);
        assert_eq!(ans["running_turns"], 1);
        // Of the tasks that count, every turn is known, and no tool ran.
        let none = json!({"seconds": 0, "share_seconds": 0.0, "turns_not_known": 0, "kinds": []});
        assert_eq!(ans["waits"], none);
        assert_eq!(ans["patterns"][0]["pattern"], "returned_by_agent"); // 50s > 40s > 5s
        let ag = pat(&ans, "returned_by_agent");
        assert_eq!(
            (
                ag["tasks"].as_u64(),
                ag["times"].as_u64(),
                ag["turns"].as_u64(),
                ag["seconds"].as_i64(),
                ag["usd"].as_f64(),
                ag["turns_without_cost"].as_u64()
            ),
            (Some(1), Some(1), Some(3), Some(50), Some(2.25), Some(1))
        );
        let ck = pat(&ans, "check");
        assert_eq!(
            (
                ck["tasks"].as_u64(),
                ck["times"].as_u64(),
                ck["turns"].as_u64(),
                ck["seconds"].as_i64(),
                ck["usd"].as_f64()
            ),
            (Some(2), Some(2), Some(1), Some(40), Some(3.0))
        );
        assert_eq!(
            ck["examples"][0],
            json!({"id": 2, "title": "", "project_id": Value::Null, "elsewhere": true})
        );
        let pe = pat(&ans, "returned_by_person");
        assert_eq!(
            (
                pe["tasks"].as_u64(),
                pe["times"].as_u64(),
                pe["turns"].as_u64(),
                pe["seconds"].as_i64(),
                pe["usd"].is_null()
            ),
            (Some(2), Some(2), Some(1), Some(5), true)
        );
    }

    #[test]
    fn message_prompt_stops_check_reopen_keeps_own_turn_cut_stops_and_unsaid_counts_without_whole()
    {
        let mut d = Db::new();
        // Task 1: failed check, then person's message shares the prompt event of turn 2 -> turn 2 is NOT under check.
        d.task(1, "Msg");
        let t1 = d.turn(1, "build", "done", (100, 110), Some(1.0), 1);
        d.mark(1, t1, 110, marks::CHECK, marks::BY_WORKFLOW, "");
        d.turn(1, "build", "done", (120, 150), None, 0); // !whole and no cost -> still in turns_without_cost
        let t2_ev = d.ev;
        d.c.execute(
            "INSERT INTO work_marks (id, task_id, turn_id, ts, kind, by, step) VALUES (?1, 1, ?2, 120, 'message', 'person', '')",
            params![t2_ev, t1],
        )
        .unwrap();

        // Task 2: reopened note, then reopening prompt shares turn 4's prompt event -> turn 4 IS counted under returned_by_person.
        // Then a second message sharing turn 5's prompt event stops it -> turn 5 is NOT counted.
        d.task(2, "Reopen");
        let t3 = d.turn(2, "build", "done", (100, 110), Some(1.0), 1);
        d.mark(2, t3, 120, marks::REOPENED, marks::BY_PERSON, "");
        let t4 = d.turn(2, "build", "done", (120, 140), Some(2.0), 1);
        let t4_ev = d.ev;
        d.c.execute(
            "INSERT INTO work_marks (id, task_id, turn_id, ts, kind, by, step) VALUES (?1, 2, ?2, 120, 'message', 'person', '')",
            params![t4_ev, t3],
        )
        .unwrap();
        d.turn(2, "build", "done", (150, 180), Some(3.0), 1);
        let t5_ev = d.ev;
        d.c.execute(
            "INSERT INTO work_marks (id, task_id, turn_id, ts, kind, by, step) VALUES (?1, 2, ?2, 150, 'message', 'person', '')",
            params![t5_ev, t4],
        )
        .unwrap();

        // Task 3: turn cut by a stop (started 100, stopped 130, restarted 500 -> meter ended_ts 500). Only 30 s counts.
        d.task(3, "Cut");
        let t6 = d.turn(3, "build", "done", (80, 90), Some(1.0), 1);
        d.mark(3, t6, 90, marks::CHECK, marks::BY_WORKFLOW, "");
        d.turn(3, "build", "interrupted", (100, 500), Some(1.0), 1);
        // Task 4: reopened, then a separate comment message mark (own event id, not the turn's prompt event),
        // then the step's turn starts later, then a second message stops it.
        d.task(4, "ReopenComment");
        let t7 = d.turn(4, "build", "done", (80, 90), Some(1.0), 1);
        d.mark(4, t7, 95, marks::REOPENED, marks::BY_PERSON, "");
        d.mark(4, t7, 96, marks::MESSAGE, marks::BY_PERSON, "");
        let t8 = d.turn(4, "build", "done", (100, 125), Some(1.5), 1);
        d.mark(4, t8, 130, marks::MESSAGE, marks::BY_PERSON, "");
        d.turn(4, "build", "done", (130, 160), Some(4.0), 1);

        let downs = [Down {
            stop: 130,
            start: 500,
        }];
        let ans = answer(&d.c, "default", Some(14), 600, false, &downs, |_| {
            Some("default".into())
        })
        .unwrap();
        assert_eq!(ans["turns_without_cost"], 1);
        let ck = pat(&ans, "check");
        assert_eq!(
            (ck["turns"].as_u64(), ck["seconds"].as_i64()),
            (Some(1), Some(30))
        );
        let pe = pat(&ans, "returned_by_person");
        assert_eq!(
            (
                pe["tasks"].as_u64(),
                pe["turns"].as_u64(),
                pe["seconds"].as_i64(),
                pe["usd"].as_f64()
            ),
            (Some(2), Some(2), Some(45), Some(3.5))
        );
    }
}
