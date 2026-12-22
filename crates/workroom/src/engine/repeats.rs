//! What an agent sends again while an earlier conversation is loaded, which is not kept.
//!
//! An agent that speaks the Agent Client Protocol answers `session/load` by sending the whole conversation again, a
//! `session/update` notification for each piece of it, and then its answer. Every line of it is in `frames` already,
//! from the turn it was said in. So while a load waits for its answer, those lines are looked at and let go
//! (`acp.rs`); the request, its answer and every other line (a request of the agent's, an error, a line that is not
//! JSON, an update that is not a piece of the conversation, such as the commands on offer) are kept as always.
//!
//! Earlier versions kept the repeats too: most of the database, where an agent was used for long. They are cleared
//! once ([`clear`], from `space.rs`): the 'in' lines of the same kind between a `session/load` request and its answer
//! in the same turn. A request with no answer clears nothing. What a line is, is read from its JSON (`method`, `id`),
//! never found by looking for words in it.

use std::fmt;

use rusqlite::OptionalExtension;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};

use super::*;

/// The updates that are pieces of a conversation. Any other kind says how things are now, and is no repeat.
const PIECES: [&str; 6] = [
    "user_message_chunk",
    "agent_message_chunk",
    "agent_thought_chunk",
    "tool_call",
    "tool_call_update",
    "plan",
];

/// Whether a line that came while a conversation was loading is a piece of it sent again.
fn is_repeat(method: Option<&str>, has_id: bool, update: Option<&str>) -> bool {
    method == Some("session/update") && !has_id && update.is_some_and(|u| PIECES.contains(&u))
}

/// The same for a line already read.
pub(super) fn sent_again(v: &Value) -> bool {
    is_repeat(
        v["method"].as_str(),
        v.get("id").is_some_and(|id| !id.is_null()),
        v["params"]["update"]["sessionUpdate"].as_str(),
    )
}

/// What a kept line is, read without building the rest of it, which can be a megabyte.
#[derive(Default, Debug)]
struct Head {
    method: Option<String>,
    id: Option<Value>,
    /// `params.update.sessionUpdate`.
    update: Option<String>,
    /// It has a `result` or an `error`.
    answers: bool,
    /// The line is JSON from its start to its end.
    whole: bool,
}

/// What `clip` ends a line with that was too long to keep whole.
const CLIPPED: &str = " more bytes not shown)";

impl Head {
    fn of(line: &str) -> Head {
        let mut head = Head::default();
        let mut read = serde_json::Deserializer::from_str(line);
        let ended = In(Part::Line, &mut head)
            .deserialize(&mut read)
            .and_then(|()| read.end());
        head.whole = ended.is_ok();
        head
    }

    fn has_id(&self) -> bool {
        self.id.as_ref().is_some_and(|id| !id.is_null())
    }

    /// The id of a `session/load` request.
    fn load(&self) -> Option<&Value> {
        (self.whole && self.method.as_deref() == Some("session/load") && self.has_id())
            .then_some(self.id.as_ref())
            .flatten()
    }

    fn answer_to(&self, id: &Value) -> bool {
        self.whole && self.method.is_none() && self.answers && self.id.as_ref() == Some(id)
    }

    /// A long piece was kept cut short, which is no JSON any more: its start says what it is.
    fn repeats(&self, line: &str) -> bool {
        (self.whole || line.ends_with(CLIPPED))
            && is_repeat(
                self.method.as_deref(),
                self.has_id(),
                self.update.as_deref(),
            )
    }
}

/// The objects of a line that are looked into.
enum Part {
    Line,
    Params,
    Update,
}

/// Reads one of them into a [`Head`], which keeps what was read when the line breaks off.
struct In<'a>(Part, &'a mut Head);

impl<'de> DeserializeSeed<'de> for In<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for In<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let In(part, head) = self;
        let text = |v: Value| v.as_str().map(str::to_string);
        while let Some(key) = map.next_key::<String>()? {
            match (&part, key.as_str()) {
                (Part::Line, "method") => head.method = text(map.next_value()?),
                (Part::Line, "id") => head.id = Some(map.next_value()?),
                (Part::Line, "result" | "error") => {
                    map.next_value::<IgnoredAny>()?;
                    head.answers = true;
                }
                // Only an update is looked into: another method's `params` may be a list.
                (Part::Line, "params") => map.next_value_seed(Maybe(Part::Params, head))?,
                (Part::Params, "update") => map.next_value_seed(Maybe(Part::Update, head))?,
                (Part::Update, "sessionUpdate") => head.update = text(map.next_value()?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

/// An object to look into where there is one, and anything else let pass.
struct Maybe<'a>(Part, &'a mut Head);

impl<'de> DeserializeSeed<'de> for Maybe<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Maybe<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any value")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        In(self.0, self.1).visit_map(map)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
}

// ---------------------------------------------------------------------- the repeats of earlier versions

/// How far the clearing is, in the table `upkeep`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// Not finished; also before its first look.
    Clearing,
    /// Every repeat is gone and in the record; the space they took is still to be given back to the disk.
    Cleared,
    /// Nothing is left to do, for good.
    Done,
}

/// What was cleared: lines, and the bytes they held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cleared {
    pub stage: Stage,
    pub lines: i64,
    pub bytes: i64,
}

