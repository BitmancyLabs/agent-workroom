//! Area: Base.
//!
//! A turn that is cut before its agent has named a conversation starts again whole: nobody was told any of it, so there is
//! nothing to go on from. A restart (`recover.rs`), a usage limit (`rest.rs`) and a pause (`agent_stop.rs`) all ask
//! [`Engine::whole_of`] for it.
//!
//! What a turn was given is otherwise only in memory. So where its session has no conversation, it is kept with the turn, in
//! the step that writes it ([`keep_in`]), until the conversation is named or the turn is over ([`named_in`], [`drop_in`]).
//! The person's words that it is told are kept beside it until it is over, whatever its session has ([`TOLD`]).
//! Of the files only those are kept that the task has nowhere else; the others are named by a digest of their bytes. The
//! messages of other agents that the turn had taken are not in it: they wait again ([`Whole::messages_wait_in`]). Until the
//! conversation is named the turn is given no further one, nor the person's ([`Engine::is_unnamed`]).

use base64ct::{Base64, Encoding};
use sha2::{Digest, Sha256};

use super::*;

/// The key of the task's kept facts (`workflow_kept`) under which the turn is.
pub(super) const KEPT: &str = "turn_whole";
/// And the person's words that the turn was told, which it gives back to the item where it is cut and dropped.
pub(super) const TOLD: &str = "turn_told";

/// A turn whose agent had not begun.
pub(super) struct Whole {
    turn: i64,
    /// The messages that a wake took for it: until they are the turn's own, only this says so.
    woken: Vec<i64>,
    /// What it was started with, as `composer::Extra::stored_whole` gives it.
    pub extra: Value,
}

impl Whole {
    /// The messages it had taken wait again, in the step that keeps the turn to start later.
    pub(super) fn messages_wait_in(&self, c: &Connection) -> Result<(), String> {
        messages_back_in(c, self.turn, &self.woken)
    }
}

/// The messages of other agents that a turn was given wait again, `woken` too where they were not the turn's yet, and so does
/// what it was to be told of messages to other projects. Its chain goes with them.
pub(super) fn messages_back_in(c: &Connection, turn: i64, woken: &[i64]) -> Result<(), String> {
    const WAITS: &str =
        "UPDATE messages SET state = 'waiting', delivered_turn = 0, delivered_ts = 0 WHERE state = 'delivered' AND";
    let mut back = db::exec(c, &format!("{WAITS} delivered_turn = ?1"), params![turn])?;
    for id in woken {
        let sql = format!("{WAITS} delivered_turn = 0 AND id = ?1");
        back += db::exec(c, &sql, params![id])?;
    }
    if back > 0 {
        let sql = "DELETE FROM message_turns WHERE turn_id = ?1";
        db::exec(c, sql, params![turn])?;
        // News of a project that its coordinator was not told after all: it has not looked, or that news would be dropped
        // as nothing new (`leads.rs`).
        let sql = "UPDATE projects SET lead_seen = '' WHERE lead_task = (SELECT s.task_id FROM turns u \
                   JOIN sessions s ON s.id = u.session_id WHERE u.id = ?1) AND EXISTS (SELECT 1 FROM messages m \
                   WHERE m.to_task = lead_task AND m.state = 'waiting' AND m.from_actor IN (?2, ?3, ?4))";
        let news = [leads::NEWS, leads::NEWS_WAITS, leads::NEWS_KEPT];
        db::exec(c, sql, params![turn, news[0], news[1], news[2]])?;
    }
    let sql = "UPDATE crossings SET told_turn = 0 WHERE told_turn = ?1";
    db::exec(c, sql, params![turn]).map(|_| ())
}

/// The pictures, texts and other files of a stored `extra`, and those of the person's words it keeps apart.
fn attached(extra: &mut Value) -> Vec<&mut Value> {
    let Some(all) = extra.as_object_mut() else {
        return Vec::new();
    };
    all.iter_mut()
        .flat_map(|(key, its)| match key.as_str() {
            "images" | "files" | "docs" => its.as_array_mut().into_iter().flatten().collect(),
            "said" => its.get_mut(1).map_or(Vec::new(), attached),
            _ => Vec::new(),
        })
        .collect()
}

