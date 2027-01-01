//! Area: Checks.
//!
//! The words of a check in the project's CI, and the lines of a job's log: what needs no Workroom to be told.

use super::check::tail;
use super::runs::FAILED;
use super::*;
use std::collections::BTreeSet;

/// How the words of a check whose CI never started begin.
pub(super) const NO_START: &str = "no check of the project's CI started on the pushed commit";
/// The lines kept up to the end of a failed job's step, or of its log.
const LOG_LINES: usize = 25;
/// What stands above a job's lines that said a failure, and above its last lines.
const SAID: &str = "Lines that said something failed:";
const STEP_END: &str = "The last lines up to the end of the step that failed:";
const LOG_END: &str = "Its last lines:";
/// The lines kept before and after a line that said a failure, and the most bytes kept of each.
const LINES_BEFORE: usize = 8;
const LINES_AFTER: usize = 5;
const MAX_AROUND: usize = 200;
/// The most kept of what a failed check in CI said, and of each job after the first where all of it is longer.
pub(super) const MAX_SAID: usize = 30 * 1024;
const LATER_JOB: usize = 1500;

/// What a check does until its run is found, as a person reads it.
pub(super) const GETS: &str = "getting the newest of the project's copy online";
pub(super) const ASKS: &str = "asking the project's copy online what is there";
pub(super) const CLEARS: &str = "taking away what an earlier check left online";
pub(super) const SENDS: &str = "sending the work online (your push hooks run first)";
pub(super) const WAITS: &str = "the work is sent; waiting for a run to begin";

/// A stretch and how long it took, for the check's notes.
pub(super) fn took(time: Duration, stretch: &str) -> String {
    format!("{} s: {stretch}", time.as_secs())
}

/// Why a check could not run when every run of its commit ended and none left a check.
pub(super) const ENDED_BARE: &str = "the project's CI ended the commit's run without a check: the run was cancelled before it began (a newer run of the same branch can do that, or a person), or it could not start";

/// What a check's output says when GitHub has made the commit's run and has not begun it.
pub(super) const NOT_BEGUN: &str = "[Workroom] GitHub has this commit's run and has not begun it: it waits there for a free machine, or behind other runs that go first. Workroom waits with it.\n";

/// Why a check ended that waited as long as it may (`line`) for a machine; `left`: the jobs that wait, none where the
/// next one is not in the list yet.
pub(super) fn line_over_words(left: &[&str], line: Duration) -> String {
    let names = match left {
        [] => String::new(),
        left => format!(" ({})", left.join(", ")),
    };
    format!(
        "the check's jobs in the project's CI waited {} in all, for other runs to go first or for a free machine, and the rest of them{names} did not get one. That is the line at the CI, not a fault of the change: the check can be asked for again later",
        minutes(line)
    )
}

/// A wait in whole minutes, or hours from two on, as words.
pub(super) fn minutes(wait: Duration) -> String {
    match wait.as_secs() / 60 {
        1 => "1 minute".into(),
        n if n >= 120 && n % 60 == 0 => format!("{} hours", n / 60),
        n => format!("{n} minutes"),
    }
}

/// Why the push of the commit to check did not go, in one plain line: GitHub's own refusal of access, or the person's
/// own pre-push check, in plain words; else git's last line. What was said in full is the check's output (Details).
pub(super) fn push_refused_words(said: &str, remote: &str) -> String {
    if let Some(plain) = super::push_refused::explain(said, "run the check again") {
        // A reason is a clause: whoever shows it ends the sentence.
        return format!(
            "the work could not be sent to {remote} for the check: {}",
            plain.trim_end_matches('.')
        );
    }
    if let Some(plain) = super::push_refused::hook_words(said) {
        return plain;
    }
    let last = said
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .rev()
        .find(|l| {
            !l.starts_with("error: failed to push")
                && !l.starts_with("To ")
                && !l.starts_with("hint:")
        })
        .map(|l| clip(l, 160))
        .unwrap_or_default();
    format!("the work could not be sent to {remote} for the check ({last}). What git said is under Details")
}

/// A line of a GitHub Actions log without the time at its start (`2026-12-21T00:20:21.0252745Z `).
fn without_time(line: &str) -> &str {
    match line.split_once(' ') {
        Some((t, rest)) if t.len() >= 20 && t.ends_with('Z') && t.as_bytes()[4] == b'-' => rest,
        _ => line,
    }
}

