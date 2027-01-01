//! Where a task's time and money went (`GET /api/tasks/N/times`, `workroom task times`): one list from the moment the
//! task was made until now, or until it ended. It only reads.
//!
//! **Every moment is in exactly one line** ([`lay`]), so the lines add up to the whole. A turn that works comes first,
//! then a check that runs, then what the task waited for; what ran at the same time is said in the line (`beside`) and
//! its time counts once. A turn that stood still for an answer, or that something else came between, is several lines:
//! all but its last say `goes_on`, and the last has what it cost.
//!
//! **A reason is never guessed.** It comes from two places: the requests a turn stood still for (`permissions`), and the
//! record, read as it was written ([`waits_said`]): an entry that begins a wait gives the reason, and any other entry
//! about the task takes it away again, unless it is known to leave the wait as it is. What is left is "not known".
//!
//! In this order: [`run_of`] and [`lay`] turn what is kept into stretches, [`waits_said`] names the reason for a wait,
//! [`told`] and [`costs`] add up. The words a person reads are the command's.
//!
//! The rows of a turn or check that Workroom's end cut say nothing of when that was, or only when the next start found
//! them. The record's restarts say it ([`Down`]); after an end nobody asked for, the last event of the task's before it.
//!
//! Area: Views.

use super::*;
use crate::track::calls::Turn;
use crate::track::turn_times::{self, Down};

/// How many reasons for waiting the sums name.
const NAMED: usize = 3;

/// What a stretch in which nothing of the task ran waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Unknown,
    Start,
    Answer,
    Choice,
    Finish,
    TurnLine,
    CheckLine,
    FinishLine,
    /// Its Finish did not go in: whoever takes the task up again.
    FinishLeft,
    Online,
    Restart,
    Rest,
    Pause,
    Server,
}

impl Why {
    /// Its word in the answer, null for not known. What a person reads for it is the command's (`task_cli/said.rs`).
    fn word(self) -> Option<&'static str> {
        Some(match self {
            Why::Unknown => return None,
            Why::Start => "start",
            Why::Answer => "answer",
            Why::Choice => "choice",
            Why::Finish => "finish",
            Why::TurnLine => "turn_line",
            Why::CheckLine => "check_line",
            Why::FinishLine => "finish_line",
            Why::FinishLeft => "finish_left",
            Why::Online => "online",
            Why::Restart => "restart",
            Why::Rest => "rest",
            Why::Pause => "pause",
            Why::Server => "server",
        })
    }

    /// Whether the task still waits for this after an entry that begins no wait itself. The record says each end of
    /// `Start`, `FinishLine`, `Online` and `Finish`, so no other entry ends them.
    fn outlasts(self, action: &str) -> bool {
        let ends = [
            "task.start",
            "task.merge",
            "task.pull_request_ended",
            "task.pull_request_back",
            "finish.line.out",
            "finish.line.left",
            "finish.line.combines",
            "finish.line.combined",
            "turn.line.out",
        ];
        // How a turn is got ready and its work brought back, and what goes on beside a wait. Not `session.stop`: a person
        // who stops a task ends what it waited for.
        let beside = [
            "turn.",
            "check.",
            "agent.",
            "work.",
            "session.sandbox",
            "session.git_view",
            "prompt.queue",
            "task.base_",
            // Workroom's housekeeping of the task, as `work.cleared` above.
            "builds.cleared",
            "session.settings_",
            "permission.rule_dropped",
        ];
        // What ends the wait for a Finish, or after one that did not go in, besides `ends`: a message, another move, the
        // task's end. A turn ends any. A check does not: its time is its own, and after it the task waits on, unless
        // what it found leads it away.
        let ends_finish = [
            "prompt.",
            "task.comment",
            "task.move",
            "task.done",
            "task.discard",
        ];
        let begins = |list: &[&str]| list.iter().any(|b| action.starts_with(b));
        !ends.contains(&action)
            && match self {
                Why::Start | Why::FinishLine | Why::Online => true,
                Why::Finish | Why::FinishLeft => !begins(&ends_finish),
                _ => begins(&beside),
            }
    }
}

/// A turn or a check: from when to when, and the times it stood still meanwhile ([`Run::why`]). `said` is what is told of it.
struct Run {
    turn: bool,
    from: i64,
    to: i64,
    still: Vec<(i64, i64)>,
    said: Value,
}

impl Run {
    fn is_on(&self, at: i64) -> bool {
        self.from <= at && at < self.to
    }

    fn works(&self, at: i64) -> bool {
        self.is_on(at) && !self.still.iter().any(|(a, b)| *a <= at && at < *b)
    }

