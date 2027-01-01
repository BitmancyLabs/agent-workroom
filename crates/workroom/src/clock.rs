//! What time it is, in the seconds since 1970 that the database and the record keep, and how long a wait is.

use std::time::Duration;

/// How often the clock is looked at.
const TICK: Duration = Duration::from_secs(5);

pub fn now() -> i64 {
    ledger::record::now_ts() as i64
}

/// The time in milliseconds: two things of one second keep their order.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The clock the schedules and the accounts' rests (`engine/rest.rs`) go by: the machine's, unless a test moves it
/// (`test_clock`).
pub fn clock() -> i64 {
    now() + test_clock::offset()
}

/// A clock the flow check can move, so that it sees a schedule fire at a whole minute, and the next minute skipped,
/// without waiting for the minutes to pass. `WORKROOM_TEST_CLOCK_FILE` names a file holding a whole number of
/// seconds that the schedules' clock is ahead of the machine's; while it is set the clock is looked at every second.
/// A file that holds `fail` makes each look stop with an error part way, so the flow check sees what `GET
/// /api/health` says of a look that keeps failing. Unset, nothing changes, as in every release build (`test_hooks.rs`).
pub mod test_clock {
    use std::path::PathBuf;
    use std::time::Duration;

    fn file() -> Option<PathBuf> {
        test_hook!("WORKROOM_TEST_CLOCK_FILE").map(PathBuf::from)
    }

    pub(super) fn offset() -> i64 {
        offset_in(file())
    }

    pub fn tick() -> Duration {
        tick_for(file())
    }

    /// The seconds the file holds; nothing, when there is no file or it holds no whole number.
    pub(super) fn offset_in(file: Option<PathBuf>) -> i64 {
        file.and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    }

    pub(super) fn tick_for(file: Option<PathBuf>) -> Duration {
        if file.is_some() {
            Duration::from_secs(1)
        } else {
            super::TICK
        }
    }

    /// Stop the look with an error, as a part of it that fails would, when the file says `fail`.
    pub fn fail_if_asked() {
        let asked = file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .is_some_and(|text| text.trim() == "fail");
        if asked {
            panic!("the test clock file asks this look to fail");
        }
    }
}

/// How long the clock waits for `secs` that a setting counts in whole minutes (`agent.quiet_minutes`,
/// `agent.warm_minutes`): `secs` itself. `WORKROOM_TEST_MINUTE_SECS` (`test_hooks.rs`) makes each of those minutes 0.1 to 60
/// seconds, so that the flow check sees a quiet turn ended or a kept program let go without waiting whole minutes; what
/// Workroom says and records still counts the minutes set.
pub fn minutes_waited(secs: u64) -> u64 {
    match crate::test_hooks::number::<f64>(test_hook!("WORKROOM_TEST_MINUTE_SECS")) {
        Some(minute) if (0.1..=60.0).contains(&minute) => (secs as f64 * minute / 60.0) as u64,
        _ => secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flow check's clock: unset it is the machine's, looked at every `TICK`; set, it is
    /// ahead by what its file holds, and a file that holds no whole number moves nothing.
    #[test]
    fn the_schedules_clock_moves_only_by_its_test_file() {
        let dir = std::env::temp_dir().join(format!("workroom-test-clock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("offset");
        let named = || Some(file.clone());
        assert_eq!(test_clock::offset_in(None), 0);
        assert_eq!(test_clock::tick_for(None), TICK);
        assert_eq!(test_clock::offset_in(named()), 0, "no file yet");
        std::fs::write(&file, "125\n").unwrap();
        assert_eq!(test_clock::offset_in(named()), 125);
        assert_eq!(test_clock::tick_for(named()), Duration::from_secs(1));
        std::fs::write(&file, "soon").unwrap();
        assert_eq!(test_clock::offset_in(named()), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
