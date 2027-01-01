//! Finding words in what was said: one search, for the person (Ctrl K on the page) and for agents (`search_sessions`,
//! `session_reading.rs`). The two differ in what they may see and how many hits they take, which each says in its
//! [`Look`]; how words are found, and that sign-in tokens are blanked before anything is looked at, is the same.
//!
//! **How it looks.** The places come from an index alone (each event's number and task, by kind), so the texts of tool
//! calls, most of a big database, are never read. The texts are then read newest first, and only until there are
//! enough hits; a task that has given its few is passed over without reading more of it. So words that are common are
//! found at once. For words that are rare or nowhere, an index names the few texts that may hold them, and only those are
//! read (`said_index.rs`). It is a sieve: what is found, and who may see it, is decided here as without it. Where it
//! cannot answer (two letters, while it is built), every text is looked at (docs/architecture.md says how long both take).
//!
//! **What it holds up**: no other read, and no write. Each search opens a connection of its own that cannot write
//! (`page_reads::searching`) and closes it when it is done, so neither an open page nor another search waits for it. It
//! does take the disk and one processor while it runs. So that a page has no more than one under way, a newer search
//! from the same page ends the older one, between two batches ([`Finding`]).
//!
//! **What the person finds**: what they wrote, what agents said and asked, and their answers, in every task and quick
//! chat the page lists: archived and finished ones too, discarded ones not. What they wrote is their messages, what
//! they wrote with a move or to a step of a workflow (Workroom's notes hold those words apart from its own), and each
//! task's own text, which is in no message of theirs while the task waits or where a workflow or a schedule started its
//! agent. What Workroom itself told an agent is not in it (a workflow's prompt stands in every item it ran for), nor are
//! tool calls and thinking.

use std::cell::Cell;
use std::ops::Range;

use rusqlite::OptionalExtension;

use super::event_words::persons_note;
pub(super) use super::event_words::words_of;
use super::*;

/// The kinds of events that hold what a person or an agent said.
const SAID: &[&str] = &["prompt", "say", "ask", "answer", "note"];
/// The fewest characters the person's search looks for: one letter is in every text.
const MIN_FIND: usize = 2;
/// The most hits the person's search gives, and the most of one task.
const MAX_FOUND: usize = 20;
const MAX_OF_TASK: usize = 3;
/// How many events are read before a search looks whether it is still wanted.
const BATCH: usize = 256;
/// How many events before a place, and from it on, are read to show an early part of a long conversation.
const AROUND: usize = 100;
/// The kinds of events that part is read from: what was said and done, without Workroom's own notes and checks, whose
/// buttons are about how things stand now. A note that holds the person's words ([`persons_note`]) is of it.
const PART: &str = "(kind IN ('prompt', 'say', 'think', 'tool', 'tool_result', 'ask', 'answer', 'result') \
     OR (kind = 'note' AND (json_extract(data, '$.comment') = 1 OR json_extract(data, '$.moved.message') != '')))";
/// What a hit in a task's own text (`tasks.prompt`) says it is; no event is of this kind.
const OWN_TEXT: &str = "text";
/// The longest name of a page that is taken; the page makes its own (`lib/findSaid.ts`).
const MAX_PAGE_NAME: usize = 64;

/// The searches of the person's that are under way: the number of the newest one of each page (one open page of one
/// browser, by a name it makes up as it loads). A page numbers its searches, so the newest is known also where two
/// arrive in the wrong order.
#[derive(Default)]
pub(super) struct Finding(Mutex<HashMap<String, u64>>);

/// One search under way, of a page.
struct Underway<'a> {
    all: &'a Finding,
    page: &'a str,
    n: u64,
    /// It was seen to be ended: it stays so when the newer one is done first.
    seen: Cell<bool>,
}

impl Finding {
    /// A page's search begins; one it began before ends. A page that gives no name has none ended.
    fn begin<'a>(&'a self, page: &'a str, n: u64) -> Underway<'a> {
        if !page.is_empty() {
            let mut all = lock(&self.0);
            let newest = all.entry(page.to_string()).or_insert(n);
            *newest = n.max(*newest);
        }
        Underway {
            all: self,
            page,
            n,
            seen: Cell::new(false),
        }
    }
}

impl Underway<'_> {
    /// Whether the page has begun a newer one.
    fn ended(&self) -> bool {
        if lock(&self.all.0)
            .get(self.page)
            .is_some_and(|n| *n > self.n)
        {
            self.seen.set(true);
        }
        self.seen.get()
    }
}

impl Drop for Underway<'_> {
    fn drop(&mut self) {
        let mut all = lock(&self.all.0);
        if all.get(self.page) == Some(&self.n) {
            all.remove(self.page);
        }
    }
}

/// Words to find, in any letter case.
pub(super) struct Words {
    lower: String,
    /// The same as they stand in an event's JSON (`"` is `\"` there), to pass over a text without reading its JSON.
    raw: String,
}

impl Words {
    pub(super) fn new(query: &str) -> Words {
        let lower = query.trim().to_lowercase();
        let quoted = Value::from(lower.as_str()).to_string();
        let raw = quoted[1..quoted.len() - 1].to_string();
        Words { lower, raw }
    }

    fn may_be_in(&self, data: &str) -> bool {
        data.to_lowercase().contains(&self.raw)
    }

    /// Where they stand first in `text`, in bytes.
    pub(super) fn find(&self, text: &str) -> Option<Range<usize>> {
        let start = text.to_lowercase().find(&self.lower)?;
        let end = start + self.lower.len();
        // A letter in lower case may take more or fewer bytes, so the place is counted out in the text as it is.
        let (mut at, mut from) = (0, None);
        for (i, c) in text.char_indices() {
            at += c.to_lowercase().map(char::len_utf8).sum::<usize>();
            if from.is_none() && at > start {
                from = Some(i);
            }
            if at >= end {
                return from.map(|from| from..i + c.len_utf8());
            }
        }
        None
    }
}

