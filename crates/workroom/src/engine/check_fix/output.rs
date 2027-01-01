//! Area: Checks.
//!
//! What a test program printed of a check: the tests it names as failed, the errors it names, and the end of
//! what it printed, cut to what an agent is sent.

use super::words::PASSED_OUTPUT;
use super::words::TOLD_LINES;
use super::words::TOLD_OUTPUT;
use super::*;

/// Most tests and errors named.
const MAX_NAMED: usize = 20;

/// The longest name kept of one test.
const MAX_NAME: usize = 200;

/// What a check's output says failed.
#[derive(Debug, Default, PartialEq)]
pub(in crate::engine) struct Failures {
    /// The tests it names as failed, in the order it named them, each once.
    pub tests: Vec<String>,
    /// Errors it printed (a compiler's, a panic's message), when it named no test.
    pub errors: Vec<String>,
}

fn keep(list: &mut Vec<String>, name: &str) {
    let name = name.trim();
    let mut cut = name.len().min(MAX_NAME);
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    let name = &name[..cut];
    if name.is_empty() || list.len() >= MAX_NAMED || list.iter().any(|n| n == name) {
        return;
    }
    list.push(name.to_string());
}

/// Does what stands after a word for a failure say that there was none: `FAIL: 0`, `FAILED 0 of 12 tests`,
/// `ERROR: none`? Not `ERROR: 0 rows loaded`, nor `ERROR: none of the rows match`.
fn counts_none(rest: &str) -> bool {
    const COUNTED: [&str; 15] = [
        "of", "total", "test", "tests", "failure", "failures", "error", "errors", "failed",
        "failing", "issue", "issues", "problem", "problems", "cases",
    ];
    let low = rest.trim().trim_end_matches(['.', '!']).to_lowercase();
    let first = low.split([',', ';', '(', '|']).next().unwrap_or("");
    let mut words = first.split_whitespace();
    let number = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    match words.next() {
        Some("none" | "nothing") => words.next().is_none(),
        Some(n) => {
            let zero = n == "0" || n.strip_prefix("0/").is_some_and(number);
            zero && words.all(|w| number(w) || COUNTED.contains(&w))
        }
        None => false,
    }
}

/// The name of a failed test on one line of output, in the words of a known test program.
fn failed_test(line: &str) -> Option<&str> {
    // TAP: a test that is known to fail, or was left out, is no failure of the run (`not ok 3 - name # TODO later`).
    let known = |line: &str| {
        let note = line
            .rsplit_once(" # ")
            .map(|(_, n)| n.trim_start().to_uppercase());
        note.is_some_and(|n| n.starts_with("TODO") || n.starts_with("SKIP"))
    };
    named_as_failed(line)
        .filter(|name| !counts_none(name))
        .filter(|_| !(line.trim_start().starts_with("not ok ") && known(line)))
}

/// What stands after a test program's word for a failure.
fn named_as_failed(line: &str) -> Option<&str> {
    let t = line.trim_end();
    let lead = t.trim_start();
    // cargo test (libtest): `test path::name ... FAILED`
    if let Some(name) = t
        .strip_prefix("test ")
        .and_then(|r| r.strip_suffix(" ... FAILED"))
    {
        return Some(name);
    }
    // pytest's short summary, and any program that says `FAILED NAME`: `FAILED tests/x.py::test_y - AssertionError`
    if let Some(rest) = lead.strip_prefix("FAILED ") {
        return Some(rest.split(" - ").next().unwrap_or(rest));
    }
    // go test: `--- FAIL: TestName (0.00s)`
    if let Some(rest) = lead.strip_prefix("--- FAIL: ") {
        return Some(rest.split(" (").next().unwrap_or(rest));
    }
    // Jest and Vitest: `✕ name (5 ms)`, `× name`; their file lines: `FAIL src/x.test.ts`
    if let Some(rest) = lead.strip_prefix("✕ ").or_else(|| lead.strip_prefix("× ")) {
        let rest = match rest.rfind(" (") {
            Some(i) if rest.ends_with("ms)") => &rest[..i],
            _ => rest,
        };
        return Some(rest);
    }
    // cargo-nextest: `FAIL [   0.004s] crate::module::test`
    if let Some(rest) = lead.strip_prefix("FAIL [") {
        return rest.split_once("] ").map(|(_, name)| name);
    }
    // A file with a line after it (`FAIL docs/a.md:1: ...`) is a finding of a lint, not a test: a test prints such
    // lines when it tests a lint.
    if let Some(rest) = lead.strip_prefix("FAIL ") {
        let first = rest.split_whitespace().next().unwrap_or("");
        let at_line = first
            .split(':')
            .nth(1)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        return (!at_line).then_some(rest);
    }
    // Python's unittest: `FAIL: test_add (tests.test_calc.CalcTest)`, `ERROR: ...`
    if let Some(rest) = lead
        .strip_prefix("FAIL: ")
        .or_else(|| lead.strip_prefix("ERROR: "))
    {
        return Some(rest);
    }
    // TAP (node --test, prove): `not ok 3 - name`, or `not ok 3 name`
    if let Some(rest) = lead.strip_prefix("not ok ") {
        let rest = rest
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim_start();
        return Some(
            rest.strip_prefix("- ")
                .unwrap_or(rest)
                .split(" # ")
                .next()
                .unwrap_or(rest),
        );
    }
    // RSpec: `rspec ./spec/x_spec.rb:12 # what it says`
    if let Some(rest) = lead.strip_prefix("rspec ./") {
        return Some(rest.split(" # ").next().unwrap_or(rest));
    }
    None
}

