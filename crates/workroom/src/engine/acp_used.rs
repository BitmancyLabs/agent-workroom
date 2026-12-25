//! What the turn of an ACP agent used, read where its program says it. The protocol leaves it optional, so each program
//! has its own way:
//!
//! - the answer to a prompt may carry `usage`: the turn's own (Antigravity CLI, as the protocol words it), or a total
//!   since the program was started (Copilot CLI and Hermes Agent, `AgentKind::tokens_since_start`);
//! - Antigravity CLI also says what the turn has used until then in each `usage_update`
//!   (`_meta.antigravity.turnUsage`);
//! - Copilot CLI writes a line for each request to its model into its own folder at once, which is there also when the
//!   turn is cut before its answer;
//! - Pi says nothing, and Workroom's extension in it says each request (`pi_tools.mjs`);
//! - Workroom's own program for a model alone says each request in a `usage_update` (`chat_agent::ASK_USED`).
//!
//! What is counted as the turn goes on stands in the meter when it is cut. The files and the lines are written inside
//! the agent's sandbox, so they are read as anything of the agent's is: no links followed, no more than a set size, and
//! only numbers taken.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::*;
use crate::budgets::{count_of, Tokens, Total};

/// The most read of Copilot's file in one look. A longer piece without a line's end is passed over.
const ONE_LOOK: u64 = 8 << 20;
/// The most looks one after another, where the file grew by more than one.
const MOST_LOOKS: usize = 8;
/// The longest name of a model that is taken from a program's own file.
const MODEL_NAME: usize = 100;

/// How far Copilot's file of the conversation was read, in bytes; none before the turn's prompt.
#[derive(Debug, Default)]
pub(super) struct Records(Option<u64>);

/// Copilot's file of a conversation, in the session's login folder. None for an id that is no plain name.
fn records_file(conversation: &str) -> Option<String> {
    let plain = !conversation.is_empty()
        && conversation.len() <= 100
        && conversation
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| format!(".copilot/session-state/{conversation}/events.jsonl"))
}

fn open_records(login: &Path, conversation: &str) -> Option<std::fs::File> {
    let rel = records_file(conversation)?;
    let (dir, name) = super::session::login_place(login, &rel, false).ok()??;
    let pin = fence::sys::pin_at(&dir, &name).ok()?;
    let plain = fence::sys::meta_of(&pin).is_ok_and(|m| m.kind == fence::sys::Kind::File);
    plain
        .then(|| fence::sys::open_pinned_file(&pin).ok())
        .flatten()
}

/// One line of the file, when it is of a request: its tokens and its model. The tokens read from a cache, and those
/// written to it, are part of `inputTokens`.
fn record(line: &[u8]) -> Option<(Tokens, String)> {
    let v: Value = serde_json::from_slice(line).ok()?;
    if v["type"] != "session.usage_record" {
        return None;
    }
    let usage = &v["data"]["usage"];
    let n = |key: &str| count_of(&usage[key]);
    let t = Tokens {
        input: (n("inputTokens") - n("cacheReadTokens") - n("cacheWriteTokens")).max(0),
        output: n("outputTokens"),
        cache_read: n("cacheReadTokens"),
        cache_write: n("cacheWriteTokens"),
    };
    let model = usage["model"].as_str().unwrap_or("");
    let model = if model.len() <= MODEL_NAME && model.bytes().all(|b| b.is_ascii_graphic()) {
        model
    } else {
        ""
    };
    (t.sum() > 0).then(|| (t, model.to_string()))
}

impl Records {
    /// What is in the file now is of earlier turns.
    fn begin(&mut self, login: &Path, conversation: &str) {
        let len = open_records(login, conversation)
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
        self.0 = Some(len);
    }

    /// The requests written since the last look, and whether there is more to read. A line whose end is not there yet
    /// waits for the next.
    fn new_ones(&mut self, login: &Path, conversation: &str) -> (Vec<(Tokens, String)>, bool) {
        let mut found = Vec::new();
        let Some(at) = self.0.as_mut() else {
            return (found, false);
        };
        let Some(mut file) = open_records(login, conversation) else {
            return (found, false);
        };
        let mut held = Vec::new();
        if file.seek(SeekFrom::Start(*at)).is_err()
            || file.take(ONE_LOOK).read_to_end(&mut held).is_err()
        {
            return (found, false);
        }
        let whole = match held.iter().rposition(|b| *b == b'\n') {
            Some(end) => end + 1,
            None if held.len() as u64 == ONE_LOOK => held.len(),
            None => 0,
        };
        *at += whole as u64;
        found.extend(held[..whole].split(|b| *b == b'\n').filter_map(record));
        (found, held.len() as u64 == ONE_LOOK)
    }
}

/// A name for the model a turn runs with, from what the program says of itself.
fn named(model: &Value) -> Option<String> {
    let name = model.as_str()?.trim();
    let plain = name.len() <= MODEL_NAME && !name.chars().any(char::is_control);
    (!name.is_empty() && plain).then(|| name.to_string())
}

impl Engine {
    pub(super) fn login_of(&self, sid: i64) -> PathBuf {
        self.home.join("login").join(format!("s{sid}"))
    }

    /// Where the program's own count of tokens stands as the turn begins, for one that counts from its start: where it
    /// stood after its last turn (`kept`), or at nothing.
    pub(super) fn acp_starts_at(ctx: &TurnCtx, kept: Option<Tokens>, end: &mut TurnEnd) {
        if ctx.kind.tokens_since_start() {
            end.count.program_starts_at(kept.unwrap_or_default());
        }
    }

