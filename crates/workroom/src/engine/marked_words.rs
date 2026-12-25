//! Area: Base.
//! One place the person marked and replies to ([`Mark`]), as it is kept with a message and shown in the conversation.
//! What an agent is told of it, and what is looked at before that, is in `composer/marks.rs`.

use serde_json::{json, Value};

use super::composer::Extra;
use super::*;

/// The words of one place, and a remark, are cut at this many characters.
pub(super) const MAX_WORDS: usize = 4_000;

/// One place the person replies to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    pub(super) at: Place,
    /// The words as they stand there; lines of a change with their sign in front.
    pub(super) words: String,
    /// They were longer.
    pub(super) cut: bool,
    /// What the person says about them; it may be empty.
    pub(super) remark: String,
    /// The file is not as it was when its lines were marked. Looked at as a turn begins ([`Engine::marks_now`]).
    pub(super) moved: bool,
}

/// Where marked words stand. A place in a document (a paragraph, a table's cell) would be one more kind.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    /// In what an agent said: the number of that event.
    Answer { entry: i64 },
    /// Lines of the task's change, as they were read at `commit`.
    Lines {
        path: String,
        /// The project the file is in, where that is not the task's own: its number and its name.
        project: Option<(i64, String)>,
        commit: String,
        /// The first and the last line, counted in the file as it was before the change, and as it is after it.
        old: Option<(u64, u64)>,
        new: Option<(u64, u64)>,
    },
}

/// A text as lines: every sign that a program may take for the end of a line ends one, and no other control character
/// is left in it.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => '\n',
            c => c,
        })
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// At most [`MAX_WORDS`] characters of a text, and whether there were more.
fn cut_at_most(text: &str) -> (String, bool) {
    match text.char_indices().nth(MAX_WORDS) {
        Some((at, _)) => (text[..at].to_string(), true),
        None => (text.to_string(), false),
    }
}

fn range(v: &Value) -> Option<(u64, u64)> {
    let (from, to) = (v[0].as_u64()?, v[1].as_u64()?);
    (from > 0 && from <= to).then_some((from, to))
}