/// An error line worth naming: a compiler's (`error[E0425]: ...`, `error: ...`), but not the lines a runner adds to
/// say that something above failed.
fn error_line(line: &str) -> Option<&str> {
    let t = line.trim();
    let is_error = t.starts_with("error: ")
        || (t.starts_with("error[") && t.contains("]: "))
        || t.starts_with("SyntaxError: ")
        || t.starts_with("TypeError: ")
        || t.starts_with("ModuleNotFoundError: ");
    let noise = [
        "error: test failed",
        "error: could not compile",
        "error: aborting",
        "error: Recipe",
        "error: process didn't exit successfully",
        "error: 1 target failed",
        "error: build failed",
    ];
    let none = t.strip_prefix("error: ").is_some_and(counts_none);
    (is_error && !none && !noise.iter().any(|n| t.starts_with(n))).then_some(t)
}

/// The most lines kept that said a failure, from all of a run's output.
pub(in crate::engine) const MAX_SEEN: usize = 40;

/// Does this line of output say that a test failed, or name an error?
pub(in crate::engine) fn says_failure(line: &str) -> bool {
    failed_test(line).is_some() || error_line(line).is_some()
}

/// What is added at the end of a run's kept output when its start was cut and lines in it said a failure: those
/// lines, so the end of the output (which is what is kept, shown and sent) still names what failed.
pub(in crate::engine) fn seen_block(lines: &[String]) -> String {
    format!(
        "\n[Workroom] Its output was longer than what is kept; these lines of it said something failed:\n{}\n",
        lines.join("\n")
    )
}

/// What failed, as the check's output says it.
pub(in crate::engine) fn failures(output: &str) -> Failures {
    let mut found = Failures::default();
    let mut panicked = false;
    for line in output.lines() {
        if let Some(name) = failed_test(line) {
            keep(&mut found.tests, name);
            continue;
        }
        // A Rust panic says where on its line, and what on the next one.
        if panicked && !line.trim().is_empty() {
            keep(&mut found.errors, line);
            panicked = false;
            continue;
        }
        if line.contains("' panicked at ") || line.contains(") panicked at ") {
            panicked = true;
            continue;
        }
        if let Some(e) = error_line(line) {
            keep(&mut found.errors, e);
        }
    }
    found
}

/// Is this the line of a test program for one test that failed? A plain `FAILED x` or `ERROR: x` may be any program's.
pub(in crate::engine) fn names_a_test(line: &str) -> bool {
    let t = line.trim();
    let of_pytest = || {
        let name = t.strip_prefix("FAILED ").or(t.strip_prefix("ERROR "))?;
        name.split(' ').next()?.split_once("::").map(|_| ())
    };
    (t.starts_with("test ") && t.ends_with(" ... FAILED"))
        || ["--- FAIL: ", "✕ ", "× ", "FAIL [", "not ok ", "rspec ./"]
            .iter()
            .any(|w| t.starts_with(w))
        || of_pytest().is_some()
}

/// The failures in a few words, for the end of the check's line: `; 2 tests failed: a, b`. `of_tests`: the output holds
/// the words of a test program; one that does not is not said to have tests.
pub(in crate::engine) fn failures_words(f: &Failures, of_tests: bool) -> String {
    let list = |names: &[String]| {
        let shown: Vec<&str> = names.iter().take(5).map(String::as_str).collect();
        let more = names.len().saturating_sub(shown.len());
        format!(
            "{}{}",
            shown.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        )
    };
    match (f.tests.len(), f.errors.first()) {
        (0, None) => String::new(),
        (0, Some(first)) => format!("; it says: {}", clip(first, 300)),
        _ if !of_tests => format!("; its output says that this failed: {}", list(&f.tests)),
        (1, _) => format!("; 1 test failed: {}", list(&f.tests)),
        (n, _) => format!("; {n} tests failed: {}", list(&f.tests)),
    }
}

