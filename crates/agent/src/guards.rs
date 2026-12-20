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

/// What stands in for a sign-in token wherever this program would have kept or shown one.
pub const TOKEN_REMOVED: &str = "[a sign-in token was here and was removed]";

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

/// Where token-shaped text starts and ends: one of [`TOKEN_HEADS`] and at least 20 more characters of the kind
/// tokens are made of. This program never reads a sign-in file, so this goes by the public shape of the vendors'
/// tokens.
fn token_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out: Vec<(usize, usize)> = Vec::new();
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
            if end - start >= head.len() + 20 {
                out.push((start, end));
            }
            from = end.max(start + head.len());
        }
    }
    // In text order, and one span where two overlap.
    out.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in out {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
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
    for (start, end) in spans {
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
}
