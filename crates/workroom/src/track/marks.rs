//! Work that came back, and the person's later messages, read out of a task's events.
//!
//! A mark names the turn whose work it is about: the last that came to its own end, since a turn that was cut, stopped or
//! refused is nobody's fault, and does not hide the one before it. The rules, in the order they are below:
//!
//! - returned: a move of the workflow that takes the task further from its end, into a step where work is done. A step
//!   that waits for an answer, and the way on from it, is not a return: the workflow's own outcomes say which way is on.
//! - reopened: a person took a finished task up again. Not when that changed nothing after all.
//! - check: the project's check failed, once for each commit, and only on a commit a turn left. One nobody's turn left is
//!   the newest version brought in, or what a command made: it can fail for what others did.
//! - message: a person wrote after the first turn. Never called a fault, never added to the others. What Workroom sends
//!   again of it, after a cut or a move to another login, is no message.

use std::collections::{BTreeMap, HashMap, VecDeque};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::err;

pub const RETURNED: &str = "returned";
pub const REOPENED: &str = "reopened";
pub const CHECK: &str = "check";
pub const MESSAGE: &str = "message";
/// Not work that came back: the task has turns from before the meter, so its cost is not all known.
pub const UNMETERED: &str = "unmetered";

/// Who sent work back: an agent, the person, or the workflow itself (a command of it failed).
pub const BY_AGENT: &str = "agent";
pub const BY_PERSON: &str = "person";
pub const BY_WORKFLOW: &str = "workflow";

/// How the note begins that a turn on a finished task leaves when it changed nothing (`engine::turn::finish`): that
/// task was not reopened after all.
const STAYS_FINISHED: &str = "Nothing changed in this turn, so the task stays finished";
/// How a turn begins that goes on after a cut (`engine::rest`, `engine::recover`): the person's message is not said
/// a second time.
const AGAIN: [&str; 2] = [
    "Your last turn was cut off ",
    "Workroom was restarted while you worked on your last turn",
];
/// What the note of a move to another login says where Workroom sends what was left undone again, as the person's
/// (`engine::runs_as`).
const GOES_ON: &str = "It goes on there now";
/// How many events are read at a time.
const BATCH: i64 = 2000;
const CURSOR: &str = "track_marks";

/// What one event says of the work.
#[derive(Debug, Clone, PartialEq)]
enum Said {
    Mark(Mark),
    /// The reopening that this event told changed nothing.
    NotReopened(i64),
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Mark {
    id: i64,
    task: i64,
    turn: i64,
    ts: i64,
    kind: &'static str,
    by: &'static str,
    /// The step it was sent back from.
    step: String,
    word: String,
    head: String,
}

/// What some events said, and the last of them.
pub struct Batch {
    /// Each with the event that said it.
    said: Vec<(i64, Said)>,
    last: i64,
    /// Whether there were no more.
    pub end: bool,
}

struct Event {
    id: i64,
    ts: i64,
    task: i64,
    kind: String,
    data: Value,
}

/// A turn of a task that ran, before an event of it.
struct Before {
    turn: i64,
    step: String,
    /// It came to its own end.
    ended: bool,
    reads: bool,
    head_start: String,
    head_end: String,
}

/// The last of some turns that came to its own end and that `f` takes.
fn last(before: &[Before], f: impl Fn(&Before) -> bool) -> Option<i64> {
    let found = before.iter().rev().find(|b| b.ended && f(b));
    found.map(|b| b.turn)
}

/// Whether the way from one step to another of a workflow, as it was read, leads back into work.
pub fn leads_back(parsed: &Value, from: &str, to: &str) -> bool {
    Steps::of(parsed).back(from, to)
}

/// The steps of a workflow: how far each is from its end, and what an outcome leads to.
struct Steps {
    order: Vec<String>,
    category: HashMap<String, String>,
    outcomes: HashMap<String, HashMap<String, String>>,
    far: HashMap<String, usize>,
}

impl Steps {
    fn of(parsed: &Value) -> Steps {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let none = Vec::new();
        let steps = parsed["steps"].as_array().unwrap_or(&none);
        let mut out = Steps {
            order: steps.iter().map(|s| text(&s["id"])).collect(),
            category: HashMap::new(),
            outcomes: HashMap::new(),
            far: HashMap::new(),
        };
        // The ways into each step.
        let mut into: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for s in steps {
            let id = text(&s["id"]);
            out.category.insert(id.clone(), text(&s["category"]));
            let words: HashMap<String, String> = s["outcomes"]
                .as_object()
                .map(|o| o.iter().map(|(w, to)| (w.clone(), text(to))).collect())
                .unwrap_or_default();
            let moves = s["on"]
                .as_object()
                .into_iter()
                .flat_map(|on| on.values())
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|a| a["move_to"].as_str().map(str::to_string));
            for to in words.values().cloned().chain(moves) {
                into.entry(to).or_default().push(id.clone());
            }
            out.outcomes.insert(id, words);
        }
        let mut line: VecDeque<String> = out
            .order
            .iter()
            .filter(|id| out.category[*id] == "done")
            .cloned()
            .collect();
        for id in &line {
            out.far.insert(id.clone(), 0);
        }
        while let Some(id) = line.pop_front() {
            let next = out.far[&id] + 1;
            for from in into.get(&id).into_iter().flatten() {
                if !out.far.contains_key(from) {
                    out.far.insert(from.clone(), next);
                    line.push_back(from.clone());
                }
            }
        }
        out
    }