/// The end of an output, at most `lines` lines and `bytes` bytes, in a fence longer than any run of backticks in it,
/// so the output cannot end it. Both count as not shown where they leave something out.
pub(in crate::engine) fn fenced_end(output: &str, lines: usize, bytes: usize) -> String {
    let printed = check::end_of(output.trim_end(), |text| {
        let ends = text.match_indices('\n').map(|(at, _)| at + 1);
        let first = ends.rev().nth(lines - 1).unwrap_or(0);
        first.max(text.len().saturating_sub(bytes))
    })
    .replace("\r\n", "\n");
    let longest = printed.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{printed}\n{fence}")
}

/// The last [`PASSED_OUTPUT`] bytes of an output, in its fence, from the start of a line on unless the last line alone is
/// longer; none where that is all of it.
pub(super) fn short_end(output: &str) -> Option<String> {
    let text = output.trim_end().lines().collect::<Vec<_>>().join("\n");
    let at = text.len().checked_sub(PASSED_OUTPUT).filter(|at| *at > 0)?;
    // From the byte before, which may be the break that ends the line before.
    let mut near = text.as_bytes()[at - 1..].iter();
    let part_of_a_line = near.position(|b| *b == b'\n').unwrap_or(0);
    Some(fenced_end(
        &text,
        usize::MAX,
        PASSED_OUTPUT - part_of_a_line,
    ))
}

/// The end of a failed check's output as an agent is sent it. Of a check in CI it is what the first failed job's log
/// said ([`check_ci::first_job`]), with half as many bytes more for the lines around its failure; where that is too
/// long its middle is left out, as the first failure stands at its start and the step's end at its end.
pub(in crate::engine) fn told_end(output: &str) -> String {
    match check_ci::first_job(output) {
        Some(job) => {
            let told = clip_ends(&job, TOLD_OUTPUT * 3 / 2);
            fenced_end(&told, usize::MAX, usize::MAX)
        }
        None => fenced_end(output, TOLD_LINES, TOLD_OUTPUT),
    }
}