    fn why(&self) -> Why {
        if self.turn {
            Why::Answer
        } else {
            Why::CheckLine
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Run(usize),
    Wait(Why),
}

#[derive(Debug, PartialEq)]
struct Line {
    what: What,
    from: i64,
    to: i64,
    beside: Vec<usize>,
    /// How many seconds of a turn's line a check ran beside it.
    checked: i64,
}

pub(super) fn int(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or(0)
}

/// Workroom is back after a restart; `stop` is the place in `said` of what the task waited for then. That wait went on as
/// one, unless the restart `cut` a turn or a check of the task, or something ended the wait before the start: the restart
/// is the reason from the stop until then.
fn back(said: &mut Vec<(i64, Why)>, stop: usize, cut: bool) {
    let (at, was) = said[stop];
    let ended = said[stop..].iter().position(|s| s.1 != was);
    if cut {
        said.truncate(stop);
        said.push((at, Why::Restart));
    } else if let Some(ended) = ended {
        said.splice(stop..stop + ended, [(at, Why::Restart)]);
    }
}

/// What a task waits for once its work left the line to finish: sent back (`finish.line.left`), or taken out by hand.
/// `ready`: the step it stands in is of the kind `done`, and it is not finished.
fn out_of_line(entry: (&str, &Value), now: Why, ready: bool) -> Why {
    match (entry.0 == "finish.line.left", now) {
        // The turn that is to take it up stands in the line already, or waits for its agent, account or server.
        (true, Why::TurnLine | Why::Rest | Why::Pause | Why::Server) => now,
        (true, _) => Why::FinishLeft,
        // A message that took it out was written before this entry, and goes to its agent.
        _ if ready && entry.1["why"] != finish_line::WROTE_TO_IT => Why::Finish,
        _ => Why::Unknown,
    }
}

/// What a turn in the line waits for, as its entry `turn.line` says it.
fn line_why(detail: &Value) -> Why {
    match detail["for"].as_str() {
        Some("limit") => Why::Rest,
        Some("account" | "turns" | "memory") => Why::TurnLine,
        Some("paused") => Why::Pause,
        Some("server") => Why::Server,
        _ => Why::Unknown,
    }
}

/// Whether an entry says that the work was sent online, and so the task waits for its pull request to be merged there
/// until an end of it or a turn: `task.pull_request`, or GitHub told to merge it by itself again (`task.pull_request_again`).
fn online(action: &str) -> bool {
    matches!(action, "task.pull_request" | "task.pull_request_again")
}

/// What `task.pull_request_held` says of the wait: GitHub does not merge it by itself any more. Only the wait online ends
/// there, and it ends into what is left of the work: its Finish where the task stands in a step of the kind `done` and is
/// not finished, else nothing known. Every other wait goes on as it was.
fn held_why(now: Why, ready: bool, closed: bool) -> Why {
    match now {
        Why::Online if ready && !closed => Why::Finish,
        Why::Online => Why::Unknown,
        _ => now,
    }
}

/// What a step's start that went into the line waits for, where `entry` is the step's own entry for it: what the line
/// wrote right before it in the record. None where it wrote nothing for this start, or the turn has begun since.
fn step_in_line(entries: &[Value], entry: Option<&Value>, turns: &[i64]) -> Option<Why> {
    let step = entry.filter(|e| {
        e["action"] == "workflow.action" && e["detail"]["turn"] == turn_line::IN_LINE
    })?;
    // By its place: in one second, `in_order` puts the move to the step between the two.
    let at = entries.iter().position(|e| std::ptr::eq(e, step))?;
    let line = entries[..at].last().filter(|l| {
        l["action"] == "turn.line" && l["detail"]["session"] == step["detail"]["session"]
    })?;
    let why = line_why(&line["detail"]);
    // No turn ends the wait for a reset in its second (`in_order`), only one after it.
    let from = int(line, "ts") + i64::from(why == Why::Rest);
    let since = from..=int(step, "ts");
    (!turns.iter().any(|t| since.contains(t))).then_some(why)
}

/// Whether an entry says that a Finish did not go in while a turn had the task already: the agent gets what a check
/// found at once, and the line sees it some seconds later. Nobody is waited for to take it up then.
fn taken_up(entry: &Value, runs: &[Run]) -> bool {
    let ts = int(entry, "ts");
    let on = |r: &Run| r.turn && (r.from == ts || r.is_on(ts));
    entry["action"] == "finish.line.left" && runs.iter().any(on)
}

/// The entries and the beginnings of turns in the order they came, each with its second.
fn in_order<'a>(entries: &'a [Value], turns: &[i64]) -> Vec<(i64, u8, Option<&'a Value>)> {
    // The record counts in seconds. Of what stands in the second a turn began in, these come before it.
    // Not a wait for a reset: no turn ends it in its second, and the move that led to it stands in that too.
    let first = |e: &Value| {
        let a = e["action"].as_str().unwrap_or("");
        a.starts_with("workroom.")
            || ["turn.line", "task.start", "agent.resume"].contains(&a)
                && e["detail"]["for"] != "limit"
    };
    let mut all: Vec<(i64, u8, Option<&Value>)> = entries
        .iter()
        .map(|e| (int(e, "ts"), if first(e) { 0 } else { 2 }, Some(e)))
        .chain(turns.iter().map(|t| (*t, 1, None)))
        .collect();
    all.sort_by_key(|(ts, rank, _)| (*ts, *rank));
    all
}

/// What the task waited for from when on, as the record's `entries` say it, oldest first. `turns`: when each began, which
/// ends any wait. `cut`: the starts of Workroom before which a turn of the task was cut, and `cut_checks` a check.
fn waits_said(
    task: i64,
    entries: &[Value],
    turns: &[i64],
    cut: &[i64],
    cut_checks: &[i64],
) -> Vec<(i64, Why)> {
    let (mut now, mut before, mut rest_over) = (Why::Start, None, i64::MAX);
    let mut said = vec![(i64::MIN, now)];
    // Whether it is finished already, and whether the step it stands in is of the kind `done`.
    let (mut closed, mut ready) = (false, false);
    // Whether a turn that the workflow was to start is held back for a restart that waits.
    let mut held = false;
    for (ts, _, entry) in in_order(entries, turns) {
        // Not while Workroom is off: only an entry ends a wait there.
        if now == Why::Rest && ts > rest_over && before.is_none() {
            now = Why::Unknown;
            said.push((rest_over, now));
        }
        let action = entry.map_or("", |e| e["action"].as_str().unwrap_or(""));
        let detail = entry.map_or(&Value::Null, |e| &e["detail"]);
        let names = |key: &str| {
            let of = detail[key].as_array();
            of.is_some_and(|l| l.contains(&json!(task)))
        };
        closed = match action {
            "task.merge" | "task.done" | "task.discard" => true,
            "task.reopen" => false,
            // Reopened by a message whose turn changed nothing: finished still, with no other entry that says so.
            "task.move" if detail["by"] == "unchanged" => true,
            _ => closed,
        };
        if action == "task.move" {
            ready = detail["category"] == "done";
        }
        // Its entry has that in place of the turn's number: the times alone do not say that anything was to begin.
        let holds =
            action == "workflow.action" && detail["turn"] == restart::HELD && !now.outlasts(action);
        let in_line = step_in_line(entries, entry, turns);
        now = match action {
            "" => Why::Unknown,
            _ if holds => Why::Restart,
            "workroom.restart_off" if !held => now,
            // What the task waits for goes on: whether the restart was a reason is known at the start after it.
            "workroom.restart" => {
                before = Some(said.len());
                now
            }
            "workroom.start" => {
                let cut_turn = cut.contains(&ts);
                if let Some(stop) = before.take() {
                    back(&mut said, stop, cut_turn || cut_checks.contains(&ts));
                }
                match (held, cut_turn) {
                    (true, _) => Why::Unknown,
                    // Its own entry (`workroom.recover`) then says whether it goes on.
                    (_, true) => Why::Restart,
                    _ => now,
                }
            }
            "workroom.recover" if detail["starts_again"] == true => Why::Restart,
            "turn.line" if detail["for"] == "limit" => {
                rest_over = int(detail, "at") + rest::WORTH_SAYING_SECS;
                Why::Rest
            }
            "turn.line" => line_why(detail),
            "finish.line" => Why::FinishLine,
            "finish.line.combined" if detail["goes_in"] == true => Why::FinishLine,
            "finish.line.left" | "finish.line.out" => {
                out_of_line((action, detail), now, ready && !closed)
            }
            _ if online(action) => Why::Online,
            "task.pull_request_held" => held_why(now, ready, closed),
            "account.rest" if detail["starts_again"] == true => {
                rest_over = int(detail, "until") + rest::AFTER_RESET_SECS + rest::WORTH_SAYING_SECS;
                Why::Rest
            }
            _ if in_line.is_some() => in_line.unwrap_or(now),
            "workflow.flag" => Why::Choice,
            "workflow.action"
                if detail["action"] == "wait_for_person" && detail["result"] == "waiting" =>
            {
                Why::Choice
            }
            // Ready to finish; not one that never started, or whose Finish was made already.
            "task.move"
                if detail["category"] == "done"
                    && !closed
                    && !matches!(now, Why::Start | Why::FinishLine | Why::Online) =>
            {
                Why::Finish
            }
            "agent.pause" if names("stopped") => Why::Pause,
            "agent.resume" if names("went_on") || names("waited") => Why::Unknown,
            "agent.pause" | "agent.resume" => now,
            other if now.outlasts(other) => now,
            _ => Why::Unknown,
        };
        held = holds || held && now == Why::Restart;
        said.push((ts, now));
    }
    if now == Why::Rest {
        said.push((rest_over, Why::Unknown));
    }
    said
}

/// The lines from `from` to `to`: each moment in one of them, and each run in at least one, also one of no length.
fn lay(runs: &[Run], waits: &[(i64, Why)], from: i64, to: i64) -> Vec<Line> {
    let edges = runs.iter().flat_map(|r| {
        let still = r.still.iter().flat_map(|(a, b)| [*a, *b]);
        [r.from, r.to].into_iter().chain(still)
    });
    let mut at: Vec<i64> = edges.chain(waits.iter().map(|w| w.0)).collect();
    at.extend([from, to]);
    at.retain(|t| (from..=to).contains(t));
    at.sort_unstable();
    at.dedup();
    let mut lines: Vec<Line> = Vec::new();
    for w in at.windows(2) {
        let mut on: Vec<usize> = (0..runs.len()).filter(|i| runs[*i].works(w[0])).collect();
        on.sort_by_key(|i| (!runs[*i].turn, runs[*i].from));
        let still = || {
            let mut still = runs.iter().filter(|r| r.is_on(w[0]));
            let first = still.clone().find(|r| r.turn).or_else(|| still.next());
            first.map(Run::why)
        };
        let recorded = || waits.iter().rev().find(|s| s.0 <= w[0]).map(|s| s.1);
        let what = match on.first() {
            Some(i) => What::Run(*i),
            None => What::Wait(still().or_else(recorded).unwrap_or(Why::Unknown)),
        };
        let beside = on.get(1..).unwrap_or(&[]);
        let with_turn = on.first().is_some_and(|i| runs[*i].turn);
        let check = with_turn && beside.iter().any(|i| !runs[*i].turn);
        let checked = if check { w[1] - w[0] } else { 0 };
        match lines.last_mut().filter(|l| l.what == what) {
            Some(line) => {
                line.to = w[1];
                line.checked += checked;
                for i in beside {
                    if !line.beside.contains(i) {
                        line.beside.push(*i);
                    }
                }
            }
            None => lines.push(Line {
                what,
                from: w[0],
                to: w[1],
                beside: beside.to_vec(),
                checked,
            }),
        }
    }
    for (i, run) in runs.iter().enumerate() {
        if !lines
            .iter()
            .any(|l| l.what == What::Run(i) || l.beside.contains(&i))
        {
            // Where it began: one that asked at once stands before its wait.
            let place = lines.iter().position(|l| l.from >= run.from);
            let line = Line {
                what: What::Run(i),
                from: run.from,
                to: run.from,
                beside: Vec::new(),
                checked: 0,
            };
            lines.insert(place.unwrap_or(lines.len()), line);
        }
    }
    lines
}

/// The tokens of a turn by their kind: what it read new (also what of that went into the cache), what it read again from
/// the cache, what it wrote.
const KINDS: [&str; 3] = ["new_tokens", "cached_tokens", "written_tokens"];

/// What a turn used.
const USED: [&str; 6] = [
    "cost_usd", "no_cost", "tokens", KINDS[0], KINDS[1], KINDS[2],
];

fn leave_out(said: &mut Value, keys: &[&str]) {
    for key in keys {
        if said.get(key).is_some() {
            said[key] = Value::Null;
        }
    }
}

/// The lines as they are told, and their sums. `open`: the task goes on, and its last line with it.
fn told(runs: &[Run], lines: &[Line], open: bool) -> (Vec<Value>, Value) {
    let (mut worked, mut checked) = (0, 0);
    let mut waited: Vec<(Why, i64)> = Vec::new();
    let mut out = Vec::new();
    // Whether a check is named again after the line `n`, in a line of its own or beside a turn.
    let named_later = |n: usize, i: usize| {
        let mut later = lines[n + 1..].iter();
        !runs[i].turn && later.any(|l| l.what == What::Run(i) || l.beside.contains(&i))
    };
    for (n, line) in lines.iter().enumerate() {
        let secs = line.to - line.from;
        let mut one = match line.what {
            What::Run(i) => {
                *(if runs[i].turn {
                    &mut worked
                } else {
                    &mut checked
                }) += secs;
                let mut one = runs[i].said.clone();
                if named_later(n, i) || lines[n + 1..].iter().any(|l| l.what == line.what) {
                    one["goes_on"] = json!(true);
                    leave_out(&mut one, &USED);
                }
                one
            }
            What::Wait(why) => {
                match waited.iter_mut().find(|w| w.0 == why) {
                    Some(w) => w.1 += secs,
                    None => waited.push((why, secs)),
                }
                json!({"what": "wait", "for": why.word()})
            }
        };
        one["from"] = json!(line.from);
        one["to"] = json!(line.to);
        one["seconds"] = json!(secs);
        one["open"] = json!(open && n + 1 == lines.len());
        // One that has a line of its own has what it used there.
        let beside = line.beside.iter().map(|i| {
            let mut other = runs[*i].said.clone();
            if lines.iter().any(|l| l.what == What::Run(*i)) {
                leave_out(&mut other, &USED);
            }
            if named_later(n, *i) {
                other["goes_on"] = json!(true);
            }
            other
        });
        one["beside"] = json!(beside.collect::<Vec<_>>());
        out.push(one);
    }
    waited.sort_by_key(|w| std::cmp::Reverse(w.1));
    let all: i64 = waited.iter().map(|w| w.1).sum();
    let named = waited
        .iter()
        .take(NAMED)
        .map(|(why, secs)| json!({"for": why.word(), "seconds": secs}));
    let beside: i64 = lines.iter().map(|l| l.checked).sum();
    let sums = json!({"agents_seconds": worked, "checks_seconds": checked, "checks_beside_seconds": beside, "waited_seconds": all,
        "waited_for": named.collect::<Vec<_>>(), "all_seconds": worked + checked + all});
    (out, sums)
}

/// What the turns cost together, as the task's page has it: null where no program said a cost, or none has yet, and how
/// many ended without one.
fn costs(turns: &[Value]) -> Value {
    let known: Vec<f64> = turns
        .iter()
        .filter_map(|t| t["cost_usd"].as_f64())
        .collect();
    let missing = |t: &&Value| t["cost_usd"].is_null() && t["state"] != "running";
    let without = turns.iter().filter(missing).count();
    let mut why: Vec<&str> = turns.iter().filter_map(|t| t["no_cost"].as_str()).collect();
    why.retain(|w| !w.is_empty());
    why.sort_unstable();
    why.dedup();
    // Not `sum()`: of nothing at all that is -0.0.
    let sum = known.iter().fold(0.0, |a, b| a + b);
    let said = sum > 0.0 || (without == 0 && known.is_empty() == turns.is_empty());
    json!({"cost_usd": said.then_some(sum), "turns_without_cost": without, "no_cost": why.join("; ")})
}

/// The [`costs`] of the turns and of the searches that accounts made for the task (`budgets::searches_of`).
fn with_searches(turns: &[Value], searches: &[Value]) -> Value {
    let mut cost = costs(&[turns, searches].concat());
    cost["turns_without_cost"] = costs(turns)["turns_without_cost"].take();
    cost["searches_without_cost"] = costs(searches)["turns_without_cost"].take();
    cost
}

fn cut_by(row: &Value, downs: &[Down]) -> Option<Down> {
    turn_times::cut_by(int(row, "started_ts"), int(row, "ended_ts"), downs)
}

/// The turn or check of a row: until `now` while it runs, and no longer than until the end of Workroom that cut it.
/// `still` are the times it stood still, one that is not over with an end of 0.
fn run_of(row: &Value, still: Vec<(i64, i64)>, said: Value, downs: &[Down], now: i64) -> Run {
    let (from, to) = turn_times::turn_bounds(
        int(row, "started_ts"),
        int(row, "ended_ts"),
        row["state"] == "running",
        now,
        downs,
        |_| Ok(0),
    )
    .unwrap_or((
        int(row, "started_ts").min(now),
        int(row, "started_ts").min(now),
    ));
    Run {
        turn: said["what"] == "turn",
        from,
        to,
        still: turn_times::clip_still(to, &still),
        said,
    }
}

/// What a line of the record holds one of, if it can bear on the task's times ([`Engine::record_marked`]): the task as
/// its subject, with both quotes, so that task 1 is not task 12; or an action of Workroom's own or of a named agent's.
fn marks(task_id: i64) -> [String; 3] {
    let subject = format!("\"{}\"", subject(task_id));
    [subject, "\"workroom.".into(), "\"agent.".into()]
}

impl Engine {
    /// `GET /api/tasks/N/times`: the lines, oldest first, and the sums. Of an attempt whose doer is hidden, neither who
    /// did a turn nor what it used is in it.
    pub fn task_times(&self, task_id: i64) -> R<Value> {
        self.times_marked(task_id, &marks(task_id))
    }