/// What a failed job's log says: its lines that said a failure, the first of them with a few lines around (at most half
/// as many lines more), then the last lines up to the end of the step that failed, not the clean-up after it. A log
/// that does not say where a failed step ended gives its own last lines.
pub(super) fn log_words(log: &str) -> String {
    let lines: Vec<&str> = log.lines().map(without_time).collect();
    let said: Vec<usize> = (0..lines.len())
        .filter(|&i| check_fix::says_failure(lines[i]))
        .take(check_fix::MAX_SEEN)
        .collect();
    let step_end = lines
        .iter()
        .rposition(|l| l.starts_with("##[error]Process completed with exit code "));
    let (heading, end) = match step_end {
        Some(i) => (STEP_END, i + 1),
        None => (LOG_END, lines.len()),
    };
    let from = end.saturating_sub(LOG_LINES);
    let most = said.len() + (said.len() + end - from) / 2;
    let mut shown: BTreeSet<usize> = said.iter().copied().collect();
    for &at in &said {
        let before = at.saturating_sub(LINES_BEFORE)..at;
        for i in before.rev().chain(at + 1..=at + LINES_AFTER) {
            if i < from && shown.len() < most {
                shown.insert(i);
            }
        }
    }
    let mut out = String::new();
    if !shown.is_empty() {
        out.push_str(SAID);
        out.push('\n');
    }
    for i in shown {
        if said.contains(&i) {
            out.push_str(lines[i]);
        } else {
            // Secrets are hidden first: one that the cut went through would not be known as one.
            out.push_str(&clip(&redact(lines[i]), MAX_AROUND));
        }
        out.push('\n');
    }
    out.push_str(&format!("{heading}\n{}", lines[from..end].join("\n")));
    out
}

/// Whether a line of a check's output stands above what one of its failed jobs said.
fn is_job(line: &str) -> bool {
    let ends = FAILED.map(|end| format!(": {end} http"));
    line.starts_with("== ") && ends.iter().any(|end| line.contains(end))
}

/// Whether a line stands above lines of a job's log.
fn is_log(line: &str) -> bool {
    [SAID, STEP_END, LOG_END].contains(&line)
}

/// What is kept of a check's output that holds failed jobs' logs. Too long, it loses the middle of the later jobs' words,
/// from the last one on, and only then of the first one's: that is what an agent is sent ([`first_job`]).
pub(super) fn kept_of(output: &str) -> String {
    let mut parts = vec![String::new()];
    for line in output.split_inclusive('\n') {
        if is_job(line) {
            parts.push(String::new());
        }
        parts.last_mut().expect("never empty").push_str(line);
    }
    let first = parts
        .iter()
        .position(|part| part.lines().any(is_log))
        .unwrap_or(0);
    let mut over = output.len().saturating_sub(MAX_SAID);
    for (n, part) in parts.iter_mut().enumerate().skip(first).rev() {
        let least = if n > first { LATER_JOB } else { MAX_SAID / 2 };
        if over > 0 && part.len() > least {
            let was = part.len();
            // Some room for the words that stand where the middle was.
            *part = clip_ends(part, least.max(was.saturating_sub(over + 100)));
            over = over.saturating_sub(was.saturating_sub(part.len()));
        }
    }
    tail(&parts.concat(), MAX_SAID)
}

/// What an agent is sent of a check's output that holds failed jobs' logs: the first one's words alone, so that those
/// of the others cannot push its error out. None where it holds no log.
pub(in crate::engine) fn first_job(output: &str) -> Option<String> {
    let lines: Vec<&str> = output.trim_end().lines().collect();
    let words = lines.iter().position(|l| is_log(l))?;
    let end = lines[words..]
        .iter()
        .position(|l| is_job(l))
        .map_or(lines.len(), |n| words + n);
    // From the job's own heading, the line above.
    let mut told = lines[words.saturating_sub(1)..end].join("\n");
    if end < lines.len() {
        told.push_str("\n(What the other failed jobs said is left out here.)");
    }
    Some(told)
}