/// The bytes of one of them as base64, as the task's files are kept. A text file has its words.
fn bytes_of(file: &Value) -> String {
    match file["text"].as_str() {
        Some(text) => Base64::encode_string(text.as_bytes()),
        None => file["data"].as_str().unwrap_or("").to_string(),
    }
}

fn digest(bytes: &str) -> String {
    Base64::encode_string(&Sha256::digest(bytes.as_bytes()))
}

/// The files the task has, by their digest: those of its messages, and those it was made with.
fn files_of(c: &Connection, task_id: i64) -> Result<HashMap<String, String>, String> {
    let sql = "SELECT data FROM item_files WHERE task_id = ?1";
    let kept = db::rows(c, sql, params![task_id])?;
    let mut files: Vec<String> = kept.iter().map(bytes_of).collect();
    let sql = "SELECT extra FROM task_attachments WHERE task_id = ?1";
    if let Some(row) = db::one(c, sql, params![task_id])? {
        let mut made_with =
            serde_json::from_str(row["extra"].as_str().unwrap_or("")).unwrap_or_default();
        files.extend(attached(&mut made_with).iter().map(|f| bytes_of(f)));
    }
    Ok(files.into_iter().map(|f| (digest(&f), f)).collect())
}

/// Keep a turn that has no conversation yet, with whatever else `c` writes: `extra` as `composer::Extra::stored_whole`
/// gives it. Or, as `kind` [`TOLD`], only what the person `said` of it.
pub(super) fn keep_in(
    c: &Connection,
    (task_id, turn): (i64, i64),
    kind: &str,
    woken: &[Value],
    mut extra: Value,
) -> Result<(), String> {
    let mut files = attached(&mut extra);
    if !files.is_empty() {
        let there = files_of(c, task_id)?;
        for file in &mut files {
            let named = digest(&bytes_of(file));
            if there.contains_key(&named) {
                // Which of the two it had says what it is.
                let had = if file["text"].is_string() {
                    "text"
                } else {
                    "data"
                };
                file[had] = Value::Null;
                file["kept"] = json!(named);
            }
        }
    }
    let woken: Vec<&Value> = woken.iter().map(|m| &m["id"]).collect();
    let data = json!({"turn": turn, "woken": woken, "extra": extra});
    db::exec(
        c,
        "INSERT OR REPLACE INTO workflow_kept (task_id, kind, data, ts) VALUES (?1, ?2, ?3, ?4)",
        params![task_id, kind, data.to_string(), now()],
    )
    .map(|_| ())
}

/// The turn has its conversation: cut from here on, it goes on in that one.
pub(super) fn named_in(c: &Connection, task_id: i64) -> Result<(), String> {
    let sql = "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = ?2";
    db::exec(c, sql, params![task_id, KEPT]).map(|_| ())
}

/// The turn is over.
pub(super) fn drop_in(c: &Connection, task_id: i64) -> Result<(), String> {
    let sql = "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind IN (?2, ?3)";
    db::exec(c, sql, params![task_id, KEPT, TOLD]).map(|_| ())
}

fn whole_in(c: &Connection, task_id: i64, turn: i64, kind: &str) -> Result<Option<Whole>, String> {
    let sql = "SELECT data FROM workflow_kept WHERE task_id = ?1 AND kind = ?2";
    let row = db::one(c, sql, params![task_id, kind])?.unwrap_or_default();
    let mut kept: Value =
        serde_json::from_str(row["data"].as_str().unwrap_or("")).unwrap_or_default();
    if kept["turn"] != json!(turn) {
        return Ok(None);
    }
    let woken = kept["woken"].as_array().into_iter().flatten();
    let woken = woken.filter_map(Value::as_i64).collect();
    let mut extra = kept["extra"].take();
    let mut files = attached(&mut extra);
    if !files.is_empty() {
        let there = files_of(c, task_id)?;
        for file in &mut files {
            // The turn had saved it by then, or had not: it is not to be there twice.
            file["of_item"] = json!(true);
            let Some(named) = file["kept"].as_str() else {
                continue;
            };
            // Without its bytes the turn is not whole; the person's words alone go on without the file.
            let Some(bytes) = there.get(named) else {
                if kind == KEPT {
                    return Ok(None);
                }
                **file = Value::Null;
                continue;
            };
            if file.get("text").is_some() {
                let text = Base64::decode_vec(bytes).map_err(|e| e.to_string())?;
                file["text"] = json!(String::from_utf8_lossy(&text));
            } else {
                file["data"] = json!(bytes);
            }
        }
    }
    extra["whole"] = json!(kind == KEPT);
    for list in ["images", "files", "docs"] {
        if let Some(Value::Array(files)) = extra.pointer_mut(&format!("/said/1/{list}")) {
            files.retain(|f| !f.is_null());
        }
    }
    Ok(Some(Whole { turn, woken, extra }))
}

