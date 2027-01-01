//! Real commands through the real shell: what they print and how they end is what it was, and each part's end is known.

use std::process::Command;

use super::*;
use crate::engine::shell;

fn ran(argv: &[OsString]) -> (i32, Vec<u8>, Vec<u8>) {
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = testdir::TestDir::new("workroom", &format!("parts-{n}"));
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(dir.path())
        .env("LC_ALL", "C")
        .output()
        .expect("the shell starts");
    (out.status.code().unwrap_or(-1), out.stdout, out.stderr)
}

/// How `command` ended, both of its outputs, and how its parts did: run as a project's command is.
fn run(command: &str) -> (i32, String, Ends) {
    let (followed, code, said, lines) = run_for_test(command);
    let ends = followed.judge(code, &lines);
    (code, said, ends)
}

/// The same, with what bash said of the parts as it is.
pub(in crate::engine) fn run_for_test(command: &str) -> (Followed, i32, String, Vec<String>) {
    let (followed, argv) = shell::followed(command);
    let (code, mut said, errors) = ran(&argv);
    let mut sieve = followed.sieve();
    // In small pieces, as a pipe may give it.
    for piece in errors.chunks(7) {
        said.extend(sieve.pass(piece));
    }
    let (rest, lines) = sieve.end();
    said.extend(rest);
    let said = String::from_utf8_lossy(&said).into_owned();
    (followed, code, said, lines)
}