/// How long a run took, in words a reader takes in at once: seconds under two minutes, else minutes.
pub(in crate::engine) fn took_words(seconds: i64) -> String {
    if seconds < 120 {
        format!("{seconds} s")
    } else {
        format!("{} minutes", (seconds + 30) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_before_the_run_is_said_in_plain_words_with_its_time() {
        for stretch in [GETS, ASKS, CLEARS, SENDS, WAITS] {
            for never in ["CI", "remote", "tests", "\n"] {
                assert!(!stretch.contains(never), "{never:?} in {stretch}");
            }
        }
        assert_eq!(
            took(Duration::from_millis(300_020), SENDS),
            "300 s: sending the work online (your push hooks run first)"
        );
    }

    #[test]
    fn a_jobs_log_is_read_for_what_failed_without_its_times() {
        let log = "2026-12-21T00:20:21.0252745Z ok     the menu opens\n\
                   2026-12-21T00:20:22.0000000Z FAILED the dialog closes [timed out]\n\
                   2026-12-21T00:20:23.0000000Z ##[error]Process completed with exit code 1.\n";
        let words = log_words(log);
        assert!(words.starts_with(
            "Lines that said something failed:\nFAILED the dialog closes [timed out]\n"
        ));
        assert!(words.ends_with("##[error]Process completed with exit code 1."));
        assert!(!words.contains("2026-12-21T"));
        assert_eq!(
            check_fix::failures(&words).tests,
            ["the dialog closes [timed out]"]
        );
        assert_eq!(without_time("a plain line"), "a plain line");
    }

    /// A log as GitHub Actions writes it: each line with its time.
    fn actions_log(lines: &[String]) -> String {
        lines
            .iter()
            .map(|l| format!("2026-12-21T00:20:21.0252745Z {l}\n"))
            .collect()
    }

    fn numbered(what: &str, n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("{what} {i}")).collect()
    }

    /// The words of a job whose step said `failure`, then `closing` lines more, and ended; then came the clean-up,
    /// more lines than are kept of a log's end.
    fn failed_job(failure: &str, closing: usize) -> String {
        let mut lines = numbered("compiling part", 60);
        lines.extend(failure.lines().map(str::to_string));
        lines.extend(numbered("closing part", closing));
        lines.extend([EXIT.into(), "Post job cleanup.".into()]);
        lines.extend(numbered("[command]/usr/bin/git config --unset-all", 30));
        lines.push("Cleaning up orphan processes".into());
        log_words(&actions_log(&lines))
    }

    const TRACEBACK: &str = "Traceback (most recent call last):\n  File \"/runner/_work/widget/widget/build.py\", line 41, in <module>\n    main()\n  File \"/runner/_work/widget/widget/build.py\", line 30, in main\n    total = add(1, None)\n  File \"/runner/_work/widget/widget/calc.py\", line 7, in add\n    return a + b\nTypeError: unsupported operand type(s) for +: 'int' and 'NoneType'";
    const EXIT: &str = "##[error]Process completed with exit code 1.";

    #[test]
    fn a_failed_steps_own_lines_are_handed_over_not_the_clean_up_after_it() {
        let words = failed_job(&format!("{}\n{TRACEBACK}", "x".repeat(5000)), 40);
        assert!(
            words.contains(&format!("x… (4800 more bytes not shown)\n{TRACEBACK}\n")),
            "the traceback is whole, and a long line says truly what is left out of it:\n{words}"
        );
        assert!(words.starts_with(SAID) && !words.contains("/usr/bin/git"));
        assert!(words.ends_with(&format!("closing part 40\n{EXIT}")));
        let sent = check_fix::fix_prompt("make test", ("it failed", false), &words, 1, 2);
        assert!(sent.contains(TRACEBACK), "{sent}");
        // Of many failures every line is there, and the lines around add at most half (two headings aside).
        let many = failed_job(&format!("{TRACEBACK}\n").repeat(60), 40);
        let said = many.matches("TypeError: ").count();
        assert_eq!(said, check_fix::MAX_SEEN);
        assert!(many.lines().count() <= (said + LOG_LINES) * 3 / 2 + 2);
    }

    /// Two jobs failed, each within the last lines of its step: the agent is sent the first failure whole.
    #[test]
    fn a_second_failed_job_does_not_push_out_the_error_of_the_first() {
        let test = "ERROR: test_add (tests.test_calc.CalcTest.test_add)\n----------------------------------------------------------------------\nTraceback (most recent call last):\n  File \"/runner/_work/widget/widget/tests/test_calc.py\", line 9, in test_add\n    self.check(1, 2)\n  File \"/runner/_work/widget/widget/tests/test_calc.py\", line 5, in check\n    self.assertEqual(add(a, b), 4)\nAssertionError: 3 != 4";
        let first = failed_job(test, 5);
        let second = first.replace("test_add", "test_page");
        let sent = check_fix::told_end(&format!(
            "[Workroom] pushed\n\n== unit: failure https://ci.example/1\n{first}\n\n== page: failure https://ci.example/2\n{second}\n"
        ));
        assert!(
            sent.contains(test) && sent.contains(&format!("closing part 5\n{EXIT}\n")),
            "{sent}"
        );
        assert!(
            !sent.contains("test_page") && sent.contains("other failed jobs"),
            "{sent}"
        );
    }

    #[test]
    fn of_long_failed_jobs_the_first_ones_words_are_kept() {
        let job = |name: &str, lines: usize| {
            let said = format!("FAILED {name} {}\n", "x".repeat(600)).repeat(lines);
            let words = failed_job(&format!("FAILED {name} at line 654\n{said}"), 5);
            format!("\n== {name}: failure https://ci.example/{name}\n{words}\n")
        };
        for lines in [30, 39] {
            let all = ["unit", "flow", "page"].map(|name| job(name, lines));
            let output = format!("[Workroom] pushed\n{}The end.\n", all.concat());
            let kept = kept_of(&output);
            assert!(kept.len() <= MAX_SAID && kept.starts_with("[Workroom] pushed\n"));
            assert!(kept.ends_with("The end.\n"));
            for name in ["unit", "flow", "page"] {
                assert!(kept.contains(&format!("FAILED {name} at line 654\n")));
            }
            let sent = first_job(&kept).unwrap();
            assert!(sent.starts_with("== unit: failure") && sent.contains(EXIT));
            assert!(!sent.contains("FAILED flow") && !sent.contains("FAILED page"));
        }
        let short = format!("{}{}", job("unit", 1), job("flow", 1));
        assert_eq!(kept_of(&short), short);
    }

    #[test]
    fn a_log_with_no_end_of_a_failed_step_gives_its_last_lines() {
        let lines = numbered("compiling part", 60);
        let last = lines[35..].join("\n");
        assert_eq!(
            log_words(&actions_log(&lines)),
            format!("Its last lines:\n{last}")
        );
    }

    /// A reason ends without a full stop: where it is put in a sentence, that sentence's own follows it.
    #[test]
    fn a_refused_push_ends_without_a_full_stop_of_its_own() {
        let denied = "remote: Permission to acme/widget.git denied to someone.\n\
                      fatal: unable to access 'https://github.com/acme/widget/': The requested URL returned error: 403\n";
        let words = push_refused_words(denied, "origin");
        assert!(
            words.starts_with("the work could not be sent to origin for the check: ")
                && words.ends_with("then run the check again"),
            "{words}"
        );
    }

    #[test]
    fn a_refused_push_is_said_in_one_line() {
        let hook = "check-public-text: clean\nleak-gate: REFUSE\npre-push: refused; fix the findings above (nothing was pushed)\nerror: failed to push some refs to 'https://github.com/acme/widget'\n";
        let words = push_refused_words(hook, "origin");
        assert_eq!(
            words,
            "your push check on this computer stopped it and nothing was sent: what would be sent seems to hold a secret or a private detail. Its words are under Details"
        );
        let net = "fatal: unable to access 'https://github.com/acme/widget/': Could not resolve host: github.com\n";
        assert_eq!(
            push_refused_words(net, "origin"),
            "the work could not be sent to origin for the check (fatal: unable to access 'https://github.com/acme/widget/': Could not resolve host: github.com). What git said is under Details"
        );
        assert!(!words.contains('\n'));
    }

    /// The refusal that once filled a task's head: the person's push check listing every commit's address. Its line is
    /// one plain sentence; every word of it is in the output, none in the line.
    #[test]
    fn a_push_check_that_lists_every_commit_is_one_short_line() {
        let mut said =
            String::from("push-check: refused, nothing was pushed (acme/widget is public).\n");
        for i in 0..40 {
            said.push_str(&format!("  commit {i:012x} author: [identity] an address that is not on your list (not shown)\n"));
        }
        said.push_str("Change the commits (git commit --amend, git rebase) and push again.\nerror: failed to push some refs to 'https://github.com/acme/widget'\n");
        let words = push_refused_words(&said, "origin");
        assert!(
            words.len() <= 200
                && !words.contains('\n')
                && !words.contains("commit 0")
                && !words.contains('`'),
            "{words}"
        );
        assert!(words.contains("an email address on the commits"), "{words}");
    }
}
