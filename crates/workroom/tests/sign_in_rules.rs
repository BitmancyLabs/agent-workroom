//! Workroom's sign-in, checked from outside by Latchwise's own check (`scripts/sign_in_check.py`, an unchanged copy pinned
//! in `scripts/vendored.sha256`): it drives a running Workroom over HTTP as a stranger would, and names the rule of each
//! finding (SI-1, SI-7 ...).
//!
//! It is a test of this crate so that `cargo test --workspace` runs it: that is in the job every pull request runs, which
//! has just built the two programs it needs, side by side. Each test starts a Workroom of its own, with an empty data
//! folder, a settings file of its own and a made-up password.
//!
//! What it promises: a check that cannot run (no Python, no sandbox on this machine, no `workroom-fence` beside
//! `workroom`) fails and begins with NOT RUN, and a rule the check skips counts as passed nowhere. The one skip that is
//! right is named in `SKIPPED`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use testdir::TestDir;

const CHECK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/sign_in_check.py"
);
const MADE_UP: &str = "made up for this check alone";
/// What a signed-in person may send (`MAX_BODY` in `api/mod.rs`): 12 MB, because people attach files. Latchwise's rule
/// SI-12 says 2 MB at most; docs/remote.md says that this is a chosen difference.
const BODY_CAP: &str = "12582912";
/// The rules the check looks at in Workroom. One that it stops looking at must not go by without a word.
const LOOKED_AT: [&str; 11] = [
    "SI-1", "SI-10", "SI-11", "SI-12", "SI-13", "SI-14", "SI-17", "SI-26", "SI-7", "SI-8", "SI-9",
];
/// Workroom takes nobody from a front door that signs in for it, so there is no door's key to try.
const SKIPPED: [&str; 1] = ["the door's key opens the app"];

/// A Workroom of this test's own, stopped when the test is done with it.
struct Running {
    child: Child,
    url: String,
    _folder: TestDir,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `workroom`, with nothing of the person who runs the tests: no home folder, settings or data of theirs.
fn workroom(folder: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_workroom"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("WORKROOM_") {
            command.env_remove(name);
        }
    }
    command
        .env("HOME", folder)
        .env("WORKROOM_CONFIG", folder.join("config.toml"));
    command
}

fn start(name: &str) -> Running {
    let fence = PathBuf::from(env!("CARGO_BIN_EXE_workroom")).with_file_name("workroom-fence");
    assert!(
        fence.is_file(),
        "NOT RUN: {} is not built, and Workroom does not start without it: cargo build --workspace",
        fence.display()
    );
    let folder = TestDir::new("sign-in-rules", name);
    let mut set = workroom(&folder)
        .args(["password", "set"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("NOT RUN: workroom did not start");
    writeln!(set.stdin.take().unwrap(), "{MADE_UP}").unwrap();
    assert!(
        set.wait().unwrap().success(),
        "NOT RUN: no password was set"
    );
    let errors = folder.join("errors.txt");
    let mut child = workroom(&folder)
        .args(["start", "--port", "0", "--home"])
        .arg(folder.join("data"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&errors).unwrap())
        .spawn()
        .expect("NOT RUN: workroom did not start");
    let mut line = String::new();
    let mut said = BufReader::new(child.stdout.take().unwrap());
    said.read_line(&mut line).unwrap();
    // What it says after is read to its end, so that it never waits for room to say it.
    std::thread::spawn(move || std::io::copy(&mut said, &mut std::io::sink()));
    let url = line
        .split_once(" is at ")
        .map(|(_, at)| at.trim().trim_end_matches('/').to_string());
    let mut running = Running {
        child,
        url: String::new(),
        _folder: folder,
    };
    let Some(url) = url else {
        let _ = running.child.wait();
        panic!(
            "NOT RUN: Workroom did not come up, so its sign-in was not checked: {line}{}",
            std::fs::read_to_string(&errors).unwrap_or_default()
        );
    };
    running.url = url;
    running
}

/// Run the check on a Workroom; what it found, each as (rule, name, outcome). Any failure ends the test.
fn check(on: &Running, more: &[&str]) -> Vec<(String, String, String)> {
    let out = Command::new("python3")
        .arg(CHECK)
        .args(["--base", &on.url, "--protected", "/api/state", "--json"])
        .args(["--password-env", "MADE_UP_PASSWORD"])
        .args(more)
        .env("MADE_UP_PASSWORD", MADE_UP)
        .output()
        .unwrap_or_else(|e| {
            panic!("NOT RUN: python3 did not start, so the sign-in was not checked: {e}")
        });
    let text = String::from_utf8_lossy(&out.stdout);
    let found: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap_or_else(|e| {
        panic!(
            "NOT RUN: the sign-in check gave no result ({e}):\n{text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let failed: Vec<String> = found
        .iter()
        .filter(|r| r["outcome"] != "pass" && r["outcome"] != "skip")
        .map(|r| format!("{} {} ({})", r["rule"], r["name"], r["detail"]))
        .collect();
    assert!(
        failed.is_empty() && out.status.success(),
        "Workroom's sign-in fails {} of Latchwise's checks:\n{}",
        failed.len(),
        failed.join("\n")
    );
    let word = |r: &serde_json::Value, key: &str| r[key].as_str().unwrap_or("").to_string();
    found
        .iter()
        .map(|r| (word(r, "rule"), word(r, "name"), word(r, "outcome")))
        .collect()
}

#[test]
fn the_sign_in_keeps_latchwises_rules() {
    let found = check(
        &start("rules"),
        &["--live-path", "/api/events", "--body-cap", BODY_CAP],
    );
    let skipped: Vec<&str> = found
        .iter()
        .filter(|(_, _, outcome)| outcome == "skip")
        .map(|(_, name, _)| name.as_str())
        .collect();
    assert_eq!(skipped, SKIPPED, "a check that was skipped did not pass");
    let mut passed: Vec<&str> = found
        .iter()
        .filter(|(_, _, outcome)| outcome == "pass")
        .map(|(rule, _, _)| rule.as_str())
        .collect();
    passed.sort_unstable();
    passed.dedup();
    assert_eq!(passed, LOOKED_AT, "the rules it looked at");
}

/// On a Workroom of its own: the check above uses the minute's tries up.
#[test]
fn wrong_passwords_sent_at_once_are_limited_as_latchwise_says() {
    let found = check(&start("at-once"), &["--parallel-guesses"]);
    assert!(
        matches!(&found[..], [(rule, _, outcome)] if rule == "SI-7" && outcome == "pass"),
        "{found:?}"
    );
}
