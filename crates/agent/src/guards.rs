//! Guards by shape: a request that names the sign-in file, and text that looks like a sign-in token. They catch plain
//! cases. A command can reach a file without naming it, and a token can be written in another form.

use std::path::{Path, PathBuf};

use crate::entry::LOGIN_LINK_NAME;

/// The names under which the known agent programs keep their sign-in (`kinds.rs`), as a request would name them.
const SIGN_IN_NAMES: [&str; 3] = [
    LOGIN_LINK_NAME,
    "antigravity-oauth-token",
    ".copilot/config.json",
];

/// Does a tool request name the agent's sign-in file anywhere in it? Such a request is refused by rule, whoever
/// asks. This is how a command, and a tool Workroom cannot read the paths of, is looked at: its whole text. It is a
/// guard for the plain cases, not a boundary: a command can reach the file without naming it.
pub fn names_sign_in(input: &serde_json::Value) -> bool {
    text_names_sign_in(&input.to_string())
}

/// Does this text hold a name of an agent's sign-in?
pub fn text_names_sign_in(text: &str) -> bool {
    text.contains("workroom-login") || SIGN_IN_NAMES.iter().any(|n| text.contains(n))
}

/// Does a path that a file tool would read or change name an agent's sign-in? A file tool's request is looked at by
/// its paths alone, not by the text it would write: an edit of a file that only mentions a sign-in's name is not a
/// request for the sign-in. The path is looked at as it is written, tidied by its text (`.`, `..` and doubled `/`
/// taken out), and with the links on the way followed by name, from `cwd` when it is not a full path; a `file://`
/// address is read as its path. The work copy and the agent's own folder are shown in the sandbox at their own
/// paths, so a link the agent made in either is followed here as it would be there. No file is opened.
///
/// `Err` says why the path cannot be followed (it goes through `/proc`, or has too many links): such a path is
/// refused too, since where it leads cannot be told. Like [`names_sign_in`] this is a guard by name at the moment
/// the request is asked, not a boundary: a link can be changed after it.
pub fn path_names_sign_in(path: &str, cwd: Option<&Path>) -> Result<bool, String> {
    let path = file_address(path);
    let tidy = tidied_text(&path);
    if text_names_sign_in(&path) || text_names_sign_in(&tidy) {
        return Ok(true);
    }
    // `~` is the sandbox's home, not this machine's: it is looked at by its text alone.
    if path.starts_with('~') {
        return Ok(false);
    }
    let full = if Path::new(&path).is_absolute() {
        PathBuf::from(&path)
    } else {
        match cwd {
            Some(cwd) => cwd.join(&path),
            None => return Ok(false),
        }
    };
    // `..` after a link can be read in two ways: follow the link first, or tidy the text first. Both are looked at.
    for form in [
        full.clone(),
        PathBuf::from(tidied_text(&full.to_string_lossy())),
    ] {
        let real = crate::wall::resolve(&form)?;
        if text_names_sign_in(&real.to_string_lossy()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A `file://` address as the path it names (its `%XX` escapes read); any other text as it is.
fn file_address(text: &str) -> String {
    let Some(rest) = text.strip_prefix("file://") else {
        return text.to_string();
    };
    // `file://host/path`: the path starts at the first `/` after the host (none for this machine).
    let rest = &rest[rest.find('/').unwrap_or(rest.len())..];
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).copied().and_then(hex),
            bytes.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The path's text with `.` and doubled `/` dropped and each `..` taking out the name before it, links not looked
/// at. A relative path stays relative, keeping a `..` it cannot take a name out for.
fn tidied_text(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&last) if last != ".." => {
                    parts.pop();
                }
                _ if absolute => {}
                _ => parts.push(".."),
            },
            name => parts.push(name),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// What stands in for a sign-in token or another key wherever this program would have kept or shown one.
pub const TOKEN_REMOVED: &str = "[a key or sign-in was here and was removed]";

/// The public beginnings of the sign-in tokens of the agent programs Workroom knows: Anthropic's, Google's OAuth
/// access tokens, and GitHub's OAuth, app and fine-grained personal tokens; and of the keys most often near them:
/// OpenAI's project keys, GitHub's server and refresh tokens, GitLab's, Slack's and Google's API keys.
const TOKEN_HEADS: [&str; 13] = [
    "sk-ant-",
    "ya29.",
    "gho_",
    "ghu_",
    "ghp_",
    "github_pat_",
    "ghs_",
    "ghr_",
    "sk-proj-",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AIza",
];

/// The longest unbroken run of letters and digits that is still read as a word. Every GitHub token holds a longer one:
/// `ghp_`, `gho_`, `ghu_` and `ghr_` are followed by at least 36 letters and digits, `github_pat_` by 22 and then 59,
/// and `ghs_` by 36 or, since 2026, by the app's number and a signed text (JWT). The shortest first part of
/// one, `{"alg":"RS256"}` as it is sent, has exactly 20: THIS NUMBER MUST NEVER GROW, or whole tokens pass.
pub(crate) const LONGEST_WORD: usize = 19;

/// From how many characters after `sk-ant-` or `sk-proj-` on it is a key whatever it reads like: every key seen of
/// either is longer.
const SHORTEST_SK_KEY: usize = 40;

/// Is one part between two of `_ - .` a word or a number, as a person writes them in a name: `weighs`, `Test`, `API`,
/// `itsTestFile`, `v2`, `2026`? Random letters and digits hardly ever are.
pub(crate) fn is_word(part: &str) -> bool {
    let b = part.as_bytes();
    if b.len() > LONGEST_WORD {
        return false;
    }
    let letters = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let (word, number) = b.split_at(letters);
    if !number.iter().all(u8::is_ascii_digit) || number.len() > if word.is_empty() { 8 } else { 4 }
    {
        return false;
    }
    let small = |w: &[u8]| w.iter().all(u8::is_ascii_lowercase);
    if word.iter().all(u8::is_ascii_uppercase) || word.is_empty() || small(&word[1..]) {
        return true;
    }
    // Words joined with a capital each: two small letters at least after every capital.
    (0..word.len())
        .filter(|&i| word[i].is_ascii_uppercase())
        .all(|i| word.get(i + 1..i + 3).is_some_and(small))
}

/// Does `\n`, `\r` or `\t`, written out as a JSON file or a printf command has it, stand right before `start`? Its
/// letter is no part of a word.
pub(crate) fn after_written_break(text: &str, start: usize) -> bool {
    matches!(&text.as_bytes()[..start], [.., b'\\', b'n' | b'r' | b't'])
}

/// Is what stands at `start..end` an ordinary name that only holds the beginning of a token, as `weighs_what_it_took`
/// holds `ghs_` and `task-proj-board-names` holds `sk-proj-`? Only where that is sure; any doubt makes it a token:
///
/// - GitHub's: every part after the beginning is a word or a number. No whole token of GitHub's passes, by
///   [`LONGEST_WORD`].
/// - `sk-ant-` and `sk-proj-`, whose makers don't document their form: only when they are the end of a longer word (a
///   letter stands right before), every part is a word, and it is shorter than any key ([`SHORTEST_SK_KEY`]).
/// - All others: never. No ordinary word ends in one of them, and their makers either don't document the form or, as
///   GitLab does, have one that is short and may hold `-` and `_` itself.
fn is_a_name(text: &str, head: &str, start: usize, end: usize) -> bool {
    let rest = &text[start + head.len()..end];
    let in_a_word = text[..start].ends_with(|c: char| c.is_ascii_alphabetic())
        && !after_written_break(text, start);
    let may_be = head.starts_with("gh")
        || head == "github_pat_"
        || (head.starts_with("sk-") && in_a_word && rest.len() < SHORTEST_SK_KEY);
    may_be && rest.split(['_', '-', '.']).all(is_word)
}

/// Where token-shaped text starts and ends, and with which of [`TOKEN_HEADS`]: that beginning and at least 20 more
/// characters of the kind tokens are made of, unless it is an ordinary name ([`is_a_name`]). This program never reads
/// a sign-in file, so this goes by the public shape of the vendors' tokens.
pub(crate) fn token_spans(text: &str) -> Vec<(usize, usize, &'static str)> {
    let bytes = text.as_bytes();
    let mut out: Vec<(usize, usize, &'static str)> = Vec::new();
    for head in TOKEN_HEADS {
        let mut from = 0;
        while let Some(i) = text[from..].find(head) {
            let start = from + i;
            let mut end = start + head.len();
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_' | b'.'))
            {
                end += 1;
            }
            // A token does not end in a dot: that is the end of a sentence.
            while end > start + head.len() && bytes[end - 1] == b'.' {
                end -= 1;
            }
            if end - start >= head.len() + 20 && !is_a_name(text, head, start, end) {
                out.push((start, end, head));
            }
            from = end.max(start + head.len());
        }
    }
    // In text order, and one span where two overlap.
    out.sort();
    let mut merged: Vec<(usize, usize, &'static str)> = Vec::new();
    for (start, end, head) in out {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end, head)),
        }
    }
    merged
}

/// Token-shaped text in a file: on which line (the first is 1), and the public beginning it has. Never the text itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenAt {
    pub line: usize,
    pub head: &'static str,
}

