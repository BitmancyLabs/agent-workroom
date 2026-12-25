//! A named agent's notes: short lessons the person approved for it, one file each, in a folder beside the agent's own
//! file: `agents/ID/notes/NAME.md`.
//!
//! A file is the note's words, after a header that says when it came to be and from which task:
//!
//! ```text
//! ---
//! date: 2026-12-23
//! task: #134 Fix the export
//! ---
//! The export's tests need the folder data/ to be there: make it first.
//! ```
//!
//! Both keys may be left out, and so may the header: a file somebody wrote by hand is a note too. A file that cannot be
//! used is listed with what is wrong and none of it is used. A link is one: neither a note nor its folder is read or
//! written through a link, which can lead to any file of the person's. Notes are words and nothing else: what an agent
//! may do is never read from them.
//!
//! Nothing an agent does writes here. An agent suggests (`engine/suggestions.rs`); the person's own request writes
//! (`engine/agent_notes.rs`).

use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::{header, id_from, id_ok};

/// The longest note, and the longest all the notes of one agent are together, in characters.
pub const MAX_NOTE: usize = 600;
pub const MAX_ALL: usize = 6000;
/// The most files looked at in one agent's folder, and the longest of them.
const MAX_FILES: usize = 200;
const MAX_BYTES: u64 = 16 << 10;
/// The longest line that says which task a note came from.
const MAX_FROM: usize = 300;
/// How many empty lines may follow each other: with more, the last words stand far below the first, where a reader who
/// has seen the end of a text does not look.
const MAX_EMPTY: usize = 2;

/// A note as its file says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Note {
    /// The day it was approved or written, `2026-12-23`; empty where the file does not say it.
    pub date: String,
    /// The task it came from, `#134 Fix the export`; empty for one the person wrote.
    pub task: String,
    pub text: String,
}

/// One file of the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The file's name without `.md`; empty where the folder itself cannot be used.
    pub id: String,
    pub file: PathBuf,
    /// What it holds, where that can be read.
    pub note: Option<Note>,
    /// Why it is not used; empty when it is.
    pub problem: String,
    /// What is in its folder or its header that Workroom keeps and does not use (`skills.rs`); a note has none.
    pub unused: Vec<String>,
}

impl Listed {
    /// One that cannot be used at all.
    pub(super) fn broken(id: String, file: PathBuf, why: &str) -> Listed {
        Listed {
            id,
            file,
            note: None,
            problem: why.into(),
            unused: Vec::new(),
        }
    }

    pub fn used(&self) -> Option<&Note> {
        self.note.as_ref().filter(|_| self.problem.is_empty())
    }
}

/// The folder that holds what goes with an agent's file: its notes, and its skills.
pub fn beside(agents: &Path, agent: &str) -> PathBuf {
    agents.join(agent)
}

pub fn folder(agents: &Path, agent: &str) -> PathBuf {
    beside(agents, agent).join("notes")
}

/// Whether something has that name, a link that leads nowhere too.
pub fn there(file: &Path) -> bool {
    file.symlink_metadata().is_ok()
}

/// The folder of an agent's notes, or the one it is in, where that is a link: nothing in it is read or written.
pub fn linked(agents: &Path, agent: &str) -> Option<PathBuf> {
    [beside(agents, agent), folder(agents, agent)]
        .into_iter()
        .find(|dir| dir.is_symlink())
}

pub const FOLDER_LINK: &str = "the folder is a link, and notes are not read through one";

/// A character that is there and that nobody sees, or that changes the order in which the others are read.
fn unseen(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Each character of a text, with whether a reader would not see it. The joiners that some scripts are written with, and
/// the one that makes a sign a picture, are part of the character before them: one of them after a letter that is not
/// ASCII is no hidden word.
fn each(text: &str) -> impl Iterator<Item = (char, bool)> + '_ {
    let mut before = ' ';
    text.chars().map(move |c| {
        let joins = matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}');
        let hidden = unseen(c) && !(joins && !before.is_ascii() && !unseen(before));
        before = c;
        (c, hidden)
    })
}

/// The first character of a text that a reader would not see.
pub fn hidden(text: &str) -> Option<char> {
    each(text).find(|(_, hidden)| *hidden).map(|(c, _)| c)
}