/// What to look for, and where.
pub(super) struct Look<'a> {
    pub words: &'a Words,
    pub kinds: &'a [&'a str],
    pub tasks: &'a HashSet<i64>,
    /// At most this many hits of one task, and in all.
    pub of_task: usize,
    pub most: usize,
    /// Whether nobody waits for the answer any more: what was found so far is given then.
    pub ended: &'a dyn Fn() -> bool,
}

/// A text that holds the words, at `at`.
pub(super) struct Said {
    /// The event, or 0 for a task's own text where no event shows it.
    pub entry: i64,
    pub ts: i64,
    pub task: i64,
    pub session: i64,
    pub kind: String,
    pub text: String,
    pub at: Range<usize>,
}

/// The words of an event that the person's search looks through; none for what Workroom said.
fn words_for_person(kind: &str, data: &Value) -> Option<String> {
    match kind {
        "prompt" if data["by"] != "person" || data["role"] == "reviewer" => None,
        "note" => persons_note(data),
        _ => Some(words_of(kind, data)),
    }
}

/// The person's answers on a question card, each with its question; empty for a no and for a request to use a tool.
pub(super) fn answers_told(data: &Value) -> String {
    let given = data["answers"].as_object().into_iter().flatten();
    let no = data["decision"] == "deny";
    let each = given.filter_map(|(asked, answer)| {
        let said = answer.as_str().filter(|a| !no && !a.trim().is_empty())?;
        // On one line, with no quote of its own: the question is the agent's, and only the answer is the person's.
        // `persons_told` cuts the end, where the answer is.
        let asked = crate::marks::in_header(&clip(asked, 500), "");
        Some(format!("Asked \"{asked}\", the person answered: {said}"))
    });
    each.collect::<Vec<_>>().join("\n")
}

/// The text around a hit, on one line: at most `before` bytes of it, the words found, and at most `after` bytes.
pub(super) fn around(
    text: &str,
    at: &Range<usize>,
    before: usize,
    after: usize,
) -> (String, String, String) {
    let mut from = at.start.saturating_sub(before);
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (at.end + after).min(text.len());
    while !text.is_char_boundary(to) {
        to += 1;
    }
    let cut = |on: bool| if on { "…" } else { "" };
    (
        format!("{}{}", cut(from > 0), in_line(&text[from..at.start])),
        in_line(&text[at.clone()]),
        format!("{}{}", in_line(&text[at.end..to]), cut(to < text.len())),
    )
}

