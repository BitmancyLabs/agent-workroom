//! What a named agent learned, of two kinds: notes (`notes.rs`), which it is told in full at every start, and skills
//! (`skills.rs`), of which it is told what each is for, and opens the one it needs.
//!
//! Both are files in a folder beside the agent's own, both are words the person approved, and both are suggested, changed
//! and undone by the same code (`engine/suggestions.rs`, `engine/agent_notes.rs`). What differs between them for that
//! code is here: where a file is, how it is read and written, and how long it may be.

use std::path::{Path, PathBuf};

use super::notes::{self, Listed, Note};
use super::skills;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Note,
    Skill,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Note => "note",
            Kind::Skill => "skill",
        }
    }

    /// By its [`word`](Kind::word). A row from before there were skills has none: it is of a note.
    pub fn of(word: &str) -> Kind {
        match word {
            "skill" => Kind::Skill,
            _ => Kind::Note,
        }
    }

    /// Several of them, as an address and an answer of the API name them.
    pub fn many(self) -> &'static str {
        match self {
            Kind::Note => "notes",
            Kind::Skill => "skills",
        }
    }
}

/// All that one agent learned, as its files are now.
#[derive(Debug, Default)]
pub struct Learned {
    pub notes: Vec<Listed>,
    pub skills: Vec<Listed>,
}

impl Learned {
    pub fn read(agents: &Path, agent: &str) -> Learned {
        Learned {
            notes: notes::list(agents, agent),
            skills: skills::list(agents, agent),
        }
    }

    pub fn of(&self, kind: Kind) -> &[Listed] {
        match kind {
            Kind::Note => &self.notes,
            Kind::Skill => &self.skills,
        }
    }

    pub fn into_of(self, kind: Kind) -> Vec<Listed> {
        match kind {
            Kind::Note => self.notes,
            Kind::Skill => self.skills,
        }
    }

    /// What of it goes with the agent ([`super::NamedAgent`]).
    pub fn give(&self, a: &mut super::NamedAgent) {
        a.learned = notes::told(&self.notes);
        a.skills = skills::used(&self.skills);
    }
}

/// The folder a file of this kind is in, and the file's name without `.md`.
pub fn place(kind: Kind, agents: &Path, agent: &str, id: &str) -> (PathBuf, String) {
    match kind {
        Kind::Note => (notes::folder(agents, agent), id.into()),
        Kind::Skill => (skills::place(agents, agent, id), "SKILL".into()),
    }
}

pub fn file(kind: Kind, agents: &Path, agent: &str, id: &str) -> PathBuf {
    let (dir, name) = place(kind, agents, agent, id);
    dir.join(format!("{name}.md"))
}

/// A folder on the way to that file which is a link, so that nothing is read or written there.
pub fn linked(kind: Kind, agents: &Path, agent: &str, id: &str) -> Option<PathBuf> {
    match kind {
        Kind::Note => notes::linked(agents, agent),
        Kind::Skill => skills::linked(agents, agent, id),
    }
}

pub fn read(kind: Kind, file: &Path) -> Result<String, String> {
    match kind {
        Kind::Note => notes::read(file),
        Kind::Skill => skills::read(file),
    }
}

/// What a file's text says.
pub fn parse(kind: Kind, id: &str, text: &str) -> Result<Note, String> {
    match kind {
        Kind::Note => Note::parse(text),
        Kind::Skill => skills::parse(id, text).map(|(note, _)| note),
    }
}

/// The text of a file that says `note`, in place of the file `was` (none: a new one).
pub fn render(kind: Kind, id: &str, note: &Note, was: Option<&str>) -> Result<String, String> {
    match kind {
        Kind::Note => Ok(note.render()),
        Kind::Skill => skills::render(id, note, was),
    }
}

/// The person's words, as they are kept; or why they cannot be.
pub fn words(kind: Kind, text: &str) -> Result<String, String> {
    match kind {
        Kind::Note => notes::words("the note", text, notes::MAX_NOTE),
        Kind::Skill => skills::words(text),
    }
}

/// What an agent with these is told of them at the start of a task.
pub fn told(kind: Kind, all: &[Listed]) -> String {
    match kind {
        Kind::Note => notes::told(all),
        Kind::Skill => skills::told(&skills::used(all)),
    }
}

/// `all` as they would be with the words `text` under the name `id`, or without that one (no text). No file is touched:
/// this is for looking at what would be.
pub fn as_if(all: &[Listed], id: &str, text: Option<&str>) -> Vec<Listed> {
    let mut out: Vec<Listed> = all.iter().filter(|n| n.id != id).cloned().collect();
    if let Some(text) = text {
        out.push(Listed {
            id: id.into(),
            file: PathBuf::new(),
            note: Some(Note {
                text: text.into(),
                ..Note::default()
            }),
            problem: String::new(),
            unused: Vec::new(),
        });
        // As the folder lists them.
        out.sort_by(|a, b| a.id.cmp(&b.id));
    }
    out
}

/// Whether `text` fits among `all`, in place of the one named `instead` (none of that name: beside them all).
pub fn fits(kind: Kind, all: &[Listed], text: &str, instead: &str) -> Result<(), String> {
    let old = all.iter().find(|n| n.id == instead);
    match kind {
        Kind::Note => {
            let gone = old
                .and_then(|n| n.note.as_ref())
                .map_or(0, |n| n.text.chars().count());
            let long = notes::length(all) - gone + text.chars().count();
            if long > notes::MAX_ALL {
                return Err(format!(
                    "the agent's notes would be {long} characters together, and {} is the most: change or remove an old one",
                    notes::MAX_ALL
                ));
            }
        }
        Kind::Skill if old.is_none() && all.len() >= skills::MAX_SKILLS => {
            return Err(format!(
                "the agent has {} skills, and {} is the most: change or remove an old one",
                all.len(),
                skills::MAX_SKILLS
            ));
        }
        Kind::Skill => {}
    }
    Ok(())
}

/// The files that go with an agent when it is removed, each with its text: also those that are not used. One that is no
/// text is none of them, and stays, and so does any other file beside them.
pub fn kept(agents: &Path, agent: &str) -> Vec<(PathBuf, String)> {
    let all = Learned::read(agents, agent);
    [Kind::Note, Kind::Skill]
        .into_iter()
        .flat_map(|kind| {
            all.of(kind)
                .iter()
                .filter_map(move |n| read(kind, &n.file).ok().map(|text| (n.file.clone(), text)))
        })
        .collect()
}

/// Take the folders away that held them, where nothing else is in there.
pub fn remove_folders(agents: &Path, agent: &str) {
    skills::remove_folders(agents, agent);
    notes::remove_folders(agents, agent);
}
