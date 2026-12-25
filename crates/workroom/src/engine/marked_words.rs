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

/// Where marked words stand.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    /// In what an agent said: the number of that event.
    Answer { entry: i64 },
    /// Lines of the task's change: the first and the last, counted in the file as it was before the change, and as it is
    /// after it.
    Lines {
        file: InFile,
        old: Option<Span>,
        new: Option<Span>,
    },
    /// Words of a document as it is drawn: the heading above them, their paragraphs counted from the first (headings,
    /// list items and table rows are ones too), and their lines in the file where it is plain text.
    Passage {
        file: InFile,
        heading: String,
        paragraphs: Option<Span>,
        lines: Option<Span>,
        /// The change took them out.
        gone: bool,
    },
    /// A block of a table's cells: its first and its last, each as row and column from 1, and the sheet it is on.
    Cells {
        file: InFile,
        sheet: Option<String>,
        from: (u64, u64),
        to: (u64, u64),
    },
}

/// The first and the last.
type Span = (u64, u64);

/// The file a place is in, as the person read it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct InFile {
    pub(super) path: String,
    /// The project the file is in, where that is not the task's own: its number and its name.
    pub(super) project: Option<(i64, String)>,
    pub(super) commit: String,
}

impl InFile {
    fn of(at: &Value) -> Option<InFile> {
        Some(InFile {
            path: at["path"].as_str().filter(|p| !p.is_empty())?.to_string(),
            project: at["project"]
                .as_i64()
                .map(|id| (id, at["of"].as_str().unwrap_or("").to_string())),
            commit: at["commit"].as_str().filter(|c| is_commit(c))?.to_string(),
        })
    }
}

impl Place {
    fn of(at: &Value) -> Option<Place> {
        Some(match at["kind"].as_str()? {
            "answer" => Place::Answer {
                entry: at["entry"].as_i64().filter(|n| *n > 0)?,
            },
            "lines" => {
                let (old, new) = (range(&at["old"]), range(&at["new"]));
                old.or(new)?;
                Place::Lines {
                    file: InFile::of(at)?,
                    old,
                    new,
                }
            }
            "passage" => Place::Passage {
                file: InFile::of(at)?,
                heading: at["heading"].as_str().unwrap_or("").to_string(),
                paragraphs: range(&at["paragraphs"]),
                lines: range(&at["lines"]),
                gone: at["gone"] == json!(true),
            },
            "cells" => {
                let (rows, columns) = (range(&at["rows"])?, range(&at["columns"])?);
                Place::Cells {
                    file: InFile::of(at)?,
                    sheet: at["sheet"].as_str().map(str::to_string),
                    from: (rows.0, columns.0),
                    to: (rows.1, columns.1),
                }
            }
            _ => return None,
        })
    }

    /// The file it is in; an answer is in none.
    pub(super) fn file(&self) -> Option<&InFile> {
        match self {
            Place::Answer { .. } => None,
            Place::Lines { file, .. } | Place::Passage { file, .. } | Place::Cells { file, .. } => {
                Some(file)
            }
        }
    }

    pub(super) fn file_mut(&mut self) -> Option<&mut InFile> {
        match self {
            Place::Answer { .. } => None,
            Place::Lines { file, .. } | Place::Passage { file, .. } | Place::Cells { file, .. } => {
                Some(file)
            }
        }
    }

    fn json(&self) -> Value {
        let mut at = match self {
            Place::Answer { entry } => return json!({"kind": "answer", "entry": entry}),
            Place::Lines { old, new, .. } => json!({"kind": "lines", "old": old, "new": new}),
            Place::Passage {
                heading,
                paragraphs,
                lines,
                gone,
                ..
            } => {
                json!({"kind": "passage", "heading": heading, "paragraphs": paragraphs, "lines": lines, "gone": gone.then_some(true)})
            }
            Place::Cells {
                sheet, from, to, ..
            } => {
                json!({"kind": "cells", "sheet": sheet, "rows": [from.0, to.0], "columns": [from.1, to.1]})
            }
        };
        if let Some(file) = self.file() {
            at["path"] = json!(file.path);
            at["commit"] = json!(file.commit);
            if let Some((id, name)) = &file.project {
                at["project"] = json!(id);
                at["of"] = json!(name);
            }
        }
        if let Some(at) = at.as_object_mut() {
            at.retain(|_, v| !v.is_null());
        }
        at
    }

    /// What of the file it is, for the agent: "line 3", "paragraph 2, under the heading “Costs”", "cells B4 to C9".
    fn part(&self) -> String {
        let span = |one: &str, (from, to): &Span| match from == to {
            true => format!("{one} {from}"),
            false => format!("{one}s {from} to {to}"),
        };
        match self {
            Place::Answer { .. } => String::new(),
            Place::Lines { old, new, .. } => match (old, new) {
                (Some(old), Some(new)) => format!(
                    "{} as the file is now, {} as it was before the change",
                    span("line", new),
                    span("line", old)
                ),
                (Some(old), None) => format!("{} as it was before the change", span("line", old)),
                (None, Some(new)) => span("line", new),
                (None, None) => String::new(),
            },
            Place::Passage {
                heading,
                paragraphs,
                lines,
                gone,
                ..
            } => {
                let mut said = Vec::new();
                if let Some(n) = paragraphs {
                    said.push(format!(
                        "{} counted from its start (empty ones are not counted; a heading, an item and a table's row are one each)",
                        span("paragraph", n)
                    ));
                }
                if let Some(n) = lines {
                    said.push(span("line", n));
                }
                if !heading.is_empty() {
                    said.push(format!("under the heading {}", one_line(heading)));
                }
                if *gone {
                    said.push("taken out by the change".into());
                }
                match said.is_empty() {
                    true => "as it is drawn".into(),
                    false => said.join(", "),
                }
            }
            Place::Cells {
                sheet, from, to, ..
            } => {
                let name = |(row, column): &(u64, u64)| {
                    format!("{}{row}", ::office::excel::letters(*column as usize - 1))
                };
                let cells = match from == to {
                    true => format!("cell {}", name(from)),
                    false => format!("cells {} to {}", name(from), name(to)),
                };
                match sheet {
                    Some(sheet) => format!("sheet {}, {cells}", one_line(sheet)),
                    None => cells,
                }
            }
        }
    }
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
        let at = Place::of(&v["at"])?;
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
        json!({"at": self.at.json(), "words": self.words, "cut": self.cut, "remark": self.remark})
    }

    /// Where the words stand, for the agent.
    pub(super) fn place(&self) -> String {
        let Some(file) = self.at.file() else {
            return "From an answer in this conversation".into();
        };
        let project = match &file.project {
            Some((_, name)) => format!(" in the project {}", one_line(name)),
            None => String::new(),
        };
        let short = &file.commit[..file.commit.len().min(7)];
        let moved = match self.moved {
            true => " The file has changed since then.",
            false => "",
        };
        format!(
            "From the file {}{project}, {}, read at commit {short}.{moved}",
            one_line(&file.path),
            self.at.part()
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
