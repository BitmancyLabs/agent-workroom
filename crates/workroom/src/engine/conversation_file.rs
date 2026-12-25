//! Area: Turns.
//!
//! The file Claude Code keeps of a conversation, in the session's settings folder: found there, read for what the page says
//! before a copy is begun, and copied, whole or up to a point, for an agent that goes on in the copy
//! (`--resume ID --fork-session`): a side question (`aside.rs`) and a task begun from an earlier message of another
//! (`from_message.rs`).
//!
//! The folder is open to an agent, so no link in it is followed, on either side of a copy, and the file it is copied from
//! is only read.

use super::*;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

/// A conversation's name as the program gave it, when it can be the name of a file.
pub(super) fn plain_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The file of the conversation `id` in the settings folder `from`, with the names of its folder and its own. The folder
/// is open to an agent, so no link in it is followed.
pub(super) fn conversation_in(
    from: &Path,
    id: &str,
) -> std::io::Result<Option<(std::os::fd::OwnedFd, String, String)>> {
    use fence::sys::{self, Kind};
    if !plain_name(id) {
        return Ok(None);
    }
    let name = format!("{id}.jsonl");
    let all = match session::login_folder(from, "projects", false) {
        Ok(Some(all)) => all,
        Ok(None) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // One folder for each working folder the program was started in. The newest copy is the conversation.
    let mut found: Option<((i64, u32), std::os::fd::OwnedFd, String)> = None;
    for folder in sys::names_in(&all, 10_000)? {
        let is = sys::meta_at(&all, &folder)?.map(|m| m.kind);
        let (Some(Kind::Dir), Some(shown)) = (is, folder.to_str()) else {
            continue;
        };
        let dir = sys::open_pinned_dir(&sys::pin_at(&all, &folder)?)?;
        if !matches!(sys::meta_at(&dir, OsStr::new(&name))?, Some(m) if m.kind == Kind::File) {
            continue;
        }
        let pin = sys::pin_at(&dir, OsStr::new(&name))?;
        let meta = sys::meta_of(&pin)?;
        if meta.kind == Kind::File && found.as_ref().is_none_or(|(at, _, _)| meta.mtime > *at) {
            found = Some((meta.mtime, pin, shown.to_string()));
        }
    }
    Ok(found.map(|(_, pin, folder)| (pin, folder, name)))
}

/// What Claude Code wrote down with the newest answers of a conversation.
#[derive(Debug, Default, PartialEq)]
pub(super) struct LastRead {
    /// Whether the model provider keeps what it read for an hour: with a subscription it is asked for an hour, else for
    /// five minutes. The last answer that says it counts.
    pub(super) hour: bool,
    /// How much the last answer had read, in tokens: what a copy made now reads first.
    pub(super) tokens: Option<u64>,
}

pub(super) fn last_read(from: &Path, id: &str) -> std::io::Result<LastRead> {
    const END: u64 = 2 << 20;
    let Some((pin, _, _)) = conversation_in(from, id)? else {
        return Ok(LastRead::default());
    };
    let mut file = fence::sys::open_pinned_file(&pin)?;
    let size = fence::sys::meta_of(&pin)?.size;
    file.seek(SeekFrom::Start(size.saturating_sub(END)))?;
    let mut end = Vec::new();
    file.take(END).read_to_end(&mut end)?;
    let (mut hour, mut tokens) = (None, None);
    for line in end.split(|b| *b == b'\n').rev() {
        let Ok(line) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let usage = &line["message"]["usage"];
        let of = |v: &Value| v.as_u64().unwrap_or(0);
        let read = [
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
        ]
        .map(|key| of(&usage[key]))
        .iter()
        .fold(0, |all: u64, n| all.saturating_add(*n));
        // An agent that the task's agent started has read something else.
        if tokens.is_none() && read > 0 && line["isSidechain"] != json!(true) {
            tokens = Some(read);
        }
        let kept = &usage["cache_creation"];
        let (long, short) = (
            of(&kept["ephemeral_1h_input_tokens"]),
            of(&kept["ephemeral_5m_input_tokens"]),
        );
        if hour.is_none() && (long > 0 || short > 0) {
            hour = Some(long > 0);
        }
        if hour.is_some() && tokens.is_some() {
            break;
        }
    }
    Ok(LastRead {
        hour: hour == Some(true),
        tokens,
    })
}

/// How much of a conversation's file a copy takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Upto {
    /// All of it, up to its last whole line: the program may be writing the next.
    Now,
    /// What was said before a turn began: the file had this many bytes then.
    Turn(u64),
}

/// How many bytes the file of the conversation `id` has; nothing where there is none.
pub(super) fn length_of(from: &Path, id: &str) -> std::io::Result<Option<u64>> {
    Ok(match conversation_in(from, id)? {
        Some((pin, _, _)) => Some(fence::sys::meta_of(&pin)?.size),
        None => None,
    })
}