/// The failures of an output in lists: the tests named as failed, then what it said went wrong.
pub(in crate::engine) fn failures_list(f: &Failures, output: &str) -> String {
    let mut out = String::new();
    if !f.tests.is_empty() {
        let of_tests = verdict::TestWords::read(output, false).spoken;
        out.push_str(if of_tests {
            "\nThe tests its output names as failed:\n"
        } else {
            "\nWhat its output names as failed:\n"
        });
        for t in &f.tests {
            out.push_str(&format!("- {t}\n"));
        }
    }
    if !f.errors.is_empty() {
        out.push_str("\nWhat it says went wrong:\n");
        for e in f.errors.iter().take(5) {
            out.push_str(&format!("- {e}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_end_an_agent_is_sent_counts_the_lines_left_out_too() {
        let said = |text: &str, lines, bytes| fenced_end(text, lines, bytes).replace("```", "");
        assert_eq!(said("one\ntwo\n", 2, 100), "\none\ntwo\n");
        assert_eq!(
            said("one\ntwo\nthree\n", 2, 100),
            "\n… (4 bytes before this not shown)\ntwo\nthree\n"
        );
        // Its start was cut off when it was kept: those bytes and the line that goes now are one number.
        let kept = "… (1000 bytes before this not shown)\none\ntwo\nthree\n";
        assert_eq!(
            said(kept, 2, 100),
            "\n… (1004 bytes before this not shown)\ntwo\nthree\n"
        );
        assert_eq!(
            said(kept, 2, 5),
            "\n… (1008 bytes before this not shown)\nthree\n"
        );
        assert_eq!(said(kept, 3, 100), format!("\n{kept}"));
    }

    #[test]
    fn the_failed_tests_are_named_as_each_test_program_says_them() {
        let cargo = "running 3 tests\ntest a::b ... ok\ntest record_actions::tests::the_documents ... FAILED\n\
                     thread 'x' (1151) panicked at crates/w/src/r.rs:865:9:\ndocs/record.md does not print the list\n\
                     test result: FAILED. 1 passed; 1 failed\nerror: test failed, to rerun pass `-p workroom`";
        let f = failures(cargo);
        assert_eq!(f.tests, ["record_actions::tests::the_documents"]);
        assert_eq!(f.errors, ["docs/record.md does not print the list"]);
        assert_eq!(
            failures_words(&f, true),
            "; 1 test failed: record_actions::tests::the_documents"
        );
        // A command with no tests in it may say FAILED too.
        assert_eq!(
            failures_words(&failures("FAILED row 3: the sum is wrong\n"), false),
            "; its output says that this failed: row 3: the sum is wrong"
        );
        let pytest = "FAILED tests/test_x.py::test_y - AssertionError: 1 != 2\nFAILED tests/test_x.py::test_z\n";
        assert_eq!(
            failures(pytest).tests,
            ["tests/test_x.py::test_y", "tests/test_x.py::test_z"]
        );
        assert_eq!(
            failures("--- FAIL: TestAdd (0.00s)\nFAIL\n").tests,
            ["TestAdd"]
        );
        assert_eq!(
            failures("  ✕ adds numbers (5 ms)\n  × works\n FAIL  src/a.test.ts > a\n").tests,
            ["adds numbers", "works", "src/a.test.ts > a"]
        );
        // A lint's finding that a test of the lint prints is not a test that failed.
        assert!(failures("FAIL docs/a.md:1: [phrase] 'a word'\nOK\n")
            .tests
            .is_empty());
        assert_eq!(
            failures("FAIL src/b.test.ts (5.1 s)\n").tests,
            ["src/b.test.ts (5.1 s)"]
        );
        assert_eq!(
            failures("not ok 3 - it opens\nok 4 - fine\nnot ok 5 it closes # time=3\n").tests,
            ["it opens", "it closes"]
        );
        // A test that is known to fail, and a count of zero, are no failure.
        for none in [
            "not ok 5 - it closes # TODO later",
            "not ok 6 - it opens # SKIP no door",
            "FAIL: 0",
            "FAILED 0 of 12 tests",
            "FAIL 0/12",
            "ERROR: none",
            "ERROR: 0, FAIL: 0",
            "error: 0 errors",
            "error: none.",
        ] {
            assert_eq!(failures(none), Failures::default(), "{none}");
        }
        for (one, name) in [
            ("ERROR: 0 rows loaded", "0 rows loaded"),
            ("ERROR: none of the rows match", "none of the rows match"),
            ("FAILED 10 of 12 tests", "10 of 12 tests"),
            ("ERROR: no such table", "no such table"),
        ] {
            assert_eq!(failures(one).tests, [name]);
        }
        assert_eq!(
            failures("FAIL: test_add (tests.test_calc.CalcTest)\nERROR: test_sub (tests.test_calc.CalcTest)\n").tests,
            ["test_add (tests.test_calc.CalcTest)", "test_sub (tests.test_calc.CalcTest)"]
        );
        assert_eq!(
            failures("        FAIL [   0.004s] calc::tests::adds\n").tests,
            ["calc::tests::adds"]
        );
        let long = format!("FAILED {}\n", "x".repeat(300));
        assert_eq!(
            failures(&long.repeat(3)).tests.len(),
            1,
            "a long name is kept once"
        );
        assert_eq!(
            failures("rspec ./spec/a_spec.rb:12 # A does B\n").tests,
            ["spec/a_spec.rb:12"]
        );
        // No test named: a compiler's errors, without the runner's own lines.
        let built =
            "error[E0425]: cannot find value `x` in this scope\nerror: could not compile `w`\n";
        let f = failures(built);
        assert!(f.tests.is_empty());
        assert_eq!(
            f.errors,
            ["error[E0425]: cannot find value `x` in this scope"]
        );
        assert_eq!(
            failures_words(&f, true),
            "; it says: error[E0425]: cannot find value `x` in this scope"
        );
        assert_eq!(failures("make: *** [test] Error 2\n"), Failures::default());
        assert_eq!(failures_words(&Failures::default(), true), "");
        // Each once, and no more than are kept.
        let many: String = (0..30)
            .map(|i| format!("FAILED t{i}\nFAILED t{i}\n"))
            .collect();
        let f = failures(&many);
        assert_eq!(f.tests.len(), MAX_NAMED);
        assert!(failures_words(&f, true)
            .starts_with("; 20 tests failed: t0, t1, t2, t3, t4 and 15 more"));
    }
    #[test]
    fn the_lines_that_said_a_failure_are_named_at_the_end() {
        assert!(says_failure("FAILED the menu opens [timed out]"));
        assert!(says_failure("test a::b ... FAILED"));
        assert!(says_failure("error[E0425]: cannot find value"));
        assert!(!says_failure("ok     the menu opens"));
        assert!(!says_failure("side_by_side: FAILED node page.mjs"));
        let block = seen_block(&["FAILED a".into(), "FAILED b".into()]);
        assert!(block.ends_with("said something failed:\nFAILED a\nFAILED b\n"));
        assert_eq!(failures(&format!("...the end{block}")).tests, ["a", "b"]);
    }
}