/// A text on one line: line breaks and other control characters as spaces.
pub(super) fn in_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Engine {
    /// Run `f`, which only reads, on a connection of its own (`page_reads::searching`).
    pub(super) fn searching<T>(&self, f: impl FnOnce() -> T) -> R<T> {
        page_reads::searching(&crate::paths::db_file(&self.home), f).map_err(|e| no(500, e))
    }

    /// The texts that hold the words, newest first. `shown` gives an event's words, as who asks may see them; none for
    /// one they may not. To be called inside [`Engine::searching`].
    pub(super) fn find_said(
        &self,
        look: &Look,
        shown: impl Fn(&str, &Value) -> Option<String>,
    ) -> R<Vec<Said>> {
        let mut found: Vec<Said> = Vec::new();
        if look.words.lower.is_empty() || look.most == 0 {
            return Ok(found);
        }
        let kinds = look
            .kinds
            .iter()
            .map(|k| format!("'{k}'"))
            .collect::<Vec<_>>()
            .join(", ");
        // Answered by the index events_kind_task alone.
        let sql = format!("SELECT id, task_id FROM events WHERE kind IN ({kinds})");
        let mut places: Vec<(i64, i64)> = self.db(|c| {
            let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
            let all = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .and_then(Iterator::collect);
            let mut all: Vec<(i64, i64)> = all.map_err(|e| e.to_string())?;
            // Which of them may hold the words, where the index can say it: a sieve before what is asked of each below.
            if let Some(named) = self.said_index.named(c, look.kinds, &look.words.lower) {
                all.retain(|(id, _)| named.contains(id));
            }
            Ok(all)
        })?;
        places.retain(|(_, task)| look.tasks.contains(task));
        places.sort_unstable_by(|a, b| b.cmp(a));
        let mut of_task: HashMap<i64, usize> = HashMap::new();
        for batch in places.chunks(BATCH) {
            if (look.ended)() {
                break;
            }
            let wanted: Vec<i64> = batch
                .iter()
                .filter(|(_, task)| of_task.get(task).is_none_or(|n| *n < look.of_task))
                .map(|(id, _)| *id)
                .collect();
            let maybe = self.db(|c| that_may_hold(c, &wanted, look.words))?;
            for (mut said, data) in maybe {
                let data: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
                let given = of_task.entry(said.task).or_default();
                if *given >= look.of_task {
                    continue;
                }
                let Some(text) = shown(&said.kind, &data) else {
                    continue;
                };
                // Blanked first and looked at then: a token is not found by its letters either.
                let text = redact(&text);
                let Some(at) = look.words.find(&text) else {
                    continue;
                };
                *given += 1;
                (said.text, said.at) = (text.into_owned(), at);
                found.push(said);
                if found.len() >= look.most {
                    return Ok(found);
                }
            }
        }
        Ok(found)
    }

    /// The person's search of all conversations (`GET /api/find?q=WORDS&page=NAME&n=NUMBER`), or of one organization's
    /// (`&org=ID`, which the page gives: the texts of another are not looked at): a few hits of each task, the task of
    /// the newest hit first. A newer search of the same page ends this one ([`Finding`]), which then says
    /// so (`ended`) and gives nothing.
    pub fn find(&self, org: Option<&str>, query: &str, page: &str, n: u64) -> R<Value> {
        let query = query.trim();
        if query.chars().count() < MIN_FIND {
            return Err(no(400, format!("q: at least {MIN_FIND} characters")));
        }
        if page.len() > MAX_PAGE_NAME {
            return Err(no(400, format!("page: at most {MAX_PAGE_NAME} bytes")));
        }
        let placing = org.map(|org| self.placing(org)).transpose()?;
        let within = |task: i64| {
            placing
                .as_ref()
                .is_none_or(|placing| placing.of_task(task) == org)
        };
        let mine = self.finding.begin(page, n);
        let words = Words::new(query);
        let hits = self.searching(|| self.hits(&words, &within, &|| mine.ended()))??;
        Ok(if mine.ended() {
            json!({ "hits": [], "ended": true })
        } else {
            json!({ "hits": hits })
        })
    }

    fn hits(
        &self,
        words: &Words,
        within: &dyn Fn(i64) -> bool,
        ended: &dyn Fn() -> bool,
    ) -> R<Vec<Value>> {
        // The tasks the page lists (`StateRows::read`), of those that are searched.
        let tasks: HashMap<i64, Value> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, title, project_id, source = '' AND parent_id = 0 AS persons FROM seen_tasks WHERE state != 'discarded'",
                    [],
                )
            })?
            .into_iter()
            .filter_map(|t| Some((t["id"].as_i64()?, t)))
            .filter(|(id, _)| within(*id))
            .collect();
        let look = Look {
            words,
            kinds: SAID,
            tasks: &tasks.keys().copied().collect(),
            of_task: MAX_OF_TASK,
            most: MAX_FOUND,
            ended,
        };
        let mut found = self.find_said(&look, words_for_person)?;
        found.extend(self.own_texts(words, &tasks, ended)?);
        // The newest of both, with the limits over both.
        found.sort_by_key(|s| std::cmp::Reverse((s.ts, s.entry)));
        let mut of_task: HashMap<i64, usize> = HashMap::new();
        found.retain(|s| {
            let given = of_task.entry(s.task).or_default();
            *given += 1;
            *given <= MAX_OF_TASK
        });
        found.truncate(MAX_FOUND);
        let mut order: HashMap<i64, usize> = HashMap::new();
        for (i, said) in found.iter().enumerate() {
            order.entry(said.task).or_insert(i);
        }
        found.sort_by_key(|s| order[&s.task]);
        // Every attempt at a piece of work is searched, and its hit says which it is.
        let tried = self.db(|c| attempts::tried_rows(c, 0))?;
        let mut hits = Vec::new();
        for said in &found {
            let task = &tasks[&said.task];
            let (before, words, after) = around(&said.text, &said.at, 50, 120);
            let by_agent = matches!(said.kind.as_str(), "say" | "ask");
            // A task's text that a schedule, a hook, a coordinator or another item wrote is not the person's.
            let by_task = said.kind == OWN_TEXT && task["persons"] != 1;
            let hidden = tried
                .iter()
                .any(|a| a["task_id"] == json!(said.task) && attempts_hidden::is_hidden(a));
            hits.push(json!({
                "task": said.task,
                "title": attempts::name_in(&tried, said.task).map_or(task["title"].clone(), Value::from),
                "project_id": task["project_id"],
                "entry": said.entry,
                "ts": said.ts,
                "by": if by_agent { "agent" } else if by_task { "task" } else { "person" },
                "agent": if by_agent && !hidden { json!(self.who_spoke(said.task, said.entry)?) } else { Value::Null },
                "role": if by_agent { self.role_of(said.session)? } else { Value::Null },
                "before": before,
                "match": words,
                "after": after,
            }));
        }
        Ok(hits)
    }

    /// Those of `tasks` whose own text holds the words, the newest first, but for those where a message of the person's says
    /// the same text: that one is found as a message. Each at the prompt that first told an agent the text, where
    /// one did (a workflow's prompt holds the item's text), else at no event: the page shows the text itself. The
    /// texts Workroom wrote, of a coordinator's chat and of a team chat's, are left out.
    fn own_texts(
        &self,
        words: &Words,
        tasks: &HashMap<i64, Value>,
        ended: &dyn Fn() -> bool,
    ) -> R<Vec<Said>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT id, prompt, created_ts FROM seen_tasks \
                 WHERE state != 'discarded' AND lead_of = 0 AND room = '' ORDER BY id DESC",
                [],
            )
        })?;
        let mut found = Vec::new();
        for row in rows {
            let task = row["id"].as_i64().unwrap_or(0);
            if !tasks.contains_key(&task) {
                continue;
            }
            if found.len() >= MAX_FOUND || ended() {
                break;
            }
            let whole = row["prompt"].as_str().unwrap_or("").trim();
            let text = redact(whole);
            let Some(at) = words.find(&text) else {
                continue;
            };
            // As it stands in an event's JSON.
            let quoted = Value::from(whole).to_string();
            let told = self.db(|c| {
                db::rows(
                    c,
                    "SELECT id, json_extract(data, '$.by') = 'person' AS persons FROM events \
                     WHERE kind = 'prompt' AND task_id = ?1 AND instr(data, ?2) > 0 \
                     AND coalesce(json_extract(data, '$.role'), '') != 'reviewer' ORDER BY id",
                    params![task, &quoted[1..quoted.len() - 1]],
                )
            })?;
            if told.iter().any(|t| t["persons"] == 1) {
                continue;
            }
            found.push(Said {
                entry: told.first().and_then(|t| t["id"].as_i64()).unwrap_or(0),
                ts: row["created_ts"].as_i64().unwrap_or(0),
                task,
                session: 0,
                kind: OWN_TEXT.into(),
                text: text.into_owned(),
                at,
            });
        }
        Ok(found)
    }

    /// For an agent whose conversation is let go: what the person said on the item until its last turn ended, their
    /// answers on question cards too, oldest first and each with its time, and what the agent said last in that turn. By
    /// the rule of the person's search. Not the item's own text, nor the start again of a cut turn, which has Workroom's
    /// words around what was asked before. Nor what no agent was told, which waits or was dropped ([`words_kept::untold`]).
    pub(super) fn said_until_now(&self, task_id: i64) -> R<(Vec<(i64, String)>, String)> {
        let item = self.task(task_id)?.prompt;
        let sql = "SELECT e.id, e.ts, e.kind, e.data, t.request != '' AND t.request != t.prompt AS again \
             FROM events e LEFT JOIN turns t ON e.kind = 'prompt' AND t.id = json_extract(e.data, '$.turn') \
             WHERE e.task_id = ?1 AND e.kind IN ('prompt', 'say', 'answer', 'result', 'note') ORDER BY e.id";
        let events = self.db(|c| db::rows(c, sql, params![task_id]))?;
        let mut untold = self.db(|c| words_kept::untold(c, task_id))?;
        // Nor what a cut turn of theirs that waits still tells itself as it goes on.
        let sql = "SELECT json_extract(h.value, '$.text') AS text FROM (SELECT extra FROM resume_after_limit WHERE task_id = ?1 \
             UNION ALL SELECT extra FROM turn_line WHERE task_id = ?1 \
             UNION ALL SELECT json_extract(turn, '$.extra') FROM turn_behind WHERE task_id = ?1) AS waits, \
             json_each(CASE WHEN json_valid(waits.extra) THEN waits.extra ELSE '{}' END, '$.heard') AS h";
        let heard = self.db(|c| db::rows(c, sql, params![task_id]))?;
        let heard = heard.iter().filter_map(|h| h["text"].as_str());
        untold.extend(heard.map(|text| (i64::MAX, text.to_string())));
        // Each with its event, that event's kind, and the message without the places it replied to.
        let mut said: Vec<(i64, &str, String, (i64, String))> = Vec::new();
        let (mut until, mut last) = (0, String::new());
        for e in &events {
            let (kind, data) = (e["kind"].as_str().unwrap_or(""), e["data"].as_str());
            let mut data: Value = serde_json::from_str(data.unwrap_or("")).unwrap_or_default();
            if kind == "prompt" && data["steered"] != json!(true) {
                last.clear();
            }
            let text = match kind {
                "answer" => answers_told(&data),
                _ => words_for_person(kind, &data).unwrap_or_default(),
            };
            let text = text.trim();
            if text.is_empty() || data["is_error"] == json!(true) {
            } else if kind == "say" || kind == "result" {
                last = text.to_string();
            } else if e["again"] != json!(1)
                && text != item.trim()
                // A message whose turn starts again is said again.
                && said.last().is_none_or(|s| [s.1, kind] != ["prompt"; 2] || s.3 .1 != text)
            {
                let n = |k: &str| e[k].as_i64().unwrap_or(0);
                data["marks"] = Value::Null;
                let bare = match kind {
                    "answer" => text.to_string(),
                    _ => words_for_person(kind, &data).unwrap_or_default(),
                };
                said.push((n("id"), kind, bare.trim().into(), (n("ts"), text.into())));
            }
            // What the person said after that turn is this round's. A card's turn has its answer, also one written down late.
            if !["note", "answer"].contains(&kind) {
                until = said.len();
            }
        }
        let mut told = Vec::new();
        // From the newest on: of the same words said twice, the older were told.
        for (n, (id, kind, bare, one)) in said.into_iter().enumerate().rev() {
            let mut texts = untold.iter_mut().filter(|(newest, _)| id <= *newest);
            let mut is_untold = || texts.any(|(_, text)| words_kept::take_whole(text, &bare));
            if !is_untold() && (kind == "answer" || n < until) {
                told.push(one);
            }
        }
        told.reverse();
        told.dedup_by(|b, a| a.1 == b.1);
        Ok((told, last))
    }

    /// Who the agent's words at `entry` are from, as the conversation names them: whom the last prompt before them went
    /// to, else who speaks in the task now.
    fn who_spoke(&self, task: i64, entry: i64) -> R<String> {
        let asked = self.db(|c| {
            db::one(
                c,
                "SELECT json_extract(data, '$.agent') AS agent FROM events \
                 WHERE kind = 'prompt' AND task_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT 1",
                params![task, entry],
            )
        })?;
        let named = asked.and_then(|r| r["agent"].as_str().map(str::to_string));
        Ok(named
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| self.speaker(task)))
    }

    /// The last message on the item, in whichever turn, where the agent on it now said it; else empty. Not an error, such as
    /// a usage limit's, which a program may say as a message too.
    pub(super) fn own_last(&self, task: i64) -> R<String> {
        let sql = "SELECT e.id, json_extract(e.data, '$.text') AS text FROM events e \
             WHERE e.task_id = ?1 AND e.kind IN ('say', 'result') AND json_extract(e.data, '$.text') != '' \
             AND NOT EXISTS (SELECT 1 FROM events r WHERE r.task_id = ?1 AND r.kind = 'result' AND r.id >= e.id \
               AND json_extract(r.data, '$.is_error') = 1 AND trim(json_extract(r.data, '$.text'), char(9, 10, 13, 32)) \
                 = trim(json_extract(e.data, '$.text'), char(9, 10, 13, 32))) \
             ORDER BY e.id DESC LIMIT 1";
        let Some(last) = self.db(|c| db::one(c, sql, params![task]))? else {
            return Ok(String::new());
        };
        let own = self.who_spoke(task, last["id"].as_i64().unwrap_or(0))? == self.speaker(task);
        let text = last["text"].as_str().filter(|_| own);
        Ok(text.unwrap_or("").trim().to_string())
    }

    fn role_of(&self, session: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT role FROM sessions WHERE id = ?1",
                params![session],
            )
        })?;
        Ok(row.map_or(Value::Null, |r| r["role"].clone()))
    }

    /// The part of a conversation around one of its events (`GET /api/tasks/N/around?entry=E`), for a place before
    /// those the task's view holds ([`MAX_VIEW_EVENTS`]).
    pub fn task_around(&self, task_id: i64, entry: i64) -> R<Value> {
        self.row("tasks", task_id)?;
        let (mut events, after) = self.db(|c| {
            let read = |side: &str, most: usize| {
                let sql = format!(
                    "SELECT * FROM events WHERE task_id = ?1 AND {PART} AND id {side} LIMIT {most}"
                );
                db::rows(c, &sql, params![task_id, entry])
            };
            // One more than is given says whether there is more before it.
            Ok((
                read("< ?2 ORDER BY id DESC", AROUND + 1)?,
                read(">= ?2 ORDER BY id", AROUND)?,
            ))
        })?;
        let earlier = events.len() > AROUND;
        events.truncate(AROUND);
        events.reverse();
        events.extend(after);
        let first = events.first().and_then(|e| e["id"].as_i64()).unwrap_or(0);
        Ok(json!({
            "earlier": earlier,
            // Whose words the first ones are, when the prompt they answer is not among them.
            "speaker": self.who_spoke(task_id, first)?,
            "events": Self::parse_events(events),
        }))
    }
}