    /// [`Engine::task_times`], from the lines of the record that hold one of `marks`.
    fn times_marked(&self, task_id: i64, marks: &[String]) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let (turns, asked, checks, over) = self.db(|c| {
            Ok((
                db::unknown_costs(db::rows(
                    c,
                    "SELECT t.id, t.session_id, t.state, t.started_ts, t.ended_ts, t.cost_usd, t.no_cost, m.workflow, m.step, m.account, \
                       CASE WHEN COALESCE(m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens) IS NOT NULL \
                         THEN COALESCE(m.input_tokens, 0) + COALESCE(m.output_tokens, 0) + COALESCE(m.cache_read_tokens, 0) \
                           + COALESCE(m.cache_write_tokens, 0) END AS tokens, \
                       COALESCE(m.input_tokens + COALESCE(m.cache_write_tokens, 0), m.cache_write_tokens) AS new_tokens, \
                       m.cache_read_tokens AS cached_tokens, m.output_tokens AS written_tokens, \
                       (SELECT json_extract(e.data, '$.agent') FROM events e WHERE e.task_id = ?1 AND e.kind = 'prompt' \
                         AND json_extract(e.data, '$.turn') = t.id LIMIT 1) AS agent \
                     FROM turns t JOIN sessions s ON s.id = t.session_id LEFT JOIN meter m ON m.turn_id = t.id \
                     WHERE s.task_id = ?1 ORDER BY t.id",
                    params![task_id],
                )?),
                db::rows(
                    c,
                    "SELECT turn_id, asked_ts, answered_ts FROM permissions WHERE task_id = ?1",
                    params![task_id],
                )?,
                // `begun`: when it had its place on the machine and its command started. `ended_by`: "restart", or the words
                // kept with one that came to no end of its own. A quick check a stop of Workroom cut is `dropped` too once
                // that was told, and has no end; one dropped with no words had any of several reasons.
                db::rows(
                    c,
                    "SELECT id, 0 AS quick, state, started_ts, ended_ts, (SELECT MIN(e.ts) FROM events e WHERE e.task_id = ?1 \
                       AND e.kind = 'check' AND json_extract(e.data, '$.check') = k.id AND json_extract(e.data, '$.state') = 'running') AS begun, \
                       CASE WHEN state = 'error' AND why = ?2 THEN 'restart' WHEN state IN ('error', ?3) THEN NULLIF(why, '') END AS ended_by \
                     FROM checks k WHERE task_id = ?1 UNION ALL \
                     SELECT id, 1, state, started_ts, ended_ts, (SELECT MIN(e.ts) FROM events e WHERE e.task_id = ?1 AND e.kind = 'note' \
                       AND e.ts >= q.started_ts AND json_extract(e.data, '$.check_quick') = 'running' AND json_extract(e.data, '$.run') = q.run), \
                       CASE WHEN state = 'cut' OR (state = 'dropped' AND ended_ts = 0) THEN 'restart' \
                         WHEN state IN ('dropped', 'error') THEN NULLIF(why, '') END \
                     FROM quick_checks q WHERE task_id = ?1 ORDER BY 4",
                    params![task_id, check::CUT_BY_A_STOP, check::NOT_NEEDED],
                )?,
                db::one(
                    c,
                    // Since when it is in the state it is in: what is told of a closed task later is no part of it.
                    "SELECT MIN(ts) AS ts FROM events WHERE task_id = ?1 AND kind = 'state' AND json_extract(data, '$.state') = ?2 \
                       AND id > COALESCE((SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'state' \
                         AND json_extract(data, '$.state') != ?2), 0)",
                    params![task_id, task["state"].as_str()],
                )?,
            ))
        })?;
        let from = int(&task, "created_ts");
        let closed = TaskState::is_closed(&task);
        let ended = over.and_then(|e| e["ts"].as_i64()).filter(|_| closed);
        let to = ended.unwrap_or_else(now).max(from);
        // What is asked for here has one of `marks` in its line: a new action needs its own there.
        let of_all = ["workroom.start", "workroom.restart", "workroom.restart_off"];
        let subject = subject(task_id);
        let mut entries = self.record_marked(marks, &mut |e| {
            let action = e["action"].as_str().unwrap_or("");
            (from..=to).contains(&int(e, "ts"))
                && (e["subject"] == json!(subject)
                    || of_all.contains(&action)
                    || ["agent.pause", "agent.resume"].contains(&action))
        })?;
        let downs = self.downs(task_id, &entries)?;

        let hidden = self.hidden_attempt(task_id).is_some();
        let mut runs = Vec::new();
        for t in &turns {
            let agent = t["agent"].as_str().filter(|a| !a.is_empty());
            let account = || t["account"].as_str().map(|a| self.account_name(a));
            let in_flow = t["workflow"].as_str().is_some_and(|w| !w.is_empty());
            let mut said = json!({"what": "turn", "turn": t["id"], "state": t["state"], "step": if in_flow { t["step"].clone() } else { Value::Null },
                "agent": agent.map(str::to_string).or_else(account), "cost_usd": t["cost_usd"], "no_cost": t["no_cost"], "tokens": t["tokens"]});
            for kind in KINDS {
                said[kind] = t[kind].clone();
            }
            if hidden {
                leave_out(&mut said, &["agent"]);
                leave_out(&mut said, &USED);
            }
            let mine = asked.iter().filter(|p| p["turn_id"] == t["id"]);
            let still = mine.map(|p| (int(p, "asked_ts"), int(p, "answered_ts")));
            runs.push(run_of(t, still.collect(), said, &downs, to));
        }
        let of = turns.iter().zip(&runs).map(|(t, run)| Turn {
            id: int(t, "id"),
            session: int(t, "session_id"),
            from: run.from,
            to: run.to,
        });
        let of: Vec<Turn> = of.collect();
        for k in &checks {
            // Of a hidden attempt without its names, as wherever its check is shown.
            let ended_by = k["ended_by"].as_str().map(|by| self.said_of(task_id, by));
            let said = json!({"what": "check", "check": k["id"], "quick": k["quick"] == 1, "state": k["state"], "ended_by": ended_by});
            let still = vec![(int(k, "started_ts"), int(k, "begun"))];
            runs.push(run_of(k, still, said, &downs, to));
        }
        let cut = |rows: &[Value]| -> Vec<i64> {
            let by = rows.iter().filter_map(|r| cut_by(r, &downs));
            by.map(|d| d.start).collect()
        };
        let began: Vec<i64> = turns.iter().map(|t| int(t, "started_ts")).collect();
        entries.retain(|e| !taken_up(e, &runs));
        let waits = waits_said(task_id, &entries, &began, &cut(&turns), &cut(&checks));
        let (mut lines, mut sums) = told(&runs, &lay(&runs, &waits, from, to), !closed);
        let calls = self.calls_of(task_id, &of)?;
        times_tools::tell(&mut lines, &mut sums, &of, &calls, hidden);
        let cost = if hidden {
            json!({"cost_usd": null, "turns_without_cost": null, "no_cost": null})
        } else {
            let searches = self.db(|c| crate::budgets::searches_of(c, task_id))?;
            with_searches(&turns, &searches)
        };
        for (key, value) in cost.as_object().into_iter().flatten() {
            sums[key] = value.clone();
        }
        for kind in KINDS {
            let known = turns.iter().filter_map(|t| t[kind].as_i64());
            sums[kind] = json!(known.reduce(|a, b| a + b).filter(|_| !hidden));
        }
        // One that runs is not counted, as with the cost.
        let missing = |t: &&Value| t["tokens"].is_null() && t["state"] != "running";
        let without = turns.iter().filter(missing).count();
        sums["turns_without_tokens"] = json!((!hidden).then_some(without));
        Ok(
            json!({"id": task_id, "title": task["title"], "from": from, "to": to, "ended": closed, "hidden": hidden,
            "lines": lines, "sums": sums}),
        )
    }

