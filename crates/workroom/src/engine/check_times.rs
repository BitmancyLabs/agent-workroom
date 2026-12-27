//! Said of a check of the project that did not pass: that it took much longer than the last run of the same command in the
//! same project that passed. One sentence, made here alone and put before the check's reason (`why`), which the task's
//! page, `workroom task show` and the agent are told. It says both times and never why, and changes no outcome.
//!
//! Area: Checks.

use super::*;

/// How the sentence begins, by which a reason that has it is known.
pub(super) const OPENS: &str = "This check ";

const MINUTE: i64 = 60_000;

/// A length as a number and its unit, beside a time that passed of `before`. Rounded down, and in seconds up to five minutes
/// where `before` is in seconds, so that a time twice as long and a minute more also reads so.
fn length(ms: i64, before: i64) -> (String, &'static str) {
    match (ms / 1000).max(1) {
        1 => ("1".into(), "second"),
        s if s < 300 && before < 2 * MINUTE => (s.to_string(), "seconds"),
        s => ((s / 60).to_string(), "minutes"),
    }
}

/// The sentence, without its full stop as every reason, for a run of `ms` where the last one that passed took `before`:
/// at least twice as long and at least a minute more, else none. `limit`: the time limit it was ended at.
fn sentence(ms: i64, before: i64, limit: Option<&str>) -> Option<String> {
    if ms < before.saturating_mul(2) || ms - before < MINUTE {
        return None;
    }
    let (n, unit) = length(ms, before);
    let took = format!("{n} {unit}");
    let (how, now) = match limit {
        Some(limit) => (format!("was ended after {limit}, its time limit"), limit),
        None => (format!("took {took}"), took.as_str()),
    };
    let (n, unit) = length(before, before);
    let then = if now.ends_with(&format!(" {unit}")) {
        n
    } else {
        format!("{n} {unit}")
    };
    Some(format!(
        "{OPENS}{how}; the last time it passed it took {then}"
    ))
}

