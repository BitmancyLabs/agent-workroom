//! How much an agent can work with: the most a sandbox's copy may hold, and how a size is said to a person. Used where a
//! folder is looked at before it is added (`first_project.rs`), and where a task's copy has grown too big
//! (`engine/big_copy.rs`), so both say the same. It follows the project and the disk, and the person can change it
//! (`machine.copy_size`, [`Room`]).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use agent::entry;
use fence::copy::Limits;

use crate::test_hooks::number;

const GB: u64 = 1 << 30;
/// The most files and folders of a copy, and the most bytes of their names, which are held in memory while it is made:
/// more than any project a person works in has, and an end for a program that makes files without end.
pub const MOST_FILES: u64 = 2_000_000;
const MOST_NAMES: u64 = 512 << 20;

/// How much a project's own files take: those of one commit.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub bytes: u64,
    pub entries: u64,
    pub names: u64,
}

impl Own {
    /// What `commit` holds in the repository or worktree at `dir`; none when that cannot be read. A commit never changes,
    /// so each is counted once. Git runs in `dir`, so never ask of a folder an agent can write git's own files in.
    pub fn of(dir: &Path, commit: &str) -> Option<Own> {
        static KNOWN: Mutex<Option<HashMap<String, Own>>> = Mutex::new(None);
        const KEPT: usize = 256;
        let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(own) = known().as_ref().and_then(|k| k.get(commit)) {
            return Some(*own);
        }
        let (bytes, entries, names) = worktree::committed_whole(dir, commit).ok()?;
        let own = Own {
            bytes,
            entries,
            names,
        };
        let mut all = known();
        let all = all.get_or_insert_default();
        if all.len() >= KEPT {
            all.clear();
        }
        all.insert(commit.to_string(), own);
        Some(own)
    }

    /// The same of what is checked out at `dir`.
    pub fn at(dir: &Path) -> Option<Own> {
        Own::of(dir, &worktree::head(dir).ok()?)
    }
}

/// The room a copy has beside the project's own files, for what is built there. `WORKROOM_TEST_COPY_BESIDE_BYTES`
/// (`test_hooks.rs`) makes the bytes fewer for a flow check.
pub fn beside() -> Limits {
    let limits = Limits::default();
    Limits {
        max_bytes: number(test_hook!("WORKROOM_TEST_COPY_BESIDE_BYTES"))
            .unwrap_or(limits.max_bytes),
        ..limits
    }
}

/// What a person's settings and the disk of Workroom's data say of the size of a copy.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// `machine.copy_size` in GB: 0 for no limit, none when nothing sets it.
    pub set: Option<u64>,
    /// How big the disk is, in bytes.
    pub disk: Option<u64>,
}

impl Room {
    /// The most bytes of any copy. With nothing set a tenth of the disk, and 4 GB at least: a task needs its copy, its
    /// sandbox's and its check's, and there are more tasks than one.
    fn most_bytes(&self) -> u64 {
        match self.set {
            Some(0) => u64::MAX,
            Some(gb) => gb.saturating_mul(GB),
            None => self.disk.map_or(0, |d| d / 10).max(4 * GB),
        }
    }

    /// The limits of a copy of a project whose own files are `own`. With nothing set they are the project's own size and
    /// room for what is built beside it, 4 GB, 200,000 files and 64 MB of names (`fence::copy::Limits`), so that old
    /// builds are cleared before each copy carries them. With a size set, that is the limit. Where the project's size is
    /// not known it is as big as any may be, so that nothing is cleared for a size nobody read.
    ///
    /// A flow check can say the bytes, so that it need not fill a disk to pass them: `WORKROOM_TEST_COPY_BYTES`
    /// (`test_hooks.rs`).
    pub fn limits(&self, own: Option<Own>) -> Limits {
        let beside = beside();
        let most = self.most_bytes();
        let own = own.unwrap_or(Own {
            bytes: most,
            entries: MOST_FILES,
            names: MOST_NAMES,
        });
        let max_bytes = match self.set {
            Some(_) => most,
            None => own.bytes.saturating_add(beside.max_bytes).min(most),
        };
        // As many times the files and names as there is room for bytes.
        let times = (max_bytes.saturating_sub(own.bytes) / beside.max_bytes).max(1);
        let with = |own: u64, beside: u64, most: u64| {
            own.saturating_add(beside.saturating_mul(times)).min(most)
        };
        Limits {
            max_bytes: number(test_hook!("WORKROOM_TEST_COPY_BYTES")).unwrap_or(max_bytes),
            max_files: with(own.entries, beside.max_files, MOST_FILES),
            max_name_bytes: with(own.names, beside.max_name_bytes, MOST_NAMES),
            link_roots: entry::LINK_ROOTS,
        }
    }

