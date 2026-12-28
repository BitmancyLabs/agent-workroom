//! How much room a folder's disk has, and how little of it is too little: what `workroom doctor`, the health answer, the
//! backups and the engine all go by.

use std::path::Path;

use crate::test_hooks::number;

/// Below this much free space in the data folder, a task's copy may not fit.
pub(crate) const LOW_SPACE: u64 = 2 << 30;

pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    disk_of(dir).map(|s| s.f_bavail.saturating_mul(s.f_frsize))
}

/// How big the disk is that `dir` is on.
pub(crate) fn disk_bytes(dir: &Path) -> Option<u64> {
    disk_of(dir).map(|s| s.f_blocks.saturating_mul(s.f_frsize))
}

/// The bytes free on the disk of Workroom's data; none when that cannot be read. A flow check can say how much it is
/// (`WORKROOM_TEST_FREE_BYTES`, `test_hooks.rs`).
pub(crate) fn free_now(home: &Path) -> Option<u64> {
    number(test_hook!("WORKROOM_TEST_FREE_BYTES")).or_else(|| free_bytes(home))
}

/// Is the disk of Workroom's data short of room for keeping a folder of so many bytes while the next build writes it
/// again? One whose free space cannot be read counts as short.
pub(crate) fn disk_short(home: &Path, bytes: u64) -> bool {
    free_now(home).is_none_or(|free| free < LOW_SPACE.saturating_add(bytes))
}

/// Can files in the folder `dir` share their blocks (Btrfs, XFS and the like), so that a copy of one there takes no room?
pub(crate) fn shares_blocks(dir: &Path) -> bool {
    let (from, to) = (dir.join(".workroom-from"), dir.join(".workroom-to"));
    let shares = || {
        std::fs::write(&from, [0; 4096]).ok()?;
        let to = std::fs::File::create_new(&to).ok()?;
        fence::sys::clone_file(&to, &std::fs::File::open(&from).ok()?).ok()
    };
    let found = shares().is_some();
    let _ = std::fs::remove_file(&from);
    let _ = std::fs::remove_file(&to);
    found
}

fn disk_of(dir: &Path) -> Option<rustix::fs::StatVfs> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    rustix::fs::statvfs(at).ok()
}
