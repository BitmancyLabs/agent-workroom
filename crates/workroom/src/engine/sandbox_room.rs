//! What one command and one sandbox may take of this machine: time (`machine.command_minutes`), memory
//! (`machine.sandbox_memory`) and room for the copy it works in (`machine.copy_size`, `copy_size.rs`). All follow the machine and the person, not one kind of project: a check that takes an
//! hour is a check like any other, and a computer with much memory lets one build use a good part of it.
//!
//! The memory is a ceiling, nothing that is set apart: how many commands go at once is said by what is free when each
//! starts (`check_line.rs`), and those that run are paused while memory is short (`memory_watch.rs`).
//!
//! Area: Accounts and agents.

use fence::copy::Limits;

use crate::copy_size::{Own, Room};

use super::*;

const GB: u64 = 1 << 30;

/// Processes and threads of one sandbox: room for a browser, or a build with a thread for each of many cores, and an end
/// for a program that starts itself again and again.
pub(super) const TASKS_MAX: u32 = 4096;

/// The time of a command that may take as long as it needs: a year, which no clock here runs over at.
pub(super) const NO_END: Duration = Duration::from_secs(365 * 24 * 3600);

/// The memory one sandbox may hold when the person set nothing: half of the machine's, at least 4 GB, and 8 GB where it
/// may start sandboxes or browsers of its own (`heavy`). These two also where the memory cannot be read.
fn own_most(total: Option<u64>, heavy: bool) -> u64 {
    let least = if heavy { 8 } else { 4 } * GB;
    total.map_or(least, |t| (t / 2).max(least))
}

/// A limit of memory as systemd reads it (`MemoryMax`).
pub(super) fn as_systemd(most: Option<u64>) -> String {
    most.map_or_else(|| "infinity".to_string(), |b| b.to_string())
}

impl Engine {
    /// How long a check, a setup or an agent's own run of a check may take; none for as long as it needs.
    pub(super) fn command_limit(&self) -> Option<Duration> {
        let secs = self.agents().machine_command_secs;
        (secs > 0).then(|| Duration::from_secs(secs))
    }

    /// The same as a time to wait for.
    pub(super) fn command_time(&self) -> Duration {
        self.command_limit().unwrap_or(NO_END)
    }

    /// The most memory a sandbox may hold, in bytes; none when the person wants no limit.
    pub(super) fn sandbox_memory(&self, heavy: bool) -> Option<u64> {
        match self.agents().machine_sandbox_memory {
            Some(0) => None,
            Some(gb) => Some(gb.saturating_mul(GB)),
            None => Some(own_most(crate::memory::all_and_free().0, heavy)),
        }
    }

    /// What the settings and the disk say of the size of a sandbox's copy.
    pub(super) fn copy_room(&self) -> Room {
        Room {
            set: self.agents().machine_copy_size,
            disk: crate::disk::disk_bytes(&self.home),
        }
    }

    /// The limits of a copy of what is checked out at `dir`, a task's worktree or a project.
    pub(super) fn copy_limits(&self, dir: &Path) -> Limits {
        self.copy_room().limits(Own::at(dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::engine_in;
    use testdir::TestDir;

    #[test]
    fn a_sandbox_may_hold_half_of_the_memory_and_never_less_than_a_small_machine_gives() {
        for (total, plain, heavy) in [
            (Some(4 * GB), 4, 8),
            (Some(8 * GB), 4, 8),
            (Some(16 * GB), 8, 8),
            (Some(32 * GB), 16, 16),
            (Some(256 * GB), 128, 128),
            (None, 4, 8),
        ] {
            assert_eq!(own_most(total, false), plain * GB, "{total:?}");
            assert_eq!(own_most(total, true), heavy * GB, "{total:?}");
        }
    }

    #[test]
    fn the_person_says_how_long_and_how_much() {
        let minutes = |n: u64| Some(Duration::from_secs(n * 60));
        for (file, time, memory) in [
            ("", minutes(60), None),
            (
                "\n[machine]\ncommand_minutes = \"180\"\nsandbox_memory = \"12\"\n",
                minutes(180),
                Some(Some(12 * GB)),
            ),
            (
                "\n[machine]\ncommand_minutes = \"0\"\nsandbox_memory = \"0\"\n",
                None,
                Some(None),
            ),
        ] {
            let dir = TestDir::new("workroom-sandbox-room", "said");
            let e = engine_in(&dir, file);
            assert_eq!(e.command_limit(), time, "{file}");
            assert_eq!(e.command_time(), time.unwrap_or(NO_END), "{file}");
            if let Some(memory) = memory {
                assert_eq!(e.sandbox_memory(false), memory, "{file}");
                assert_eq!(e.sandbox_memory(true), memory, "{file}");
            }
        }
    }
}