    fn category(&self, id: &str) -> &str {
        self.category.get(id).map_or("", String::as_str)
    }

    /// Whether the way from one step to another leads back, into a step where work is done. Where the outcomes do not
    /// say which is nearer the end, the order of the file does.
    fn back(&self, from: &str, to: &str) -> bool {
        if from == to || self.category(to) != "active" {
            return false;
        }
        let far = |id: &str| self.far.get(id).copied().unwrap_or(usize::MAX);
        let place = |id: &str| self.order.iter().position(|s| s == id);
        match far(to).cmp(&far(from)) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => place(to) < place(from),
        }
    }
}

/// The reader of events, with the workflow versions it has met.
struct Reader<'a> {
    c: &'a Connection,
    steps: HashMap<i64, std::rc::Rc<Steps>>,
}

impl Reader<'_> {
    /// The steps of the workflow a task is on; none for the built-in one, whose steps only follow the task.
    fn steps(&mut self, task: i64) -> Result<Option<std::rc::Rc<Steps>>, String> {
        if let Some(s) = self.steps.get(&task) {
            return Ok(Some(s.clone()));
        }
        let parsed: Option<String> = self
            .c
            .query_row(
                "SELECT v.parsed FROM tasks t JOIN workflow_versions v ON v.sha = t.workflow_sha \
                 WHERE t.id = ?1 AND t.workflow != ?2",
                params![task, crate::workflows::BUILTIN],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        let Some(parsed) = parsed else {
            return Ok(None);
        };
        let steps = std::rc::Rc::new(Steps::of(
            &serde_json::from_str(&parsed).unwrap_or_default(),
        ));
        self.steps.insert(task, steps.clone());
        Ok(Some(steps))
    }

    /// The turns of a task that had begun before an event, oldest first. A turn begins with the event of its prompt.
    fn before(&self, e: &Event) -> Result<Vec<Before>, String> {
        let mut st = self
            .c
            .prepare_cached(
                "SELECT m.turn_id, m.step, COALESCE(t.read_only, 0), COALESCE(t.head_start, ''), COALESCE(t.head_end, ''), \
                   m.state = 'done' \
                 FROM meter m LEFT JOIN turns t ON t.id = m.turn_id WHERE m.task_id = ?1 AND m.state != ?2 \
                 AND m.turn_id <= COALESCE((SELECT json_extract(data, '$.turn') FROM events \
                   WHERE kind = 'prompt' AND task_id = ?1 AND id < ?3 ORDER BY id DESC LIMIT 1), 0) ORDER BY m.turn_id",
            )
            .map_err(err)?;
        let found = st
            .query_map(params![e.task, crate::budgets::NOT_STARTED, e.id], |r| {
                Ok(Before {
                    turn: r.get(0)?,
                    step: r.get(1)?,
                    reads: r.get::<_, i64>(2)? != 0,
                    head_start: r.get(3)?,
                    head_end: r.get(4)?,
                    ended: r.get(5)?,
                })
            })
            .map_err(err)?;
        found.collect::<Result<_, _>>().map_err(err)
    }

    fn read(&mut self, e: &Event) -> Result<Option<Said>, String> {
        match e.kind.as_str() {
            "note" if e.data["moved"].is_object() => self.moved(e),
            "note" if e.data["reopened"] == true => self.reopened(e),
            "note" if e.data["comment"] == true && e.data["by"] == BY_PERSON => self.message(e),
            "note"
                if e.data["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with(STAYS_FINISHED)) =>
            {
                self.not_reopened(e)
            }
            "check" if e.data["state"] == "failed" => self.check(e),
            "prompt" if e.data["by"] == BY_PERSON => self.message(e),
            _ => Ok(None),
        }
    }

    fn moved(&mut self, e: &Event) -> Result<Option<Said>, String> {
        let moved = &e.data["moved"];
        let text = |k: &str| moved[k].as_str().unwrap_or("");
        let (from, word, trigger) = (text("from"), text("word"), text("trigger"));
        let by = match text("by") {
            // Its own event says that the task was reopened, or that it was not after all, or that finishing ended it.
            "reopen" | "unchanged" | "finish" => return Ok(None),
            // Nobody sent it back: it stood still for too long.
            _ if trigger == "stall_after" => return Ok(None),
            "workflow" if word == "command_failed" => BY_WORKFLOW,
            "workflow" if trigger == "turn_end" => BY_AGENT,
            "workflow" if trigger == "comment" => BY_PERSON,
            "workflow" => BY_WORKFLOW,
            _ => BY_PERSON,
        };
        if moved["again"] == true {
            return Ok(None);
        }
        let Some(steps) = self.steps(e.task)? else {
            return Ok(None);
        };
        // A step that has had all its tries sends the task elsewhere; the work was returned all the same.
        let to = (by == BY_PERSON)
            .then_some(text("to"))
            .or_else(|| Some(steps.outcomes.get(from)?.get(word)?.as_str()))
            .unwrap_or(text("to"));
        let mut mark = Mark {
            id: e.id,
            task: e.task,
            ts: e.ts,
            kind: RETURNED,
            by,
            step: from.into(),
            word: word.into(),
            ..Mark::default()
        };
        let ends = |id: &str| ["done", "stopped"].contains(&steps.category(id));
        if by == BY_PERSON && steps.category(from) == "done" && !ends(to) {
            mark.kind = REOPENED;
        } else if !steps.back(from, to) {
            return Ok(None);
        }
        let before = self.before(e)?;
        let step =
            |f: &dyn Fn(&Before) -> bool| before.iter().rev().find(|b| f(b)).map(|b| &b.step);
        // The work of the step it goes back to; for a step that only mends (`fix`), and had no turn yet, that of the last
        // step that worked before the one that returned it. Where all turns of that step were cut, it is nobody's: not
        // that of an earlier step, which was let through.
        let of = step(&|b| b.step == to)
            .or_else(|| step(&|b| b.step != from && !b.reads))
            .or_else(|| step(&|b| b.step != from));
        let turn = of.and_then(|of| last(&before, |b| b.step == *of));
        Ok(turn.map(|turn| Said::Mark(Mark { turn, ..mark })))
    }

    fn reopened(&mut self, e: &Event) -> Result<Option<Said>, String> {
        // Merged, closed with nothing to bring in, or discarded, as it was last closed: taking up again what was given up,
        // or an answer to ask more about it, is not work that came back.
        let was: Option<String> = self
            .c
            .prepare_cached(
                "SELECT json_extract(data, '$.state') FROM events WHERE kind = 'state' AND task_id = ?1 AND id < ?2 \
                 AND json_extract(data, '$.state') IN ('merged', 'done', 'discarded') ORDER BY id DESC LIMIT 1",
            )
            .map_err(err)?
            .query_row(params![e.task, e.id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        if was.as_deref() != Some("merged") {
            return Ok(None);
        }
        let before = self.before(e)?;
        let turn = last(&before, |b| !b.reads).or_else(|| last(&before, |_| true));
        Ok(turn.map(|turn| {
            Said::Mark(Mark {
                id: e.id,
                task: e.task,
                ts: e.ts,
                turn,
                kind: REOPENED,
                by: BY_PERSON,
                ..Mark::default()
            })
        }))
    }

    /// A turn on a finished task changed nothing: the reopening it is about is the last one told before it.
    fn not_reopened(&self, e: &Event) -> Result<Option<Said>, String> {
        self.c
            .prepare_cached(
                "SELECT id FROM events WHERE kind = 'note' AND task_id = ?1 AND id < ?2 \
                 AND json_extract(data, '$.reopened') = 1 ORDER BY id DESC LIMIT 1",
            )
            .map_err(err)?
            .query_row(params![e.task, e.id], |r| r.get(0))
            .optional()
            .map(|id| id.map(Said::NotReopened))
            .map_err(err)
    }

    fn check(&mut self, e: &Event) -> Result<Option<Said>, String> {
        let head = e.data["head"].as_str().unwrap_or("");
        let before = self.before(e)?;
        let turn = if head.is_empty() {
            last(&before, |b| {
                !b.head_end.is_empty() && b.head_end != b.head_start
            })
            .or_else(|| last(&before, |b| !b.reads))
        } else {
            // The first turn that left the commit checked: one after it that changed nothing did not make it. No other
            // turn stands in for it.
            let made = |b: &&Before| b.head_end == head && b.head_start != head;
            before.iter().find(made).map(|b| b.turn)
        };
        Ok(turn.map(|turn| {
            Said::Mark(Mark {
                id: e.id,
                task: e.task,
                ts: e.ts,
                turn,
                kind: CHECK,
                by: BY_WORKFLOW,
                head: head.into(),
                ..Mark::default()
            })
        }))
    }

    fn message(&mut self, e: &Event) -> Result<Option<Said>, String> {
        let turn = e.data["turn"].as_i64().unwrap_or(0);
        if turn != 0 && e.data["steered"] != true {
            // A turn keeps what was asked without the words a start again put around it: where those differ, it is one.
            let again: Option<bool> = self
                .c
                .prepare_cached(
                    "SELECT request != '' AND request != prompt FROM turns WHERE id = ?1",
                )
                .map_err(err)?
                .query_row(params![turn], |r| r.get(0))
                .optional()
                .map_err(err)?;
            let text = e.data["text"].as_str().unwrap_or("");
            if again == Some(true)
                || AGAIN.iter().any(|a| text.starts_with(a))
                || self.goes_on_elsewhere(e, turn, text)?
            {
                return Ok(None);
            }
        }
        // The turn it follows, or the running one it was put into. The task's first words follow none.
        Ok(self.before(e)?.last().map(|b| {
            Said::Mark(Mark {
                id: e.id,
                task: e.task,
                ts: e.ts,
                turn: b.turn,
                kind: MESSAGE,
                by: BY_PERSON,
                ..Mark::default()
            })
        }))
    }
}

impl Reader<'_> {
    /// Whether a prompt is what Workroom sent again when the person moved the task to another login "and go on": the
    /// first one since the note that says so, and it begins with what an earlier turn was asked. It has the person's
    /// name and no words around it, so nothing in the turn itself tells it apart.
    fn goes_on_elsewhere(&self, e: &Event, turn: i64, text: &str) -> Result<bool, String> {
        self.c
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM events WHERE kind = 'note' AND task_id = ?1 AND id < ?2 \
                   AND id > COALESCE((SELECT MAX(id) FROM events WHERE kind = 'prompt' AND task_id = ?1 AND id < ?2), 0) \
                   AND json_type(data, '$.runs_as') = 'object' AND instr(json_extract(data, '$.text'), ?3) > 0) \
                 AND EXISTS (SELECT 1 FROM (SELECT trim(CASE t.request WHEN '' THEN t.prompt ELSE t.request END, \
                       ' ' || char(9, 10, 13)) AS asked \
                     FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 AND t.id < ?4) \
                   WHERE asked != '' AND substr(?5, 1, length(asked)) = asked)",
            )
            .map_err(err)?
            .query_row(params![e.task, e.id, GOES_ON, turn, text], |r| r.get(0))
            .map_err(err)
    }
}