/// Whether a line of the file is where the program was given a message to begin a turn with: the message as it came in, or
/// the person's words themselves. What a tool gave stands in the file as the person's too, and begins none.
fn begins_a_turn(line: &[u8]) -> bool {
    let Ok(line) = serde_json::from_slice::<Value>(line) else {
        return false;
    };
    match line["type"].as_str() {
        Some("queue-operation") => line["operation"] == "enqueue",
        Some("user") => match &line["message"]["content"] {
            Value::Array(parts) => !parts.iter().any(|p| p["type"] == "tool_result"),
            _ => true,
        },
        _ => false,
    }
}

/// Where a file of `size` bytes is cut for a copy that ends before a turn: at the `length` it had as the turn began, or a
/// little later. A program that was kept ready may still have been writing the end of the turn before; so what follows
/// goes along, up to the line that begins the turn. Nothing where the file is not the one that was measured: shorter by
/// now, or with no line that ends there.
fn before_the_turn(
    file: &mut std::fs::File,
    size: u64,
    length: u64,
) -> std::io::Result<Option<u64>> {
    if length == 0 || length > size {
        return Ok(None);
    }
    let mut last = [0u8];
    file.seek(SeekFrom::Start(length - 1))?;
    file.read_exact(&mut last)?;
    if last != *b"\n" {
        return Ok(None);
    }
    let mut rest = BufReader::new(file.take(size - length));
    let (mut at, mut line) = (length, Vec::new());
    loop {
        line.clear();
        let n = rest.read_until(b'\n', &mut line)?;
        if n == 0 {
            // Nothing says where the turn began: what was measured counts.
            return Ok(Some(length));
        }
        if begins_a_turn(&line) {
            return Ok(Some(at));
        }
        at += n as u64;
    }
}

/// Whether the conversation `id` can be copied up to there.
pub(super) fn can_copy(from: &Path, id: &str, upto: Upto) -> std::io::Result<bool> {
    let Some((pin, _, _)) = conversation_in(from, id)? else {
        return Ok(false);
    };
    let size = fence::sys::meta_of(&pin)?.size;
    Ok(match upto {
        Upto::Now => size > 0,
        Upto::Turn(length) => {
            before_the_turn(&mut fence::sys::open_pinned_file(&pin)?, size, length)?.is_some()
        }
    })
}

