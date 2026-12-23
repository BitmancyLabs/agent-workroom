//! What is said of a command that has ended: that it passed, failed or could not run, or what is known instead.
//!
//! "Passed" is said only when no part of the command failed ([`super::parts`]). For a command that an agent wrote, its
//! output must also name no failure, and the output of a test program must not say that nothing was tested; for the
//! project's own check, which the agent cannot change, both are told beside the pass. Everything between that and a
//! failure is `unsure`: a state of its own, with words for what is known.
//!
//! A command may have nothing to do with tests: it adds up a table, or looks for a word. Tests are spoken of only when
//! the output holds the words of a test program ([`TestWords`]).

use super::check_fix::{failures, failures_words};
use super::parts::Ends;

/// What the output of a run says of tests.
#[derive(Debug, Default, PartialEq)]
pub(super) struct TestWords {
    /// It holds the words of a test program.
    pub spoken: bool,
    /// At least one test ran.
    pub ran: bool,
    /// The words by which it says that none did.
    pub none: Option<String>,
    /// The test file it asked for in vain.
    pub missing: Option<String>,
}

/// What a test program prints when it ran no test, in small letters.
const NO_TESTS: [&str; 13] = [
    "no tests ran",
    "no tests to run",
    "no tests found",
    "no test files",
    "no tests were found",
    "no tests executed",
    "no tests collected",
    "no test suite found",
    "collected 0 items",
    "ran 0 tests",
    "running 0 tests",
    "0 examples, 0 failures",
    "0 passing",
];

/// The number before `word` in a line, such as 3 in "3 passed; 0 failed".
fn count_of(line: &str, word: &str) -> Option<u64> {
    let words: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '='))
        .filter(|w| !w.is_empty())
        .collect();
    words
        .windows(2)
        .find(|w| w[1] == word)
        .and_then(|w| w[0].parse().ok())
}

/// How many tests a line of a test program says it ran.
fn tests_run(line: &str) -> Option<u64> {
    let t = line.trim();
    let low = t.to_lowercase();
    // cargo test: `running 3 tests`, `test result: ok. 3 passed; ...`; one test: `test a::b ... ok`
    if let Some(rest) = t.strip_prefix("running ") {
        return rest
            .strip_suffix(" tests")
            .or_else(|| rest.strip_suffix(" test"))
            .and_then(|n| n.parse().ok());
    }
    if t.starts_with("test ") && (t.ends_with(" ... ok") || t.ends_with(" ... FAILED")) {
        return Some(1);
    }
    // unittest: `Ran 3 tests in 0.1s`; JUnit: `Tests run: 3, Failures: 0`
    if let Some(rest) = t.strip_prefix("Ran ") {
        return count_of(rest, "tests").or_else(|| count_of(rest, "test"));
    }
    if let Some(rest) = t.split("Tests run:").nth(1) {
        return rest.split(',').next().and_then(|n| n.trim().parse().ok());
    }
    // node --test: `# tests 3`, `ℹ tests 3`
    for lead in ["# tests ", "ℹ tests "] {
        if let Some(n) = t.strip_prefix(lead) {
            return n.trim().parse().ok();
        }
    }
    // TAP, and programs that say `ok` for each thing they tried; Go: `ok  	example.com/x	0.1s`
    if (t.starts_with("ok ") || t.starts_with("ok\t") || t.starts_with("--- PASS: "))
        && !low.contains("[no tests to run]")
    {
        return Some(1);
    }
    // pytest, Jest, Vitest, Playwright, nextest, PHPUnit, RSpec, Mocha
    let summary = low.contains("test")
        || t.starts_with('=')
        || low.contains(" passed in ")
        || (low.contains(" passed (") && low.ends_with("s)"));
    if summary {
        let sum: Option<u64> = ["passed", "failed"]
            .iter()
            .filter_map(|w| count_of(&low, w))
            .reduce(|a, b| a + b);
        if sum.is_some() {
            return sum;
        }
        if low.starts_with("ok (") {
            return count_of(&low, "tests").or_else(|| count_of(&low, "test"));
        }
    }
    if low.contains(" examples, ") || low.contains(" example, ") {
        return count_of(&low, "examples").or_else(|| count_of(&low, "example"));
    }
    if low.contains(" passing") {
        return count_of(&low, "passing");
    }
    None
}