/// What a program answers stays an answer when something else hands its end on. `grep x f` finds nothing in `f`.
#[test]
fn an_answer_that_is_handed_on_is_no_failure() {
    let mut wrong = Vec::new();
    for command in [
        // An assignment.
        "x=$(grep x f)",
        "n=$(grep -c TODO f); echo \"$n left\"",
        "x=`grep x f`",
        "x=$(echo a | grep x)",
        "x=$(echo a)$(grep x f)",
        "x=\"$(grep x f)\" y=$(grep y f)",
        "a=($(grep x f))",
        "export x=$(grep x f)",
        "declare x=$(grep x f)",
        "f() { local x=$(grep x f); echo $x; }; f",
        "f() { local x; x=$(grep x f); }; f",
        "for i in 1 2; do x=$(grep $i f); done",
        "echo a | while read r; do x=$(grep $r f); done",
        // A function, with `return` or without.
        "f() { grep x f; }; f",
        "f() { grep x f; return $?; }; f",
        "f() { grep x f; return; }; f",
        "f() { grep x f; rc=$?; return $rc; }; f",
        "f() { grep x f; return $?; }; g() { f; return $?; }; g",
        "f() { grep x f; return $?; }; x=$(f)",
        "count() { grep -c $1 f; }; a=$(count x); b=$(count y)",
        "g() { echo a | grep x | cat; }; g",
        "(grep x f; exit $?)",
        // A job.
        "grep x f & wait $!",
        "grep x f & p=$!; wait $p",
        "(grep x f) & wait $!",
        "for i in 1 2; do grep $i f & p=$!; wait $p; done",
        // An `eval`.
        "eval 'grep x f'",
        "eval \"grep x $PWD/f\"",
        "eval 'x=$(grep x f)'",
        // A pipe that ends with the error of any of its programs.
        "set -o pipefail; echo a | grep x | cat",
        "set -o pipefail; for p in a b; do echo $p; grep x f | cat; done",
        "set -o pipefail; for p in a b; do echo $p; echo $p | grep x | cat; done",
        "set -o pipefail; f() { echo a | grep x | cat; }; f; echo b; f",
        "set -o pipefail; f() { echo a | grep x | cat; return $?; }; f",
        "set -o pipefail; { echo a | grep x | cat; }",
        "set -o pipefail; (echo a | grep x | cat)",
        "(set -o pipefail; echo a | grep x | cat)",
        "set -o pipefail; x=$(echo a | grep x | cat)",
        "set -o pipefail; (echo a | grep x | cat) & wait $!",
        "set -o pipefail; echo a | (grep x) | cat",
    ] {
        for after in ["echo b", "exit 0"] {
            let command = format!("echo a > f; {command}; {after}");
            let (code, _, ends) = run(&command);
            if code != 0 || !ends.failed.is_empty() || ends.unjudged.is_some() {
                wrong.push(format!("{command}: {code} {ends:?}"));
            }
        }
        // As the last command its end is the command's own, and an answer still.
        let command = format!("echo a > f; {command}");
        let (code, _, ends) = run(&command);
        if !ends.failed.is_empty() || (code != 0) != ends.answer.is_some() {
            wrong.push(format!("{command}: {code} {ends:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// With `pipefail` too, a program that ended as `head` read no further is one that was cut off.
#[test]
fn a_program_cut_off_under_pipefail_is_no_failure() {
    for command in ["yes | head -1", "f() { yes | head -1; }; f"] {
        let (code, _, ends) = run(&format!("set -o pipefail; {command}; echo b"));
        assert_eq!(
            (code, &ends.failed, &ends.unjudged),
            (0, &Vec::new(), &None)
        );
        assert_eq!(ends.cut, [("yes".into(), "head -1".into())], "{command}");
    }
}

/// Handed on or not, a failure is one: some program's name and end is said, or else that it is not known.
#[test]
fn a_failure_that_is_handed_on_stays_one() {
    let mut wrong = Vec::new();
    for (command, text, code) in [
        // `grep` ends with 2 when it could not look.
        ("x=$(grep x none)", "x=$(grep x none)", 2),
        ("f() { grep x none; return $?; }; f", "return $?", 2),
        ("grep x none & wait $!", "wait $!", 2),
        ("eval 'grep x none'", "eval 'grep x none'", 2),
        ("x=$(false)", "x=$(false)", 1),
        ("x=$(echo a)$(false)", "x=$(echo a)$(false)", 1),
        ("x=$(grep x f)$(false)", "x=$(grep x f)$(false)", 1),
        ("x=$(false)$(grep x f)", "false", 1),
        ("x=$(false)$(echo a)", "false", 1),
        ("f() { false; return $?; }; f", "return $?", 1),
        ("(grep x none) & wait $!", "wait $!", 2),
        ("f() { echo a; false; echo c; }; x=$(f)", "false", 1),
        ("false & wait $!", "wait $!", 1),
        ("false & p=$!; grep x f & wait $p", "wait $p", 1),
        ("eval 'false'", "eval 'false'", 1),
        (
            "grep x f; while read r; do echo; done < none",
            "while read r; do echo; done",
            1,
        ),
        ("set -o pipefail; false | cat", "false", 1),
        ("set -o pipefail; false | grep x | cat", "false", 1),
        ("set -o pipefail; echo a | false | grep a", "false", 1),
        (
            "set -o pipefail; g() { grep x none | cat; }; g",
            "grep x none",
            2,
        ),
        (
            "set -o pipefail; g() { echo a | false | cat; }; g",
            "false",
            1,
        ),
        ("set -o pipefail; echo a | (exit 3) | cat", "(exit 3)", 3),
        (
            "set -o pipefail; echo a | grep x | cat; { echo; } < none",
            "{ echo; }",
            1,
        ),
        (
            "set -o pipefail; echo a | cat; { echo; } < none",
            "{ echo; }",
            1,
        ),
        ("echo a | grep x | cat; { echo; } < none", "{ echo; }", 1),
    ] {
        let command = format!("echo a > f; {command}; echo b");
        let (end, _, ends) = run(&command);
        let named = ends
            .failed
            .iter()
            .any(|f| f.text.starts_with(text) && f.code == code);
        if end != 0 || !named {
            wrong.push(format!("{command}: {end} {ends:?}"));
        }
    }
    // What stands behind the end cannot be told for all of these: they have not passed.
    for command in [
        "f() { grep x f; return 1; }; f",
        "f() { false; rc=$?; grep x f; return $rc; }; f",
        "f() { grep x f; while read r; do echo; done < none; }; f",
        "x=$(grep x f)$(< none)",
        "(grep x none) & wait",
        "false & grep x f & for p in $(jobs -p); do wait $p; done",
        "echo 'set -o pipefail' > env; . ./env; echo a | false | cat",
    ] {
        let command = format!("echo a > f; {command}; echo b");
        let (end, _, ends) = run(&command);
        if end != 0 || (ends.failed.is_empty() && ends.unjudged.is_none()) {
            wrong.push(format!("{command}: {end} {ends:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Past what is followed, bash only says what failed.
#[test]
fn a_pipe_past_what_is_followed_is_judged_by_its_programs() {
    let many = format!(
        "set -o pipefail; for i in $(seq {}); do :; done",
        bash::MOST
    );
    for (last, text) in [
        ("echo a | grep x | cat", None),
        ("f() { echo a | grep x | cat; }; f", None),
        ("echo a | false | cat", Some("false")),
    ] {
        let (code, _, ends) = run(&format!("{many}; {last}; echo b"));
        let failed: Vec<&str> = ends.failed.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(code, 0);
        assert_eq!(failed, Vec::from_iter(text), "{last}");
        assert!(ends.unjudged.is_some(), "{last}");
    }
}

/// Bash's `ERR` trap tells of these, and nothing else does.
#[test]
fn what_only_bash_s_err_trap_tells_of_is_a_failure() {
    const ROWS: &str = "while IFS=, read -r a b; do echo $a; done";
    const LOOP: &str = "while read r; do echo $r; done";
    let mut wrong = Vec::new();
    for (command, text, code) in [
        // A loop whose file is not there, inside another loop, a function or a `case`.
        (
            format!("for f in jan.csv feb.csv; do {ROWS} < $f; done; echo 'all rows add up'"),
            ROWS,
            1,
        ),
        (
            format!("echo 1,2 >feb.csv; for f in jan.csv feb.csv; do {ROWS} < $f; done; echo b"),
            ROWS,
            1,
        ),
        (
            format!("f() {{ {LOOP} <missing; echo in; }}; f; echo b"),
            LOOP,
            1,
        ),
        (
            format!("case a in a) {LOOP} <missing;; esac; echo b"),
            LOOP,
            1,
        ),
        (
            format!("g() {{ case $1 in a) {LOOP} <missing;; esac; return 0; }}; g a; echo b"),
            LOOP,
            1,
        ),
        // A program inside a function that ends well by its own word.
        (
            "report() { echo \"total: $(python3 total.py)\"; return 0; }; report; echo done".into(),
            "python3 total.py",
            2,
        ),
        (
            "g() { local x=$(sh -c 'exit 4'); return 0; }; g; echo b".into(),
            "sh -c 'exit 4'",
            4,
        ),
        // A group in brackets whose file is not there.
        (
            "(python3 v.py) < missing.csv; echo b".into(),
            "( python3 v.py ) < missing.csv",
            1,
        ),
        (
            "echo a; (python3 v.py) < missing.csv; echo b".into(),
            "( python3 v.py ) < missing.csv",
            1,
        ),
        // A redirection that stands alone.
        ("> /no/such/x; echo b".into(), "> /no/such/x", 1),
        ("echo a; > /no/such/x; echo b".into(), "> /no/such/x", 1),
    ] {
        let found = failed(&command);
        if found != [(text.to_string(), code)] {
            wrong.push(format!("{command}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Good commands in which bash's `ERR` trap tells of an end all the same: an answer, an end that the next command
/// looks at, one that `!` turns round, that of what the command itself ended.
#[test]
fn what_bash_s_err_trap_tells_of_is_not_always_a_failure() {
    let mut wrong = Vec::new();
    for command in [
        "grep -q x /dev/null; echo b",
        "timeout 5 grep x /dev/null; echo b",
        "for i in 1 2 3; do grep $i /dev/null; done; echo b",
        "trap 'rm -f x' EXIT; grep x /dev/null; echo b",
        "diff /dev/null /etc/passwd >/dev/null; echo b",
        "diff <(echo a) <(echo b) >/dev/null; echo b",
        "command -v no-such; echo b",
        "for i in 1 2; do [ $i = 1 ]; done; echo b",
        "[[ a = b ]]; echo b",
        "((0)); echo b",
        "let n=0; echo b",
        "read x </dev/null; echo b",
        // More than the highest number Linux gives a process.
        "kill 4194305; echo b",
        // Once it has begun: killed in its first moment, it may end with 0 for bash.
        "sleep 5 & sleep 0.3; kill $!; wait $!; echo b",
        "(grep -q x /dev/null); echo b",
        "(cd / && [ -d nope ]); echo b",
        "(sleep 0.1; grep -q x /dev/null) & wait; echo b",
        "f() { [ -f no ] && echo a; }; f; echo b",
        "f() { [ -f no ]; }; f; echo b",
        "f() { grep -q x /dev/null; }; f | cat; echo b",
        "f() { local x=$(grep x /dev/null); echo \"$x\"; }; f; echo b",
        "echo $(grep x /dev/null); echo b",
        "printf 'a\\nb\\n' | while read r; do grep -q z <<<$r; done; echo b",
        "sh -c 'exit 3'; [ $? -eq 3 ] && echo as-it-should",
        "sh -c 'exit 3'; rc=$?; if [ $rc -ne 3 ]; then exit 1; fi",
        "sh -c 'exit 5'; case $? in 5) echo ok;; esac",
        "f() { return 3; }; f; [ $? -eq 3 ] && echo ok",
        "(exit 3); rc=$?; [ $rc = 3 ]; echo b",
        "x=$(sh -c 'exit 3'); rc=$?; [ $rc = 3 ] && echo b",
        "f() { x=$(sh -c 'exit 3'); rc=$?; [ $rc = 3 ] && echo b; return 0; }; f; echo c",
        "while read r; do echo $r; done <missing; [ $? = 1 ] && echo none",
        "! (false); echo b",
        "f() { false; }; ! f; echo b",
        "! if true; then false; else echo a; fi; echo b",
        "! for i in 1; do false; done; echo b",
        "echo 'false; true' >env.sh; . ./env.sh; echo b",
    ] {
        let (followed, code, _, lines) = run_for_test(command);
        let ends = followed.judge(code, &lines);
        let told = lines.iter().any(|l| l.starts_with("E\u{1f}"));
        if !told || code != 0 || !ends.failed.is_empty() || ends.unjudged.is_some() {
            wrong.push(format!("{command}: told {told}, {code} {ends:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_difference_that_git_finds_is_an_answer_and_a_call_it_cannot_make_is_no_signal() {
    let repo = "git init -q . && echo a >a && git add a; echo b >a; git diff --quiet; echo b";
    assert_eq!(failed(repo), []);
    let (_, _, ends) = run("cd /; git diff --quiet; echo b");
    assert_eq!(ends.failed_words(), "`git diff --quiet` ended with 129");
}

fn failed(command: &str) -> Vec<(String, i32)> {
    let (_, _, ends) = run(command);
    let mut found: Vec<_> = ends.failed.into_iter().map(|f| (f.text, f.code)).collect();
    found.extend(ends.unjudged.map(|why| (why, -1)));
    found
}

#[test]
fn a_failure_in_any_part_is_named() {
    let mut wrong = Vec::new();
    for (command, text, code) in [
        ("sh -c 'exit 101' | tail -5", "sh -c 'exit 101'", 101),
        ("sh -c 'exit 2'; echo done", "sh -c 'exit 2'", 2),
        ("false && echo a; echo b", "false", 1),
        ("echo a && false; echo b", "false", 1),
        (
            "(cd / && sh -c 'exit 3' | cat); echo b",
            "sh -c 'exit 3'",
            3,
        ),
        ("cd / && false | tail -1", "false", 1),
        ("false | tail -1 && echo built", "false", 1),
        ("false | tee /dev/null | cat", "false", 1),
        (
            "for i in 1 2 3; do sh -c \"exit $((i % 2 * 5))\"; done; echo b",
            "sh -c \"exit $((i % 2 * 5))\"",
            5,
        ),
        (
            "printf 'a\\nb\\n' | while read -r x; do test $x = c; false; done; echo b",
            "false",
            1,
        ),
        ("f() { false; echo in; }; f; echo b", "false", 1),
        ("f() { return 4; }; f | cat", "f", 4),
        ("f() { return 4; }; f; g() { true; }; g", "return 4", 4),
        (
            "for i in 1 2; do (sh -c 'exit 8'); echo b; done",
            "sh -c 'exit 8'",
            8,
        ),
        ("false; g() { true; }; g", "false", 1),
        (
            "{ echo a; sh -c 'exit 7'; } | cat",
            "{ echo a; sh -c 'exit 7'; }",
            7,
        ),
        ("n=$(sh -c 'exit 6' | cat); echo $n", "sh -c 'exit 6'", 6),
        ("echo $(sh -c 'exit 6')", "sh -c 'exit 6'", 6),
        ("f() { true; false | cat; }; f; echo b", "false", 1),
        ("f() { false | cat; }; f | cat", "false", 1),
        ("cat <(sh -c 'exit 6'); echo b", "sh -c 'exit 6'", 6),
        ("(echo a; false) & wait; echo b", "false", 1),
        ("(echo a; exit 3) & wait; echo b", "exit 3", 3),
        ("(exit 3) & echo b", "exit 3", 3),
        ("sh -c 'exit 9' & wait $!; echo b", "wait $!", 9),
        ("trap 'echo bye; echo two' EXIT; false | cat", "false", 1),
        (
            "grep -q x /no/such/file; echo b",
            "grep -q x /no/such/file",
            2,
        ),
        ("if false | true; then echo a; fi", "false", 1),
        ("false\necho b", "false", 1),
        (
            "make -f /no/such/file 2>/dev/null; echo \"exit $?\"",
            "make -f /no/such/file 2>/dev/null",
            2,
        ),
        (
            "no-such-program 2>&1 | tail -3",
            "no-such-program 2>&1",
            127,
        ),
        ("false; exec true", "false", 1),
        ("cat <<X | false | cat\na | b; c\nX\n", "false", 1),
        ("case a in a) false;; b) echo;; esac; echo b", "false", 1),
        (
            "while read r; do echo $r; done < missing.csv; echo 'all rows add up'",
            "while read r; do echo $r; done",
            1,
        ),
        ("{ echo a; } <missing; echo b", "{ echo a; }", 1),
        (
            "f() { while read r; do echo $r; done <missing; }; f; echo b",
            "f",
            1,
        ),
        ("cat <<X\n$(false)\nX\necho b", "false", 1),
        (
            "cat <<X\n`sh -c 'exit 4'` a\nX\necho b",
            "sh -c 'exit 4'",
            4,
        ),
        ("echo $((1 + $(echo 2; false))); echo b", "false", 1),
        ("echo \"ERR $(false)\"; echo b", "false", 1),
        ("f() { echo \"$(false) x\"; }; f; echo b", "false", 1),
        (
            "log() { echo \"$(date) $1\"; }; log a; false; log b",
            "false",
            1,
        ),
        (
            "cleanup() { rm -f x; }; trap cleanup EXIT; false | cat; echo b",
            "false",
            1,
        ),
        (
            "{ false && echo x; } | cat; echo b",
            "{ false && echo x; }",
            1,
        ),
        ("f() { false; }; f | cat; echo b", "f", 1),
        ("set -u; false | cat; echo b", "false", 1),
        (
            "x='sh -c \"exit 3\"'; eval \"$x\"; echo b",
            "eval \"$x\"",
            3,
        ),
    ] {
        let found = failed(command);
        if !found.contains(&(text.to_string(), code)) {
            wrong.push(format!("{command}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_end_that_is_no_failure_is_not_one() {
    let mut wrong = Vec::new();
    for command in [
        "echo ok | grep -v '^ok' | cat",
        "echo ok | grep -v '^ok'; echo b",
        "seq 100000 | head -1",
        "seq 100000 | grep -q 5; echo b",
        "false || echo b",
        "(false) || echo b",
        "false || { echo b; }; echo c",
        "echo a && false || echo b",
        "if false; then echo a; fi; echo b",
        "if false; then echo a; else echo b; fi",
        "if false; then echo a; elif true; then echo b; fi",
        "while false; do echo a; done; echo b",
        "until true; do echo a; done",
        "n=0; until [ $n -ge 3 ]; do n=$((n+1)); done; echo $n",
        "! false; echo b",
        "! true; echo b",
        "diff <(echo a) <(echo b) >/dev/null; echo b",
        "[ -f /no/such/file ] && echo a; echo b",
        "test 1 = 2; echo b",
        "command -v no-such-program; echo b",
        "sh -c 'exit 3'; [ $? -eq 3 ] && echo as-it-should",
        "sh -c 'exit 3'; rc=$?; if [ $rc -ne 3 ]; then exit 1; fi",
        "false | cat; [ ${PIPESTATUS[0]} = 1 ]",
        "f() { [ \"$1\" = x ]; }; f y || echo b",
        "for i in 1 2; do [ $i = 2 ] && echo $i; done",
        "printf 'a\\nb\\n' | while read -r x; do echo $x; done",
        "sleep 5 & kill $!; wait $!; echo b",
        "(echo a; echo b) & wait; echo c",
        "set -a; x=1; . /dev/null; echo b",
        "for ((i = 0; i < 3; i++)); do echo $i; done; echo b",
        "x=$(false) || echo b",
        "seq 3 | xargs -I{} sh -c 'echo {}'",
        "log() { echo \"$(date) $1\"; }; log a; log b",
        "f() { x=$(false) || return 1; echo \"$(date)\"; }; f || echo b; echo c",
        "cleanup() { rm -f x; }; trap cleanup EXIT; echo a; echo b",
        "trap 'rm -f x' EXIT INT TERM; ls / | wc -l",
        "echo \"ERR $(date)\"; echo b",
        "trap 'echo oops' ERR; echo a; echo b",
        "cat <<'X'\n$(false)\nX\necho b",
        "cat <<X\n\\$(false) $(date)\nX\necho $((1 + $(echo 2)))",
        "{ echo a; } <missing || echo b",
        "if while read x; do :; done <missing; then echo a; else echo b; fi; echo c",
        "printf 'a\\nb\\n' | while read r; do [ $r = c ] && echo $r; done; echo b",
        "f() { [ -f missing ] && echo a; }; f | cat; echo b",
        "x='echo a'; eval \"$x\"; echo b",
        "set -u; echo a; echo b",
        ">out; >out2 echo a; { echo c; } >out3; echo b",
    ] {
        let found = failed(command);
        if !found.is_empty() {
            wrong.push(format!("{command}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_end_of_one_that_is_an_answer_is_said_as_one() {
    let answer = |command: &str| {
        let (code, _, ends) = run(command);
        assert_eq!((code, &ends.failed[..]), (1, &[][..]), "{command}");
        let a = ends.answer.expect(command);
        (a.says, a.filter)
    };
    assert_eq!(answer("echo ok | grep -v '^ok'"), ("found no line", true));
    assert_eq!(answer("grep -q root /dev/null"), ("found no line", false));
    assert_eq!(
        answer("diff /dev/null /etc/passwd >&2"),
        ("found a difference", false)
    );
    assert_eq!(
        answer("echo a; diff /dev/null /etc/passwd"),
        ("found a difference", false)
    );
    // Said beside a failure before it, never in place of one.
    let (_, _, ends) = run("false | grep x");
    assert_eq!(ends.failed.len(), 1);
}

#[test]
fn what_cannot_be_judged_is_said() {
    let mut wrong = Vec::new();
    for (command, why) in [
        ("sh -c 'false | cat'", "a shell of its own"),
        (
            "seq 2 | xargs -I{} bash -c 'false; echo {}'",
            "a shell of its own",
        ),
        ("sh -c 'exit 3' & echo a; wait", "background"),
        ("false | cat; echo $-", "looks at the shell"),
        ("set -v; false | cat", "looks at the shell"),
        ("trap -p; false | cat", "looks at the shell"),
        ("false | cat & wait", "background"),
        ("coproc sh -c 'exit 3'; wait; echo ok", "background"),
        ("x='false | cat'; eval \"$x\"; echo hi", "as `eval` does"),
        ("trap 'false; echo x' EXIT; echo b", "its `trap`"),
        ("trap 'false | cat' EXIT; echo b", "its `trap`"),
        ("f() { false; }; trap f EXIT; echo b", "its `trap`"),
        ("f() { false; true; }; trap f EXIT; echo b", "its `trap`"),
    ] {
        let (code, said, ends) = run(command);
        let words = ends.unjudged_words().unwrap_or_default();
        if code != 0 || !words.contains(why) {
            wrong.push(format!("{command}: {code} {said} {ends:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    for command in [
        "sh -c 'true && true'",
        "bash -c 'set -euo pipefail; true | cat; true'",
        "bash -euo pipefail -c 'true | cat; true'",
    ] {
        assert_eq!(run(command).2.unjudged, None, "{command}");
    }
    let (_, _, ends) = run("false | cat; echo $-");
    assert!(ends
        .unjudged_words()
        .unwrap()
        .contains("only its last part, `echo $-`, decided"));
}

#[test]
fn with_no_bash_a_chain_is_judged_and_a_pipe_is_not() {
    let of = |command: &str| Followed::new(command, false).judge(0, &[]).unjudged;
    assert_eq!(of("make && make test"), None);
    assert_eq!(of("make test"), None);
    assert!(of("make test | tee log").is_some());
    assert!(of("make test; echo done").is_some());
}

#[test]
fn a_program_before_head_that_failed_may_have_been_cut_off() {
    let (_, _, ends) = run("sh -c 'exit 101' | head -5");
    assert_eq!(ends.failed[0].cut_by.as_deref(), Some("head -5"));
    let (_, _, ends) = run("sh -c 'exit 101' | tail -5");
    assert_eq!(ends.failed[0].cut_by, None);
    let (_, _, ends) = run("seq 100000 | head -1");
    assert_eq!(
        ends.cut,
        [("seq 100000".to_string(), "head -1".to_string())]
    );
}

/// The command prints and ends as it does with nothing asked of bash.
#[test]
fn a_followed_command_runs_as_it_was_written() {
    let mut wrong = Vec::new();
    for command in [
        "echo a; echo b >&2; exit 7",
        "false | true; echo ${PIPESTATUS[*]} $?",
        "sh -c 'exit 3' x; echo $_ $? ${PIPESTATUS[*]}",
        "f() { sh -c 'exit 3' y; }; f; echo $_ $?",
        "cat <missing | cat; echo ${PIPESTATUS[*]}; { echo a; } <missing; echo $?",
        "set -eu; f() { return 3; }; if f; then :; fi; echo a; f; echo no",
        // Only one side of the pipe writes its trace: two sides write theirs in either order.
        "set -x; false; echo a | { cat; } 2>/dev/null; echo b",
        "echo one two; echo $_",
        "mkdir -p x/y; cd $_; basename $PWD",
        "set -euo pipefail; f() { local a=1; echo $a; }; f; (exit 3) | cat; echo no",
        "set -e; x=$(false; echo hi); echo went on",
        "set -ux; a=1; f() { echo $a; }; f",
        "set -u; echo $nope",
        "set -v; echo hi",
        "trap 'echo bye' EXIT; false",
        "trap 'echo bye' EXIT; echo a | cat; exit 4",
        "trap 'echo err' ERR; false; echo b",
        "trap -p; echo $-",
        "IFS=,; x='a,b'; echo $x; false | true | true; echo \"${PIPESTATUS[*]}\"",
        "set -a; x=1; env | grep -c '^_workroom'",
        "echo $LINENO\necho $LINENO; nosuch\necho \"$BASH_COMMAND\"",
        "[[ ab =~ (.)b ]]; echo ${BASH_REMATCH[1]}",
        "read x < <(echo a); echo $x; echo $'a\\tb\\'c'",
        "cat <<'X' | tr a-z A-Z\nquoted $x | y\nX\necho end",
        "f() { return 3; }; f; echo $?; f || echo $?",
        "f() { return 4; }; f | cat; echo ${PIPESTATUS[*]}; x=$(f); echo $?; (f); echo $?; f",
        "f() { return 4; }; { f; } | cat; echo ${PIPESTATUS[*]}; f & wait $!; echo $?",
        "f() ( exit 4 ); f | f; echo ${PIPESTATUS[*]}",
        "printf 'x' | (cat; echo; exit 5); echo $?",
        "for i in 1 2 3; do [ $i = 2 ] && continue; echo $i; done",
        "exec 3>&1; echo a >&3; exec 3>&-; echo b",
        "sleep 0.1 & wait $!; echo $?; jobs",
        "echo 'unclosed",
        "echo a\nif; then\necho b",
        "kill -TERM $$",
        "exec echo replaced",
        "echo a; exec sh -c 'exit 6'",
        "printf '%s' no-line-end; printf no-end >&2",
        "printf '\\036\\037\\035' | cat; echo; printf '\\036' >&2",
        "eval 'false | true; echo ${PIPESTATUS[0]}'",
        "x=5; echo \"$((x * 2)) ${x:-$(echo no)} `echo back`\"",
    ] {
        let (code, out, err) = ran(&shell::argv(command));
        let (followed, argv) = shell::followed(command);
        let (new_code, new_out, new_err) = ran(&argv);
        let mut sieve = followed.sieve();
        let mut clean = sieve.pass(&new_err);
        clean.extend(sieve.end().0);
        let text = |b: Vec<u8>| String::from_utf8_lossy(&b).replace(followed.before(), "");
        let (now, was) = (
            (new_code, text(new_out), text(clean)),
            (code, text(out), text(err)),
        );
        if now != was {
            wrong.push(format!("{command}\n   now {now:?}\n   was {was:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_workflow_s_words_are_followed_when_they_are_bash_s() {
    let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let judge = |w: &[&str]| {
        let (followed, argv) = Followed::of_words(&words(w));
        let (code, _, errors) = ran(&argv);
        let mut sieve = followed.sieve();
        sieve.pass(&errors);
        followed.judge(code, &sieve.end().1)
    };
    let ends = judge(&["bash", "-c", "false | cat"]);
    assert_eq!(ends.failed_words(), "`false` ended with 1");
    let ends = judge(&["sh", "-c", "false | cat"]);
    assert!(ends.only_last && ends.unjudged_words().unwrap().contains("another shell"));
    assert_eq!(judge(&["sh", "-c", "true && true"]).unjudged, None);
    let (_, argv) = Followed::of_words(&words(&["echo", "a | b; c"]));
    assert_eq!(argv, ["echo", "a | b; c"].map(OsString::from));
    assert_eq!(
        judge(&["echo", "a | b; c"]),
        Ends {
            last: "echo 'a | b; c'".into(),
            ..Ends::default()
        }
    );
}

/// Commands put together at random from programs that end with a number of their own, pipes, lists, groups, `if`, `!`
/// and loops. Each runs as it is and followed: both end alike and run the same programs, and what is named as failed is
/// what a reader of the command would name.
mod at_random {
    use super::*;
    use std::collections::BTreeSet;

    enum Node {
        Program(usize, i32),
        Pipe(Vec<Node>),
        And(Box<[Node; 2]>),
        Or(Box<[Node; 2]>),
        Row(Box<[Node; 2]>),
        If(Box<[Node; 2]>, Option<Box<Node>>),
        Shell(Box<Node>),
        Group(Box<Node>),
        Not(Box<Node>),
        Twice(Box<Node>),
        Function(usize, Box<Node>),
    }

    /// Numbers that look random and are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }

        fn node(&mut self, deep: usize, n: &mut usize) -> Node {
            let two =
                |d: &mut Dice, n: &mut usize| Box::new([d.node(deep - 1, n), d.node(deep - 1, n)]);
            match if deep == 0 { 0 } else { self.roll(14) } {
                1 | 2 => Node::Pipe(
                    (0..2 + self.roll(2))
                        .map(|_| self.node(deep - 1, n))
                        .collect(),
                ),
                3 => Node::And(two(self, n)),
                4 => Node::Or(two(self, n)),
                5 | 6 => Node::Row(two(self, n)),
                7 => {
                    let both = two(self, n);
                    let other = (self.roll(2) == 0).then(|| Box::new(self.node(deep - 1, n)));
                    Node::If(both, other)
                }
                8 => Node::Shell(Box::new(self.node(deep - 1, n))),
                9 => Node::Group(Box::new(self.node(deep - 1, n))),
                10 => Node::Not(Box::new(self.node(deep - 1, n))),
                11 => Node::Twice(Box::new(self.node(deep - 1, n))),
                12 => {
                    *n += 1;
                    Node::Function(*n, Box::new(self.node(deep - 1, n)))
                }
                _ => {
                    *n += 1;
                    Node::Program(*n, [0, 0, 3, 5][self.roll(4) as usize])
                }
            }
        }
    }

    impl Node {
        fn text(&self) -> String {
            // One command, so that what stands around it holds for all of it.
            let one = |n: &Node| match n {
                Node::Program(..)
                | Node::Shell(_)
                | Node::Group(_)
                | Node::If(..)
                | Node::Twice(_) => n.text(),
                _ => format!("{{ {}; }}", n.text()),
            };
            match self {
                Node::Program(n, code) => format!("sh -c 'echo $0 >>ran && exit {code}' N{n}N"),
                Node::Pipe(all) => all.iter().map(one).collect::<Vec<_>>().join(" | "),
                Node::And(two) => format!("{} && {}", one(&two[0]), one(&two[1])),
                Node::Or(two) => format!("{} || {}", one(&two[0]), one(&two[1])),
                Node::Row(two) => format!("{}; {}", two[0].text(), two[1].text()),
                Node::If(two, None) => format!("if {}; then {}; fi", two[0].text(), two[1].text()),
                Node::If(two, Some(other)) => {
                    let (a, b) = (two[0].text(), two[1].text());
                    format!("if {a}; then {b}; else {}; fi", other.text())
                }
                Node::Shell(n) => format!("( {} )", n.text()),
                Node::Group(n) => format!("{{ {}; }}", n.text()),
                Node::Not(n) => format!("! {}", one(n)),
                Node::Function(name, n) => format!("f{name}() {{ {}; }}; f{name}", n.text()),
                Node::Twice(n) => format!("for i in 1 2; do {}; done", n.text()),
            }
        }

        /// How it ends, and the program that end is of; what failed unseen is added to `failed`.
        fn end(&self, failed: &mut BTreeSet<usize>) -> (i32, Option<usize>) {
            let row = |all: &[&Node], failed: &mut BTreeSet<usize>| {
                let mut end = (0, None);
                for (i, n) in all.iter().enumerate() {
                    if i > 0 && end.0 != 0 {
                        failed.extend(end.1);
                    }
                    end = n.end(failed);
                }
                end
            };
            match self {
                Node::Program(n, code) => (*code, (*code != 0).then_some(*n)),
                Node::Pipe(all) => row(&all.iter().collect::<Vec<_>>(), failed),
                Node::Row(two) => row(&[&two[0], &two[1]], failed),
                Node::Twice(n) => row(&[n, n], failed),
                Node::Shell(n) | Node::Group(n) | Node::Function(_, n) => n.end(failed),
                Node::And(two) => match two[0].end(failed) {
                    (0, _) => two[1].end(failed),
                    end => end,
                },
                Node::Or(two) => match two[0].end(failed) {
                    (0, _) => (0, None),
                    _ => two[1].end(failed),
                },
                Node::If(two, other) => match (two[0].end(failed), other) {
                    ((0, _), _) => two[1].end(failed),
                    (_, Some(other)) => other.end(failed),
                    _ => (0, None),
                },
                Node::Not(n) => (i32::from(n.end(failed).0 == 0), None),
            }
        }
    }

    fn programs(argv: &[OsString]) -> (i32, String, Vec<String>) {
        let mut argv = argv.to_vec();
        let mut line = argv[2].clone();
        line.push("\nend=$?; sort ran; exit $end");
        argv[2] = line;
        let (code, out, err) = ran(&argv);
        let mut ran: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .map(str::to_string)
            .collect();
        ran.sort();
        (code, String::from_utf8_lossy(&err).into_owned(), ran)
    }

    #[test]
    fn commands_are_judged_as_a_reader_would_and_run_as_written() {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        let (mut wrong, mut quiet) = (Vec::new(), 0);
        let many = std::env::var("PARTS_AT_RANDOM")
            .ok()
            .and_then(|n| n.parse::<usize>().ok());
        for _ in 0..many.unwrap_or(150) {
            let node = dice.node(3, &mut 0);
            let command = node.text();
            let (code, _, was) = programs(&shell::argv(&command));
            let (_, argv) = shell::followed(&command);
            let (new_code, _, now) = programs(&argv);
            let (_, _, ends) = run(&command);
            let mut failed = BTreeSet::new();
            let end = node.end(&mut failed);
            failed.extend(end.1);
            let names = |text: &str| failed.iter().any(|n| text.contains(&format!("N{n}N")));
            let texts: Vec<&str> = ends.failed.iter().map(|f| f.text.as_str()).collect();
            // A long group, a function, or a group that a `!` in it gave its end: named as a whole.
            let whole = |t: &str| {
                t.ends_with('…')
                    || t.contains("! ")
                    || t.trim_start_matches('f').parse::<usize>().is_ok()
            };
            // `! program` that ended well: the end is the command's own word, and no program's.
            let turned = end.0 != 0 && end.1.is_none();
            // The mark must be right each time. The names may miss one: programs of a pipe run at the same time, so
            // the order bash tells of them in is not always the order they are written in.
            let right = turned
                || if failed.is_empty() {
                    // A group in a pipe that `! program` gave its 1: the command says itself that this is wrong.
                    texts.iter().all(|t| t.contains("! "))
                } else {
                    texts.iter().any(|t| names(t) || whole(t)) || ends.unjudged.is_some()
                };
            // A shell that holds nothing but other shells says nothing of its own.
            quiet += usize::from(ends.unjudged.is_some());
            if (code, was) != (new_code, now) || code != end.0 || !right {
                let texts: Vec<_> = ends.failed.iter().map(|f| (&f.text, f.code)).collect();
                wrong.push(format!(
                    "{command}\n   {code} {new_code} {}; expected {failed:?}, named {texts:?} {:?}",
                    end.0, ends.unjudged
                ));
            }
        }
        eprintln!("{quiet} could not be judged whole");
        assert!(quiet <= many.unwrap_or(150) / 6, "{quiet}");
        assert!(
            wrong.is_empty(),
            "{} wrong:\n{}",
            wrong.len(),
            wrong[..wrong.len().min(6)].join("\n")
        );
    }
}

#[test]
fn a_long_command_that_fails_is_named_and_does_not_take_long() {
    let long = format!("sh -c 'exit 3' {}; echo b", "x".repeat(70_000));
    let began = std::time::Instant::now();
    let found = failed(&long);
    assert_eq!(found.len(), 1);
    assert!(found[0].0.starts_with("sh -c 'exit 3' xxx") && found[0].1 == 3);
    assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
}

/// Two shells of a `diff <(...) <(...)` tell of their ends in any order.
#[test]
fn shells_that_run_at_the_same_time_are_told_apart() {
    let mut wrong = Vec::new();
    for _ in 0..20 {
        let two = "diff <(printf 'b\\na\\n' | sort) <(printf 'a\\nb\\n' | sort); echo same";
        let found = failed(two);
        if !found.is_empty() {
            wrong.push(format!("{found:?}"));
        }
        let found = failed("diff <(false | sort) <(echo a | sort) >/dev/null; echo b");
        if found != [("false".to_string(), 1)] {
            wrong.push(format!("{found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_loop_over_many_rows_is_judged_and_ends_in_good_time() {
    let rows = "seq 10000 | while read -r n; do [ \"$n\" = 9999 ] && echo $n; done; echo b";
    assert_eq!(failed(rows), []);
    // More than are followed, in one shell: bash's `ERR` trap still says what fails after that.
    let past = |then: &str| {
        let all = bash::MOST + 2000;
        failed(&format!(
            "seq {all} >rows; while read -r n; do :; done <rows; {then}; echo b"
        ))
    };
    assert_eq!(past("true"), []);
    let missing = "grep -c x /no/such/file";
    assert_eq!(past(missing), [(missing.to_string(), 2)]);
}

/// The budget is the run's, not each shell's.
#[test]
fn many_shells_share_what_is_followed() {
    let nested = "for i in $(seq 100); do for j in $(seq 70); do x=$(:); done; done; false | cat";
    let (followed, code, _, lines) = run_for_test(nested);
    assert!(lines.len() < 2 * bash::MOST, "{}", lines.len());
    let ends = followed.judge(code, &lines);
    let why = ends.unjudged_words().unwrap_or_default();
    assert!(why.contains("more commands than Workroom follows"), "{why}");
}

/// A command can write lines that look like bash's own, as many as it likes.
#[test]
fn what_bash_says_is_kept_up_to_a_limit() {
    let lines = |many: usize, long: usize| {
        let mut sieve = Sieve::new(Some("aa"));
        let line = format!(
            "\u{1e}aa\u{1f}D\u{1f}7\u{1f}{}\u{1f}\u{1d}\u{1f}",
            "x".repeat(long)
        );
        let piece = line.repeat(20);
        for _ in 0..many / 20 {
            assert!(sieve.pass(piece.as_bytes()).is_empty());
        }
        sieve.end().1
    };
    let many = lines(bash::KEPT + 100, 1);
    assert_eq!(many.len(), bash::KEPT + 1);
    assert_eq!(many.last().map(String::as_str), Some(NO_MORE));
    let long = lines(4000, 5000);
    assert!(long.iter().map(String::len).sum::<usize>() <= bash::KEPT_BYTES);
    assert_eq!(long.last().map(String::as_str), Some(NO_MORE));
    // One that never ends is not held back whole.
    let mut sieve = Sieve::new(Some("aa"));
    let mut out = sieve.pass("\u{1e}aa\u{1f}D\u{1f}".as_bytes()).len();
    for _ in 0..1000 {
        out += sieve.pass(&[b'x'; 1000]).len();
    }
    assert!(out > 900_000, "{out}");
    // What was not kept is not taken for a pass.
    let (followed, code, _, mut said) = run_for_test("true; echo b");
    said.push(NO_MORE.to_string());
    assert!(followed.judge(code, &said).unjudged.is_some());
}

#[test]
fn words_about_a_command_that_cannot_be_read_hold_nothing_of_ours() {
    for command in ["echo a | cat; )", "echo a\nif; then\necho b", "echo 'open"] {
        let (code, _, said) = ran(&shell::followed(command).1);
        assert_ne!(code, 0);
        let said = shell::without_ours(&String::from_utf8_lossy(&said));
        assert!(
            said.contains("syntax error") || said.contains("unexpected EOF"),
            "{said}"
        );
        for ours in ["_workroom", "trap", "shopt", "exec"] {
            assert!(!said.contains(ours), "{said}");
        }
    }
}
