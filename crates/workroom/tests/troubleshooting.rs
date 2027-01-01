//! docs/troubleshooting.md quotes messages as people see them, in its ```text blocks. A message that is changed in the
//! program and not there would no longer be found by whoever has it, so each quoted line is looked for in the source.
//! `…` in the document stands for a part that changes.

use std::path::Path;

/// Where the messages come from.
const SOURCES: [&str; 16] = [
    "scripts/install.sh",
    "scripts/build_page.sh",
    "crates/agent/src/entry/mod.rs",
    "crates/workroom/src/api/mod.rs",
    "crates/workroom/src/doctor.rs",
    "crates/workroom/src/engine/acp.rs",
    "crates/workroom/src/engine/copilot_login.rs",
    "crates/workroom/src/engine/rest.rs",
    "crates/workroom/src/engine/task_agent.rs",
    "crates/workroom/src/engine/turn/finish.rs",
    "crates/workroom/src/installed.rs",
    "crates/workroom/src/machine_checks.rs",
    "crates/workroom/src/service.rs",
    "crates/workroom/src/settings_checks.rs",
    "crates/workroom/web-app/src/lib/accounts.ts",
    "crates/workroom/web-app/src/task/RunsAs.tsx",
];
/// What a program puts before its message.
const BEFORE: [&str; 4] = [
    "install: ",
    "build_page: ",
    "workroom start: ",
    "workroom service install: ",
];

/// The lines of a source file that a person may be shown: no comments and no unit tests, a string that goes on over
/// several lines as one, and its quotes as they are printed.
fn shown(source: &str) -> Vec<String> {
    let code = source.split("#[cfg(test)]\nmod tests").next().unwrap();
    let mut joined = String::new();
    for line in code.lines() {
        let text = line.trim_start();
        if text.starts_with("//") || text.starts_with('#') {
            continue;
        }
        match line.strip_suffix('\\') {
            Some(goes_on) => joined.push_str(goes_on.trim_start()),
            None => joined.push_str(&format!("{text}\n")),
        }
    }
    joined
        .replace("\\\"", "\"")
        .lines()
        .map(str::to_string)
        .collect()
}

/// Does this line of a source say `message`? Its parts stand there in their order, and where the document has `…`
/// between two of them the source has something that is filled in.
fn says(line: &str, message: &str) -> bool {
    let mut rest = Some(line);
    for (n, part) in message.split('…').filter(|p| !p.is_empty()).enumerate() {
        rest = rest.and_then(|rest| {
            rest.match_indices(part)
                .find(|(at, _)| n == 0 || rest[..*at].contains(['{', '$']))
                .map(|(at, _)| &rest[at + part.len()..])
        });
    }
    rest.is_some()
}

#[test]
fn the_messages_the_troubleshooting_guide_quotes_are_the_programs_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).expect(file);
    let lines: Vec<String> = SOURCES.iter().flat_map(|f| shown(&read(f))).collect();
    let guide = read("docs/troubleshooting.md");
    let quoted: Vec<&str> = guide
        .split("```text\n")
        .skip(1)
        .flat_map(|block| block.split("\n```").next().unwrap().lines())
        .collect();
    assert!(quoted.len() > 20, "the guide's quoted lines: {quoted:?}");
    let mut wrong = Vec::new();
    for quote in quoted {
        let mut message = BEFORE
            .iter()
            .find_map(|b| quote.strip_prefix(b))
            .unwrap_or(quote);
        // A line of `workroom doctor`: how the check ended and its name, in columns, before the words.
        if let Some(row) = message
            .strip_prefix("FAIL  ")
            .or(message.strip_prefix("warn  "))
        {
            message = row.split_once("  ").expect(quote).1;
        }
        let message = message.trim();
        let longest = message.split('…').map(|p| p.trim().len()).max();
        assert!(longest >= Some(12), "too little to look for: {quote}");
        if !lines.iter().any(|l| says(l, message)) {
            wrong.push(quote);
        }
    }
    assert!(
        wrong.is_empty(),
        "docs/troubleshooting.md quotes what no source says (any more):\n{}",
        wrong.join("\n")
    );
}