fn cursor(c: &Connection) -> Result<i64, String> {
    c.query_row(
        "SELECT lines FROM upkeep WHERE name = ?1",
        params![CURSOR],
        |r| r.get(0),
    )
    .optional()
    .map(|n| n.unwrap_or(0))
    .map_err(err)
}

/// Whether there are events of the kinds marks are read from past the cursor.
pub fn unread(c: &Connection) -> Result<bool, String> {
    let from = cursor(c)?;
    c.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM events INDEXED BY events_kind_task \
           WHERE kind IN ('note', 'check', 'prompt') AND id > ?1)",
    )
    .map_err(err)?
    .query_row(params![from], |r| r.get(0))
    .map_err(err)
}

/// The timestamp of the newest event read for marks (at or before the cursor, in case the cursor's event was deleted),
/// or none when no event has been read yet.
pub fn read_until(c: &Connection) -> Result<Option<i64>, String> {
    let from = cursor(c)?;
    if from <= 0 {
        return Ok(None);
    }
    c.prepare_cached("SELECT ts FROM events WHERE id <= ?1 ORDER BY id DESC LIMIT 1")
        .map_err(err)?
        .query_row(params![from], |r| r.get(0))
        .optional()
        .map_err(err)
}

/// The next events nobody has read yet, and what they say. It only reads: any connection will do.
pub fn next(c: &Connection) -> Result<Batch, String> {
    let from = cursor(c)?;
    // Found by the index alone, which has the few kinds that matter apart from the many lines agents say.
    let mut st = c
        .prepare_cached(
            "SELECT e.id, e.ts, e.task_id, e.kind, e.data FROM (SELECT id FROM events INDEXED BY events_kind_task \
               WHERE kind IN ('note', 'check', 'prompt') AND id > ?1 ORDER BY id LIMIT ?2) AS n \
             JOIN events e ON e.id = n.id ORDER BY e.id",
        )
        .map_err(err)?;
    let mut reader = Reader {
        c,
        steps: HashMap::new(),
    };
    let mut batch = Batch {
        said: Vec::new(),
        last: from,
        end: false,
    };
    let mut found = st.query(params![from, BATCH]).map_err(err)?;
    let mut n = 0;
    while let Some(r) = found.next().map_err(err)? {
        n += 1;
        let data: String = r.get(4).map_err(err)?;
        let e = Event {
            id: r.get(0).map_err(err)?,
            ts: r.get(1).map_err(err)?,
            task: r.get(2).map_err(err)?,
            kind: r.get(3).map_err(err)?,
            data: serde_json::from_str(&data).unwrap_or_default(),
        };
        batch.last = e.id;
        if e.task != 0 {
            batch.said.extend(reader.read(&e)?.map(|said| (e.id, said)));
        }
    }
    batch.end = n < BATCH;
    Ok(batch)
}