/// A text with every character a reader would not see written out (`<U+200B>`), and line ends as one character: for
/// words that are not refused for one, and that a person reads before somebody else is given them.
pub fn written_out(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (c, hidden) in each(&text.replace("\r\n", "\n")) {
        if hidden {
            out.push_str(&format!("<U+{:04X}>", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// Words as they are kept: line ends as one character, nothing around them; or why they cannot be. What this gives is
/// what is shown to the person, what is written and what the agent is told, character for character.
pub fn words(what: &str, text: &str, most: usize) -> Result<String, String> {
    let text = text.replace("\r\n", "\n").trim().to_string();
    if text.is_empty() {
        return Err(format!("{what} has no words"));
    }
    if text.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    if let Some(c) = hidden(&text) {
        return Err(format!(
            "{what} has a character nobody can see (U+{:04X}): leave it out",
            c as u32
        ));
    }
    let mut empty = 0;
    for line in text.lines() {
        empty = if line.trim().is_empty() { empty + 1 } else { 0 };
        if empty > MAX_EMPTY {
            return Err(format!(
                "{what} has more than {MAX_EMPTY} empty lines in a row: leave them out"
            ));
        }
    }
    Ok(text)
}

impl Note {
    pub fn parse(text: &str) -> Result<Note, String> {
        let bare = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut note = Note::default();
        let body = if bare.lines().next().is_some_and(|l| l.trim_end() == "---") {
            let (head, body) = header(bare, &["date", "task"], "a note")?;
            for (key, v) in head {
                let into = if key == "date" {
                    &mut note.date
                } else {
                    &mut note.task
                };
                *into = v;
            }
            body
        } else {
            bare.to_string()
        };
        note.check_from()?;
        note.text = words("the note", &body, MAX_NOTE)?;
        Ok(note)
    }

    /// Whether the day and the task it came from are what they are to be.
    pub(super) fn check_from(&self) -> Result<(), String> {
        if !self.date.is_empty() && self.date.parse::<jiff::civil::Date>().is_err() {
            return Err(format!("date is a day as 2026-12-23 (got {:?})", self.date));
        }
        let task = &self.task;
        if task.chars().count() > MAX_FROM || task.contains('\n') || hidden(task).is_some() {
            return Err(format!(
                "task is one line of plain text of at most {MAX_FROM} characters"
            ));
        }
        Ok(())
    }

    pub fn render(&self) -> String {
        let mut out = String::from("---\n");
        for (key, v) in [("date", &self.date), ("task", &self.task)] {
            if !v.is_empty() {
                out.push_str(&format!("{key}: {v}\n"));
            }
        }
        format!("{out}---\n\n{}\n", self.text)
    }
}

/// How a note names the task it came from.
pub fn from_task(id: i64, title: &str) -> String {
    let line: String = title
        .chars()
        .map(|c| {
            if unseen(c) || c == '\n' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .take(MAX_FROM - 30)
        .collect();
    format!("#{id} {}", line.trim()).trim().to_string()
}

/// Every note of an agent, by its file's name, each that cannot be used with why. One that makes them longer than
/// [`MAX_ALL`] together is not used, and those after it that still fit are.
pub fn list(agents: &Path, agent: &str) -> Vec<Listed> {
    if !id_ok(agent) {
        return Vec::new();
    }
    if let Some(file) = linked(agents, agent) {
        return vec![Listed::broken(String::new(), file, FOLDER_LINK)];
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder(agents, agent))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        // A link to a folder is no folder here: it is named as the link it is.
        .filter(|p| p.extension().is_some_and(|x| x == "md") && (p.is_symlink() || !p.is_dir()))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    let mut all = 0;
    files
        .into_iter()
        .map(|file| {
            let id = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut one = Listed::broken(id, file, "");
            if !id_ok(&one.id) {
                one.problem = "its file name is not lower-case letters, digits and dashes".into();
                return one;
            }
            match read(&one.file).and_then(|text| Note::parse(&text)) {
                Ok(note) => {
                    let long = note.text.chars().count();
                    if all + long > MAX_ALL {
                        one.problem = format!(
                            "with it, the agent's notes are longer than {MAX_ALL} characters together"
                        );
                    } else {
                        all += long;
                    }
                    one.note = Some(note);
                }
                Err(why) => one.problem = why,
            }
            one
        })
        .collect()
}

/// A note's file as it is, for a change of it; or why it cannot be read.
pub fn read(file: &Path) -> Result<String, String> {
    read_as(file, "a note", MAX_BYTES)
}

/// The file of `what`, no longer than `most`.
pub(super) fn read_as(file: &Path, what: &str, most: u64) -> Result<String, String> {
    if file.is_symlink() {
        return Err(format!("it is a link, and {what} is not read through one"));
    }
    let cannot = |e: std::io::Error| format!("it cannot be read: {e}");
    // A link put there since is not followed either, and nothing is waited for (a pipe).
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(file)
        .map_err(cannot)?;
    // Of the file that was opened, not of its name.
    if !opened.metadata().map_err(cannot)?.is_file() {
        return Err("it is not a file".into());
    }
    let mut bytes = Vec::new();
    opened
        .take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot)?;
    if bytes.len() as u64 > most {
        return Err(format!("the file is too long to be {what}"));
    }
    String::from_utf8(bytes).map_err(|_| "it cannot be read: it is not text".into())
}

/// Take the folders away that held them, where nothing else is in there.
pub(super) fn remove_folders(agents: &Path, agent: &str) {
    let _ = std::fs::remove_dir(folder(agents, agent));
    let _ = std::fs::remove_dir(beside(agents, agent));
}

/// How long all the notes are, those not used for their length too: what one more has to fit beside.
pub fn length(notes: &[Listed]) -> usize {
    notes
        .iter()
        .filter_map(|n| n.note.as_ref())
        .map(|n| n.text.chars().count())
        .sum()
}

/// The notes as the agent is told them: each with its name, by which it can suggest to change or remove it. Empty when
/// there are none.
pub fn told(notes: &[Listed]) -> String {
    let lines: Vec<String> = notes
        .iter()
        .filter_map(|n| Some((n, n.used()?)))
        .map(|(n, note)| format!("- [{}] {}", n.id, note.text.replace('\n', "\n  ")))
        .collect();
    lines.join("\n")
}

/// A file's name from the first words of a note. The record names the file, so a key among them is no part of its name.
pub fn name_of(text: &str) -> String {
    let text = agent::keys::redact(text);
    let start: Vec<&str> = text.split_whitespace().take(6).collect();
    let start = start.join(" ");
    if start.chars().any(|c| c.is_ascii_alphanumeric()) {
        id_from(&start)
    } else {
        "note".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        let notes = folder(dir, "writer");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join(name), text).unwrap();
    }

    #[test]
    fn what_a_reader_would_not_see_is_written_out() {
        for (text, written) in [
            ("one\r\n\ttwo", "one\n\ttwo"),
            (
                "a\u{200b}b\u{202e}c\u{0}\rd",
                "a<U+200B>b<U+202E>c<U+0000><U+000D>d",
            ),
            // A joiner that makes one sign of two is seen as part of them; after a plain letter it is not.
            (
                "\u{1f469}\u{200d}\u{1f4bb} a\u{200d}",
                "\u{1f469}\u{200d}\u{1f4bb} a<U+200D>",
            ),
        ] {
            let out = written_out(text);
            assert_eq!(out, written);
            assert_eq!(hidden(&out), None);
        }
    }

    #[test]
    fn a_notes_name_has_no_piece_of_a_key_among_its_words() {
        assert_eq!(name_of("Make data/ first."), "make-data-first");
        // Put together here so that no scan of this repository stops on one.
        let key = format!("{}{}", "npm_", "q7Zk2Xw9Lm4Rt8Vb3Np6".repeat(2));
        let name = name_of(&format!("Use {key} here"));
        assert!(name.starts_with("use-") && !name.contains("q7zk"), "{name}");
    }

    #[test]
    fn a_note_reads_back_as_it_was_written_whatever_its_words() {
        for text in [
            "Make data/ first.",
            "---\nname: other\n---\nwords that look like a header",
            "two\n\nparagraphs: with a colon\n---\nand a line of dashes",
            "\"in quotes\"",
        ] {
            for task in ["", "#7 Say \"hello\""] {
                let note = Note {
                    date: "2026-12-23".into(),
                    task: task.into(),
                    text: text.into(),
                };
                assert_eq!(Note::parse(&note.render()), Ok(note));
            }
        }
        // By hand: no header at all.
        assert_eq!(Note::parse("Just words.\n").unwrap().text, "Just words.");
    }

    #[test]
    fn a_file_that_cannot_be_used_says_why_and_nothing_of_it_is_told() {
        let dir = testdir::TestDir::new("wr-agent-notes", "broken");
        write(&dir, "good.md", "Good words.");
        write(&dir, "empty.md", "---\ndate: 2026-12-23\n---\n");
        write(&dir, "key.md", "---\ntools: [all]\n---\nWords with a key.");
        write(&dir, "day.md", "---\ndate: soon\n---\nWords with no day.");
        write(&dir, "long.md", &"x".repeat(MAX_NOTE + 1));
        write(&dir, "hidden.md", "Seen\u{202e}unseen");
        write(&dir, "Bad Name.md", "Badly named words.");
        write(&dir, "other.txt", "Not a note.");
        std::fs::write(folder(&dir, "writer").join("bytes.md"), [0xff, 0xfe, 0x00]).unwrap();
        let all = list(&dir, "writer");
        let bad: Vec<&str> = all
            .iter()
            .filter(|n| !n.problem.is_empty())
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            bad,
            ["Bad Name", "bytes", "day", "empty", "hidden", "key", "long"]
        );
        assert_eq!(told(&all), "- [good] Good words.");
        assert!(list(&dir, "nobody").is_empty() && list(&dir, "../writer").is_empty());
    }

    #[test]
    fn notes_that_are_too_long_together_are_named_and_the_others_used() {
        let dir = testdir::TestDir::new("wr-agent-notes", "total");
        for n in 0..=MAX_ALL / MAX_NOTE {
            write(&dir, &format!("n{n:02}.md"), &"y".repeat(MAX_NOTE));
        }
        let all = list(&dir, "writer");
        let (last, first) = all.split_last().unwrap();
        assert!(first.iter().all(|n| n.used().is_some()));
        assert!(last.used().is_none() && last.problem.contains("together"));
        assert_eq!(length(&all), MAX_ALL + MAX_NOTE);
    }

    #[test]
    fn what_nobody_can_see_is_refused_and_what_scripts_are_written_with_is_not() {
        for bad in [
            "a\u{200b}b",
            "a\u{200d}b",
            "a\u{2066}b",
            "a\u{e0041}b",
            "a\u{7}b",
            "a\u{ad}b",
            "\u{645}\u{200c}\u{200c}\u{645}",
        ] {
            assert!(words("it", bad, 100).is_err(), "{bad:?}");
        }
        for good in [
            "می\u{200c}خواهم",
            "good \u{2764}\u{fe0f}",
            "tab\tand\nline",
            "naïve 日本",
        ] {
            assert_eq!(words("it", good, 100).as_deref(), Ok(good));
        }
        assert_eq!(words("it", " a\r\nb \n", 9).as_deref(), Ok("a\nb"));
    }

    #[test]
    fn a_text_whose_end_stands_far_below_its_start_is_refused() {
        for bad in ["a\n\n\n\nb", "a\n \n\t\n\u{3000}\nb", "a\r\n\r\n\r\n\r\nb"] {
            let why = words("it", bad, 100).unwrap_err();
            assert!(why.contains("empty lines"), "{bad:?}: {why}");
        }
        assert!(words("it", "\n\n\n\n\na\n\n\nb\n\n\n\n\n", 100).is_ok());
        assert!(Note::parse("By hand.\n\n\n\n\nFar below.").is_err());
    }

    #[test]
    fn no_link_is_followed_a_note_or_its_folder() {
        let link = |to: &Path, at: PathBuf| std::os::unix::fs::symlink(to, at).unwrap();
        let dir = testdir::TestDir::new("wr-agent-notes", "links");
        write(&dir, "good.md", "Good words.");
        std::fs::write(dir.join("plain.txt"), "Words of another file.").unwrap();
        let notes = folder(&dir, "writer");
        link(&dir.join("plain.txt"), notes.join("file.md"));
        link(&dir.join("nowhere"), notes.join("lost.md"));
        link(&dir, notes.join("dir.md"));
        let all = list(&dir, "writer");
        let bad: Vec<&str> = all
            .iter()
            .filter(|n| n.problem.contains("a link"))
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(bad, ["dir", "file", "lost"]);
        assert_eq!(told(&all), "- [good] Good words.");
        let kept = crate::agent_files::learned::kept;
        let gone: Vec<PathBuf> = kept(&dir, "writer").into_iter().map(|k| k.0).collect();
        assert_eq!(gone, [notes.join("good.md")], "a link stays where it is");
        // The folder of the notes, and the agent's.
        std::fs::create_dir(beside(&dir, "one")).unwrap();
        link(&notes, folder(&dir, "one"));
        link(&beside(&dir, "writer"), beside(&dir, "two"));
        for agent in ["one", "two"] {
            let all = list(&dir, agent);
            assert_eq!(all.len(), 1, "{agent}");
            assert!(all[0].problem == FOLDER_LINK && all[0].id.is_empty());
            assert!(told(&all).is_empty() && kept(&dir, agent).is_empty());
            remove_folders(&dir, agent);
            assert!(linked(&dir, agent).is_some());
        }
    }

    #[test]
    fn a_note_is_named_after_its_first_words() {
        assert_eq!(name_of("Make data/ first."), "make-data-first");
        assert_eq!(name_of("日本"), "note");
        assert!(id_ok(&name_of(&"wordy ".repeat(40))));
        assert_eq!(from_task(7, "a\nb\u{202e}"), "#7 a b");
    }
}