/// The file a program says is not there, when it is one of tests.
fn missing_test(line: &str) -> Option<&str> {
    let t = line.trim();
    let quoted = |rest: &'static str, end: char| -> Option<&str> {
        let from = t.find(rest)? + rest.len();
        t[from..].split(end).next()
    };
    // pytest, node --test, cargo test --test: these look for tests only.
    let of_tests = t
        .split_once("file or directory not found: ")
        .map(|(_, f)| f)
        .or_else(|| quoted("Could not find '", '\''))
        .or_else(|| quoted("no test target named `", '`'));
    if of_tests.is_some_and(|f| !f.trim().is_empty()) {
        return of_tests.map(str::trim);
    }
    let any = quoted("Cannot find module '", '\'')
        .or_else(|| quoted("can't open file '", '\''))
        .or_else(|| {
            // `bash: tests/a.sh: No such file or directory`
            let said = t.strip_suffix(": No such file or directory")?;
            said.rsplit(": ").next()
        })?;
    let low = any.to_lowercase();
    // A folder or a name of tests, not any file whose name happens to hold the letters.
    let named = low.split('/').any(|part| {
        part.split(|c: char| !c.is_alphanumeric())
            .any(|w| ["test", "tests", "spec", "specs"].contains(&w))
    });
    (named && !any.contains(' ')).then_some(any)
}

impl TestWords {
    /// `cut`: a part of the output may be missing, cut off by a program such as `tail`.
    pub(super) fn read(output: &str, cut: bool) -> TestWords {
        let mut found = TestWords::default();
        // Rust's examples in comments are tried last, and most crates have none: when what stood before is cut off,
        // that says nothing of the tests.
        let mut in_docs = false;
        for line in output.lines() {
            in_docs = (in_docs || line.trim_start().starts_with("Doc-tests "))
                && !line.trim_start().starts_with("Running ");
            if let Some(f) = missing_test(line) {
                found.missing.get_or_insert_with(|| f.to_string());
            }
            if super::check_fix::names_a_test(line) {
                found.spoken = true;
                found.ran = true;
            }
            let count = tests_run(line);
            if count.is_some_and(|n| n > 0) {
                found.spoken = true;
                found.ran = true;
                continue;
            }
            let low = line.to_lowercase();
            let says_none = NO_TESTS.iter().any(|w| {
                // "10 passing" holds "0 passing".
                low.match_indices(w).any(|(at, _)| {
                    !w.starts_with('0') || !low[..at].ends_with(|c: char| c.is_ascii_digit())
                })
            });
            // Lines a person's own command may print too are a test program's only beside its other words.
            if count == Some(0) || says_none {
                found.spoken = true;
                if !(cut && in_docs) {
                    found.none.get_or_insert_with(|| line.trim().to_string());
                }
            }
        }
        if found.ran {
            found.none = None;
        }
        found.spoken |= found.missing.is_some();
        found
    }

    /// That nothing was tested, in words, when that is so.
    pub(super) fn nothing(&self, cut: bool) -> Option<String> {
        if self.ran {
            return None;
        }
        if let Some(file) = &self.missing {
            return Some(format!(
                "the test file {file} is not there, so nothing was tested in it"
            ));
        }
        let none = self.none.as_ref()?;
        let none = super::clip(none, 120);
        Some(if cut {
            format!("what is left of its output shows no test that ran (it says \"{none}\")")
        } else {
            format!("nothing was tested: its output says \"{none}\"")
        })
    }
}

/// Said when a command of the person's fails by a part that was not looked at before: what is different, and how to put
/// it right.
pub(super) const MAY_FAIL: &str =
    ". Workroom looked only at the last part before; now each part counts. There are two \
    ways to put it right: fix what failed, or, if this part may fail, say so in the command with \
    `|| true` after it (in a pipe: `(PART || true) | ...`)";

/// How a check ended, for the person and the agent.
#[derive(Debug, PartialEq)]
pub(super) struct Verdict {
    pub state: &'static str,
    pub why: String,
}