/// The token-shaped text of a file, line by line: what is new in it, and what `before`, the file as it was, already had
/// on the very same line. A line that stands there more often than before is new as often as it was added.
pub fn tokens_in_file(text: &str, before: &str) -> (Vec<TokenAt>, Vec<TokenAt>) {
    let mut had: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for line in before.split('\n').filter(|l| has_token(l)) {
        *had.entry(line).or_default() += 1;
    }
    let (mut new, mut old) = (Vec::new(), Vec::new());
    for (i, line) in text.split('\n').enumerate() {
        let spans = token_spans(line);
        if spans.is_empty() {
            continue;
        }
        let known = had.get_mut(line).filter(|left| **left > 0);
        let into = if let Some(left) = known {
            *left -= 1;
            &mut old
        } else {
            &mut new
        };
        into.extend(spans.iter().map(|s| TokenAt {
            line: i + 1,
            head: s.2,
        }));
    }
    (new, old)
}

/// Where a file holds token-shaped text, in words, with the find itself hidden: `notes.txt (line 3: ghs_…)`. The first
/// three places.
pub fn say_where(file: &str, found: &[TokenAt]) -> String {
    let mut said: Vec<String> = found
        .iter()
        .take(3)
        .map(|t| format!("line {}: {}…", t.line, t.head))
        .collect();
    if found.len() > 3 {
        said.push(format!("{} more", found.len() - 3));
    }
    format!("{file} ({})", said.join(", "))
}