impl Engine {
    /// What the person said that the turn was told, as a stored `extra`. Null once the turn is over, or where it was nothing.
    pub(super) fn told_of_person(&self, task_id: i64, turn: i64) -> Value {
        let told = self.db(|c| whole_in(c, task_id, turn, TOLD));
        told.ok().flatten().map_or(Value::Null, |told| told.extra)
    }

    /// The turn as it was started, where it has no conversation yet. None for one that has, and for one that a Workroom wrote
    /// which kept nothing of it: those go on from where they were.
    pub(super) fn whole_of(&self, task_id: i64, turn: i64) -> Option<Whole> {
        self.db(|c| whole_in(c, task_id, turn, KEPT)).ok().flatten()
    }

    /// Whether a turn of the task that was cut before its agent began is to start again by itself.
    pub(super) fn whole_waits(&self, task_id: i64) -> bool {
        let sql = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND json_valid(extra) AND json_extract(extra, '$.whole')";
        self.db(|c| db::one(c, sql, params![task_id]))
            .is_ok_and(|row| row.is_some())
    }

    /// Whether the session's agent has named no conversation: what a turn is told then is lost when it is cut.
    pub(super) fn is_unnamed(&self, sid: i64) -> bool {
        self.row("sessions", sid)
            .is_ok_and(|s| s["agent_session"].as_str().unwrap_or("").is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(e: &Engine, sql: &str) -> i64 {
        e.db(|c| {
            c.query_row(sql, [], |r| r.get(0))
                .map_err(|e| e.to_string())
        })
        .unwrap()
    }

    /// Files the task has are named, and one it has nowhere else keeps its bytes, so that a cut before it is saved loses
    /// nothing. One whose bytes are gone makes no turn that looks whole.
    #[test]
    fn a_turn_is_whole_with_the_bytes_of_all_its_files_or_not_at_all() {
        let dir = testdir::TestDir::new("wr", "cut-before");
        let e = crate::engine::tests::engine_in(&dir, "");
        let extra = json!({"images": [{"type": "image/png", "data": "AAAA", "name": "a.png"}],
            "files": [{"name": "n.txt", "text": "wörds"}], "docs": [{"name": "d.pdf", "type": "", "data": "BBBB", "size": 3}], "preface": "told"});
        let made_with = json!({"files": extra["files"]}).to_string();
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO item_files (task_id, name, data) VALUES (1, 'a.png', 'AAAA')",
                [],
            )?;
            db::exec(
                c,
                "INSERT INTO task_attachments (task_id, extra) VALUES (1, ?1)",
                params![made_with],
            )?;
            keep_in(c, (1, 7), KEPT, &[json!({"id": 4})], extra.clone())
        })
        .unwrap();
        let kept = e
            .db(|c| db::one(c, "SELECT data FROM workflow_kept", []))
            .unwrap()
            .unwrap()["data"]
            .to_string();
        assert!(
            !kept.contains("AAAA") && !kept.contains("wörds") && kept.contains("BBBB"),
            "{kept}"
        );
        let whole = e.whole_of(1, 7).unwrap();
        assert_eq!(whole.woken, [4]);
        for (list, key) in [("images", "data"), ("files", "text"), ("docs", "data")] {
            assert_eq!(whole.extra[list][0][key], extra[list][0][key]);
        }
        assert_eq!(whole.extra["preface"], "told");
        // Of that turn alone.
        assert!(e.whole_of(1, 8).is_none() && e.whole_of(2, 7).is_none());
        e.db(|c| db::exec(c, "DELETE FROM item_files", [])).unwrap();
        assert!(e.whole_of(1, 7).is_none());
        e.db(|c| drop_in(c, 1)).unwrap();
        assert_eq!(count(&e, "SELECT COUNT(*) FROM workflow_kept"), 0);
    }

    /// What the person said alone never looks like a whole turn, stays once the conversation has its name, and goes on
    /// without a file whose bytes are gone. It goes when the turn is over.
    #[test]
    fn what_the_person_said_is_kept_to_the_end_of_the_turn_and_is_no_whole_turn() {
        let dir = testdir::TestDir::new("wr", "cut-before-told");
        let e = crate::engine::tests::engine_in(&dir, "");
        let docs =
            json!([{"name": "gone.pdf", "data": "AAAA"}, {"name": "here.pdf", "data": "BBBB"}]);
        let said = json!({"said": ["make it blue", {"docs": docs}]});
        e.db(|c| {
            let sql = "INSERT INTO item_files (task_id, name, data) VALUES (1, 'gone.pdf', 'AAAA')";
            db::exec(c, sql, [])?;
            keep_in(c, (1, 7), TOLD, &[], said.clone())?;
            named_in(c, 1)
        })
        .unwrap();
        assert!(e.whole_of(1, 7).is_none());
        let told = |turn| composer::Extra::from_stored(&e.told_of_person(1, turn)).said;
        let names = || {
            let (text, extra) = *told(7).flatten().unwrap();
            assert_eq!(text, "make it blue");
            extra.docs.into_iter().map(|d| d.name).collect::<Vec<_>>()
        };
        assert_eq!(names(), ["gone.pdf", "here.pdf"]);
        e.db(|c| db::exec(c, "DELETE FROM item_files", [])).unwrap();
        assert_eq!(names(), ["here.pdf"]);
        assert!(told(8).is_none(), "of that turn alone");
        e.db(|c| drop_in(c, 1)).unwrap();
        assert!(told(7).is_none());
    }

    /// A message that comes before the kept turn has started neither takes its place nor starts a turn of its own: it is given
    /// with that turn.
    #[test]
    fn a_message_does_not_start_a_turn_before_the_one_that_is_kept_whole() {
        let dir = testdir::TestDir::new("wr", "cut-before-wake");
        let e = crate::engine::tests::engine_in(&dir, "");
        e.db(|c| {
            c.execute_batch(
                "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 'a', 'p', 'idle', 1);
                 INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'idle', 1);
                 INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, needs_reply, state, created_ts) VALUES (2, 1, 'a', 'A', 1, 'x', 1, 'waiting', 1);
                 INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why, extra) VALUES (1, 1, 99, 1, 'p', 'restart', '{\"whole\":true}');",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let why = e.wake(1, false).unwrap_err();
        assert!(why.contains("starts by itself"), "{why}");
        assert_eq!(count(&e, "SELECT COUNT(*) FROM resume_after_limit"), 1);
        assert_eq!(
            count(&e, "SELECT COUNT(*) FROM messages WHERE state = 'waiting'"),
            1
        );
        // Any other turn that is to start again gives way, as ever.
        e.db(|c| db::exec(c, "UPDATE resume_after_limit SET extra = ''", []))
            .unwrap();
        assert!(!e.wake(1, false).unwrap_err().contains("starts by itself"));
    }

    #[test]
    fn a_wakes_messages_wait_again_also_where_they_were_not_the_turns_yet() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&c).unwrap();
        for (state, turn) in [
            ("delivered", 0),
            ("delivered", 7),
            ("delivered", 6),
            ("dropped", 0),
            ("delivered", 0),
        ] {
            c.execute(
                "INSERT INTO messages (from_task, from_turn, from_actor, from_name, to_task, text, state, created_ts, delivered_turn) \
                 VALUES (2, 1, 'a', 'A', 1, 'x', ?1, 1, ?2)",
                params![state, turn],
            )
            .unwrap();
        }
        messages_back_in(&c, 7, &[1, 4]).unwrap();
        let waiting = db::rows(
            &c,
            "SELECT id FROM messages WHERE state = 'waiting' ORDER BY id",
            [],
        )
        .unwrap();
        assert_eq!(json!(waiting), json!([{"id": 1}, {"id": 2}]));
    }
}