impl Engine {
    /// The reason `why` of a check that ended as `state` after `ms`, with the sentence before it where there is one to
    /// say. Before and not after: the page shortens a long reason from its end.
    pub(super) fn why_with_times(
        &self,
        (project_id, command): (i64, &str),
        state: &str,
        why: String,
        ms: i64,
    ) -> String {
        if !matches!(state, "failed" | "unsure") {
            return why;
        }
        let passed = self.db(|c| {
            db::one(
                c,
                "SELECT duration_ms FROM checks WHERE project_id = ?1 AND command = ?2 AND state = 'passed' \
                 ORDER BY ended_ts DESC, id DESC LIMIT 1",
                params![project_id, command],
            )
        });
        let before = passed
            .ok()
            .flatten()
            .and_then(|r| r["duration_ms"].as_i64());
        let limit = check::time_limit(&why);
        let Some(said) = before.and_then(|before| sentence(ms, before, limit)) else {
            return why;
        };
        // The sentence says the limit itself.
        if limit.is_some() || why.is_empty() {
            return said;
        }
        let mut rest = why.chars();
        let first = rest.next().into_iter().flat_map(char::to_uppercase);
        format!("{said}. {}", first.chain(rest).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::super::whose_move::tests::{engine, sql};
    use super::*;

    const TWO: i64 = 2 * MINUTE;
    const SIX: i64 = 6 * MINUTE;

    #[test]
    fn it_is_said_only_of_twice_as_long_and_a_minute_more() {
        let said = |ms, before| sentence(ms, before, None);
        assert_eq!(said(50_000, 10_000), None, "five times, 40 seconds more");
        assert_eq!(said(SIX, 4 * MINUTE), None, "two minutes more, not twice");
        assert_eq!(said(TWO - 1, MINUTE), None);
        assert!(said(TWO, MINUTE).is_some());
        assert_eq!(
            said(SIX, TWO).unwrap(),
            "This check took 6 minutes; the last time it passed it took 2"
        );
    }

    #[test]
    fn each_time_has_its_unit_where_the_two_differ() {
        let said = |ms, before| sentence(ms, before, None).unwrap();
        assert!(said(SIX, 50_000)
            .ends_with("took 6 minutes; the last time it passed it took 50 seconds"));
        assert!(said(70_000, 5_000).ends_with("took 70 seconds; the last time it passed it took 5"));
        assert!(said(70_000, 300).ends_with("it took 1 second"));
        // 2 minutes 50 and 5 minutes 40: never "5" beside "3".
        assert!(
            said(340_000, 170_000).ends_with("took 5 minutes; the last time it passed it took 2")
        );
    }

    #[test]
    fn the_times_it_shows_keep_the_rule_it_is_said_by() {
        assert_eq!(
            sentence(150_000, 75_000, None).unwrap(),
            "This check took 150 seconds; the last time it passed it took 75"
        );
        let shown = |ms, before| {
            let (n, unit) = length(ms, before);
            n.parse::<i64>().unwrap() * if unit == "minutes" { 60 } else { 1 }
        };
        for before in (1_000..20 * MINUTE).step_by(700) {
            let least = (2 * before).max(before + MINUTE);
            for ms in (least..least + SIX).step_by(1_900) {
                let (now, then) = (shown(ms, before), shown(before, before));
                assert!(now >= 2 * then && now >= then + 60, "{ms} {before}");
            }
        }
    }

    #[test]
    fn only_the_newest_run_that_passed_of_the_same_command_and_project_counts() {
        let (_dir, e) = engine("check-times", "");
        let ran = |project: i64, command: &str, state: &str, ended: i64, ms: i64| {
            let text = format!(
                "INSERT INTO checks (task_id, project_id, head, command, state, started_ts, ended_ts, duration_ms) \
                 VALUES (?1, {project}, 'a', '{command}', '{state}', 1, {ended}, {ms})"
            );
            sql(&e, &text, 7);
        };
        let why = |state: &str, why: &str| e.why_with_times((1, "make"), state, why.into(), SIX);
        let plain = "it ended with 1";
        assert_eq!(why("failed", plain), plain, "none ran yet");
        ran(2, "make", "passed", 10, TWO);
        ran(1, "make all", "passed", 10, TWO);
        ran(1, "make", "failed", 10, TWO);
        assert_eq!(why("failed", plain), plain, "none of these is it");
        ran(1, "make", "passed", 20, TWO);
        // Begun later and ended earlier: not the last that passed.
        ran(1, "make", "passed", 15, SIX);
        let said = "This check took 6 minutes; the last time it passed it took 2";
        assert_eq!(why("failed", plain), format!("{said}. It ended with 1"));
        assert_eq!(why("unsure", "`a` did"), format!("{said}. `a` did"));
        assert_eq!(
            why("unsure", "its output names a failure"),
            format!("{said}. Its output names a failure")
        );
        assert_eq!(why("unsure", ""), said);
        for state in ["passed", "error", "stopped"] {
            assert_eq!(why(state, plain), plain, "{state}");
        }
        ran(1, "make", "passed", 30, SIX);
        assert_eq!(why("failed", plain), plain, "the newest took as long");
    }

    #[test]
    fn the_time_limit_comes_first() {
        let (_dir, e) = engine("check-times-limit", "");
        let ended =
            check::Limits::from(Duration::from_secs(30 * 60)).ran_out(&check::FencedEnd::TimedOut);
        let why = || e.why_with_times((1, "make"), "failed", ended.clone(), 30 * MINUTE + 900);
        assert_eq!(why(), ended, "none passed yet");
        sql(
            &e,
            "INSERT INTO checks (task_id, project_id, head, command, state, started_ts, duration_ms) \
             VALUES (?1, 1, 'a', 'make', 'passed', 1, 720000)",
            7,
        );
        assert_eq!(
            why(),
            "This check was ended after 30 minutes, its time limit; the last time it passed it took 12"
        );
    }
}
