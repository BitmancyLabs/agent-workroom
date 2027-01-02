//! Steering an ACP agent with the words of a refusal, and joining waiting refusal notes of one turn.
//!
//! Adapters that announce `"_meta": {"steering": {"supported": true}}` at `initialize` (pi-acp 0.0.36 and later,
//! among others) accept `_session/steering` with `sessionId`, `prompt`, and `idleBehavior: "promptRequired"`.
//! Words wait in `queued` first, tagged with `$.no_of` and `$.no_to`; only `"outcome": "injected"` takes the row
//! and shows it as a steered prompt. Everything else leaves it waiting to be joined per turn.
//!
//! Area: Turns.

use super::*;

const FIRST_ID: i64 = 1_000_000;
const STEER_WAIT: Duration = Duration::from_secs(2);
const STOPPED_NOTE: &str = "The agent was stopped before it may have read your words with the no. Send them again if they still matter.";
const EDITED_NOTE: &str = "The agent has the first words you gave with the no. What you changed them to goes to it as your next message.";

struct OpenSteer {
    queued_id: i64,
    perm_id: i64,
    text: String,
    waiter: SyncSender<()>,
}

/// Steering state for a session's ACP program. Kept in [`Live`] so warm turns (`warm.rs`) keep what `initialize` said.
#[derive(Default)]
pub(super) struct Steering {
    supported: bool,
    session: String,
    next_id: i64,
    open: HashMap<i64, OpenSteer>,
    injected_for: HashSet<i64>,
    unread: bool,
}

fn no_field(extra: &str, key: &str) -> Option<i64> {
    serde_json::from_str::<Value>(extra)
        .ok()
        .and_then(|v| v[key].as_i64())
        .filter(|n| *n > 0)
}

fn init_supports_steering(v: &Value) -> bool {
    v["result"]["_meta"]["steering"]["supported"] == json!(true)
}

fn clear_no_to(c: &Connection, task_id: i64, perm_id: i64) -> Result<(), String> {
    db::exec(c, "DELETE FROM queued WHERE task_id = ?1 AND CASE WHEN json_valid(extra) THEN json_extract(extra, '$.no_to') END = ?2", params![task_id, perm_id]).map(|_| ())
}

fn mark_no(
    c: &Connection,
    task_id: i64,
    text: &str,
    turn_id: i64,
    perm_id: i64,
) -> Result<i64, String> {
    let Some(id) = db::one(
        c,
        "SELECT id FROM queued WHERE task_id = ?1 AND text = ?2 ORDER BY id DESC LIMIT 1",
        params![task_id, text],
    )?
    .and_then(|r| r["id"].as_i64()) else {
        return Ok(0);
    };
    db::exec(c, "UPDATE queued SET extra = json_set(CASE WHEN json_valid(extra) THEN extra ELSE '{}' END, '$.no_of', ?2, '$.no_to', ?3) WHERE id = ?1", params![id, turn_id, perm_id])?;
    Ok(id)
}

fn take_steered(c: &Connection, id: i64, text: &str) -> Result<Option<Value>, String> {
    db::one(
        c,
        "DELETE FROM queued WHERE id = ?1 AND text = ?2 AND now = 0 RETURNING *",
        params![id, text],
    )
}

fn join_noes_in(c: &Connection, task_id: i64) -> Result<bool, String> {
    let named = db::one(
        c,
        "SELECT queued FROM turn_line WHERE task_id = ?1 AND how = 'message'",
        params![task_id],
    )?
    .and_then(|r| r["queued"].as_i64())
    .unwrap_or(0);
    let rows = db::rows(
        c,
        "SELECT id, text, extra, person_id FROM queued WHERE task_id = ?1 AND now = 0 AND held = 0 ORDER BY pos, id",
        params![task_id],
    )?;
    let mut groups: BTreeMap<(i64, String), Vec<(i64, String)>> = BTreeMap::new();
    for r in rows {
        let Some(no_of) = no_field(r["extra"].as_str().unwrap_or(""), "no_of") else {
            continue;
        };
        if let (Some(id), Some(text)) = (r["id"].as_i64(), r["text"].as_str()) {
            groups
                .entry((no_of, people::of(&r).to_string()))
                .or_default()
                .push((id, text.to_string()));
        }
    }
    let mut joined = false;
    for items in groups.into_values().filter(|g| g.len() >= 2) {
        let keep = items
            .iter()
            .find(|(id, _)| *id == named)
            .map_or(items[0].0, |(id, _)| *id);
        let merged = items
            .iter()
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        db::exec(
            c,
            "UPDATE queued SET text = ?1 WHERE id = ?2",
            params![merged, keep],
        )?;
        for (id, _) in items.iter().filter(|(id, _)| *id != keep) {
            db::exec(c, "DELETE FROM queued WHERE id = ?1", params![id])?;
        }
        joined = true;
    }
    Ok(joined)
}