/// Keep what a batch said, and that its events are read. Two looks at once may have read the same events: whichever
/// comes second, in whole or in part, changes nothing by those the first has kept.
pub fn keep(c: &Connection, batch: &Batch, now: i64) -> Result<(), String> {
    // Most looks find nothing new, and take no lock for it.
    if batch.last <= cursor(c)? {
        return Ok(());
    }
    let tx = crate::db::write_tx(c)?;
    let read = cursor(&tx)?;
    if batch.last <= read {
        return Ok(());
    }
    for (_, said) in batch.said.iter().filter(|(event, _)| *event > read) {
        match said {
            Said::Mark(m) => tx.execute(
                "INSERT OR IGNORE INTO work_marks (id, task_id, turn_id, ts, kind, by, step, word, head) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 WHERE ?5 != 'check' OR NOT EXISTS \
                   (SELECT 1 FROM work_marks WHERE task_id = ?2 AND kind = 'check' AND head = ?9)",
                params![m.id, m.task, m.turn, m.ts, m.kind, m.by, m.step, m.word, m.head],
            ),
            // A mark's id is its event's.
            Said::NotReopened(event) => tx.execute(
                "DELETE FROM work_marks WHERE id = ?1 AND kind = ?2",
                params![event, REOPENED],
            ),
        }
        .map_err(err)?;
    }
    tx.execute(
        "INSERT INTO upkeep (name, stage, lines, ts) VALUES (?1, 'reading', ?2, ?3) \
         ON CONFLICT (name) DO UPDATE SET lines = excluded.lines, ts = excluded.ts",
        params![CURSOR, batch.last, now],
    )
    .map_err(err)?;
    tx.commit().map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_until_uses_newest_event_up_to_cursor_when_cursor_event_is_gone() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO events (id, ts, task_id, session_id, kind, data) VALUES
               (2, 100, 1, 1, 'note', '{}'),
               (4, 200, 1, 1, 'note', '{}'),
               (6, 300, 1, 1, 'note', '{}');",
        )
        .unwrap();
        assert_eq!(read_until(&c).unwrap(), None);
        c.execute(
            "INSERT INTO upkeep (name, stage, lines, ts) VALUES (?1, 'reading', 5, 250)",
            params![CURSOR],
        )
        .unwrap();
        assert_eq!(read_until(&c).unwrap(), Some(200));
    }
}