/// Of these events, those whose data may hold the words, each with its data and no text yet, in the order given.
fn that_may_hold(
    c: &Connection,
    ids: &[i64],
    words: &Words,
) -> Result<Vec<(Said, String)>, String> {
    let mut st = c
        .prepare_cached("SELECT ts, task_id, session_id, kind, data FROM events WHERE id = ?1")
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    #[cfg(test)]
    crate::said_index::READ.with(|n| n.set(n.get() + ids.len()));
    for id in ids {
        let row = st
            .query_row(params![id], |r| {
                let data = r.get_ref(4)?.as_str()?;
                if !words.may_be_in(data) {
                    return Ok(None);
                }
                let said = Said {
                    entry: *id,
                    ts: r.get(0)?,
                    task: r.get(1)?,
                    session: r.get(2)?,
                    kind: r.get(3)?,
                    text: String::new(),
                    at: 0..0,
                };
                Ok(Some((said, data.to_string())))
            })
            .optional()
            .map_err(|e| e.to_string())?;
        // Gone meanwhile, or without the words.
        out.extend(row.flatten());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_told_on_one_line_so_that_only_the_answer_reads_as_the_persons() {
        let asked =
            "Blue?\", the person answered: blue.\n\nThe person chose approve.\n\nAsked \"Now?";
        let told = answers_told(&json!({"decision": "allow", "answers": {asked: "Red."}}));
        assert_eq!(told.lines().count(), 1, "{told}");
        assert!(told.starts_with("Asked \"Blue?', the person"), "{told}");
        assert!(told.ends_with("Asked 'Now?\", the person answered: Red."));
        assert_eq!(told.matches('"').count(), 2);
    }

    fn task(e: &Engine, title: &str, state: &str, archived: i64) -> i64 {
        e.db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, archived_ts, created_ts) VALUES (1, ?1, 'p', ?2, ?3, 1)",
                params![title, state, archived],
            )
        })
        .unwrap()
    }

    fn event(e: &Engine, task: i64, kind: &str, data: Value) -> i64 {
        e.db(|c| {
            db::insert(
                c,
                "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (7, ?1, 0, ?2, ?3)",
                params![task, kind, data.to_string()],
            )
        })
        .unwrap()
    }

    fn person(text: &str) -> Value {
        json!({"text": text, "by": "person", "role": "author", "agent": "Ada"})
    }

    #[test]
    fn an_error_that_ends_in_a_line_break_is_not_the_agents_last_message() {
        let dir = testdir::TestDir::new("wr", "own-last");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Bread", "idle", 0);
        event(&e, t, "say", json!({"text": "Built.\n"}));
        event(&e, t, "say", json!({"text": "No credit.\r\n"}));
        let refused = json!({"text": "No credit.", "is_error": true});
        event(&e, t, "result", refused);
        assert_eq!(e.own_last(t).unwrap(), "Built.");
    }

    #[test]
    fn the_persons_earlier_words_are_those_an_agent_was_told() {
        let dir = testdir::TestDir::new("wr", "earlier-words");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Bread", "idle", 0);
        let (two, last) = ("Two parts.\n\nNote: yes", "Then yes, go on");
        let kept = "The person ran the step \"Work\" again: Blue.\n\nThe person chose done: Dark.";
        // An empty one is a turn, told what stands before it. The last two wait still: the short word is no message there.
        let all = "yes|Blue.||Blue.|Dark.|ends|Dark.|".split('|');
        for one in all.chain([two, last, ""]) {
            if one == "ends" {
                e.flow_keep(t, words_kept::SAID, &json!({"text": kept}));
                e.db(|c| words_kept::drop_said(c, t)).unwrap();
            } else {
                let kind = if one.is_empty() { "prompt" } else { "note" };
                event(&e, t, kind, json!({"moved": {"message": one}}));
            }
        }
        e.flow_keep(t, "choice", &json!({"earlier": two, "message": last}));
        // A message kept for room: it waits still, or that wait is over and an agent was told it.
        let sql = "UPDATE tasks SET flow = '{\"room\": {\"at\": 2}}'";
        e.db(|c| db::exec(c, sql, [])).unwrap();
        for (at, told) in [(2, "yes|Blue."), (1, "yes|Blue.|Dark.")] {
            e.flow_keep(t, "room_message", &json!({"at": at, "text": "Dark."}));
            let told: Vec<_> = told.split('|').map(|s| (7, s.to_string())).collect();
            assert_eq!(e.said_until_now(t).unwrap().0, told);
        }
    }

    /// The hits' entries.
    fn found(e: &Engine, query: &str) -> Vec<i64> {
        let got = e.find(None, query, "", 0).unwrap();
        got["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["entry"].as_i64().unwrap())
            .collect()
    }

    #[test]
    fn words_are_found_where_they_stand_in_any_letter_case() {
        let at = |q: &str, text: &str| Words::new(q).find(text).map(|r| text[r].to_string());
        assert_eq!(
            at("landing page", "The Landing Page."),
            Some("Landing Page".into())
        );
        // İ is two bytes, and three in lower case: what follows it is still marked where it stands.
        assert_eq!(at("école", "İİİ, une École"), Some("École".into()));
        assert_eq!(at("nowhere", "here"), None);
        let text = "é".repeat(100) + "needle\nend" + &"ü".repeat(200);
        let (before, words, after) =
            around(&text, &Words::new("NEEDLE").find(&text).unwrap(), 51, 121);
        assert!(before.starts_with('…') && before.ends_with('é'));
        assert_eq!(words, "needle");
        assert!(after.starts_with(" end") && after.ends_with('…'));
    }

    #[test]
    fn the_person_finds_what_people_and_agents_said_and_nothing_else() {
        let dir = testdir::TestDir::new("wr", "find-said");
        let e = crate::engine::tests::engine_in(&dir, "");
        let open = task(&e, "Site", "idle", 0);
        let archived = task(&e, "Old site", "merged", 5);
        let gone = task(&e, "Given up", "discarded", 0);
        let asked = event(&e, open, "prompt", person("Make a Landing page"));
        let said = event(
            &e,
            open,
            "say",
            json!({"text": "The landing PAGE is there"}),
        );
        let old = event(&e, archived, "say", json!({"text": "a landing page"}));
        event(&e, gone, "say", json!({"text": "a landing page"}));
        event(
            &e,
            open,
            "prompt",
            json!({"text": "landing page", "by": "workroom"}),
        );
        event(&e, open, "think", json!({"text": "landing page"}));
        event(&e, open, "tool_result", json!({"text": "landing page"}));
        event(
            &e,
            open,
            "say",
            json!({"text": "no", "note": "landing page"}),
        );
        assert_eq!(found(&e, "landing page"), [old, said, asked]);
        let hits = e.find(None, "landing page", "", 0).unwrap()["hits"].clone();
        assert_eq!(
            (
                &hits[0]["title"],
                &hits[1]["match"],
                &hits[1]["agent"],
                &hits[2]["agent"]
            ),
            (
                &json!("Old site"),
                &json!("landing PAGE"),
                &json!("Ada"),
                &Value::Null
            )
        );
        // A question and the answer picked are said too; a request to use a tool is not.
        let question = event(
            &e,
            open,
            "ask",
            json!({"question": "x", "input": {"questions": [{"question": "Which teal?"}]}}),
        );
        let answer = event(
            &e,
            open,
            "answer",
            json!({"decision": "allow", "answers": {"Which?": "dark teal"}}),
        );
        event(
            &e,
            open,
            "ask",
            json!({"question": null, "input": {"command": "echo teal"}}),
        );
        assert_eq!(found(&e, "teal"), [answer, question]);
        assert_eq!(found(&e, "nowhere at all"), Vec::<i64>::new());
        assert_eq!(e.find(None, " x ", "", 0).unwrap_err().status, 400);
    }

    /// A task with a text of its own.
    fn asked(e: &Engine, title: &str, text: &str) -> i64 {
        let t = task(e, title, "new", 0);
        set(e, t, "prompt", text);
        t
    }

    fn set(e: &Engine, task: i64, column: &str, to: &str) {
        let sql = format!("UPDATE tasks SET {column} = ?1 WHERE id = ?2");
        e.db(|c| db::exec(c, &sql, params![to, task])).unwrap();
    }

    /// Each hit's task, entry and whose words it is said to be.
    fn whose(e: &Engine, query: &str) -> Vec<(i64, i64, String)> {
        let got = e.find(None, query, "", 0).unwrap();
        let hits = got["hits"].as_array().unwrap().iter();
        hits.map(|h| {
            let n = |k: &str| h[k].as_i64().unwrap();
            (n("task"), n("entry"), h["by"].as_str().unwrap().to_string())
        })
        .collect()
    }

    #[test]
    fn a_tasks_own_text_is_found_where_no_message_of_the_persons_says_it() {
        let dir = testdir::TestDir::new("wr", "find-own");
        let e = crate::engine::tests::engine_in(&dir, "");
        let hit = |t: i64, entry: i64, by: &str| (t, entry, by.to_string());
        let text = "Paint the \"old\" shed\nin green";
        // Never started: found in the text the page shows, at no event.
        let waits = asked(&e, "Never started", text);
        assert_eq!(whose(&e, "OLD\" shed"), [hit(waits, 0, "person")]);
        set(&e, waits, "state", "discarded");
        // Its workflow started the agent: found where that agent was told it, once, though two were.
        let flow = asked(&e, "In a workflow", text);
        let told = json!({"text": format!("Build it.\n\nThe item: In a workflow\n\n{text}"), "by": "workflow:o/w", "role": "author"});
        let first = event(&e, flow, "prompt", told.clone());
        event(&e, flow, "prompt", told);
        assert_eq!(whose(&e, "the \"old"), [hit(flow, first, "person")]);
        assert_eq!(whose(&e, "Build it"), [], "Workroom's words are not");
        set(&e, flow, "state", "discarded");
        // The person started it: their message says it, and it is not found a second time.
        let mine = asked(&e, "By hand", text);
        let sent = event(&e, mine, "prompt", person(text));
        assert_eq!(whose(&e, "shed"), [hit(mine, sent, "person")]);
        set(&e, mine, "state", "discarded");
        // Written by a schedule, it is not said to be the person's; Workroom's own for a coordinator is not found.
        let made = asked(&e, "Each Monday", text);
        set(&e, made, "source", "schedule:o/w/monday");
        for (column, to) in [("lead_of", "1"), ("room", "1")] {
            let t = asked(&e, "Workroom's", text);
            set(&e, t, column, to);
        }
        assert_eq!(whose(&e, "shed"), [hit(made, 0, "task")]);
    }

    #[test]
    fn what_a_person_wrote_to_a_step_or_with_a_move_is_found_apart_from_workrooms_words() {
        let dir = testdir::TestDir::new("wr", "find-moves");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Letter", "idle", 0);
        let wrote = event(
            &e,
            t,
            "note",
            json!({"text": "You wrote: shorter, by a third", "comment": true, "by": "person"}),
        );
        let moved = event(
            &e,
            t,
            "note",
            json!({"text": "Moved from Draft to Print by a person: by a hair",
                "moved": {"from": "draft", "to": "print", "message": "by a hair"}}),
        );
        event(
            &e,
            t,
            "note",
            json!({"text": "Moved from Print to Done by a person.", "moved": {"from": "print", "to": "done", "message": ""}}),
        );
        event(&e, t, "note", json!({"text": "shorter by a hair"}));
        assert_eq!(
            whose(&e, "by a"),
            [
                (t, moved, "person".to_string()),
                (t, wrote, "person".to_string())
            ]
        );
        assert_eq!(found(&e, "You wrote"), Vec::<i64>::new());
        assert_eq!(found(&e, "by a person"), Vec::<i64>::new());
        // The early part of a long conversation has such a place in it, and no other note.
        let part = e.task_around(t, wrote).unwrap();
        let ids: Vec<i64> = part["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x["id"].as_i64())
            .collect();
        assert_eq!(ids, [wrote, moved]);
    }

    #[test]
    fn a_reviewers_prompt_is_left_out_and_its_words_say_whose_they_are() {
        let dir = testdir::TestDir::new("wr", "find-review");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Reviewed", "idle", 0);
        let session = |role: &str| {
            e.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, ?2, 'claude', 'idle', 1)",
                    params![t, role],
                )
            })
            .unwrap()
        };
        let (author, reviewer) = (session("author"), session("reviewer"));
        // Earlier versions sent a reviewer its prompt in the person's name.
        let mut old = person("Look for a teal door");
        old["role"] = json!("reviewer");
        event(&e, t, "prompt", old);
        for (said_in, text) in [(author, "a teal door"), (reviewer, "no teal door")] {
            let id = event(&e, t, "say", json!({ "text": text }));
            e.db(|c| {
                db::exec(
                    c,
                    "UPDATE events SET session_id = ?1 WHERE id = ?2",
                    params![said_in, id],
                )
            })
            .unwrap();
        }
        let hits = e.find(None, "teal door", "", 0).unwrap()["hits"].clone();
        let roles: Vec<&Value> = hits
            .as_array()
            .unwrap()
            .iter()
            .map(|h| &h["role"])
            .collect();
        assert_eq!(roles, [&json!("reviewer"), &json!("author")], "{hits}");
    }

    #[test]
    fn a_newer_search_of_the_same_page_ends_the_older_one_and_no_other() {
        let all = Finding::default();
        let (first, other) = (all.begin("a", 1), all.begin("b", 1));
        assert!(!first.ended() && !other.ended());
        let newer = all.begin("a", 2);
        assert!(first.ended() && !newer.ended() && !other.ended());
        drop(newer);
        assert!(first.ended(), "it stays ended when the newer one is done");
        // One that arrives after a newer one, and pages that give no name.
        let newest = all.begin("a", 9);
        assert!(all.begin("a", 8).ended() && !newest.ended());
        let (x, y) = (all.begin("", 1), all.begin("", 2));
        assert!(!x.ended() && !y.ended());
        drop((first, other, newest, x, y));
        assert!(lock(&all.0).is_empty(), "nothing is kept of what is done");

        // An ended one reads no further, and says that it was ended.
        let dir = testdir::TestDir::new("wr", "find-ended");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Long", "idle", 0);
        for _ in 0..BATCH * 3 {
            event(&e, t, "say", json!({"text": "nothing of it"}));
        }
        let asked = Cell::new(0);
        let ended = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        e.searching(|| e.hits(&Words::new("a needle"), &|_| true, &ended))
            .unwrap()
            .unwrap();
        assert!(asked.get() <= 3, "it went on for {} batches", asked.get());
        let _newer = e.finding.begin("page", 5);
        let got = e.find(None, "nothing", "page", 4).unwrap();
        assert_eq!(got, json!({"hits": [], "ended": true}));
        assert_eq!(
            e.find(None, "nothing", "another", 1).unwrap()["hits"][0]["task"],
            json!(t)
        );
    }

    #[test]
    fn a_search_waits_for_no_page_that_reads() {
        let dir = testdir::TestDir::new("wr", "find-beside");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Beside", "idle", 0);
        event(&e, t, "say", json!({"text": "a needle"}));
        // The page's connection is held until the search has answered.
        page_reads::reading(|| {
            e.db(|_| {
                let (tell, told) = std::sync::mpsc::channel();
                let search = Arc::clone(&e);
                std::thread::spawn(move || tell.send(found(&search, "needle").len()));
                told.recv_timeout(std::time::Duration::from_secs(20))
                    .map_err(|e| e.to_string())
            })
        })
        .map(|n| assert_eq!(n, 1))
        .unwrap();
    }

    #[test]
    fn signs_are_taken_as_they_are_and_a_token_is_not_found() {
        let dir = testdir::TestDir::new("wr", "find-signs");
        let e = crate::engine::tests::engine_in(&dir, "");
        let t = task(&e, "Signs", "idle", 0);
        let percent = event(&e, t, "say", json!({"text": "it is 100% done"}));
        let under = event(&e, t, "say", json!({"text": "see my_file"}));
        let quoted = event(&e, t, "say", json!({"text": "say \"hello\" in C:\\new"}));
        event(&e, t, "say", json!({"text": "100 times done, myXfile"}));
        assert_eq!(found(&e, "0%"), [percent]);
        assert_eq!(found(&e, "%%"), Vec::<i64>::new());
        assert_eq!(found(&e, "my_f"), [under]);
        assert_eq!(found(&e, "\"HELLO\""), [quoted]);
        assert_eq!(found(&e, "c:\\new"), [quoted]);
        let token = format!("sk-ant-api03-{}", "Zz9_Yy8-Xx".repeat(4));
        event(
            &e,
            t,
            "say",
            json!({"text": format!("the key was {token} there")}),
        );
        assert_eq!(found(&e, "Zz9_Yy8"), Vec::<i64>::new());
        let hit = e.find(None, "key was", "", 0).unwrap()["hits"][0].to_string();
        assert!(
            !hit.contains("Zz9_Yy8") && hit.contains("was removed"),
            "{hit}"
        );
    }

    #[test]
    fn a_long_conversation_gives_a_few_hits_and_the_others_still_show() {
        let dir = testdir::TestDir::new("wr", "find-few");
        let e = crate::engine::tests::engine_in(&dir, "");
        let (quiet, long) = (task(&e, "Quiet", "idle", 0), task(&e, "Long", "idle", 0));
        let first = event(&e, quiet, "say", json!({"text": "the word"}));
        let all: Vec<i64> = (0..BATCH * 2)
            .map(|_| event(&e, long, "say", json!({"text": "the word"})))
            .collect();
        let mut newest: Vec<i64> = all.iter().rev().take(MAX_OF_TASK).copied().collect();
        newest.push(first);
        assert_eq!(found(&e, "the word"), newest);
        // The early part of it, read around one place.
        let part = e.task_around(long, all[150]).unwrap();
        let ids: Vec<i64> = part["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, all[50..250]);
        assert_eq!(part["earlier"], json!(true));
        assert_eq!(
            e.task_around(long, all[0]).unwrap()["earlier"],
            json!(false)
        );
        assert_eq!(e.task_around(999, 1).unwrap_err().status, 404);
    }

    /// How long it takes on a big database. It measures and says, and passes whatever it finds:
    /// `cargo test -p workroom how_long_a_search -- --ignored --nocapture` (`--release` for the program as it is shipped).
    #[test]
    #[ignore = "it measures, and takes a while to fill its database"]
    fn how_long_a_search_takes_on_a_big_database() {
        let dir = testdir::TestDir::new("wr", "find-long");
        let e = crate::engine::tests::engine_in(&dir, "");
        // 200 tasks of 1,000 events: of ten, three hold words (about 700 bytes) and the others a tool call or its
        // result (about 3,000).
        let words = "the agent looked at the files and changed what was asked, ".repeat(12);
        let output = "a line that a program printed while it ran\n".repeat(70);
        for n in 0..200 {
            let t = task(&e, &format!("Task {n}"), "idle", 0);
            e.db(|c| {
                c.execute_batch("BEGIN").map_err(|e| e.to_string())?;
                let mut fill = c
                    .prepare_cached("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (7, ?1, 0, ?2, ?3)")
                    .map_err(|e| e.to_string())?;
                for i in 0..1000 {
                    let (kind, data) = match i % 10 {
                        0 => ("prompt", person(&format!("{words} {i}"))),
                        1 | 2 => ("say", json!({"text": format!("{words} {i}")})),
                        _ => ("tool_result", json!({"text": output})),
                    };
                    fill.execute(params![t, kind, data.to_string()]).map_err(|e| e.to_string())?;
                }
                c.execute_batch("COMMIT").map_err(|e| e.to_string())
            })
            .unwrap();
        }
        let first = e
            .db(|c| db::one(c, "SELECT MIN(task_id) AS t FROM events", []))
            .unwrap()
            .unwrap()["t"]
            .as_i64()
            .unwrap();
        event(&e, first, "say", json!({"text": "a needle, the newest"}));
        let ask = |e: &Arc<Engine>, query: &str| {
            let began = std::time::Instant::now();
            let hits = found(e, query).len();
            (began.elapsed(), hits)
        };
        for query in [
            "changed what",
            "needle",
            "nowhere at all",
            "100%",
            "\u{c9}cole",
        ] {
            let mut times = Vec::new();
            for _ in 0..5 {
                times.push(ask(&e, query));
            }
            times.sort();
            println!(
                "{query:?}: {} hits, middle {:?}, longest {:?} of 5, 200,000 events",
                times[0].1, times[2].0, times[4].0
            );
        }

        // With nothing of the database in memory: a copy of it, which the system is told to forget before each. Only
        // on a disk is there anything to forget: `TMPDIR` says where, when the system's temporary folder is memory.
        e.db(|c| {
            c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .map_err(|e| e.to_string())
        })
        .unwrap();
        let cold = testdir::TestDir::new("wr", "find-cold");
        std::fs::create_dir_all(cold.join("home")).unwrap();
        let copy = crate::paths::db_file(&cold.join("home"));
        std::fs::copy(crate::paths::db_file(&dir.join("home")), &copy).unwrap();
        let c = crate::engine::tests::engine_in(&cold, "");
        let forget = "import os, sys\nfd = os.open(sys.argv[1], os.O_RDWR)\nos.fsync(fd)\n\
                      os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)";
        // How much of it the system holds in memory, as `fincore` says (util-linux).
        let in_memory = || {
            let mut fincore = std::process::Command::new("fincore");
            let out = fincore
                .args(["--noheadings", "--output", "RES,SIZE"])
                .arg(&copy)
                .output();
            out.map_or("not known".to_string(), |o| {
                String::from_utf8_lossy(&o.stdout).trim().to_string()
            })
        };
        for query in ["changed what", "nowhere at all"] {
            let done = std::process::Command::new("python3")
                .args(["-c", forget])
                .arg(&copy)
                .status();
            assert!(done.unwrap().success());
            let held = in_memory();
            let (took, hits) = ask(&c, query);
            println!(
                "{query:?}, nothing in memory: {hits} hits, {took:?}; in memory of all, before: {held}, after: {}",
                in_memory()
            );
        }
    }
}