fn is_commit(text: &str) -> bool {
    matches!(text.len(), 7..=64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Mark {
    /// One mark as the page sends it, or as it was kept ([`Mark::json`]); none where it names no place or no words.
    pub(super) fn of(v: &Value) -> Option<Mark> {
        let at = &v["at"];
        let at = match at["kind"].as_str()? {
            "answer" => Place::Answer {
                entry: at["entry"].as_i64().filter(|n| *n > 0)?,
            },
            "lines" => Place::Lines {
                path: at["path"].as_str().filter(|p| !p.is_empty())?.to_string(),
                project: at["project"]
                    .as_i64()
                    .map(|id| (id, at["of"].as_str().unwrap_or("").to_string())),
                commit: at["commit"].as_str().filter(|c| is_commit(c))?.to_string(),
                old: range(&at["old"]),
                new: range(&at["new"]),
            },
            _ => return None,
        };
        if matches!(
            &at,
            Place::Lines {
                old: None,
                new: None,
                ..
            }
        ) {
            return None;
        }
        let words = plain(v["words"].as_str()?);
        let (words, cut) = cut_at_most(words.trim_matches('\n').trim_end());
        if words.trim().is_empty() {
            return None;
        }
        let (remark, _) = cut_at_most(plain(v["remark"].as_str().unwrap_or("")).trim());
        Some(Mark {
            at,
            words,
            cut: cut || v["cut"] == json!(true),
            remark,
            moved: false,
        })
    }

    /// As it is kept with a message that waits, and as the conversation shows it.
    fn json(&self) -> Value {
        let at = match &self.at {
            Place::Answer { entry } => json!({"kind": "answer", "entry": entry}),
            Place::Lines {
                path,
                project,
                commit,
                old,
                new,
            } => {
                let mut at = json!({"kind": "lines", "path": path, "commit": commit});
                if let Some((id, name)) = project {
                    at["project"] = json!(id);
                    at["of"] = json!(name);
                }
                for (side, lines) in [("old", old), ("new", new)] {
                    if let Some((from, to)) = lines {
                        at[side] = json!([from, to]);
                    }
                }
                at
            }
        };
        json!({"at": at, "words": self.words, "cut": self.cut, "remark": self.remark})
    }

    /// Where the words stand, for the agent.
    pub(super) fn place(&self) -> String {
        let (path, project, commit, old, new) = match &self.at {
            Place::Answer { .. } => return "From an answer in this conversation".into(),
            Place::Lines {
                path,
                project,
                commit,
                old,
                new,
            } => (path, project, commit, old, new),
        };
        let lines = |(from, to): &(u64, u64)| match from == to {
            true => format!("line {from}"),
            false => format!("lines {from} to {to}"),
        };
        let which = match (old, new) {
            (Some(old), Some(new)) => format!(
                "{} as the file is now, {} as it was before the change",
                lines(new),
                lines(old)
            ),
            (Some(old), None) => format!("{} as it was before the change", lines(old)),
            (None, Some(new)) => lines(new),
            (None, None) => String::new(),
        };
        let project = match project {
            Some((_, name)) => format!(" in the project {}", one_line(name)),
            None => String::new(),
        };
        let short = &commit[..commit.len().min(7)];
        let moved = match self.moved {
            true => " The file has changed since then.",
            false => "",
        };
        format!(
            "From the file {}{project}, {which}, read at commit {short}.{moved}",
            one_line(path)
        )
    }
}

/// A name in quotation marks on one line, whatever is in it.
fn one_line(name: &str) -> String {
    let name: String = plain(name).split('\n').collect::<Vec<_>>().join(" ");
    // A sign that ends the quotation is not left in it.
    let name = name.replace(['“', '”'], "\"");
    format!("“{}”", clip(&name, 300))
}

/// A message of the conversation as text for an agent that reads it later: what was written, and after it each place it
/// replied to, quoted, with what was said about it. A message that is nothing but marks says nothing without them.
pub(super) fn said_with_marks(data: &Value) -> String {
    let mut said = data["text"].as_str().unwrap_or("").trim().to_string();
    for mark in Extra::marks_from(&data["marks"]) {
        for line in mark.words.split('\n') {
            said.push_str(&format!("\n> {line}"));
        }
        if !mark.remark.is_empty() {
            said.push_str(&format!("\n{}", mark.remark));
        }
    }
    said
}

impl Extra {
    pub(super) fn marks_stored(&self) -> Value {
        self.marks.iter().map(Mark::json).collect()
    }

    pub(super) fn marks_from(stored: &Value) -> Vec<Mark> {
        let list = stored.as_array().into_iter().flatten();
        list.filter_map(Mark::of).collect()
    }

    /// Puts the marks into an event of the conversation, which shows them; nothing where there are none.
    pub(super) fn show_marks(&self, event: &mut Value) {
        if !self.marks.is_empty() {
            event["marks"] = self.marks_stored();
        }
    }

    /// Puts into an entry of the record how many places the message replies to. Never their words, which the
    /// conversation has.
    pub(super) fn count_marks(&self, entry: &mut Value) {
        if !self.marks.is_empty() {
            entry["marks"] = json!(self.marks.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_read_later_says_what_it_replied_to() {
        let mark = |words: &str, remark: &str| json!({"at": {"kind": "answer", "entry": 1}, "words": words, "remark": remark});
        let data = json!({"text": "Look at what I marked.", "marks": [mark("Two cups\nof tea", "Make it four"), mark("Milk", "")]});
        assert_eq!(
            said_with_marks(&data),
            "Look at what I marked.\n> Two cups\n> of tea\nMake it four\n> Milk"
        );
        assert_eq!(said_with_marks(&json!({"text": " Hello "})), "Hello");
    }
}