/// Copy the conversation `id` from the settings folder `from` to `to`, up to `upto`. Whether there was something to copy.
pub(super) fn copy_conversation(
    from: &Path,
    to: &Path,
    id: &str,
    upto: Upto,
) -> std::io::Result<bool> {
    use fence::sys;
    let Some((pin, folder, name)) = conversation_in(from, id)? else {
        return Ok(false);
    };
    let mut from = sys::open_pinned_file(&pin)?;
    let mut size = sys::meta_of(&pin)?.size;
    if let Upto::Turn(length) = upto {
        match before_the_turn(&mut from, size, length)? {
            Some(end) => size = end,
            None => return Ok(false),
        }
        from.seek(SeekFrom::Start(0))?;
    }
    let mut read = from.take(size);
    let Some((dir, last)) = session::login_place(to, &format!("projects/{folder}/{name}"), true)?
    else {
        return Ok(false);
    };
    if sys::meta_at(&dir, &last)?.is_some() {
        sys::unlink_at(&dir, &last)?;
    }
    let mut file = sys::create_at(&dir, &last, 0o600)?;
    let (mut buf, mut at, mut whole) = (vec![0u8; 1 << 16], 0u64, 0u64);
    loop {
        let n = read.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        if let Some(end) = buf[..n].iter().rposition(|b| *b == b'\n') {
            whole = at + end as u64 + 1;
        }
        at += n as u64;
    }
    file.set_len(whole)?;
    Ok(whole > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_is_copied_up_to_its_last_whole_line_and_no_link_is_followed() {
        let dir = testdir::TestDir::new("wr", "side-copy");
        let (from, to) = (dir.join("from"), dir.join("to"));
        let projects = from.join("projects/-work");
        std::fs::create_dir_all(&projects).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let copied = to.join("projects/-work/a-1.jsonl");
        assert!(!copy_conversation(&from, &to, "a-1", Upto::Now).unwrap());
        std::fs::write(projects.join("a-1.jsonl"), "{\"n\":1}\n{\"n\":2}\n{\"n\":").unwrap();
        assert!(copy_conversation(&from, &to, "a-1", Upto::Now).unwrap());
        assert_eq!(
            std::fs::read_to_string(&copied).unwrap(),
            "{\"n\":1}\n{\"n\":2}\n"
        );
        // Copied anew, over what a first try left.
        std::fs::write(projects.join("a-1.jsonl"), "{\"n\":3}\n").unwrap();
        assert!(copy_conversation(&from, &to, "a-1", Upto::Now).unwrap());
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), "{\"n\":3}\n");
        // Whether what was read is kept for an hour, by the last answer that says so.
        let kept = |hour: u64, minutes: u64| {
            let line = json!({"message": {"usage": {"cache_creation":
                {"ephemeral_1h_input_tokens": hour, "ephemeral_5m_input_tokens": minutes}}}});
            format!("{line}\n")
        };
        for (lines, hour) in [
            (String::new(), false),
            (kept(9, 0), true),
            (kept(0, 9) + &kept(9, 0) + &kept(0, 0) + "{\"n\":", true),
            (kept(9, 0) + &kept(0, 9), false),
            ("x".repeat(3 << 20) + "\n" + &kept(9, 0), true),
        ] {
            std::fs::write(projects.join("a-1.jsonl"), lines).unwrap();
            assert_eq!(last_read(&from, "a-1").unwrap().hour, hour);
        }
        // How much there is to read, by the last answer of the task's own agent.
        let read = |new: u64, again: u64, kept: u64, beside: bool| {
            let line = json!({"isSidechain": beside, "message": {"usage": {"input_tokens": new,
                "cache_read_input_tokens": again, "cache_creation_input_tokens": kept}}});
            format!("{line}\n")
        };
        let lines = read(9, 9, 9, false) + &read(2, 300, 40, false) + &read(1, 1, 1, true);
        std::fs::write(projects.join("a-1.jsonl"), lines + "{\"n\":1}\n").unwrap();
        let last = LastRead {
            hour: false,
            tokens: Some(342),
        };
        assert_eq!(last_read(&from, "a-1").unwrap(), last);
        assert_eq!(last_read(&from, "c-1").unwrap(), LastRead::default());
        // A name that is no name of a conversation, and links the agent put there: to a file, and to a folder.
        let secret = dir.join("secret");
        std::fs::create_dir(&secret).unwrap();
        std::fs::write(secret.join("b-1.jsonl"), "a key\n").unwrap();
        assert!(!copy_conversation(&from, &to, "../../secret/b-1", Upto::Now).unwrap());
        std::os::unix::fs::symlink(secret.join("b-1.jsonl"), projects.join("b-1.jsonl")).unwrap();
        std::os::unix::fs::symlink(&secret, from.join("projects/-other")).unwrap();
        assert!(!copy_conversation(&from, &to, "b-1", Upto::Now).unwrap());
        assert!(!to.join("projects/-work/b-1.jsonl").exists());
    }

    #[test]
    fn a_copy_that_ends_before_a_turn_has_all_that_was_said_until_then_and_nothing_after() {
        let dir = testdir::TestDir::new("wr", "cut-copy");
        let (from, to) = (dir.join("from"), dir.join("to"));
        let projects = from.join("projects/-work");
        std::fs::create_dir_all(&projects).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let file = projects.join("a-1.jsonl");
        let line = |v: Value| format!("{v}\n");
        let asked = |words: &str| line(json!({"type": "user", "message": {"content": words}}));
        let said = |words: &str| {
            line(
                json!({"type": "assistant", "message": {"content": [{"type": "text", "text": words}]}}),
            )
        };
        let came = line(json!({"type": "queue-operation", "operation": "enqueue"}));
        let gone = line(json!({"type": "queue-operation", "operation": "dequeue"}));
        let tool = line(
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "ok"}]}}),
        );
        let first = came.clone() + &gone + &asked("one") + &tool + &said("done");
        let second = came.clone() + &gone + &asked("two") + &said("done too");
        std::fs::write(&file, first.clone() + &second).unwrap();
        let cut = |length: usize| {
            let there = can_copy(&from, "a-1", Upto::Turn(length as u64)).unwrap();
            let copied = copy_conversation(&from, &to, "a-1", Upto::Turn(length as u64)).unwrap();
            assert_eq!(there, copied);
            copied.then(|| std::fs::read_to_string(to.join("projects/-work/a-1.jsonl")).unwrap())
        };
        assert_eq!(
            length_of(&from, "a-1").unwrap(),
            Some((first.len() + second.len()) as u64)
        );
        assert_eq!(length_of(&from, "b-1").unwrap(), None);
        assert_eq!(cut(first.len()), Some(first.clone()));
        // Measured while the end of the turn before was still being written: that end goes along.
        for early in [said("done").len(), said("done").len() + tool.len()] {
            assert_eq!(cut(first.len() - early), Some(first.clone()));
        }
        // The last message of all, with nothing after it yet.
        let whole = first.clone() + &second;
        assert_eq!(cut(whole.len()), Some(whole.clone()));
        // Not the file that was measured, or never measured.
        for wrong in [0, 3, first.len() - 1, whole.len() + 1] {
            assert_eq!(cut(wrong), None, "{wrong}");
        }
    }
}
