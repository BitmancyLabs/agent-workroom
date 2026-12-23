//! How much room a folder's disk has, and how little of it is too little: what `workroom doctor`, the health answer, the
//! backups and the engine all go by.

use std::path::Path;

/// Below this much free space in the data folder, a task's copy may not fit.
pub(crate) const LOW_SPACE: u64 = 2 << 30;

pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    disk_of(dir).map(|s| s.f_bavail.saturating_mul(s.f_frsize))
}

/// How big the disk is that `dir` is on.
pub(crate) fn disk_bytes(dir: &Path) -> Option<u64> {
    disk_of(dir).map(|s| s.f_blocks.saturating_mul(s.f_frsize))
}

fn disk_of(dir: &Path) -> Option<rustix::fs::StatVfs> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    rustix::fs::statvfs(at).ok()
}
