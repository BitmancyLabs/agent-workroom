//! The zip file an office file is: its parts by name, each unzipped only when asked for and only so far.

use std::cell::Cell;

use super::Unread;

/// The most one part may unzip to, and all that is asked of one file together.
const PART: usize = 32 << 20;
const ALL: usize = 96 << 20;

/// How a file that is no zip but a "compound file" begins: one locked with a password, and one from before 2007.
const COMPOUND: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

struct Entry<'a> {
    name: &'a str,
    flags: usize,
    method: usize,
    packed: usize,
    size: usize,
    local: usize,
}

/// An office file's parts. Read are the kinds of zip office programs write: stored or deflated parts, no zip64.
pub struct Package<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry<'a>>,
    left: Cell<usize>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]) as usize)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, Unread> {
        if bytes.starts_with(COMPOUND) {
            return Err(Unread::Locked);
        }
        Ok(Package {
            bytes,
            entries: Self::entries(bytes).ok_or(Unread::Damaged)?,
            left: Cell::new(ALL),
        })
    }

    fn entries(zip: &'a [u8]) -> Option<Vec<Entry<'a>>> {
        // The list of parts is named at the end: within the last 64 KB and its 22 bytes.
        let from = zip.len().saturating_sub(22 + 65535);
        let end = (from..=zip.len().checked_sub(22)?)
            .rev()
            .find(|&i| u32_at(zip, i) == Some(0x0605_4b50))?;
        let mut at = u32_at(zip, end + 16)?;
        let mut out = Vec::new();
        for _ in 0..u16_at(zip, end + 10)? {
            if u32_at(zip, at)? != 0x0201_4b50 {
                return None;
            }
            let short = |by: usize| u16_at(zip, at + by);
            let long = |by: usize| u32_at(zip, at + by);
            let (name, extra, comment) = (short(28)?, short(30)?, short(32)?);
            let entry = Entry {
                name: std::str::from_utf8(zip.get(at + 46..at + 46 + name)?).unwrap_or(""),
                flags: short(8)?,
                method: short(10)?,
                packed: long(20)?,
                size: long(24)?,
                local: long(42)?,
            };
            out.push(entry);
            at += 46 + name + extra + comment;
        }
        Some(out)
    }

    /// The names of its parts.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.entries.iter().map(|e| e.name)
    }

    /// One part as text: office programs write UTF-8.
    pub(crate) fn part(&self, name: &str) -> Result<String, Unread> {
        let entry = self.entries.iter().find(|e| e.name == name);
        let entry = entry.ok_or(Unread::Damaged)?;
        // Encrypted.
        if entry.flags & 1 != 0 {
            return Err(Unread::Locked);
        }
        let most = PART.min(self.left.get());
        if entry.size > most {
            return Err(Unread::TooLarge);
        }
        let data = self.packed(entry).ok_or(Unread::Damaged)?;
        // `size` is what the file says of itself: the limit holds whatever it says.
        let raw = match entry.method {
            0 if data.len() > most => return Err(Unread::TooLarge),
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, most).map_err(|e| {
                self.left
                    .set(self.left.get() - e.output.len().min(self.left.get()));
                match e.status {
                    miniz_oxide::inflate::TINFLStatus::HasMoreOutput => Unread::TooLarge,
                    _ => Unread::Damaged,
                }
            })?,
            _ => return Err(Unread::Damaged),
        };
        self.left.set(self.left.get().saturating_sub(raw.len()));
        String::from_utf8(raw).map_err(|_| Unread::Damaged)
    }

    fn packed(&self, entry: &Entry) -> Option<&'a [u8]> {
        let at = entry.local;
        if u32_at(self.bytes, at)? != 0x0403_4b50 {
            return None;
        }
        let start = at + 30 + u16_at(self.bytes, at + 26)? + u16_at(self.bytes, at + 28)?;
        self.bytes.get(start..start.checked_add(entry.packed)?)
    }
}
