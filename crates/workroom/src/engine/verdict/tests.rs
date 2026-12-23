//! Real commands through the real shell, and the mark each gets.

use super::*;
use crate::engine::parts::run_for_test;

fn judged(command: &str, own: bool) -> (&'static str, String) {
    let (followed, code, output, said) = run_for_test(command);
    let ends = followed.judge(code, &said);
    let end = of_check(&ends, code, &output, followed.leaves_out(), own);
    (end.state, end.why)
}

/// Runs an agent's `command`: its mark must be `state`, and its words hold `words`.
fn expect(command: &str, state: &str, words: &str) {
    let (got, why) = judged(command, false);
    assert!(
        got == state && why.contains(words),
        "{command}\n  is {got}: {why}\n  not {state}: {words}"
    );
}

#[test]
fn a_program_that_fails_before_tail_fails_the_command() {
    expect(
        "sh -c 'echo some words; exit 101' | tail -60",
        "failed",
        "`sh -c 'echo some words; exit 101'` ended with 101, though the last part, `tail -60`, ended with 0",
    );
}

#[test]
fn a_32_bit_program_that_the_sandbox_ended_is_said_in_plain_words() {
    // What a shell and bubblewrap hand on for a program ended by signal 31.
    let ended = "sh -c 'exit 159'";
    expect(ended, "failed", "it ended with 159");
    expect(ended, "failed", "the sandbox runs no 32-bit programs");
    let before = format!("{ended}; echo done");
    expect(&before, "failed", "the sandbox runs no 32-bit programs");
}

#[test]
fn a_failing_command_before_one_that_works_fails_the_command() {
    expect("sh -c 'exit 2'; echo done", "failed", "ended with 2");
    expect(
        "sh -c 'exit 2'; sh -c 'exit 5'",
        "failed",
        "it ended with 5 (`sh -c 'exit 5'` did); before that `sh -c 'exit 2'` ended with 2",
    );
    expect("no-such-program 2>&1 | tail -3", "error", "is not there");
}

#[test]
fn what_is_no_failure_passes() {
    expect("echo ok 1 | grep -v '^ok'", "passed", "nothing failed");
    expect("seq 100000 | head -1", "passed", "");
    expect("false || echo went on", "passed", "");
    expect("if false; then echo a; fi; echo b", "passed", "");
    expect(
        "diff /etc/passwd /dev/null >/dev/null; echo b",
        "passed",
        "",
    );
    // Its own end is 1, and nobody failed: what it says is told, and it is no pass.
    expect(
        "diff /etc/passwd /dev/null >/dev/null",
        "unsure",
        "found a difference",
    );
}

#[test]
fn a_missing_test_file_tested_nothing() {
    expect(
        "bash tests/not_there_test.sh 2>&1 || true",
        "unsure",
        "the test file tests/not_there_test.sh is not there, so nothing was tested in it",
    );
    expect(
        "bash tests/not_there_test.sh | tail -3",
        "error",
        "`bash tests/not_there_test.sh` ended with 127",
    );
    expect(
        "echo 'ERROR: file or directory not found: tests/a.py'; exit 4",
        "failed",
        "the test file tests/a.py is not there, so nothing was tested in it",
    );
}

#[test]
fn a_runner_that_ran_no_tests_tested_nothing() {
    for said in [
        "running 0 tests\\n\\ntest result: ok. 0 passed; 0 failed; 0 ignored; 12 filtered out",
        "========= no tests ran in 0.01s =========",
        "testing: warning: no tests to run\\nok  \\tx\\t0.1s [no tests to run]",
        "Ran 0 tests in 0.000s\\n\\nOK",
        "  0 passing (2ms)",
    ] {
        expect(
            &format!("printf '{said}\\n'"),
            "unsure",
            "nothing was tested: its output says",
        );
    }
    // One of many that ran none, and the other did.
    expect(
        "printf 'running 0 tests\\ntest result: ok. 0 passed; 0 failed\\nrunning 3 tests\\ntest result: ok. 3 passed; 0 failed\\n'",
        "passed",
        "",
    );
    expect("echo '10 passing (2ms)'", "passed", "");
}