impl Engine {
    pub(super) fn steer_session(&self, live: &Live, session: &str) {
        let mut s = lock(&live.steering);
        s.session = session.to_string();
        s.unread = false;
        s.injected_for.clear();
    }

    pub(super) fn steer_heard(&self, live: &Live) {
        lock(&live.steering).unread = false;
    }

    pub(super) fn steer_ended(&self, live: &Live, ctx: &TurnCtx) {
        let (open, unread) = {
            let mut s = lock(&live.steering);
            s.injected_for.clear();
            (
                std::mem::take(&mut s.open),
                std::mem::replace(&mut s.unread, false),
            )
        };
        drop(open);
        if live.stop_asked.load(Ordering::SeqCst) && unread {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": STOPPED_NOTE}));
        }
    }

    pub(super) fn steer_answered(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value) -> bool {
        let Some(id) = v["id"].as_i64() else {
            return false;
        };
        let ok = v.get("error").is_none_or(Value::is_null);
        if id == acp::INIT {
            if ok {
                lock(&live.steering).supported = init_supports_steering(v);
            }
            return false;
        }
        let Some(open) = lock(&live.steering).open.remove(&id) else {
            return false;
        };
        if ok && v["result"]["outcome"] == json!("injected") {
            self.steer_take_and_show(live, ctx, open.queued_id, open.perm_id, &open.text);
        }
        let _ = open.waiter.try_send(());
        true
    }

    fn steer_take_and_show(
        &self,
        live: &Live,
        ctx: &TurnCtx,
        queued_id: i64,
        perm_id: i64,
        sent_text: &str,
    ) {
        let Ok(taken) = self.db(|c| take_steered(c, queued_id, sent_text)) else {
            return;
        };
        let Some(row) = taken else {
            let still = self.db(|c| {
                db::one(
                    c,
                    "SELECT text, now FROM queued WHERE id = ?1",
                    params![queued_id],
                )
            });
            if let Ok(Some(r)) = still {
                if r["now"].as_i64() == Some(0) && r["text"].as_str() != Some(sent_text) {
                    self.emit(ctx.task_id, ctx.sid, "note", json!({"text": EDITED_NOTE}));
                }
            }
            return;
        };
        {
            let mut s = lock(&live.steering);
            s.unread = true;
            s.injected_for.insert(perm_id);
        }
        let text = row["text"].as_str().unwrap_or("").to_string();
        let mut extra = composer::Extra::stored_in(&row);
        extra.mentions = composer::mentions_in(&text, &ctx.worktree);
        let attached = extra.shown();
        let mut said = json!({"text": text, "by": "person", "role": ctx.role, "turn": ctx.turn_id,
            "attachments": attached, "mentions": extra.mentions, "steered": true, "agent": self.speaker(ctx.task_id)});
        extra.show_marks(&mut said);
        self.emit(ctx.task_id, ctx.sid, "prompt", said);
        let mut entry = json!({"session": ctx.sid, "turn": ctx.turn_id, "queued": queued_id,
            "text": clip_clean(&text, 2000), "attachments": attached, "mentions": extra.mentions});
        extra.count_marks(&mut entry);
        people::by(people::of(&row), || {
            self.note(ctx.task_id, "person", "prompt.steer", entry)
        });
        live.went_in(1);
        if let Ok(q) = self.queued(ctx.task_id) {
            self.emit(ctx.task_id, 0, "queue", json!({"queued": q}));
        }
    }

