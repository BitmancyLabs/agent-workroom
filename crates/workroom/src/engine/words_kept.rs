//! How an item goes on that keeps what the person said for the agent that starts next (`actions/command_wait.rs`): its step
//! is run again. A line that would else ask them to send or choose the same again asks here first, or its agent would be
//! told twice.
//!
//! Such a line is often said while a start is being refused, before its words are kept: so `begin_turn_with` says for the
//! whole start whether they will be ([`with_words_kept`]), and whoever refuses it asks [`go_on`]. What is said later, by
//! itself, asks for the item ([`Engine::goes_on_where_kept`]).
//!
//! The headings that Workroom puts before a person's kept words are written here too ([`choice_told`], [`moved_how`]) and
//! recognised again ([`heading`]). They are not in `actions/`, because [`take_whole`] needs them and this file may not call
//! up into that area.
//!
//! Area: Base.

use std::cell::Cell;

use super::task_facts::{starts_on_enter, step_of};
use super::*;

/// The kind under which is kept what the person said and no agent was told: with a command whose wait they stopped, for a
/// turn that waits (`Engine::line_up`, `Engine::hold_turn`), for a check a step waits for, for a list that ended without
/// an agent, and a message that a move or an outcome takes along. It is of the item's present round ([`drop_said`]).
pub(super) const SAID: &str = "said_before";

/// The kind under which is kept what a message that took a finished task up again had to tell first, once it is taken back
/// (`actions/reopened_words.rs`). While the message waits it is kept with that.
pub(super) const REOPENED: &str = "told_first";

/// The kind under which is kept what the first turn in a new copy of the task's folder is `told` (`new_copy.rs`), and the
/// `turn` that was.
pub(super) const NEW_COPY: &str = "new_copy";

/// What the person said and no agent was told: what [`drop_said`] dropped, with the newest event it can be in, and what
/// waits now (for room: only in the wait it was kept for), with `i64::MAX`. An empty line joins several ([`take_whole`]).
pub(super) fn untold(c: &Connection, task_id: i64) -> Result<Vec<(i64, String)>, String> {
    let sql = "SELECT json_extract(v.value, '$.entry') AS entry, json_extract(v.value, '$.text') AS text \
         FROM workflow_kept k, json_each(k.data) v WHERE k.task_id = ?1 AND k.kind = 'said_dropped' \
         UNION ALL SELECT 9223372036854775807, group_concat(v.value, char(10, 10)) \
         FROM workflow_kept k, json_each(k.data) v WHERE k.task_id = ?1 AND v.key IN ('text', 'earlier', 'message') \
         AND (k.kind IN ('said_before', 'choice') OR k.kind = 'room_message' AND json_extract(k.data, '$.at') = \
           (SELECT CASE WHEN json_valid(flow) THEN json_extract(flow, '$.room.at') END FROM tasks WHERE id = ?1))";
    let one = |r: &Value| Some((r["entry"].as_i64()?, r["text"].as_str()?.to_string()));
    let all = db::rows(c, sql, params![task_id])?;
    Ok(all.iter().filter_map(one).collect())
}

/// What an agent is told of the words the person gave with an outcome they chose or a move they made; none where they gave
/// none.
pub(super) fn choice_told(choice: &Value) -> Option<String> {
    let said = choice["message"].as_str().filter(|m| !m.is_empty())?;
    let told = match choice["moved"].as_str() {
        // A move by hand says where the person put the item, not an outcome word.
        Some(how) => format!("The person {how}: {said}"),
        None => format!(
            "The person chose {}: {said}",
            choice["word"].as_str().unwrap_or("an outcome")
        ),
    };
    Some(match choice["earlier"].as_str() {
        Some(earlier) => format!("{earlier}\n\n{told}"),
        None => told,
    })
}

/// What a move by hand did, by the names of the steps: [`choice_told`] says it before the person's words.
pub(super) fn moved_how(again: bool, from: &str, to: &str) -> String {
    if again {
        format!("ran the step {to:?} again")
    } else {
        format!("moved the item from {from:?} to {to:?}")
    }
}