    /// The ends of Workroom that the record's `entries` tell of. One that was asked for says when it was; of any other
    /// the last sign of the task before the next start is all that is known.
    fn downs(&self, task_id: i64, entries: &[Value]) -> R<Vec<Down>> {
        let pairs = entries
            .iter()
            .map(|e| (e["action"].as_str().unwrap_or(""), int(e, "ts")));
        let mut downs = turn_times::downs_of(pairs);
        for d in &mut downs {
            if d.stop == 0 {
                d.stop = self.db(|c| turn_times::last_event_before(c, task_id, d.start))?;
            }
        }
        Ok(downs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(turn: bool, id: i64, from: i64, to: i64, still: &[(i64, i64)]) -> Run {
        let said = if turn {
            json!({"what": "turn", "turn": id, "cost_usd": 1.5, "no_cost": "", "tokens": 10})
        } else {
            json!({"what": "check", "check": id, "quick": false, "state": "passed"})
        };
        Run {
            turn,
            from,
            to,
            still: still.to_vec(),
            said,
        }
    }

    fn entry(ts: i64, action: &str, detail: Value) -> Value {
        json!({"ts": ts, "action": action, "detail": detail})
    }

    /// The lines from 0 to `to` as (what, from, to), held to the promise: one after the other, without a gap.
    fn laid(runs: &[Run], waits: &[(i64, Why)], to: i64) -> Vec<(What, i64, i64)> {
        let lines = lay(runs, waits, 0, to);
        let mut at = 0;
        for l in &lines {
            assert_eq!(l.from, at, "{lines:?}");
            at = l.to;
        }
        assert_eq!(at, to, "{lines:?}");
        let (_, sums) = told(runs, &lines, true);
        assert_eq!(sums["all_seconds"], to, "{sums}");
        lines.iter().map(|l| (l.what, l.from, l.to)).collect()
    }

    #[test]
    fn every_moment_is_in_one_line_and_what_no_entry_explains_is_not_known() {
        let runs = [
            run(true, 1, 10, 100, &[(20, 60)]),
            run(false, 1, 130, 200, &[(130, 150)]),
            run(true, 2, 200, 200, &[]),
        ];
        let waits = waits_said(5, &[], &[10, 200], &[], &[]);
        use What::{Run as R, Wait as W};
        assert_eq!(
            laid(&runs, &waits, 230),
            [
                (W(Why::Start), 0, 10),
                (R(0), 10, 20),
                (W(Why::Answer), 20, 60),
                (R(0), 60, 100),
                (W(Why::Unknown), 100, 130),
                (W(Why::CheckLine), 130, 150),
                (R(1), 150, 200),
                (R(2), 200, 200),
                (W(Why::Unknown), 200, 230),
            ]
        );
        let (lines, sums) = told(&runs, &lay(&runs, &waits, 0, 230), true);
        // What a turn cost is on its last line alone, and only the very last line is open.
        assert_eq!(
            (&lines[1]["cost_usd"], &lines[1]["goes_on"]),
            (&Value::Null, &json!(true))
        );
        assert_eq!(
            (&lines[3]["cost_usd"], &lines[3]["goes_on"]),
            (&json!(1.5), &Value::Null)
        );
        assert_eq!(
            lines[8],
            json!({"what": "wait", "for": null, "from": 200, "to": 230, "seconds": 30, "open": true, "beside": []})
        );
        let open: Vec<bool> = lines.iter().map(|l| l["open"] == true).collect();
        assert_eq!(open.iter().position(|o| *o), Some(8));
        assert_eq!(
            [
                &sums["agents_seconds"],
                &sums["checks_seconds"],
                &sums["waited_seconds"]
            ],
            [50, 50, 130]
        );
        let named: Vec<_> = sums["waited_for"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (w["for"].clone(), w["seconds"].clone()))
            .collect();
        assert_eq!(
            named,
            [
                (Value::Null, json!(60)),
                (json!("answer"), json!(40)),
                (json!("check_line"), json!(20))
            ]
        );
        // A turn that asked in the second it began has worked no time yet, and stands before its wait.
        let asks = [run(true, 1, 5, 20, &[(5, 20)])];
        assert_eq!(
            laid(&asks, &[(0, Why::Start)], 20),
            [(W(Why::Start), 0, 5), (R(0), 5, 5), (W(Why::Answer), 5, 20)]
        );
        // A task that never started, and one that ended: nothing is open then.
        assert_eq!(
            laid(&[], &waits_said(5, &[], &[], &[], &[]), 9),
            [(W(Why::Start), 0, 9)]
        );
        assert_eq!(
            told(&runs, &lay(&runs, &waits, 0, 230), false).0[8]["open"],
            false
        );
    }

    #[test]
    fn what_ran_at_the_same_time_counts_once_and_is_said_beside() {
        let runs = [
            run(false, 1, 0, 50, &[]),
            run(true, 1, 20, 30, &[]),
            run(false, 2, 22, 25, &[]),
        ];
        use What::Run as R;
        assert_eq!(
            laid(&runs, &[], 50),
            [(R(0), 0, 20), (R(1), 20, 30), (R(0), 30, 50)]
        );
        let (lines, sums) = told(&runs, &lay(&runs, &[], 0, 50), true);
        let beside: Vec<_> = lines[1]["beside"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["check"].clone())
            .collect();
        assert_eq!(beside, [1, 2]);
        assert_eq!(
            (&sums["agents_seconds"], &sums["checks_seconds"]),
            (&json!(10), &json!(40))
        );
        // Two checks beside the turn at once count once, and the check in three lines goes on after the first two.
        assert_eq!(sums["checks_beside_seconds"], 10);
        let goes_on = [&lines[0], &lines[1]["beside"][0], &lines[2]].map(|l| l["goes_on"] == true);
        assert_eq!(goes_on, [true, true, false]);
        assert!(lines[1]["beside"][1]["goes_on"].is_null() && lines[1]["goes_on"].is_null());
    }

    #[test]
    fn tokens_are_told_by_their_kind_and_an_ended_check_with_what_was_kept_of_why() {
        let (dir, e, id) = made("times-kinds", "'done', 110, 150, 0.25, ''");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, [])).unwrap();
        set("INSERT INTO meter (turn_id, started_ts, task_id, input_tokens, output_tokens, cache_write_tokens) VALUES (1, 110, 1, 300, 20, 40)");
        for (state, ended, why) in [
            ("cut", 0, ""),
            ("dropped", 0, ""),
            ("dropped", 170, "it was settled"),
            ("dropped", 170, ""),
        ] {
            set(&format!("INSERT INTO quick_checks (task_id, head, command, state, started_ts, ended_ts, why) VALUES (1, 'a', 'q', '{state}', 160, {ended}, '{why}')"));
        }
        let v = e.task_times(id).unwrap();
        let kinds = |of: &Value| KINDS.map(|k| of[k].clone());
        assert_eq!(kinds(&v["lines"][1]), [json!(340), Value::Null, json!(20)]);
        assert_eq!(kinds(&v["sums"]), kinds(&v["lines"][1]));
        assert_eq!(v["lines"][1]["tokens"], 360);
        let lines = v["lines"].as_array().unwrap().iter();
        let mut by: Vec<(i64, Value)> = lines
            .flat_map(|l| [l].into_iter().chain(l["beside"].as_array().unwrap()))
            .filter(|l| l["what"] == "check")
            .map(|l| (int(l, "check"), l["ended_by"].clone()))
            .collect();
        by.sort_by_key(|b| b.0);
        by.dedup();
        let said = [json!("restart"), json!("restart"), json!("it was settled")];
        let said = said.into_iter().chain([Value::Null]);
        assert_eq!(by, (1..).zip(said).collect::<Vec<_>>());
        assert_eq!(v["sums"]["turns_without_tokens"], 0);
        // A check of the project says what is kept of why, and only where it came to no end of its own.
        set("DELETE FROM quick_checks");
        set("INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (1, 'p', 'done', 151, 152)");
        for (table, state, why, by) in [
            ("checks", "error", check::STOPPED, Some(check::STOPPED)),
            ("checks", "error", check::CUT_BY_A_STOP, Some("restart")),
            ("checks", check::NOT_NEEDED, "settled", Some("settled")),
            ("checks", "error", "", None),
            ("checks", "failed", "it ended with 1", None),
            (
                "quick_checks",
                "error",
                check::STOPPED,
                Some(check::STOPPED),
            ),
        ] {
            set(&format!("INSERT INTO {table} (task_id, head, command, state, started_ts, ended_ts, why) VALUES (1, 'a', 'c', '{state}', 160, 170, '{why}')"));
            let v = e.task_times(id).unwrap();
            let mut lines = v["lines"].as_array().unwrap().iter();
            let line = lines.find(|l| l["what"] == "check").unwrap();
            assert_eq!(line["ended_by"], json!(by), "{table} {state} {why}");
            assert_eq!(v["sums"]["turns_without_tokens"], 1);
            set(&format!("DELETE FROM {table}"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_turn_held_back_for_a_restart_waits_for_it_and_a_task_with_nothing_to_begin_does_not() {
        let ends = |ts: i64, how: &str| entry(ts, &format!("workroom.{how}"), json!({}));
        let starts = |turn: i64| {
            let detail = json!({"action": "start_agent", "result": "started", "turn": turn});
            entry(20, "workflow.action", detail)
        };
        let none = |from: i64, to: i64| (What::Wait(Why::Unknown), from, to);
        let of = |why: Why, from: i64, to: i64| (What::Wait(why), from, to);
        let (held, came, up) = (
            starts(restart::HELD),
            ends(40, "restart"),
            ends(43, "start"),
        );
        // The task's turn ended at 10, and its next was to begin at 20.
        let lines = after_a_turn(&[held.clone(), came.clone(), up.clone()], 60);
        let want = [none(10, 20), of(Why::Restart, 20, 43), none(43, 60)];
        assert_eq!(lines, want);
        // Until now while the restart waits; called off, what follows is not known again.
        let lines = after_a_turn(std::slice::from_ref(&held), 60);
        assert_eq!(lines, [none(10, 20), of(Why::Restart, 20, 60)]);
        let lines = after_a_turn(&[held.clone(), ends(30, "restart_off")], 60);
        let want = [none(10, 20), of(Why::Restart, 20, 30), none(30, 60)];
        assert_eq!(lines, want);
        // Nothing was to begin, or it stands in the line: the restart is no reason, and cuts nothing.
        let only = [none(10, 60)];
        assert_eq!(after_a_turn(&[came.clone(), up.clone()], 60), only);
        let in_line = starts(turn_line::IN_LINE);
        assert_eq!(after_a_turn(&[in_line, came, up], 60), only);
        assert_eq!(after_a_turn(&[ends(30, "restart_off")], 60), [none(10, 60)]);
        // A person's choice that opens meanwhile is the task's own reason, also once the restart is called off.
        let choice = entry(25, "workflow.flag", json!({}));
        let lines = after_a_turn(&[held, choice, ends(30, "restart_off")], 60);
        let want = [
            none(10, 20),
            of(Why::Restart, 20, 25),
            of(Why::Choice, 25, 60),
        ];
        assert_eq!(lines, want);
    }

    #[test]
    fn the_record_says_when_a_wait_begins_and_ends_and_nothing_is_guessed_after_it() {
        let at = |entries: &[Value], turns: &[i64], cut: &[i64], t: i64| {
            let said = waits_said(5, entries, turns, cut, &[]);
            said.iter().rev().find(|s| s.0 <= t).unwrap().1
        };
        let line = [
            entry(10, "turn.line", json!({"for": "turns"})),
            entry(40, "finish.line", json!({})),
            entry(45, "task.update", json!({})),
            entry(50, "check.run", json!({"state": "passed"})),
            entry(60, "task.pull_request", json!({})),
            entry(70, "task.pull_request_ended", json!({"how": "closed"})),
        ];
        let of_line = |t| at(&line, &[10], &[], t);
        assert_eq!(of_line(9), Why::Start);
        // The turn began in the second it stood in line: nothing of the line is left after it.
        assert_eq!(
            [20, 41, 55, 65, 75].map(of_line),
            [
                Why::Unknown,
                Why::FinishLine,
                Why::FinishLine,
                Why::Online,
                Why::Unknown
            ]
        );
        // A rest is over some time after its reset, whether or not anything says so; one of a turn that does not start
        // again by itself is no reason.
        let rest = |again: bool| {
            [
                entry(
                    20,
                    "account.rest",
                    json!({"until": 1000, "starts_again": again}),
                ),
                entry(20, "turn.end", json!({})),
            ]
        };
        assert_eq!(
            [30, 1010, 2000].map(|t| at(&rest(true), &[5], &[], t)),
            [Why::Rest, Why::Rest, Why::Unknown]
        );
        assert_eq!(at(&rest(false), &[5], &[], 30), Why::Unknown);
        // So does a step's start that waits in the line for the reset, and the step's own entry for it ends nothing.
        let step = [
            entry(20, "task.move", json!({"category": "active"})),
            entry(20, "turn.line", json!({"for": "limit", "at": 1015})),
            entry(
                20,
                "workflow.action",
                json!({"action": "start_agent", "result": "started", "turn": turn_line::IN_LINE}),
            ),
        ];
        assert_eq!(
            [30, 1020, 2000].map(|t| at(&step, &[5], &[], t)),
            [Why::Rest, Why::Rest, Why::Unknown]
        );
        // Where the turn began before the step's own entry was written, that entry does not bring the wait back.
        let mut late = step.clone();
        late[2]["ts"] = json!(21);
        assert_eq!(at(&late, &[5, 21], &[], 30), Why::Unknown);
        // So with what else the line says of that start, until the turn begins or a person takes it out.
        for (what, why) in [
            ("turns", Why::TurnLine),
            ("memory", Why::TurnLine),
            ("paused", Why::Pause),
            ("server", Why::Server),
        ] {
            let mut step = step.clone();
            step[1] = entry(20, "turn.line", json!({"for": what}));
            let of_step = |turns: &[i64]| [30, 50].map(|t| at(&step, turns, &[], t));
            assert_eq!(of_step(&[5, 40]), [why, Why::Unknown], "{what}");
            // It began in the second it stood in line.
            assert_eq!(of_step(&[5, 20]), [Why::Unknown; 2], "{what}");
            let out = [&step[..], &[entry(40, "turn.line.out", json!({}))]].concat();
            assert_eq!(at(&out, &[5], &[], 50), Why::Unknown, "{what}");
            // Only the step's entry is there: a line from before it says nothing of this start.
            step.swap(0, 1);
            assert_eq!(at(&step, &[5], &[], 30), Why::Unknown, "{what}");
        }
        // The pause of another task's agent is none of this one's.
        let pause = |task: i64| {
            [
                entry(20, "agent.pause", json!({"stopped": [task]})),
                entry(90, "agent.resume", json!({"went_on": [task]})),
            ]
        };
        assert_eq!(
            [30, 95].map(|t| at(&pause(5), &[5], &[], t)),
            [Why::Pause, Why::Unknown]
        );
        assert_eq!(at(&pause(6), &[5], &[], 30), Why::Unknown);
        // A restart that cut nothing is part of the wait.
        let restart = [
            entry(12, "finish.line", json!({})),
            entry(20, "workroom.restart", json!({})),
            entry(25, "workroom.start", json!({})),
        ];
        assert_eq!(
            [15, 22, 30].map(|t| at(&restart, &[5], &[], t)),
            [Why::FinishLine; 3]
        );
        assert_eq!(at(&restart, &[5], &[25], 30), Why::Restart);
        // The sandbox of the turn that goes on is made before it begins, a while before on a busy machine; a stop ends it.
        let mut goes_on = vec![
            restart[2].clone(),
            entry(26, "workroom.recover", json!({"starts_again": true})),
            entry(28, "session.sandbox", json!({})),
        ];
        assert_eq!(at(&goes_on, &[5, 40], &[25], 35), Why::Restart);
        goes_on.push(entry(30, "session.stop", json!({})));
        assert_eq!(at(&goes_on, &[5, 40], &[25], 35), Why::Unknown);
        // Of the actions that wait, one asks a person; the others wait for a check or for what goes on beside.
        let waits = |action: &str| {
            let asks = [
                entry(
                    20,
                    "workflow.action",
                    json!({"action": action, "result": "waiting"}),
                ),
                entry(30, "task.move", json!({})),
            ];
            [25, 35].map(|t| at(&asks, &[5], &[], t))
        };
        assert_eq!(waits("wait_for_person"), [Why::Choice, Why::Unknown]);
        for action in ["run_check", "use_outcome"] {
            assert_eq!(waits(action), [Why::Unknown; 2], "{action}");
        }
        // Work that its agent combined stands in line again where it goes in by itself, and not where a person looks first.
        let combined = |goes_in: bool| {
            let line = [
                entry(20, "finish.line", json!({})),
                entry(30, "finish.line.combines", json!({})),
                entry(50, "finish.line.combined", json!({"goes_in": goes_in})),
            ];
            [25, 45, 55].map(|t| at(&line, &[5, 40], &[], t))
        };
        assert_eq!(
            combined(true),
            [Why::FinishLine, Why::Unknown, Why::FinishLine]
        );
        assert_eq!(
            combined(false),
            [Why::FinishLine, Why::Unknown, Why::Unknown]
        );
    }

    /// The lines of a task whose one turn ran from 0 to 10, with these entries after it.
    fn after_a_turn(entries: &[Value], to: i64) -> Vec<(What, i64, i64)> {
        let mut lines = laid(
            &[run(true, 1, 0, 10, &[])],
            &waits_said(5, entries, &[0], &[], &[]),
            to,
        );
        assert_eq!(lines.remove(0), (What::Run(0), 0, 10));
        lines
    }

    /// A restart of Workroom from 20 to 25, with what else the record has, in its order.
    fn restarted(more: &[(i64, &str, Value)]) -> Vec<Value> {
        let mut all = vec![
            entry(20, "workroom.restart", json!({})),
            entry(25, "workroom.start", json!({})),
        ];
        all.extend(more.iter().map(|(ts, a, d)| entry(*ts, a, d.clone())));
        all.sort_by_key(|e| int(e, "ts"));
        all
    }

    fn wait(why: Why, from: i64, to: i64) -> (What, i64, i64) {
        (What::Wait(why), from, to)
    }

    /// A task that sent its work online, had it held by GitHub and sent it online again: the order the record says.
    #[test]
    fn a_task_that_sent_its_work_online_again_waits_for_its_pull_request_until_it_is_merged_or_a_turn(
    ) {
        let moves = |at: i64, category: &str| entry(at, "task.move", json!({"category": category}));
        let entries = [
            entry(60, "task.pull_request", json!({"number": 7})),
            moves(80, "active"),
            entry(100, "task.pull_request_held", json!({"number": 7})),
            entry(101, "turn.line", json!({"for": "turns"})),
            moves(110, "done"),
            entry(120, "task.pull_request_again", json!({"number": 7})),
        ];
        let runs = [
            run(true, 1, 0, 10, &[]),
            run(true, 2, 105, 108, &[]),
            run(true, 3, 150, 160, &[]),
        ];
        // With the times in between held: the wait online, the held, the turn line until its turn begins (105), the
        // turn, its Finish, and the wait online again until a turn begins at 150.
        let lines = laid(
            &runs,
            &waits_said(5, &entries, &[0, 105, 150], &[], &[]),
            200,
        );
        assert_eq!(
            lines,
            [
                (What::Run(0), 0, 10),
                wait(Why::Unknown, 10, 60),
                wait(Why::Online, 60, 100),
                wait(Why::Unknown, 100, 101),
                wait(Why::TurnLine, 101, 105),
                (What::Run(1), 105, 108),
                wait(Why::Unknown, 108, 110),
                wait(Why::Finish, 110, 120),
                wait(Why::Online, 120, 150),
                (What::Run(2), 150, 160),
                wait(Why::Unknown, 160, 200)
            ],
            "{lines:?}"
        );
    }

    /// `task.pull_request_held` with no turn after it: it ends the wait online and no other.
    #[test]
    fn one_whose_pull_request_github_holds_waits_for_its_finish_where_it_stands_in_a_done_step() {
        let online = entry(60, "task.pull_request", json!({"number": 7}));
        let held = entry(100, "task.pull_request_held", json!({"number": 7}));
        let why = |last: Value| {
            waits_said(5, &[online.clone(), last, held.clone()], &[0], &[], &[])
                .last()
                .map_or(Why::Unknown, |s| s.1)
        };
        // In a step of the kind `done` and not finished: it waits for its Finish from then on.
        let done = entry(80, "task.move", json!({"category": "done", "to": "last"}));
        assert_eq!(
            after_a_turn(&[online.clone(), done.clone(), held.clone()], 200),
            [
                wait(Why::Unknown, 10, 60),
                wait(Why::Online, 60, 100),
                wait(Why::Finish, 100, 200)
            ]
        );
        // Elsewhere nothing is said of it, and every other wait goes on as it was.
        assert_eq!(
            why(entry(
                80,
                "task.move",
                json!({"category": "active", "to": "building"})
            )),
            Why::Unknown
        );
        assert_eq!(why(entry(70, "finish.line", json!({}))), Why::FinishLine);
        assert_eq!(
            why(entry(
                90,
                "workflow.action",
                json!({"action": "wait_for_person", "result": "waiting"})
            )),
            Why::Choice
        );
        assert_eq!(why(done), Why::Finish);
    }

    /// The wait online ends as every wait ends: a turn does, and a check at GitHub does not.
    #[test]
    fn a_turn_ends_the_wait_online_and_a_check_at_github_does_not() {
        let online = entry(60, "task.pull_request", json!({"number": 7}));
        let of = |turns: &[i64]| {
            waits_said(
                5,
                &[
                    online.clone(),
                    entry(80, "check.run", json!({"state": "failed"})),
                ],
                turns,
                &[],
                &[],
            )
            .last()
            .map_or(Why::Unknown, |s| s.1)
        };
        assert_eq!(of(&[0]), Why::Online);
        assert_eq!(of(&[0, 80]), Why::Unknown);
    }

    #[test]
    fn a_wait_that_only_restarts_interrupted_is_one_line() {
        let twice = [
            (12, "finish.line", json!({})),
            // Neither ends that wait.
            (22, "turn.end", json!({})),
            (23, "task.update", json!({})),
            (30, "workroom.restart", json!({})),
            (34, "workroom.start", json!({})),
        ];
        let line = [wait(Why::Unknown, 10, 12), wait(Why::FinishLine, 12, 60)];
        assert_eq!(after_a_turn(&restarted(&twice), 60), line);
        // An end nobody asked for says nothing of when it was, and cuts nothing either.
        let died = [
            entry(12, "finish.line", json!({})),
            entry(40, "workroom.start", json!({})),
        ];
        assert_eq!(after_a_turn(&died, 60), line);
        // One of a reason that is not known, too: nothing known ended there.
        let changed = restarted(&[(22, "task.update", json!({}))]);
        assert_eq!(after_a_turn(&changed, 60), [wait(Why::Unknown, 10, 60)]);
        // The new reason too.
        let left = restarted(&[(12, "finish.line.left", json!({}))]);
        let line = [wait(Why::Unknown, 10, 12), wait(Why::FinishLeft, 12, 60)];
        assert_eq!(after_a_turn(&left, 60), line);
    }

    #[test]
    fn a_restart_that_cut_a_turn_or_a_check_or_held_one_back_is_a_line_of_its_own() {
        let restart = wait(Why::Restart, 20, 25);
        let in_line = restarted(&[(12, "finish.line", json!({}))]);
        let runs = [run(true, 1, 0, 10, &[]), run(false, 2, 15, 20, &[])];
        // The check it cut: what follows the start keeps its reason.
        let waits = waits_said(5, &in_line, &[0], &[], &[25]);
        let lines = laid(&runs, &waits, 60);
        assert_eq!(lines[4..], [restart, wait(Why::FinishLine, 25, 60)]);
        // The turn it cut: the restart until its next one.
        let waits = waits_said(5, &in_line, &[0, 40], &[25], &[]);
        let turns = [run(true, 1, 0, 20, &[]), run(true, 2, 40, 60, &[])];
        let lines = laid(&turns, &waits, 60);
        assert_eq!(lines[1], wait(Why::Restart, 20, 40));
        // A turn held back for it.
        let start = json!({"action": "start_agent", "turn": restart::HELD});
        let lines = after_a_turn(&restarted(&[(15, "workflow.action", start)]), 60);
        assert_eq!(
            lines[1..],
            [wait(Why::Restart, 15, 25), wait(Why::Unknown, 25, 60)]
        );
    }

    #[test]
    fn waits_with_something_between_them_are_not_joined() {
        // Another reason after the restart than before it.
        let choice = (12, "workflow.flag", json!({}));
        let turns = (25, "turn.line", json!({"for": "turns"}));
        let lines = after_a_turn(&restarted(&[choice.clone(), turns]), 60);
        assert_eq!(
            lines[1..],
            [wait(Why::Choice, 12, 25), wait(Why::TurnLine, 25, 60)]
        );
        // An entry that ends the wait before Workroom is back.
        let ready = (12, "task.move", json!({"category": "done"}));
        let left = (12, "finish.line.left", json!({}));
        let in_line = (12, "finish.line", json!({}));
        for (begins, was, ends, then) in [
            (&choice, Why::Choice, "task.move", Why::Unknown),
            (&choice, Why::Choice, "finish.line", Why::FinishLine),
            (&ready, Why::Finish, "prompt.queue", Why::Unknown),
            (&left, Why::FinishLeft, "prompt.queue", Why::Unknown),
            (&in_line, Why::FinishLine, left.1, Why::FinishLeft),
        ] {
            let lines = after_a_turn(&restarted(&[begins.clone(), (22, ends, json!({}))]), 60);
            let restart = wait(Why::Restart, 20, 22);
            let want = [wait(was, 12, 20), restart, wait(then, 22, 60)];
            assert_eq!(lines[1..], want, "{ends}");
        }
        // A check while the task waits for its Finish.
        let ready = restarted(&[(10, "task.move", json!({"category": "done"}))]);
        let runs = [run(true, 1, 0, 10, &[]), run(false, 2, 30, 40, &[])];
        let lines = laid(&runs, &waits_said(5, &ready, &[0], &[], &[]), 60);
        let want = [
            wait(Why::Finish, 10, 30),
            (What::Run(1), 30, 40),
            wait(Why::Finish, 40, 60),
        ];
        assert_eq!(lines[1..], want);
    }

    #[test]
    fn a_task_whose_finish_did_not_go_in_waits_for_someone_until_it_is_taken_up() {
        let then = |ts: i64, action: &str, detail: Value| {
            let entries = [
                entry(10, "finish.line", json!({})),
                entry(20, "finish.line.left", json!({})),
                entry(30, "check.run", json!({})),
                entry(ts, action, detail),
            ];
            let lines = after_a_turn(&entries, 90);
            assert_eq!(lines[1], wait(Why::FinishLeft, 20, ts));
            lines[2]
        };
        for (end, why) in [
            ("finish.line", Why::FinishLine),
            ("prompt.queue", Why::Unknown),
            ("task.comment", Why::Unknown),
            ("task.move", Why::Unknown),
            ("task.done", Why::Unknown),
            ("task.discard", Why::Unknown),
            ("workflow.flag", Why::Choice),
        ] {
            assert_eq!(then(70, end, json!({})), wait(why, 70, 90), "{end}");
        }
        let left = [entry(20, "finish.line.left", json!({}))];
        let said = waits_said(5, &left, &[0, 50], &[], &[]);
        assert_eq!(said.last(), Some(&(50, Why::Unknown)));
        // Its agent has it already, or stands in the line for it.
        let runs = [run(true, 1, 15, 40, &[]), run(false, 2, 0, 90, &[])];
        assert!(taken_up(&left[0], &runs) && !taken_up(&left[0], &runs[1..]));
        assert!(!taken_up(&entry(40, "finish.line.left", json!({})), &runs));
        let turn_line = entry(15, "turn.line", json!({"for": "turns"}));
        let lines = after_a_turn(&[turn_line, left[0].clone()], 90);
        assert_eq!(lines[1..], [wait(Why::TurnLine, 15, 90)]);
    }

    #[test]
    fn a_task_taken_out_of_the_line_waits_for_its_finish_again() {
        let (out, by_hand) = ("finish.line.out", "you took it out");
        for (category, action, why, then) in [
            ("done", out, by_hand, Why::Finish),
            ("active", out, by_hand, Why::Unknown),
            // The message that took it out goes to its agent.
            ("done", out, finish_line::WROTE_TO_IT, Why::Unknown),
            // Its agent works.
            ("done", "finish.line.combines", "", Why::Unknown),
        ] {
            let entries = [
                entry(10, "task.move", json!({"category": category})),
                entry(20, "finish.line", json!({})),
                entry(30, action, json!({"why": why})),
            ];
            let lines = after_a_turn(&entries, 90);
            assert_eq!(lines[2], wait(then, 30, 90), "{category} {action} {why}");
        }
    }

    #[test]
    fn housekeeping_ends_no_wait_for_a_person_and_a_stop_does() {
        let asks = json!({"action": "wait_for_person", "result": "waiting"});
        let lines = |between: &str| {
            let entries = [
                entry(10, "workflow.action", asks.clone()),
                entry(60, between, json!({})),
                entry(80, "task.move", json!({"category": "active"})),
            ];
            after_a_turn(&entries, 90)
        };
        let (choice, unknown) = (What::Wait(Why::Choice), What::Wait(Why::Unknown));
        for kept in [
            "builds.cleared",
            "work.cleared",
            "session.settings_removed",
            "permission.rule_dropped",
        ] {
            assert_eq!(lines(kept), [(choice, 10, 80), (unknown, 80, 90)], "{kept}");
        }
        assert_eq!(lines("session.stop"), [(choice, 10, 60), (unknown, 60, 90)]);
    }

    #[test]
    fn a_task_that_is_ready_to_finish_waits_for_its_finish_until_something_ends_that() {
        let lines = |category: Value, then: &str| {
            let entries = [
                entry(
                    10,
                    "task.move",
                    json!({"to": "ready", "category": category}),
                ),
                entry(10, "turn.end", json!({})),
                entry(30, "builds.cleared", json!({})),
                entry(70, then, json!({})),
            ];
            after_a_turn(&entries, 90)
        };
        let wait = |why, from, to| (What::Wait(why), from, to);
        assert_eq!(
            lines(json!("done"), "finish.line"),
            [wait(Why::Finish, 10, 70), wait(Why::FinishLine, 70, 90)]
        );
        for end in ["prompt.queue", "task.comment", "task.move"] {
            let told = [wait(Why::Finish, 10, 70), wait(Why::Unknown, 70, 90)];
            assert_eq!(lines(json!("done"), end), told, "{end}");
        }
        // A quick check that ends after the move and a full one take their own time only; a move back after them ends it.
        let (quick, full) = (run(false, 2, 12, 20, &[]), run(false, 3, 40, 60, &[]));
        let runs = [run(true, 1, 0, 10, &[]), quick, full];
        for (then, why) in [
            ("finish.line", Why::FinishLine),
            ("task.move", Why::Unknown),
        ] {
            let entries = [
                entry(10, "task.move", json!({"category": "done"})),
                entry(10, "turn.end", json!({})),
                entry(20, "check.quick", json!({})),
                entry(60, "check.run", json!({})),
                entry(70, then, json!({"category": "active"})),
            ];
            let waits = waits_said(5, &entries, &[0], &[], &[]);
            let told_of = [
                (What::Run(0), 0, 10),
                wait(Why::Finish, 10, 12),
                (What::Run(1), 12, 20),
                wait(Why::Finish, 20, 40),
                (What::Run(2), 40, 60),
                wait(Why::Finish, 60, 70),
                wait(why, 70, 90),
            ];
            assert_eq!(laid(&runs, &waits, 90), told_of, "{then}");
            let (_, sums) = told(&runs, &lay(&runs, &waits, 0, 90), true);
            assert_eq!(
                sums["waited_for"][0],
                json!({"for": "finish", "seconds": 32})
            );
        }
        // Another kind of step, or an entry that does not say which: not known.
        for other in [json!("stopped"), Value::Null] {
            assert_eq!(lines(other, "turn.end"), [wait(Why::Unknown, 10, 90)]);
        }
        // One that never started waits for its start, wherever it is moved.
        let moved = [entry(10, "task.move", json!({"category": "done"}))];
        assert_eq!(
            waits_said(5, &moved, &[], &[], &[]).last().unwrap().1,
            Why::Start
        );
    }

    #[test]
    fn a_task_that_is_finished_already_waits_for_no_finish() {
        let done = |ts, by: &str| entry(ts, "task.move", json!({"category": "done", "by": by}));
        let last = |entries: &[Value], turns: &[i64]| {
            let said = waits_said(5, entries, turns, &[], &[]);
            said.last().unwrap().1
        };
        // Moved by hand after it was closed.
        for end in ["task.merge", "task.done", "task.discard"] {
            let moved = [entry(20, end, json!({})), done(30, "")];
            assert_eq!(last(&moved, &[5]), Why::Unknown, "{end}");
        }
        // Reopened by a message: finished still where its turn changed nothing, and ready again where it did.
        let again = |by: &str| {
            let reopened = entry(30, "task.reopen", json!({}));
            [entry(20, "task.merge", json!({})), reopened, done(50, by)]
        };
        assert_eq!(last(&again("unchanged"), &[5, 40]), Why::Unknown);
        assert_eq!(last(&again("workflow"), &[5, 40]), Why::Finish);
    }

    /// A task made at 100, with a turn from 110 on as `turn` says, in an engine of its own.
    fn made(name: &str, turn: &str) -> (PathBuf, Arc<Engine>, i64) {
        let dir = std::env::temp_dir().join(format!("workroom-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let e = crate::engine::tests::engine_in(&dir, "");
        let id = e
            .db(|c| {
                let p = project_folder::for_a_test(c, "p", "/nonexistent/times")?;
                let t = db::insert(c, "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 100)", params![p])?;
                let s = db::insert(c, "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)", params![t])?;
                db::insert(c, &format!("INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts, cost_usd, no_cost) VALUES (?1, 'p', {turn})"), params![s])?;
                db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (110, ?1, ?2, 'prompt', '{\"turn\": 1, \"agent\": \"Ada\"}')", params![t, s])?;
                Ok(t)
            })
            .unwrap();
        (dir, e, id)
    }

    #[test]
    fn a_turn_a_stop_cut_ends_with_the_last_sign_of_it_and_the_rest_is_not_known() {
        // Its row says that it ended when the next start brought its work back.
        let (dir, e, id) = made("times-cut", "'interrupted', 110, 500, 0, ''");
        let row = json!({"started_ts": 110, "ended_ts": 500, "state": "interrupted"});
        let started = [entry(480, "workroom.start", json!({}))];
        let downs = e.downs(id, &started).unwrap();
        assert_eq!((downs[0].stop, downs[0].start), (110, 480));
        let asked = [
            entry(300, "workroom.restart", json!({})),
            started[0].clone(),
        ];
        let downs = e.downs(id, &asked).unwrap();
        let first = run_of(&row, vec![(290, 0)], json!({"what": "turn"}), &downs, 900);
        assert_eq!(
            (first.from, first.to, &first.still[..]),
            (110, 300, &[(290, 300)][..])
        );
        // The turn that goes on began in the second of that start, and no end of Workroom cut it.
        let again = json!({"started_ts": 480, "ended_ts": 0, "state": "running"});
        assert_eq!(
            run_of(&again, vec![], json!({"what": "turn"}), &downs, 900).to,
            900
        );
        // One that had ended before a later start was cut by none, though nothing was said of the task after it.
        let ended = json!({"started_ts": 110, "ended_ts": 150, "state": "done"});
        let later = e.downs(id, &started).unwrap();
        assert_eq!(
            run_of(&ended, vec![], json!({"what": "turn"}), &later, 900).to,
            150
        );
        // A cut check's row has no end of its own, and only the first start after it cut it.
        let check = json!({"started_ts": 120, "ended_ts": 0, "state": "error"});
        let two = [
            asked[0].clone(),
            asked[1].clone(),
            entry(800, "workroom.start", json!({})),
        ];
        let two = e.downs(id, &two).unwrap();
        assert_eq!(cut_by(&check, &two).map(|d| d.stop), Some(300));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_look_back_has_the_same_waiting_seconds_for_a_task() {
        let (dir, e, id) = made("times-waits", "'done', 110, 200, 0.25, ''");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, [])).unwrap();
        // It waits for a person from 130 to 150, with a call open, and another runs beside that and never comes back.
        set("INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts, answered_ts) VALUES (1, 1, 1, 'r', 't', '', 'allow', 130, 150)");
        set("INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (1, 'p', 'done', 200, 260)");
        set("INSERT INTO meter (turn_id, started_ts, ended_ts, state, task_id) VALUES (1, 110, 200, 'done', 1), (2, 200, 260, 'done', 1)");
        for (ts, kind, data) in [
            (
                120,
                "tool",
                json!({"id": "a", "name": "Bash", "input": {"command": "make"}}),
            ),
            (160, "tool_result", json!({"id": "a", "text": ""})),
            (170, "tool", json!({"id": "b", "name": "Read", "input": {}})),
            (200, "prompt", json!({"turn": 2})),
            (
                200,
                "tool",
                json!({"id": "c", "name": "Bash", "input": {"command": "$X"}}),
            ),
            (225, "tool_result", json!({"id": "c", "text": ""})),
        ] {
            set(&format!("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES ({ts}, 1, 1, '{kind}', '{data}')"));
        }
        let times = e.task_times(id).unwrap();
        let org = |_| Some(crate::names::DEFAULT_ORG.to_string());
        let back = e.db(|c| {
            let org_here = crate::names::DEFAULT_ORG;
            crate::track::patterns::answer(c, org_here, None, now(), false, &[], org)
        });
        let back = back.unwrap();
        assert_eq!(times["sums"]["tools_seconds"], 75);
        assert_eq!(back["waits"]["seconds"], times["sums"]["tools_seconds"]);
        assert_eq!(back["seconds"], times["sums"]["agents_seconds"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hidden_attempt_says_when_it_worked_and_neither_who_nor_what_it_cost() {
        let (dir, e, id) = made("times-hidden", "'done', 110, 150, 0.25, ''");
        let set = |sql: &str| e.db(|c| db::exec(c, sql, [])).unwrap();
        let bash = r#"{"id": "c", "name": "Bash", "input": {"command": "Lovelace"}}"#;
        set(&format!("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (120, 1, 1, 'tool', '{bash}')"));
        let open = e.task_times(id).unwrap();
        assert_eq!(
            open["lines"][1]["longest_tool"],
            json!({"seconds": 30, "tool": "Bash", "asked": "Lovelace"})
        );
        assert_eq!(
            (&open["lines"][1]["agent"], &open["sums"]["cost_usd"]),
            (&json!("Ada"), &json!(0.25))
        );
        set("INSERT INTO meter (turn_id, started_ts, task_id, input_tokens) VALUES (1, 110, 1, 98765432109876)");
        set("INSERT INTO tries (project_id, title, base_sha, created_ts, hidden) VALUES (1, 'w', 'x', 1, 1)");
        set("INSERT INTO attempts (task_id, try_id, place) VALUES (1, 1, 1)");
        let hidden = e.task_times(id).unwrap();
        assert!(
            hidden["hidden"] == true && hidden["lines"][1]["seconds"] == 40,
            "{hidden}"
        );
        assert_eq!(hidden["lines"][1]["tools_seconds"], 30);
        // A number longer than any time in the answer: the clock held the digits of a short one.
        for secret in ["Ada", "0.25", "98765432109876", "Bash", "Lovelace"] {
            assert!(!hidden.to_string().contains(secret), "{hidden}");
        }
        assert_eq!(
            hidden["sums"]["agents_seconds"],
            open["sums"]["agents_seconds"]
        );
        // Ended, its lines stop there: what is told of it later is no part of it.
        set("UPDATE tasks SET state = 'discarded'");
        for ts in [200, 300] {
            set(&format!("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES ({ts}, 1, 0, 'state', '{{\"state\": \"discarded\"}}')"));
        }
        let over = e.task_times(id).unwrap();
        assert_eq!(
            (&over["to"], &over["ended"], &over["sums"]["all_seconds"]),
            (&json!(200), &json!(true), &json!(100))
        );
        assert!(over["lines"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["open"] == false));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Entries (time, action, subject, detail) put into `e`'s record by the record's own writer.
    fn write(e: &Engine, entries: &[(u64, &str, &str, Value)]) {
        let mut store = store::Store::open(&crate::paths::db_file(&e.home)).unwrap();
        let record = ledger::Record::new(crate::paths::record_file(&e.home));
        for (ts, action, subject, detail) in entries {
            let ledger::json::Value::Object(detail) = crate::record_entry::to_ledger(detail) else {
                panic!("{detail}");
            };
            let entry = ledger::NewEntry {
                org: "local",
                actor: "person",
                action,
                subject,
                detail,
            };
            record.append_at(entry, *ts, &mut store).unwrap();
        }
    }

    /// The times of the entries that a look for `task` reads as JSON, and of those among them with it as their subject.
    fn looked_at(e: &Engine, task: i64) -> (Vec<i64>, Vec<i64>) {
        let (mut seen, subject) = (Vec::new(), subject(task));
        let kept = e.record_marked(&marks(task), &mut |x| {
            seen.push(int(x, "ts"));
            x["subject"] == json!(subject)
        });
        // Without the entry of the engine's own start, which has the clock's time.
        seen.retain(|ts| *ts < 100);
        (seen, kept.unwrap().iter().map(|x| int(x, "ts")).collect())
    }

    #[test]
    fn a_line_that_names_the_task_elsewhere_is_looked_at_and_refused() {
        let (dir, e, _) = made("times-elsewhere", "'done', 110, 150, 0, ''");
        let rows = [
            (1, "task.update", "task/7", json!({"from": "task/12"})),
            (2, "task.update", "task/7", json!({"why": "as \"task/12\""})),
            (3, "task.update", "task/12", json!({})),
        ];
        write(&e, &rows);
        assert_eq!(looked_at(&e, 12), (vec![1, 3], vec![3]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_whose_number_begins_anothers_is_told_from_it() {
        let (dir, e, _) = made("times-numbers", "'done', 110, 150, 0, ''");
        let of = |ts, subject| (ts, "task.update", subject, json!({}));
        write(&e, &[of(1, "task/1"), of(2, "task/12"), of(3, "task/1")]);
        assert_eq!(looked_at(&e, 1), (vec![1, 3], vec![1, 3]));
        assert_eq!(looked_at(&e, 12), (vec![2], vec![2]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn whatever_the_records_writer_writes_of_the_task_is_looked_at() {
        let (dir, e, _) = made("times-spelled", "'done', 110, 150, 0, ''");
        let odd = json!({"title": "caf\u{e9} \u{2615} a/b \\ \"c\"\n", "n": 1.5});
        let rows = [
            (1, "task.update", "task/12", odd.clone()),
            (2, "workroom.start", "workroom", odd.clone()),
            (3, "workroom.restart", "workroom", odd.clone()),
            (4, "workroom.restart_off", "workroom", odd.clone()),
            (5, "settings.set", "settings", odd.clone()),
            (6, "agent.pause", "agent/3", odd.clone()),
            (7, "agent.resume", "agent/3", odd.clone()),
            (8, "task.update", "task/3", odd),
        ];
        write(&e, &rows);
        assert_eq!(looked_at(&e, 12), (vec![1, 2, 3, 4, 6, 7], vec![1]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_line_that_is_no_entry_and_bytes_that_are_no_text_do_as_before() {
        let (dir, e, id) = made("times-odd", "'done', 110, 150, 0, ''");
        let file = crate::paths::record_file(&e.home);
        let add = |bytes: &[u8]| {
            let mut all = std::fs::read(&file).unwrap();
            all.extend_from_slice(bytes);
            std::fs::write(&file, all).unwrap();
        };
        write(&e, &[(1, "task.update", "task/1", json!({}))]);
        add(b"{\"ts\":2,\"subject\":\"task/1\"\n\nwords \"task/1\"\n{\"ts\":3,\"subject\":\"task/1\"}\n");
        assert_eq!(looked_at(&e, 1), (vec![1, 3], vec![1, 3]));
        // Not text, in a line that no look asks for.
        add(b"{\"ts\":4,\"subject\":\"settings\xff\"}\n");
        let was = e.record_last(usize::MAX, &mut |_| true).unwrap_err();
        let now = e.task_times(id).unwrap_err();
        assert_eq!((now.status, now.text), (was.status, was.text));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_answer_is_the_same_as_when_every_line_is_read() {
        let (dir, e, first) = made("times-same", "'interrupted', 110, 480, 0, ''");
        e.db(|c| {
            for n in 2..=12 {
                db::exec(c, "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 't', 'p', 'idle', ?1)", params![100 + n])?;
            }
            // All have ended, so that the answer does not move with the clock.
            db::exec(c, "INSERT INTO events (ts, task_id, session_id, kind, data) SELECT 900, id, 0, 'state', '{\"state\": \"discarded\"}' FROM tasks", [])?;
            db::exec(c, "UPDATE tasks SET state = 'discarded'", [])
        })
        .unwrap();
        let rows = [
            (50, "workroom.start", "workroom", json!({})),
            (120, "task.start", "task/1", json!({})),
            (130, "task.start", "task/12", json!({})),
            (200, "workflow.flag", "task/12", json!({"from": "task/1"})),
            (300, "workroom.restart", "workroom", json!({})),
            (310, "workroom.restart_off", "workroom", json!({})),
            (400, "workroom.restart", "workroom", json!({})),
            (480, "workroom.start", "workroom", json!({})),
            (500, "finish.line", "task/2", json!({"about": "task/12"})),
            (600, "agent.pause", "agent/3", json!({"stopped": [12]})),
            (700, "agent.resume", "agent/3", json!({"went_on": [12]})),
            (950, "task.start", "task/2", json!({})),
        ];
        write(&e, &rows);
        let file = crate::paths::record_file(&e.home);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text + "no entry \"task/1\"\n\n{\"ts\":1\n").unwrap();
        // Every line holds the empty mark.
        let every = [String::new()];
        for id in first..=12 {
            let whole = e.times_marked(id, &every).unwrap();
            assert_eq!(e.task_times(id).unwrap(), whole, "task {id}");
        }
        // And it is an answer that the entries of each kind had a part in.
        let waits = |id| {
            let of = e.task_times(id).unwrap()["lines"].clone();
            of.to_string()
        };
        assert!(waits(1).contains("\"restart\""), "{}", waits(1));
        assert!(waits(2).contains("\"finish_line\""), "{}", waits(2));
        for why in ["\"choice\"", "\"pause\""] {
            assert!(waits(12).contains(why), "{}", waits(12));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cost_no_program_said_is_not_known_and_never_nothing() {
        let turn =
            |cost: Value, why: &str| json!({"state": "done", "cost_usd": cost, "no_cost": why});
        let none = costs(&[turn(Value::Null, "it names none")]);
        assert_eq!(
            none,
            json!({"cost_usd": null, "turns_without_cost": 1, "no_cost": "it names none"})
        );
        let some = costs(&[turn(json!(0.5), ""), turn(Value::Null, "it names none")]);
        assert_eq!(
            (&some["cost_usd"], &some["turns_without_cost"]),
            (&json!(0.5), &json!(1))
        );
        assert_eq!(costs(&[])["cost_usd"].to_string(), "0.0");
        // A turn that runs has said no cost yet: alone it leaves the sum not known, and it is not counted as without one.
        let runs = json!({"state": "running", "cost_usd": null, "no_cost": ""});
        let first = costs(std::slice::from_ref(&runs));
        assert_eq!(
            (&first["cost_usd"], &first["turns_without_cost"]),
            (&Value::Null, &json!(0))
        );
        assert_eq!(costs(&[turn(json!(0.5), ""), runs])["cost_usd"], 0.5);
        // What was searched for the task is in it, and one that is not known is said.
        let searches = [turn(json!(0.25), ""), turn(Value::Null, "cut")];
        assert_eq!(
            with_searches(&[turn(Value::Null, "it names none")], &searches),
            json!({"cost_usd": 0.25, "turns_without_cost": 1, "searches_without_cost": 1, "no_cost": "cut; it names none"})
        );
        assert_eq!(
            with_searches(&[json!({"state": "running"})], &[])["cost_usd"],
            Value::Null
        );
    }
}