pub(super) fn cleared(conn: &Connection) -> Result<Cleared, String> {
    conn.query_row(
        "SELECT stage, lines, bytes FROM upkeep WHERE name = 'repeats'",
        [],
        |r| {
            Ok(Cleared {
                stage: match r.get_ref(0)?.as_str()? {
                    "cleared" => Stage::Cleared,
                    "done" => Stage::Done,
                    _ => Stage::Clearing,
                },
                lines: r.get(1)?,
                bytes: r.get(2)?,
            })
        },
    )
    .optional()
    .map(|c| {
        c.unwrap_or(Cleared {
            stage: Stage::Clearing,
            lines: 0,
            bytes: 0,
        })
    })
    .map_err(|e| e.to_string())
}

pub(super) fn set_stage(conn: &Connection, stage: Stage) -> Result<(), String> {
    let word = match stage {
        Stage::Clearing => "clearing",
        Stage::Cleared => "cleared",
        Stage::Done => "done",
    };
    db::exec(
        conn,
        "INSERT INTO upkeep (name, stage, ts) VALUES ('repeats', ?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET stage = excluded.stage, ts = excluded.ts",
        params![word, now()],
    )
    .map(|_| ())
}

/// How many lines are listed at a time.
const LISTED: i64 = 1000;
/// The most one transaction deletes, in lines and bytes: a few milliseconds of the write lock.
const BATCH_LINES: usize = 200;
const BATCH_BYTES: i64 = 2 << 20;

/// A `session/load` request whose answer has not been met yet: its id, and the repeats since, each with its size.
struct Load {
    id: Value,
    repeats: Vec<(i64, i64)>,
}

/// Delete the repeats earlier versions kept. It reads without a lock and deletes in small batches, each with the
/// count of what it deleted in the same transaction, so a stop at any moment leaves a database that is right, and a
/// later run finds what is left: the request and the answer around it stay. `go_on` is called between two short pieces
/// of work, to rest in; false stops the clearing there. True when every line was looked at.
pub(super) fn clear(conn: &Connection, go_on: &dyn Fn() -> bool) -> Result<bool, String> {
    let err = |e: rusqlite::Error| e.to_string();
    let mut list = conn
        .prepare("SELECT id, session_id, turn_id, dir = 'out' FROM frames WHERE id > ?1 ORDER BY id LIMIT ?2")
        .map_err(err)?;
    let mut body = conn
        .prepare("SELECT body FROM frames WHERE id = ?1")
        .map_err(err)?;
    let mut loads: HashMap<(i64, i64), Load> = HashMap::new();
    let mut last = 0;
    loop {
        let lines: Vec<(i64, (i64, i64), bool)> = list
            .query_map(params![last, LISTED], |r| {
                Ok((r.get(0)?, (r.get(1)?, r.get(2)?), r.get(3)?))
            })
            .and_then(Iterator::collect)
            .map_err(err)?;
        let Some(end) = lines.last().map(|l| l.0) else {
            return Ok(true);
        };
        last = end;
        if !go_on() {
            return Ok(false);
        }
        for (id, turn, out) in lines {
            // The text of an 'in' line is read only while its turn has a load open.
            if !out && !loads.contains_key(&turn) {
                continue;
            }
            let read = body
                .query_row([id], |r| {
                    let text = r.get_ref(0)?.as_str().unwrap_or("");
                    let head = Head::of(text);
                    let repeats = !out && head.repeats(text);
                    Ok((head, repeats, text.len() as i64))
                })
                .optional()
                .map_err(err)?;
            // Forgotten meanwhile, for its age.
            let Some((head, repeats, bytes)) = read else {
                continue;
            };
            if out {
                if let Some(id) = head.load() {
                    let id = id.clone();
                    let repeats = Vec::new();
                    loads.insert(turn, Load { id, repeats });
                } else if head.method.is_some() {
                    // The turn went on to another request with no answer to the load: nothing before it is judged.
                    loads.remove(&turn);
                }
                continue;
            }
            let Some(load) = loads.get_mut(&turn) else {
                continue;
            };
            if repeats {
                load.repeats.push((id, bytes));
                if load.repeats.len() % BATCH_LINES == 0 && !go_on() {
                    return Ok(false);
                }
            } else if head.answer_to(&load.id) {
                let load = loads.remove(&turn);
                if !delete(conn, &load.map(|l| l.repeats).unwrap_or_default(), go_on)? {
                    return Ok(false);
                }
            }
        }
    }
}

fn delete(
    conn: &Connection,
    mut lines: &[(i64, i64)],
    go_on: &dyn Fn() -> bool,
) -> Result<bool, String> {
    while !lines.is_empty() {
        let mut bytes = 0;
        let fit = lines
            .iter()
            .take(BATCH_LINES)
            .take_while(|(_, size)| {
                bytes += size;
                bytes <= BATCH_BYTES
            })
            .count()
            .max(1);
        let (batch, rest) = lines.split_at(fit);
        lines = rest;
        let tx = db::write_tx(conn)?;
        let (mut gone, mut size) = (0, 0);
        for (id, bytes) in batch {
            let n = db::exec(&tx, "DELETE FROM frames WHERE id = ?1", [id])? as i64;
            gone += n;
            size += n * bytes;
        }
        db::exec(
            &tx,
            "INSERT INTO upkeep (name, stage, lines, bytes, ts) VALUES ('repeats', 'clearing', ?1, ?2, ?3) \
             ON CONFLICT (name) DO UPDATE SET lines = lines + excluded.lines, bytes = bytes + excluded.bytes, ts = excluded.ts",
            params![gone, size, now()],
        )?;
        tx.commit().map_err(|e| e.to_string())?;
        if !go_on() {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