/// `code`: what the command ended with. `cut`: a program such as `tail` may have left a part of its output out.
/// `own`: it is the project's own check, whose end is the person's word: anything but 0 is a failure, and one that
/// always passed and does not now is told why.
pub(super) fn of_check(ends: &Ends, code: i32, output: &str, cut: bool, own: bool) -> Verdict {
    let read = failures(output);
    let tests = TestWords::read(output, cut);
    let nothing = tests.nothing(cut);
    let named = failures_words(&read, tests.spoken);
    let and_nothing = nothing.as_ref().map_or(String::new(), |n| format!("; {n}"));
    let verdict = |state, why| Verdict { state, why };
    let filtered = ends.answer.as_ref().is_some_and(|a| a.filter);
    if code != 0 && (own || ends.answer.is_none()) {
        let part = match &ends.answer {
            Some(a) => format!(", which is how `{}` says that it {}", a.text, says(a.says)),
            None if ends.many && !ends.last.is_empty() => format!(" (`{}` did)", ends.last),
            None => String::new(),
        };
        // 128 and signal 31, as a shell and bubblewrap hand it on.
        let bad_call = if code == 159 {
            format!(", {}", super::parts::BAD_CALL)
        } else {
            String::new()
        };
        let mut others = ends.clone();
        others
            .failed
            .retain(|f| f.text != ends.last || f.code != code);
        let others = match others.failed_words() {
            w if w.is_empty() => w,
            w => format!("; before that {w}"),
        };
        return verdict(
            "failed",
            format!("it ended with {code}{part}{bad_call}{others}{named}{and_nothing}"),
        );
    }
    if !ends.failed.is_empty() {
        let words = ends.failed_words();
        // The command's own word was an answer, or 0: neither tells of the part that failed.
        let last = if code == 0 {
            format!(", though the last part, `{}`, ended with 0", ends.last)
        } else {
            String::new()
        };
        if ends.failed.iter().all(|f| matches!(f.code, 126 | 127)) {
            return verdict("error", format!("{words}{last}"));
        }
        let cutters = ends.failed.iter().map(|f| f.cut_by.as_ref());
        if let (Some(by), true, true) = (
            cutters
                .collect::<Option<Vec<_>>>()
                .and_then(|c| c.first().copied()),
            named.is_empty(),
            nothing.is_none(),
        ) {
            return verdict(
                "unsure",
                format!(
                    "{words}, which may only be because `{by}` stopped reading before its end: whether it failed is \
                     not known"
                ),
            );
        }
        let new_rule = if own && code == 0 { MAY_FAIL } else { "" };
        return verdict(
            "failed",
            format!("{words}{last}{named}{and_nothing}{new_rule}"),
        );
    }
    // Nothing failed that could be seen. What else is known? The project's own check goes by how its parts ended: a
    // passing test may log an error on purpose, and then no change of the work would ever make it pass. What its
    // output names is told beside it. An agent's command is one it put together itself, and it can write another.
    let what = named.trim_start_matches("; ");
    let what = what.trim_start_matches("its output says that this failed: ");
    let unseen = ends.unjudged.is_some() || (tests.spoken && !ends.cut.is_empty());
    if own && !unseen {
        let mut beside = Vec::new();
        if !named.is_empty() {
            beside.push(format!("its output also names a failure: {what}"));
        }
        beside.extend(nothing.map(|n| format!("but {n}")));
        return verdict("passed", beside.join("; "));
    }
    let mut known = Vec::new();
    if let Some(why) = ends.unjudged_words() {
        known.push(why);
    }
    if !named.is_empty() {
        known.push(if known.is_empty() {
            format!("no part of it ended with an error, but its output names a failure: {what}")
        } else {
            format!("its output names a failure: {what}")
        });
    }
    known.extend(nothing);
    if let Some((program, by)) = ends
        .cut
        .first()
        .filter(|_| tests.spoken && known.is_empty())
    {
        known.push(format!(
            "`{by}` stopped reading before `{program}` was done, so what came after is not known"
        ));
    }
    if !known.is_empty() {
        return verdict("unsure", known.join("; "));
    }
    match &ends.answer {
        Some(a) if !filtered => verdict(
            "unsure",
            format!(
                "nothing failed; it ended with 1, which is how `{}` says that it {}",
                a.text,
                says(a.says)
            ),
        ),
        Some(a) => verdict(
            "passed",
            format!(
                "nothing failed; `{}` {}, and ends with 1 then",
                a.text, a.says
            ),
        ),
        None => verdict("passed", String::new()),
    }
}

/// "found no line", after "says that it"; an answer has words of its own.
fn says(what: &str) -> &str {
    if what == "the answer is no" {
        "is not so"
    } else {
        what
    }
}

/// How a command of the person's that is no check ended when its own end was 0 (the setup, the step after Finish, a
/// workflow's command, the quick check): what failed in it, or else what cannot be said for sure. What it printed is
/// not read.
pub(super) fn of_parts(ends: &Ends) -> Result<Option<String>, String> {
    let (cut, failed): (Vec<_>, Vec<_>) = ends.failed.iter().partition(|f| f.cut_by.is_some());
    if !failed.is_empty() {
        return Err(format!(
            "{}, though the last part, `{}`, ended with 0",
            ends.failed_words(),
            ends.last
        ));
    }
    if let Some(f) = cut.first() {
        return Ok(Some(format!(
            "{}, which may only be because `{}` stopped reading before its end",
            ends.failed_words(),
            f.cut_by.as_deref().unwrap_or("")
        )));
    }
    Ok(ends.unjudged_words())
}

#[cfg(test)]
mod tests;