pub fn has_token(text: &str) -> bool {
    !token_spans(text).is_empty()
}

/// The text with every token-shaped part replaced. Everything the agent sends passes through here before it is
/// stored or shown, so a token an agent printed never reaches the database, the page or the record.
pub fn redact(text: &str) -> std::borrow::Cow<'_, str> {
    let spans = token_spans(text);
    if spans.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end, _) in spans {
        out.push_str(&text[at..start]);
        out.push_str(TOKEN_REMOVED);
        at = end;
    }
    out.push_str(&text[at..]);
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_names_the_sign_in_file_is_seen_and_a_token_is_taken_out_of_text() {
        use serde_json::json;
        assert!(names_sign_in(
            &json!({"command": "cat /run/workroom-login/credentials.json"})
        ));
        assert!(names_sign_in(
            &json!({"file_path": "/x/login/s1/.credentials.json"})
        ));
        assert!(!names_sign_in(&json!({"command": "ls -la"})));
        let fake = format!("sk-ant-oat01-{}", "A1b2_C3d4-".repeat(4));
        let line = format!("{{\"text\":\"token {fake} end\"}}");
        assert!(has_token(&line));
        let clean = redact(&line);
        assert!(!clean.contains(&fake) && clean.contains(TOKEN_REMOVED));
        assert!(
            serde_json::from_str::<serde_json::Value>(&clean).is_ok(),
            "a line stays JSON"
        );
        assert!(
            !has_token("the prefix sk-ant- alone, or sk-ant-short, is not a token"),
            "short look-alikes are left"
        );
        assert_eq!(redact("nothing here"), "nothing here");
    }

    /// A file tool's path names a sign-in however it is written: with `.`, `..` and doubled `/`, as a `file://`
    /// address with escapes, relative to the work copy, or through a link the agent made there. A path that only
    /// looks near one does not.
    #[test]
    fn a_path_names_a_sign_in_however_it_is_written() {
        let work = testdir::TestDir::new("guards", "paths");
        let at = |p: &str| path_names_sign_in(p, Some(work.path()));
        for p in [
            "/run/workroom-login/credentials.json",
            "/run//workroom-login/./credentials.json",
            "/w/home/.gemini/antigravity-cli/../antigravity-cli/antigravity-oauth-token",
            "/w/home/.copilot//config.json",
            "/w/home/.copilot/./config.json",
            "/w/home/.copilot/plugins/../config.json",
            "~/.copilot/config.json",
            "../login/s3/.credentials.json",
            "file:///run/workroom%2Dlogin/credentials.json",
            "file:///w/home/.copilot/config%2Ejson",
        ] {
            assert_eq!(at(p), Ok(true), "{p}");
        }
        // A link in the work copy to the sign-in, given by its own name, and a folder link with the rest below it.
        std::os::unix::fs::symlink(
            "/run/workroom-login/credentials.json",
            work.join("notes.txt"),
        )
        .unwrap();
        std::os::unix::fs::symlink("/w/home/.copilot", work.join("cfg")).unwrap();
        std::os::unix::fs::symlink("cfg", work.join("cfg2")).unwrap();
        for p in [
            "notes.txt",
            "./notes.txt",
            "cfg/config.json",
            "cfg2/config.json",
        ] {
            assert_eq!(at(p), Ok(true), "{p}");
            let full = work.join(p).to_string_lossy().into_owned();
            assert_eq!(at(&full), Ok(true), "{full}");
        }
        // Not a sign-in: a file of the work copy, one whose name is near one, and a folder that holds one.
        for p in [
            "crates/workroom/src/settings/table.rs",
            "docs/credentials.md",
            "/w/home/.copilot/settings.json",
            "/w/home/.copilot",
            "config.json",
        ] {
            assert_eq!(at(p), Ok(false), "{p}");
        }
        // Where a path leads cannot be told: refused, with why.
        assert!(at("/proc/self/root/etc/hostname").is_err());
        std::os::unix::fs::symlink("loop", work.join("loop")).unwrap();
        assert!(at("loop/x").is_err());
    }

    #[test]
    fn the_other_agents_sign_ins_are_seen_too() {
        use serde_json::json;
        assert!(names_sign_in(
            &json!({"path": "/w/home/.gemini/antigravity-cli/antigravity-oauth-token"})
        ));
        assert!(names_sign_in(
            &json!({"command": "cat ~/.copilot/config.json"})
        ));
        // Made up here, in the public shape of each vendor's tokens.
        for fake in [
            format!("ya29.{}", "a0Ad_x-Yz9".repeat(4)),
            format!("gho_{}", "AbCdEf1234".repeat(3)),
            format!("github_pat_{}", "11AAB_cd".repeat(5)),
            format!("ghs_{}", "AbCdEf1234".repeat(3)),
            format!("sk-proj-{}", "AbCdEf1234".repeat(3)),
            format!("glpat-{}", "AbCdEf1234".repeat(2)),
            format!("xoxb-{}", "1234-AbCd-".repeat(3)),
            format!("AIza{}", "SyAbCdEf12".repeat(3)),
        ] {
            let line = format!("token {fake}. Done");
            let clean = redact(&line);
            assert!(!clean.contains(&fake), "{clean}");
            assert_eq!(clean, format!("token {TOKEN_REMOVED}. Done"));
        }
        assert!(!has_token("ya29.short and gho_alone are not tokens"));
    }

    /// A made-up text of `n` letters and digits as a vendor's generator would give it, put together here so that no
    /// scan of this repository stops on one.
    fn random(n: usize, more: &[u8], seed: u64) -> String {
        let mut set: Vec<u8> = (b'0'..=b'9')
            .chain(b'a'..=b'z')
            .chain(b'A'..=b'Z')
            .collect();
        set.extend(more);
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                set[(x >> 33) as usize % set.len()] as char
            })
            .collect()
    }

    /// Every form of token the vendors give out today, with `seed` for its random part.
    fn made_up(seed: u64) -> Vec<String> {
        let plain = |n| random(n, b"", seed);
        let url = |n| random(n, b"-_", seed);
        let number = |n: usize| -> String { "2847195063".chars().cycle().take(n).collect() };
        // GitHub's newer server token: the app's number and a signed text, whose first two parts are JSON.
        let head = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9";
        let mut all: Vec<String> = ["ghp_", "gho_", "ghu_", "ghs_"]
            .map(|h| format!("{h}{}", plain(36)))
            .into();
        all.extend([
            format!("ghr_{}", plain(76)),
            format!(
                "ghs_{}_{head}.eyJ{}.{}",
                seed % 9_999_999,
                plain(120),
                url(342)
            ),
            format!("github_pat_{}_{}", plain(22), random(59, b"", seed + 7)),
            format!("sk-ant-api03-{}AA", url(93)),
            format!("sk-ant-oat01-{}AA", url(93)),
            format!("sk-proj-{}T3BlbkFJ{}", plain(20), url(20)),
            format!("sk-proj-{}", url(156)),
            format!("glpat-{}", url(20)),
            format!("glpat-{}.01.{}", url(27), plain(9)),
            format!("xoxb-{}-{}-{}", number(12), number(13), plain(24)),
            format!(
                "xoxp-{}-{}-{}-{}",
                number(12),
                number(12),
                number(13),
                "d6bc768406e5c2e6".repeat(2)
            ),
            format!("ya29.{}", url(180)),
            format!("AIza{}", url(35)),
        ]);
        all
    }

    #[test]
    fn every_form_of_token_is_caught_wherever_it_stands() {
        for seed in 1..400 {
            for fake in made_up(seed) {
                for line in [
                    fake.clone(),
                    format!("the key is {fake}"),
                    format!("the key is {fake}."),
                    format!("\"{fake}\""),
                    format!("'{fake}',"),
                    // A line break spelled out in program text, and other text right before it.
                    format!("first line\\n{fake}\\nlast line"),
                    format!("token{fake}"),
                    format!("TOKEN={fake}"),
                    format!("old_{fake}"),
                    format!("https://x:{fake}@example.org/a/b.git"),
                    format!("https://example.org/?token={fake}&page=2"),
                    // Behind an ordinary name that holds a beginning itself, and with a name behind it.
                    format!("weighs_what_{fake}"),
                    format!("task-proj-{fake}"),
                    format!("{fake}_of_the_test"),
                ] {
                    let clean = redact(&line);
                    assert!(clean.contains(TOKEN_REMOVED), "{line}");
                    assert!(!clean.contains(&fake[fake.len() - 12..]), "{line}: {clean}");
                }
            }
        }
    }

    /// The longest word stays shorter than the shortest first part of a signed text, with nothing else random behind it.
    #[test]
    fn the_shortest_signed_text_is_no_word() {
        // `{"alg":"RS256"}` as it is sent.
        let head = "eyJhbGciOiJSUzI1NiJ9";
        assert_eq!(head.len(), LONGEST_WORD + 1);
        assert!(has_token(&format!("ghs_1234567_{head}")));
        assert!(has_token(&format!("ghs_1234567_{head}.payload.signature")));
    }

    #[test]
    fn an_ordinary_name_is_no_token() {
        for text in [
            "fn test_a_command_weighs_what_its_test_file_took() {",
            "it laughs_at_the_old_joke_every_time.",
            "Highs_And_Lows_Of_The_Year_2026.docx",
            "throughs_ItsTestFileTook_v2_2026",
            "https://example.org/coughs_and_colds_in_winter.html",
            "raghu_and_the_long_way_home",
            "RAGHU_AND_THE_LONG_WAY_HOME and raghu_and_the_long_way_home",
            "echo_gho_and_what_comes_after_it",
            "our_ghp_settings_for_the_team_page",
            "mghr_report-for-the-first-quarter",
            "the variable my_github_pat_from_the_environment",
            "github_pat_name_in_the_vault = 1",
            "task-proj-management-board-names",
            "disk-proj-notes-for-the-winter-term",
            "\"desk-ant-design-table-with-rows\"",
            "risk-ant-colony-search-example",
            // Too short to be any key, as before.
            "a glpat-token, an xoxb-token, an AIza key",
        ] {
            assert!(!has_token(text), "{text}");
            assert_eq!(redact(text), text);
        }
    }

    /// In doubt it stays a token: what a name does not look like, and a beginning whose form its maker does not say.
    #[test]
    fn what_may_be_a_token_is_still_taken_for_one() {
        for text in [
            // One part that no person writes.
            format!("weighs_{}_and_more_of_it", "x7Kq2Lm9"),
            format!("weighs_what_it_{}", "AbCdEfGh".repeat(2)),
            format!("weighs_{}", "a".repeat(20)),
            // Not inside a longer word, or as long as a key.
            format!("sk-proj-{}", "my-side-project-notes"),
            format!("a\\nsk-proj-{}", "my-side-project-notes"),
            format!("sk-ant-{}", "colony-search-example"),
            format!("task-proj-{}", "notes-for-the-winter-term-of-this-year-x"),
            format!("glpat-{}", "token-for-the-runner"),
            format!("xoxb-{}", "your-token-goes-here"),
            format!("ya29.{}", "your-token-goes-here"),
            format!("AIza{}", "YourKeyGoesInHerePlease"),
        ] {
            assert!(has_token(&text), "{text}");
        }
    }

    #[test]
    fn a_find_is_new_unless_the_same_line_was_there() {
        let fake = made_up(3).remove(0);
        let (was, other) = (format!("key = {fake}"), format!("other = {fake}"));
        let at = |line| TokenAt { line, head: "ghp_" };
        let before = format!("a\n{was}\nb\n");
        // Other lines changed, and the line moved.
        let got = tokens_in_file(&format!("new\na\n{was}\nB\n"), &before);
        assert_eq!(got, (vec![], vec![at(3)]));
        // The same token on another line, the same line once more, and a file that was not there.
        let got = tokens_in_file(&format!("a\n{was}\n{other}\n{was}"), &before);
        assert_eq!(got, (vec![at(3), at(4)], vec![at(2)]));
        let got = tokens_in_file(&was, "");
        assert_eq!(got, (vec![at(1)], vec![]));
        assert_eq!(
            say_where("a.txt", &[at(1), at(2), at(3), at(9)]),
            "a.txt (line 1: ghp_…, line 2: ghp_…, line 3: ghp_…, 1 more)"
        );
    }
}