/// Whether a text begins as one of the headings of [`choice_told`] does, and if so whether it is nothing but that heading
/// (without its ": "). Whoever rewords one there or in [`moved_how`] rewords it here.
fn heading(text: &str) -> Option<bool> {
    let did = text.strip_prefix("The person ")?;
    if let Some(word) = did.strip_prefix("chose ") {
        return Some(!word.contains(' ') || word == "an outcome");
    }
    if did.starts_with("moved the item ") {
        return Some(did.ends_with('"'));
    }
    did.starts_with("ran the step ")
        .then(|| did.ends_with("\" again"))
}

/// Whether words begin as those do, so that nobody has to say whose they are.
pub(super) fn is_choice_told(said: &str) -> bool {
    heading(said).is_some()
}

/// Take the message `said` out of such a text, the last one like it; whether it was there. Only a whole one: between the
/// joins, or behind what [`choice_told`] says the person did. The same words in a longer message are others.
pub(super) fn take_whole(text: &mut String, said: &str) -> bool {
    let end = said.rsplit_once("… ("); // the conversation has only the beginning of a long one (`clip`)
    let cut = end.filter(|(_, end)| end.ends_with(" more bytes not shown)"));
    let said = cut.map_or(said, |(begin, _)| begin);
    let whole = |at: &usize| {
        let (before, after) = (&text[..*at], &text[at + said.len()..]);
        let begins = before.rsplit("\n\n").next().unwrap_or("");
        let headed = || begins.strip_suffix(": ").and_then(heading) == Some(true);
        (begins.is_empty() || headed())
            && (cut.is_some() || after.is_empty() || after.starts_with("\n\n"))
    };
    let at = text.rmatch_indices(said).map(|(at, _)| at).find(whole);
    if let Some(at) = at {
        text.replace_range(at..at + said.len(), "");
    }
    at.is_some()
}

/// The item's round is over: it was closed, came into a final step, or is taken up again. What the person said in it and
/// no agent was told goes, and is never told as their earlier words either ([`untold`]).
pub(super) fn drop_said(c: &Connection, task_id: i64) -> Result<(), String> {
    if let Some((_, text)) = untold(c, task_id)?.iter().find(|w| w.0 == i64::MAX) {
        let sql = "INSERT INTO workflow_kept (task_id, kind, ts, data) SELECT ?1, 'said_dropped', ?2, json_array(json_object( \
             'text', ?3, 'entry', (SELECT IFNULL(MAX(id), 0) FROM events WHERE task_id = ?1))) WHERE true \
             ON CONFLICT (task_id, kind) DO UPDATE SET data = json_insert(data, '$[#]', json(json_extract(excluded.data, '$[0]')))";
        db::exec(c, sql, params![task_id, now(), text])?;
    }
    db::exec(
        c,
        "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind IN ('said_before', 'choice', 'room_message')",
        params![task_id],
    )
    .map(|_| ())
}

/// The task was finished and its branch starts anew: what was to be told first of the time before is no longer so. One that
/// was discarded goes on from where it was, so that is told still.
pub(super) fn drop_reopened(c: &Connection, task_id: i64) -> Result<(), String> {
    let sql = "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = ?2";
    db::exec(c, sql, params![task_id, REOPENED])?;
    let sql = "UPDATE queued SET extra = json_set(extra, '$.preface', '') WHERE task_id = ?1 AND json_valid(extra) \
         AND extra LIKE '%\"preface\":\"%'";
    db::exec(c, sql, params![task_id]).map(|_| ())
}