    pub(super) fn refusal_note(
        self: &Arc<Self>,
        live: &Live,
        stdin: Option<&Arc<Mutex<Option<ChildStdin>>>>,
        task_id: i64,
        asked: &Value,
        message: &str,
    ) {
        let (sid, turn_id, perm_id) = (
            asked["session_id"].as_i64().unwrap_or(0),
            asked["turn_id"].as_i64().unwrap_or(0),
            asked["id"].as_i64().unwrap_or(0),
        );
        if lock(&live.steering).injected_for.contains(&perm_id) {
            return;
        }
        self.save(
            &format!("clearing an earlier refusal note of task {task_id}"),
            |c| clear_no_to(c, task_id, perm_id),
        );
        let Some(text) = self.refusal_note_next(task_id, asked, message) else {
            return;
        };
        let found = AtomicI64::new(0);
        self.save(&format!("marking a refusal note of task {task_id}"), |c| {
            found.store(
                mark_no(c, task_id, &text, turn_id, perm_id)?,
                Ordering::SeqCst,
            );
            Ok(())
        });
        let (Some(stdin), queued_id) = (stdin, found.load(Ordering::SeqCst)) else {
            return;
        };
        if queued_id == 0 || self.is_unnamed(sid) {
            return;
        }
        let (tx, rx) = sync_channel(1);
        let (req_id, session) = {
            let mut s = lock(&live.steering);
            if !s.supported || s.session.is_empty() {
                return;
            }
            let req_id = s.next_id.max(FIRST_ID);
            s.next_id = req_id + 1;
            s.open.insert(
                req_id,
                OpenSteer {
                    queued_id,
                    perm_id,
                    text: text.clone(),
                    waiter: tx,
                },
            );
            (req_id, s.session.clone())
        };
        let req = json!({"jsonrpc": "2.0", "id": req_id, "method": "_session/steering",
            "params": {"sessionId": session, "prompt": [{"type": "text", "text": text}], "_meta": {"steering": {"idleBehavior": "promptRequired"}}}});
        let line = req.to_string();
        if write_line(stdin, &line).is_err() {
            lock(&live.steering).open.remove(&req_id);
            return;
        }
        self.save(&format!("a steering line of task {task_id}"), |c| {
            db::exec(
                c,
                "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, 'out', ?4)",
                params![now(), sid, turn_id, redact(&line)],
            )
            .map(|_| ())
        });
        let _ = rx.recv_timeout(STEER_WAIT);
    }

