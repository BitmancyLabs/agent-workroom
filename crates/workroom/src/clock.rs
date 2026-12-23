//! What time it is, in the seconds since 1970 that the database and the record keep, and how long a wait is.

pub fn now() -> i64 {
    ledger::record::now_ts() as i64
}

/// How long the clock waits for `secs` that a setting counts in whole minutes (`agent.quiet_minutes`,
/// `agent.warm_minutes`): `secs` itself. `WORKROOM_TEST_MINUTE_SECS` (`test_hooks.rs`) makes each of those minutes 1 to 60
/// seconds, so that the flow check sees a quiet turn ended or a kept program let go without waiting whole minutes; what
/// Workroom says and records still counts the minutes set.
pub fn minutes_waited(secs: u64) -> u64 {
    match crate::test_hooks::number::<u64>(test_hook!("WORKROOM_TEST_MINUTE_SECS")) {
        Some(minute) if (1..=60).contains(&minute) => secs * minute / 60,
        _ => secs,
    }
}