thread_local! {
    /// How the item goes on whose start this thread is making, where the words of that start stay with it.
    static KEPT: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Make a start whose words stay with the item where it is refused, which then goes on by `kept`; none where they do not.
pub(super) fn with_words_kept<T>(kept: Option<&'static str>, start: impl FnOnce() -> T) -> T {
    let outer = KEPT.replace(kept);
    let out = start();
    KEPT.set(outer);
    out
}

/// What the person does to go on after the start that is being refused: `otherwise`, unless its words are kept.
pub(super) fn go_on(otherwise: &'static str) -> &'static str {
    KEPT.get().unwrap_or(otherwise)
}

/// Whether something is kept for the item.
pub(super) fn said_waits(c: &Connection, task_id: i64) -> Result<bool, String> {
    let row = db::one(
        c,
        "SELECT 1 FROM workflow_kept WHERE task_id = ?1 AND kind = ?2",
        params![task_id, SAID],
    )?;
    Ok(row.is_some())
}

impl Engine {
    /// Whether what the person said before is kept for the agent that starts next.
    pub(super) fn said_before_waits(&self, task_id: i64) -> bool {
        self.db(|c| said_waits(c, task_id)).unwrap_or(false)
    }

    /// The same of any item, for words that name none.
    pub(super) fn said_before_anywhere(&self) -> bool {
        let sql = "SELECT 1 FROM workflow_kept WHERE kind = ?1 LIMIT 1";
        self.db(|c| db::one(c, sql, params![SAID]))
            .is_ok_and(|row| row.is_some())
    }

    /// What brings the item's agent to what is kept: running its step again, as the page's button says it, or a message,
    /// where that would start no agent.
    pub(super) fn goes_on_by(&self, task_id: i64) -> &'static str {
        let starts = self.row("tasks", task_id).is_ok_and(|t| {
            let parsed = self.version(t["workflow_sha"].as_str().unwrap_or(""));
            parsed.is_ok_and(|p| {
                step_of(&p, t["step"].as_str().unwrap_or("")).is_some_and(starts_on_enter)
            })
        });
        if starts {
            "run this step again"
        } else {
            "write to the agent"
        }
    }

    /// The same where something is kept, and else none.
    pub(super) fn goes_on_where_kept(&self, task_id: i64) -> Option<&'static str> {
        self.said_before_waits(task_id)
            .then(|| self.goes_on_by(task_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The headings are made by what writes them: one that is reworded without its reader fails here.
    #[test]
    fn the_persons_words_are_found_whole_behind_every_heading() {
        let (a, b) = ("To do", "Ask: \"why\"");
        let said = "Use blue.\n\nNot: green";
        let moved = |again, from, to| json!({"moved": moved_how(again, from, to), "message": said});
        for mut choice in [
            json!({"word": "ok", "message": said}),
            json!({"message": said}),
            moved(false, a, b),
            moved(false, b, a),
            moved(true, a, a),
            moved(true, b, b),
        ] {
            for earlier in [None, Some("Older."), Some("The person chose no: Older.")] {
                choice["earlier"] = json!(earlier);
                let told = choice_told(&choice).unwrap();
                assert!(is_choice_told(&told) || earlier == Some("Older."), "{told}");
                let mut text = told.clone();
                assert!(take_whole(&mut text, said), "{told}");
                assert_eq!(text, told.strip_suffix(said).unwrap());
                for longer in [format!("Yes: {said}"), format!("{said} or red")] {
                    choice["message"] = json!(longer);
                    let mut text = choice_told(&choice).unwrap();
                    assert!(!take_whole(&mut text, said), "{text}");
                }
                choice["message"] = json!(said);
            }
        }
    }

    #[test]
    fn a_refusal_asks_for_the_words_again_only_where_the_start_does_not_keep_them() {
        let said = crate::engine::task_agent::no_program_said;
        assert!(said().ends_with("choose it for this task. Then send again."));
        with_words_kept(Some("run this step again"), || {
            assert!(said().ends_with("choose it for this task. Then run this step again."));
            // A start of another turn from within says what is so for its own words.
            with_words_kept(None, || assert_eq!(go_on("send again"), "send again"));
            assert_eq!(go_on("send again"), "run this step again");
        });
        assert_eq!(go_on("send again"), "send again");
    }
}
