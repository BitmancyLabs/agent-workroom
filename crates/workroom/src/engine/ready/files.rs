//! Area: Checks.
//!
//! The list of the files that a kept build was made from ([`Files`]): what is noted of each, how that is written beside the
//! build and read again, and the times and hashes it is made of. What follows from it is said in `settle.rs`.
//!
//! **A task without a ready-made build.** Its runs go on from each other too, at the place of its own copy (`Files::apart`).
//! They are given their files' times by the same list, since a file that the agent put back, or wrote while a run went, may
//! be older than what was built from another content of it.

use std::time::SystemTime;

use super::*;

/// A time as the file system has it: seconds and nanoseconds.
pub(super) type Time = (i64, u32);

/// The time a listed file had in the folder it was copied from, when that is another folder than the one it is compared
/// with next: no time there says anything of it.
pub(super) const ANOTHER: Time = (i64::MIN, 0);
/// The hash of a file that the build itself wrote anew: what was built may be from that content, which no commit has.
pub(super) const REWRITTEN: &str = "!";
/// What the first line of a list says of the build besides its end ([`Files`]).
const READY: &str = " ready";
const APART: &str = " apart";
const BEGAN: &str = " began ";
/// In place of a hash: a file in a folder that git leaves out in the agent's copy, known by its time and size alone.
pub(super) const OWN: &str = "own";

/// A file (or folder) as a run was given it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) size: u64,
    /// May its owner run it? A change of that changes no time of the file.
    pub(super) runs: bool,
    /// The time it had in the folder the work was copied from.
    pub(super) was: Time,
    /// The time the run was given.
    pub(super) given: Time,
    /// The SHA-256 of its content (of a folder's names), or `-` when it was not read.
    pub(super) sha: String,
}

/// A link's, by the text of where it leads.
pub(super) fn link_hash(at: &Path) -> std::io::Result<String> {
    let text = std::fs::read_link(at)?;
    Ok(ledger::hex::sha256_hex(text.as_os_str().as_encoded_bytes()))
}

/// What the runs that made a kept build were given: each file by its path, a folder with a `/` at its end.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Files {
    /// When the last of those runs had ended; none while one goes, or when it was cut off.
    pub(super) ended: Option<Time>,
    /// Did a task's build begin as a ready-made one? Until the task builds from nothing there may be things in it that
    /// were built from what only the base branch has.
    pub(super) ready: bool,
    /// Was it made at the place of the task's own copy, as every build of a task that had no ready-made one?
    pub(super) apart: bool,
    /// From when on a time before `ended` is one that the file was written at, and so says what came before what: the work
    /// was copied for the last run from then on. None in a build that began as a ready-made one, where nobody asks.
    pub(super) began: Option<Time>,
    pub(super) files: BTreeMap<String, Seen>,
}

impl Files {
    /// Those of a task's build that began as no ready-made one, and of which nobody noted what it was made from: every file
    /// is new to it, in the order of their times. `ended` as there: none where there is no build.
    pub(super) fn unknown(ended: Option<Time>) -> Files {
        Files {
            ended,
            apart: true,
            began: ended.and(Some(ANOTHER)),
            ..Files::default()
        }
    }

    /// A line for each. No name holds a line break: a file with one goes into no sandbox.
    pub(super) fn text(&self) -> String {
        use std::fmt::Write;
        let at = |t: Time| format!("{}.{:09}", t.0, t.1);
        let ended = self.ended.map_or("-".into(), at);
        let word = |it: bool, word: &'static str| if it { word } else { "" };
        let (ready, apart) = (word(self.ready, READY), word(self.apart, APART));
        let began = self
            .began
            .map_or(String::new(), |t| format!("{BEGAN}{}", at(t)));
        let mut out = format!("{ended}{ready}{apart}{began}\n");
        for (path, f) in &self.files {
            let _ = writeln!(
                out,
                "{} {} {} {} {} {path}",
                f.size,
                if f.runs { 'x' } else { '-' },
                at(f.was),
                at(f.given),
                f.sha
            );
        }
        out
    }

    pub(super) fn read(text: &str) -> Option<Files> {
        let at = |t: &str| -> Option<Time> {
            let (s, n) = t.split_once('.')?;
            Some((s.parse().ok()?, n.parse().ok()?))
        };
        let mut lines = text.lines();
        let first = lines.next()?;
        let (first, began) = match first.split_once(BEGAN) {
            Some((first, t)) => (first, Some(at(t)?)),
            None => (first, None),
        };
        let apart = first.strip_suffix(APART);
        let first = apart.unwrap_or(first);
        let ready = first.strip_suffix(READY);
        let ended = match ready.unwrap_or(first) {
            "-" => None,
            t => Some(at(t)?),
        };
        let mut files = BTreeMap::new();
        for line in lines {
            let mut parts = line.splitn(6, ' ');
            let seen = Seen {
                size: parts.next()?.parse().ok()?,
                runs: parts.next()? == "x",
                was: at(parts.next()?)?,
                given: at(parts.next()?)?,
                sha: parts.next()?.to_string(),
            };
            files.insert(parts.next()?.to_string(), seen);
        }
        Some(Files {
            ended,
            ready: ready.is_some(),
            apart: apart.is_some(),
            began,
            files,
        })
    }
}

/// Where the list of the files of the build kept in `keep` is: beside it.
pub(in crate::engine) fn list_of(keep: &Path) -> PathBuf {
    let mut name = keep.file_name().unwrap_or_default().to_os_string();
    name.push(".files");
    keep.with_file_name(name)
}

pub(super) fn clock() -> Time {
    let d = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() as i64, d.subsec_nanos())
}

pub(super) fn time_of(meta: &std::fs::Metadata) -> Time {
    (meta.mtime(), meta.mtime_nsec() as u32)
}

pub(super) fn set_time(at: &Path, time: Time) -> std::io::Result<()> {
    fence::sys::set_mtime(std::fs::File::open(at)?, time)
}

/// The time right after another.
pub(super) fn next((secs, nanos): Time) -> Time {
    if nanos >= 999_999_999 {
        (secs + 1, 0)
    } else {
        (secs, nanos + 1)
    }
}

pub(super) fn hash_of(at: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let (mut file, mut part) = (std::fs::File::open(at)?, vec![0; 1 << 16]);
    loop {
        match file.read(&mut part)? {
            0 => break,
            n => hasher.update(&part[..n]),
        }
    }
    Ok(ledger::hex::hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::super::settle::tests::Folder;
    use super::*;

    #[test]
    fn a_list_reads_back_as_it_was_written() {
        let f = Folder::new("list");
        f.put("two words", "x", (10, 5));
        f.mode("two words", 0o755);
        f.link("a link", "two words");
        let mut files = f.built((12, 34));
        assert_eq!(Files::read(&files.text()), Some(files.clone()));
        files.ended = None;
        for (ready, apart, began) in [
            (true, true, None),
            (false, true, Some((5, 6))),
            (false, false, Some(ANOTHER)),
        ] {
            (files.ready, files.apart, files.began) = (ready, apart, began);
            assert_eq!(Files::read(&files.text()), Some(files.clone()));
        }
        assert_eq!(Files::read(""), None);
        assert_eq!(Files::read("-\n3 1.0 nonsense"), None);
    }
}