    pub(super) fn join_noes(&self, task_id: i64) {
        let changed = AtomicBool::new(false);
        self.save(&format!("joining refusal notes of task {task_id}"), |c| {
            changed.store(join_noes_in(c, task_id)?, Ordering::SeqCst);
            Ok(())
        });
        if changed.load(Ordering::SeqCst) {
            if let Ok(q) = self.queued(task_id) {
                self.emit(task_id, 0, "queue", json!({"queued": q}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue_with_extra(e: &Engine, task_id: i64, text: &str, extra: &str) -> i64 {
        e.db(|c| composer::queue_message(c, task_id, text, extra, false))
            .unwrap()
    }

    #[test]
    fn init_capability_reads_meta_steering_supported() {
        assert!(init_supports_steering(
            &json!({"result": {"_meta": {"steering": {"supported": true}}}})
        ));
        assert!(!init_supports_steering(
            &json!({"result": {"_meta": {"steering": {"supported": false}}}})
        ));
        assert!(!init_supports_steering(&json!({"result": {}})));
        assert!(!init_supports_steering(
            &json!({"result": {"_meta": {"steering": {"supported": "true"}}}})
        ));
    }

    #[test]
    fn joining_refusal_notes_keeps_order_and_person_messages_and_turn_line() {
        let dir = testdir::TestDir::new("wr", "join-noes");
        let e = composer::engine_with_a_task(&dir);
        let a = queue_with_extra(&e, 1, "About A: first", r#"{"no_of": 10, "no_to": 1}"#);
        let mid = queue_with_extra(&e, 1, "my own message", "{}");
        let b = queue_with_extra(&e, 1, "About B: second", r#"{"no_of": 10, "no_to": 2}"#);
        let other = queue_with_extra(&e, 1, "About C: other turn", r#"{"no_of": 11, "no_to": 3}"#);
        let now_one = queue_with_extra(&e, 1, "About D: send now", r#"{"no_of": 10, "no_to": 4}"#);
        e.db(|c| {
            db::exec(
                c,
                "UPDATE queued SET now = 1 WHERE id = ?1",
                params![now_one],
            )
        })
        .unwrap();
        let held_one = queue_with_extra(&e, 1, "About E: held", r#"{"no_of": 10, "no_to": 5}"#);
        e.db(|c| {
            db::exec(
                c,
                "UPDATE queued SET held = 1 WHERE id = ?1",
                params![held_one],
            )
        })
        .unwrap();
        queue_with_extra(&e, 1, "plain empty extra", "");

        e.join_noes(1);
        let rows = e.queued(1).unwrap();
        let texts: Vec<(i64, &str)> = rows
            .iter()
            .map(|r| (r["id"].as_i64().unwrap(), r["text"].as_str().unwrap()))
            .collect();
        assert_eq!(texts[0], (a, "About A: first\n\nAbout B: second"));
        assert_eq!(texts[1], (mid, "my own message"));
        assert_eq!(texts[2], (other, "About C: other turn"));
        assert_eq!(texts[3], (now_one, "About D: send now"));
        assert_eq!(texts[4], (held_one, "About E: held"));
        assert!(!rows.iter().any(|r| r["id"].as_i64() == Some(b)));

        let c1 = queue_with_extra(&e, 1, "About X: one", r#"{"no_of": 20, "no_to": 6}"#);
        let c2 = queue_with_extra(&e, 1, "About Y: two", r#"{"no_of": 20, "no_to": 7}"#);
        e.db(|c| {
            c.execute_batch(&format!(
                "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, queued, prompt, preface, request, by, principal, extra, again, chain, hop) \
                 VALUES (1, 1, 1, 1, 'message', 'claude', 0, {c2}, '', '', '', 'person', '', '{{}}', '', 0, 0);"
            )).map_err(|e| e.to_string())
        }).unwrap();
        e.join_noes(1);
        let rows = e.queued(1).unwrap();
        assert!(!rows.iter().any(|r| r["id"].as_i64() == Some(c1)));
        assert_eq!(
            rows.iter().find(|r| r["id"].as_i64() == Some(c2)).unwrap()["text"],
            "About X: one\n\nAbout Y: two"
        );
    }

    #[test]
    fn marking_and_clearing_refusal_note_handles_invalid_json_and_repeats() {
        let dir = testdir::TestDir::new("wr", "mark-clear-no");
        let e = composer::engine_with_a_task(&dir);
        let old = queue_with_extra(&e, 1, "About A: old", "not-json");
        let keep = queue_with_extra(&e, 1, "About B: other", r#"{"no_of": 7, "no_to": 99}"#);
        assert_eq!(e.db(|c| mark_no(c, 1, "About A: old", 7, 42)).unwrap(), old);
        let extra = e.row("queued", old).unwrap()["extra"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            (no_field(&extra, "no_of"), no_field(&extra, "no_to")),
            (Some(7), Some(42))
        );
        let newer = queue_with_extra(&e, 1, "About A: old", "{}");
        assert_eq!(
            e.db(|c| mark_no(c, 1, "About A: old", 7, 43)).unwrap(),
            newer
        );
        queue_with_extra(&e, 1, "bad json row", "{broken");
        e.db(|c| clear_no_to(c, 1, 42)).unwrap();
        let ids: Vec<i64> = e
            .queued(1)
            .unwrap()
            .iter()
            .filter_map(|r| r["id"].as_i64())
            .collect();
        assert!(!ids.contains(&old) && ids.contains(&keep) && ids.contains(&newer));
        assert_eq!(e.db(|c| mark_no(c, 1, "nonexistent", 7, 44)).unwrap(), 0);
    }

    #[test]
    fn take_steered_checks_text_and_now() {
        let dir = testdir::TestDir::new("wr", "take-steered");
        let e = composer::engine_with_a_task(&dir);
        let q = queue_with_extra(&e, 1, "original words", r#"{"no_of": 5, "no_to": 1}"#);
        // Different text (edited): row stays intact.
        assert!(e
            .db(|c| take_steered(c, q, "other words"))
            .unwrap()
            .is_none());
        assert_eq!(e.queued(1).unwrap().len(), 1);
        // now = 1 (Send now): row stays intact even when text matches.
        e.db(|c| db::exec(c, "UPDATE queued SET now = 1 WHERE id = ?1", params![q]))
            .unwrap();
        assert!(e
            .db(|c| take_steered(c, q, "original words"))
            .unwrap()
            .is_none());
        assert_eq!(e.queued(1).unwrap().len(), 1);
        // Matching text and now = 0: row is taken and returned.
        e.db(|c| db::exec(c, "UPDATE queued SET now = 0 WHERE id = ?1", params![q]))
            .unwrap();
        let taken = e.db(|c| take_steered(c, q, "original words")).unwrap();
        assert_eq!(taken.unwrap()["text"], "original words");
        assert!(e.queued(1).unwrap().is_empty());
    }

    #[test]
    fn joining_refusal_notes_keeps_different_people_separate() {
        let dir = testdir::TestDir::new("wr", "join-people");
        let e = composer::engine_with_a_task(&dir);
        let add = |text: &str, who: &str| {
            let id = queue_with_extra(&e, 1, text, r#"{"no_of": 10, "no_to": 1}"#);
            e.db(|c| {
                db::exec(
                    c,
                    "UPDATE queued SET person_id = ?2 WHERE id = ?1",
                    params![id, who],
                )
            })
            .unwrap();
            id
        };
        let a1 = add("About A: alice one", "alice");
        let b1 = add("About B: bob one", "bob");
        let a2 = add("About C: alice two", "alice");
        e.join_noes(1);
        let rows = e.queued(1).unwrap();
        let texts: Vec<(i64, &str)> = rows
            .iter()
            .map(|r| (r["id"].as_i64().unwrap(), r["text"].as_str().unwrap()))
            .collect();
        assert_eq!(
            texts,
            vec![
                (a1, "About A: alice one\n\nAbout C: alice two"),
                (b1, "About B: bob one"),
            ]
        );
        assert!(!rows.iter().any(|r| r["id"].as_i64() == Some(a2)));
    }
}