    /// The most a project's own files may be for a task to start in it.
    pub fn most(&self) -> crate::folders::Most {
        let bytes = number(test_hook!("WORKROOM_TEST_COPY_BYTES")).unwrap_or(self.most_bytes());
        crate::folders::Most {
            bytes,
            entries: MOST_FILES,
        }
    }
}

/// Where a person lets agents work with more, for the words that say a folder is too big.
pub const MORE_IN_SETTINGS: &str = "“Size of a folder an agent can work in” in Settings";

/// The most a copy may hold, in words: its size, when that has a limit, and its files.
pub fn most_words(limits: &Limits) -> String {
    let files = format!("{} files", count_words(limits.max_files));
    if limits.max_bytes == u64::MAX {
        files
    } else {
        format!("{} and {files}", bytes_words(limits.max_bytes))
    }
}

/// What the sandbox says of a copy over its limits (`fence::copy::Limits`), in or out.
pub fn too_big(why: &str) -> bool {
    [
        "more bytes than this copy may carry",
        "entries in the host folder",
        "entries in the work copy",
        "more entries than the copy may still take",
        "bytes of path text in the",
    ]
    .iter()
    .any(|words| why.contains(words))
}

pub fn bytes_words(bytes: u64) -> String {
    const MB: f64 = (1 << 20) as f64;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        let gb = format!("{:.1}", mb / 1024.0);
        format!("{} GB", gb.trim_end_matches(".0"))
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// A number with a comma between its thousands: 200,000.
pub fn count_words(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", count_words(n / 1000), n % 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Own = Own {
        bytes: 30 * GB,
        entries: 700_000,
        names: 100 << 20,
    };

    #[test]
    fn a_big_project_has_room_for_its_own_files_and_for_builds() {
        let room = Room {
            set: None,
            disk: Some(1000 * GB),
        };
        let small = room.limits(Some(Own::default()));
        let before = Limits::default();
        assert_eq!(
            (small.max_bytes, small.max_files, small.max_name_bytes),
            (before.max_bytes, before.max_files, before.max_name_bytes)
        );
        let big = room.limits(Some(OWN));
        assert_eq!(big.max_bytes, 34 * GB);
        assert_eq!(big.max_files, 900_000);
        assert_eq!(big.max_name_bytes, 164 << 20);
    }

    #[test]
    fn no_disk_makes_it_less_than_it_was_and_a_small_one_holds_a_big_project_back() {
        let before = Limits::default();
        for disk in [None, Some(0), Some(20 * GB), Some(64 * GB), Some(4000 * GB)] {
            for own in [Some(Own::default()), Some(OWN), None] {
                let l = Room { set: None, disk }.limits(own);
                assert!(l.max_bytes >= before.max_bytes, "{disk:?}");
                assert!(l.max_files >= before.max_files, "{disk:?}");
                assert!(l.max_name_bytes >= before.max_name_bytes, "{disk:?}");
            }
        }
        let room = Room {
            set: None,
            disk: Some(100 * GB),
        };
        assert_eq!(room.limits(Some(OWN)).max_bytes, 10 * GB);
        assert_eq!(room.most().bytes, 10 * GB);
    }

    #[test]
    fn the_person_says_how_much_or_that_there_is_no_limit() {
        let set = |gb| Room {
            set: Some(gb),
            disk: Some(100 * GB),
        };
        let fifty = set(50).limits(Some(Own::default()));
        assert_eq!(fifty.max_bytes, 50 * GB);
        assert_eq!(fifty.max_files, 2_000_000);
        assert_eq!(set(50).limits(Some(OWN)).max_bytes, 50 * GB);
        assert_eq!(set(2).limits(Some(OWN)).max_bytes, 2 * GB);
        let none = set(0).limits(Some(OWN));
        assert_eq!((none.max_bytes, none.max_files), (u64::MAX, MOST_FILES));
        assert_eq!(most_words(&none), "2,000,000 files");
        assert_eq!(
            most_words(&set(2).limits(Some(OWN))),
            "2 GB and 900,000 files"
        );
    }
}
