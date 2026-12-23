//! Reads the two kinds of office file: what a Word document says ([`word`]) and what an Excel workbook holds
//! ([`excel`]), for a person who looks at a file on the page and for an agent that is to work from it.
//!
//! The files come from anybody. So only the text is read: no macro or formula runs, nothing a file names is fetched, and
//! no part of it is written anywhere. All of it is bounded, however small a file is that says very much: what its parts
//! unzip to ([`zip`]), how deep things stand in one another, and the text it is read as.

pub mod excel;
mod formats;
#[cfg(test)]
pub(crate) mod tests;
pub mod word;
mod xml;
pub mod zip;

/// Why a file with an office file's name is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Locked with a password, or in the format from before 2007: both are the same kind of file from outside.
    Locked,
    /// Its text unzips to more than is read.
    TooLarge,
    /// Not such a file, or a damaged one.
    Damaged,
}

impl Unread {
    /// Said to a person or an agent, after "it cannot be read:".
    pub fn why(self) -> &'static str {
        match self {
            Unread::Locked => {
                "it is locked with a password, or kept in the format from before 2007"
            }
            Unread::TooLarge => "it unzips to more than is read here",
            Unread::Damaged => "it is damaged, or not the kind of file its name says",
        }
    }
}

/// Text that is taken only so far: `add` puts in what still fits and says whether all of it did.
pub(crate) struct Room(pub usize);

impl Room {
    fn add(&mut self, to: &mut String, text: &str) -> bool {
        let part = clip(text, self.0);
        to.push_str(part);
        self.0 -= part.len();
        part.len() == text.len()
    }
}

/// The start of a text, at most `most` bytes and never the middle of a character.
pub fn clip(s: &str, most: usize) -> &str {
    let mut end = most.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
