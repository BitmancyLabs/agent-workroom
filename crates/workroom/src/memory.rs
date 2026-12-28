//! How much memory the machine has, and how much of it is free: what the engine's lines of turns and commands, its watch
//! over memory and the sandboxes' own limits all go by.

use std::path::PathBuf;

/// The machine's memory that is free for a new program, in bytes.
pub(crate) fn free() -> Option<u64> {
    free_in(&std::fs::read_to_string(meminfo()).ok()?)
}

/// The machine's memory, in bytes: all of it, and what is free for a new program.
pub(crate) fn all_and_free() -> (Option<u64>, Option<u64>) {
    let meminfo = std::fs::read_to_string(meminfo()).unwrap_or_default();
    (bytes_in(&meminfo, "MemTotal:"), free_in(&meminfo))
}

fn free_in(meminfo: &str) -> Option<u64> {
    bytes_in(meminfo, "MemAvailable:")
}

fn bytes_in(meminfo: &str, name: &str) -> Option<u64> {
    let kb = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
    kb.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
        .map(|kb| kb * 1024)
}

/// Where the free memory is read. `WORKROOM_TEST_MEMINFO_FILE` (`test_hooks.rs`) names another file, so that the flow
/// check sees memory run short and come free.
fn meminfo() -> PathBuf {
    test_hook!("WORKROOM_TEST_MEMINFO_FILE")
        .unwrap_or_else(|| "/proc/meminfo".into())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_free_is_read_and_nothing_is_guessed() {
        assert_eq!(
            free_in("MemTotal: 9 kB\nMemAvailable:    2048 kB\n"),
            Some(2048 * 1024)
        );
        assert_eq!(free_in("MemTotal: 9 kB\n"), None);
    }
}