#[test]
fn a_failure_read_in_the_output_is_never_a_pass() {
    expect(
        "echo 'test a::b ... FAILED'",
        "unsure",
        "no part of it ended with an error, but its output names a failure: 1 test failed: a::b",
    );
    expect(
        "echo 'error: could not read it'; true",
        "unsure",
        "it says: error: could not read it",
    );
}

#[test]
fn a_command_with_no_tests_is_never_said_to_have_any() {
    for command in [
        "printf '3\\n4\\n' | awk '{s+=$1} END {print s}'",
        "echo a banned word | grep -c banned",
        "echo a banned word | grep -v banned",
        "echo a banned word | grep missing",
        "sh -c 'echo FAILED row 3; exit 1' | tail -2",
        "echo 'FAILED row 3: the sum is wrong'",
        "echo 'the latest protest is over'; false; echo b",
        "cat /no/such/table.csv",
        "echo a & echo b",
        "exit 3",
    ] {
        for own in [false, true] {
            let (state, why) = judged(command, own);
            let said = why.replace(command, "").to_lowercase();
            assert!(!said.contains("test"), "{command} is {state}: {why}");
        }
    }
    expect("printf '3\\n4\\n' | sort -n | tail -1", "passed", "");
}

#[test]
fn what_only_its_last_part_decided_is_said() {
    let run = |bash: bool| {
        let command = "sh look.sh | tail -5";
        let ends = crate::engine::parts::Followed::new(command, bash).judge(0, &[]);
        of_check(&ends, 0, "all fine\n", true, false)
    };
    let end = run(false);
    assert_eq!(end.state, "unsure");
    assert!(
        end.why
            .starts_with("it ended without an error, but only its last part, `tail -5`, decided"),
        "{}",
        end.why
    );
    expect("sh -c 'exit 3' & echo b", "unsure", "in the background");
}

#[test]
fn a_projects_own_check_that_always_passed_is_told_what_is_new() {
    let (state, why) = judged("sh -c 'exit 2' | tee /dev/null", true);
    assert_eq!(state, "failed");
    for words in [
        "ended with 2",
        "looked only at the last part before",
        "fix what failed",
        "`(PART || true) | ...`",
    ] {
        assert!(why.contains(words), "{words}: {why}");
    }
    // What the words say to do puts it right.
    assert_eq!(
        judged("(sh -c 'exit 2' || true) | tee /dev/null", true).0,
        "passed"
    );
    // Its own end is the person's word, as it always was.
    let (state, why) = judged("grep -q x /dev/null", true);
    assert_eq!(state, "failed");
    assert!(
        why.contains("found no line") && !why.contains("before;"),
        "{why}"
    );
}

/// Nothing an agent does to the work takes these words out of the output, so they would keep the check from passing.
#[test]
fn a_projects_own_check_goes_by_its_parts_and_tells_what_its_output_names() {
    let own = |command: &str, state: &str, words: &str| {
        let (got, why) = judged(command, true);
        assert!(
            got == state && why.contains(words),
            "{command} is {got}: {why}"
        );
    };
    own(
        "echo 'ERROR: could not read it'; true",
        "passed",
        "its output also names a failure: could not read it",
    );
    own(
        "echo 'running 0 tests'; true",
        "passed",
        "but nothing was tested",
    );
    for quiet in ["echo 'FAIL: 0'; true", "echo 'ERROR: none'; true"] {
        assert_eq!(judged(quiet, true), ("passed", String::new()), "{quiet}");
        assert_eq!(judged(quiet, false), ("passed", String::new()), "{quiet}");
    }
    // Only when every part was judged.
    own(
        "sh -c 'exit 3' & echo 'FAIL: x'",
        "unsure",
        "its output names a failure",
    );
    own(
        "echo 'FAIL: x'; false; true",
        "failed",
        "`false` ended with 1",
    );
}

#[test]
fn a_persons_command_that_is_no_check_is_judged_by_its_parts_alone() {
    let end = |command: &str| {
        let (followed, code, _, said) = run_for_test(command);
        assert_eq!(code, 0, "{command}");
        of_parts(&followed.judge(code, &said))
    };
    assert_eq!(end("echo 'test a ... FAILED' | tail -1"), Ok(None));
    assert!(end("false; echo b")
        .unwrap_err()
        .contains("`false` ended with 1"));
    assert!(end("false & echo b").unwrap().is_some());
}