    /// The prompt goes next: what Copilot wrote down until now is not this turn's.
    pub(super) fn acp_before_prompt(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        if ctx.kind == AgentKind::Copilot {
            let conversation = end.acp.conversation().to_string();
            end.records.begin(&self.login_of(ctx.sid), &conversation);
        }
    }

    /// What Copilot wrote down since the last look. True when there was something.
    pub(super) fn acp_records(&self, ctx: &TurnCtx, end: &mut TurnEnd) -> bool {
        let conversation = end.acp.conversation().to_string();
        let login = self.login_of(ctx.sid);
        let mut any = false;
        // Look by look until nothing is left, and no more looks than a turn's file could ever need.
        for _ in 0..MOST_LOOKS {
            let (new, more) = end.records.new_ones(&login, &conversation);
            any |= !new.is_empty();
            for (t, model) in new {
                end.count.used_more(t);
                if !model.is_empty() {
                    end.model = model;
                }
            }
            if !more {
                break;
            }
        }
        any
    }

    /// A `usage_update`, or a line of Workroom's extension in Pi: what the turn used until now, or in one more request.
    pub(super) fn acp_used(&self, ctx: &TurnCtx, u: &Value, end: &mut TurnEnd) {
        if !end.acp.has_prompted() {
            return;
        }
        let meta = &u["_meta"];
        let mut more = self.acp_records(ctx, end);
        let asked = Tokens::of_claude(&meta[chat_agent::ASK_USED]);
        // All 0: the model's server counts none.
        if let Some(t) = asked.filter(|t| t.sum() > 0) {
            end.count.used_more(t);
            more = true;
        }
        if ctx.kind == AgentKind::Antigravity {
            if let Some(t) = Tokens::of_acp(&meta["antigravity"]["turnUsage"]) {
                end.count.turn_stands_at(t);
                more = true;
            }
        }
        if more {
            self.used_so_far(ctx, end);
        }
    }

    /// What Workroom's extension in Pi says one request used. Counted also when it comes after the answer of the turn
    /// before (Pi shortens a long conversation then): each is said once, so the sum of the turns has it.
    pub(super) fn pi_used(&self, ctx: &TurnCtx, said: &Value, end: &mut TurnEnd) {
        let n = |key: &str| count_of(&said[key]);
        let t = Tokens {
            input: n("input"),
            output: n("output"),
            cache_read: n("cacheRead"),
            cache_write: n("cacheWrite"),
        };
        if t.sum() > 0 {
            end.count.used_more(t);
            self.used_so_far(ctx, end);
        }
    }

    /// The answer to the turn's prompt came, with what it says it used, if it does.
    pub(super) fn acp_answer_used(&self, ctx: &TurnCtx, answer: &Value, end: &mut TurnEnd) {
        self.acp_records(ctx, end);
        let Some(t) = Tokens::of_acp(&answer["usage"]) else {
            return;
        };
        if ctx.kind.tokens_since_start() {
            end.count.stands_at(Total {
                cost: None,
                tokens: Some(t),
            });
        } else {
            end.count.turn_stands_at(t);
        }
    }

    /// The model the turn runs with, as the program names it when its conversation opens or its choice changes.
    pub(super) fn acp_model(end: &mut TurnEnd, model: &Value) {
        if let Some(name) = named(model) {
            end.model = name;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn line(input: i64, read: i64, output: i64) -> String {
        json!({"type": "session.usage_record", "data": {"usage": {"model": "m-1", "inputTokens": input,
            "cacheReadTokens": read, "cacheWriteTokens": 0, "outputTokens": output, "reasoningTokens": 1}}})
        .to_string()
    }

    #[test]
    fn copilots_own_lines_are_read_from_the_turns_start_and_each_once() {
        let login = testdir::TestDir::new("copilot-records", "appended");
        let dir = login.path().join(".copilot/session-state/c-1");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("events.jsonl");
        std::fs::write(&file, format!("{}\n", line(9, 0, 9))).unwrap();
        let mut r = Records::default();
        let ones = |r: &mut Records| r.new_ones(login.path(), "c-1").0;
        assert!(ones(&mut r).is_empty(), "no prompt yet");
        r.begin(login.path(), "c-1");
        assert!(ones(&mut r).is_empty(), "an earlier turn's");
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        // One whole line, one of another kind, and the beginning of a third.
        let third = line(5, 0, 5);
        write!(
            f,
            "{}\n{}\nnot json\n{}",
            line(1000, 400, 10),
            json!({"type": "assistant.message", "data": {"usage": {"inputTokens": 7}}}),
            &third[..20]
        )
        .unwrap();
        let t = Tokens {
            input: 600,
            output: 10,
            cache_read: 400,
            cache_write: 0,
        };
        assert_eq!(ones(&mut r), [(t, "m-1".to_string())]);
        assert!(ones(&mut r).is_empty());
        writeln!(f, "{}", &third[20..]).unwrap();
        assert_eq!(ones(&mut r).len(), 1);
    }

    #[test]
    fn copilots_file_is_not_read_through_a_link_or_a_name_with_a_way_in_it() {
        let login = testdir::TestDir::new("copilot-records", "link");
        let state = login.path().join(".copilot/session-state");
        std::fs::create_dir_all(state.join("c-1")).unwrap();
        std::fs::create_dir_all(state.join("real")).unwrap();
        std::fs::write(state.join("real/events.jsonl"), "").unwrap();
        std::os::unix::fs::symlink("../real/events.jsonl", state.join("c-1/events.jsonl")).unwrap();
        assert!(open_records(login.path(), "real").is_some());
        assert!(open_records(login.path(), "c-1").is_none());
        assert_eq!(records_file("../real"), None);
        assert_eq!(records_file(""), None);
    }
}
