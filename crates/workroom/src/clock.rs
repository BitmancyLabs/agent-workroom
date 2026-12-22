//! What time it is, in the seconds since 1970 that the database and the record keep, and how long a wait is.

pub fn now() -> i64 {
    ledger::record::now_ts() as i64
}

/// How long the clock waits for `secs` that a setting counts in whole minutes (`agent.quiet_minutes`,
/// `agent.warm_minutes`): `secs` itself. Only a debug build can be told to make each of those minutes
/// `WORKROOM_TEST_MINUTE_SECS` seconds (1 to 60), so that the flow check sees a quiet turn ended or a kept program let go
/// without waiting whole minutes; what Workroom says and records still counts the minutes set. A release build is
/// compiled without it (`cfg(debug_assertions)`), and `make dist` refuses a release program that holds the name.
pub fn minutes_waited(secs: u64) -> u64 {
    #[cfg(debug_assertions)]
    if let Some(minute) = std::env::var("WORKROOM_TEST_MINUTE_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|m| (1..=60).contains(m))
    {
        return secs * minute / 60;
    }
    secs
}
