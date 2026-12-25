//! Where a text holds a key, by its known beginning: what the notice before a person's message is sent goes by, and what
//! the record leaves out. It is the sign-in tokens of [`crate::guards`] and the vendors' beginnings of [`crate::mcp`]
//! together, in one place.
//!
//! Never by length alone: a commit number, a checksum or a long file name is no key here, or people learn to click the
//! notice away. (`mcp::looks_like_key`, which guards a settings file, takes any long run for one: a wrong hit costs less
//! there.)

use crate::guards::{after_written_break, is_word, token_spans, LONGEST_WORD, TOKEN_REMOVED};
use crate::mcp::KEY_HEADS;

/// The beginnings of the sign-ins of agent programs Workroom runs, which the page's Accounts is the place for: Claude
/// Code's, Google's, and those GitHub Copilot takes.
const SIGN_INS: [&str; 5] = ["sk-ant-", "ya29.", "gho_", "ghu_", "github_pat_"];
/// How many characters follow a beginning at least, as in `mcp::looks_like_key`.
const SHORTEST: usize = 16;
/// From how many characters after `sk-` or one of Slack's on it is a key when a part of it is no word. A UUID has 36.
const LONGEST_NAME: usize = 36;
const BEGIN: &str = "-----BEGIN";
const END: &str = "-----END";

/// One key in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub start: usize,
    pub end: usize,
    /// Its public beginning, which gives nothing of it away.
    pub head: &'static str,
}

impl Key {
    /// Is it an agent program's own sign-in?
    pub fn is_sign_in(&self) -> bool {
        SIGN_INS.contains(&self.head)
    }
}

/// The keys a text holds, in its order; none overlaps another.
pub fn find(text: &str) -> Vec<Key> {
    let mut all = token_spans(text);
    for head in KEY_HEADS {
        if head == BEGIN {
            all.extend(private_keys(text));
        } else {
            all.extend(headed(text, head));
        }
    }
    // Of two that start together, the one with the longer beginning names it (`sk-ant-`, not `sk-`).
    all.sort_by_key(|&(start, _, head)| (start, std::cmp::Reverse(head.len())));
    let mut out: Vec<Key> = Vec::new();
    for (start, end, head) in all {
        match out.last_mut() {
            Some(last) if start < last.end => last.end = last.end.max(end),
            _ => out.push(Key { start, end, head }),
        }
    }
    out
}

/// The text with every key in it replaced.
pub fn redact(text: &str) -> std::borrow::Cow<'_, str> {
    let keys = find(text);
    if keys.is_empty() {
        return text.into();
    }
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    for key in keys {
        out.push_str(&text[at..key.start]);
        out.push_str(TOKEN_REMOVED);
        at = key.end;
    }
    out.push_str(&text[at..]);
    out.into()
}

fn in_key(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'=' | b'-')
}

/// Is what follows `head` the rest of an ordinary name, as in `npm_config_registry_of_the_team` and
/// `hf_Qwen3-Coder-30B-A3B-Instruct`? What follows a beginning that ends in `-` or `_` is a key when it holds an
/// unbroken run of letters and digits that is longer than any word. Without one:
///
/// - after `sk-` and Slack's, when it has [`LONGEST_NAME`] characters or more and not every part is a word: some
///   services put a UUID behind `sk-`;
/// - after `glpat-`, when not every part is a word: GitLab's keys have 20 characters that may be `-` and `_` too, so
///   about half of them hold no long run;
/// - after those that end in `_`, never.
fn is_a_name(head: &str, rest: &str) -> bool {
    if !head.ends_with(['-', '_']) {
        return false;
    }
    let mut parts = rest.split(['_', '-', '.', '+', '=']);
    if parts.clone().any(|p| p.len() > LONGEST_WORD) {
        return false;
    }
    head.ends_with('_') || (head != "glpat-" && rest.len() < LONGEST_NAME) || parts.all(is_word)
}

/// Where `head` begins a word with enough behind it, and it is no ordinary name ([`is_a_name`]).
///
/// What was read as one run is not read again from a beginning inside it: that one is a part of the same key, or of the
/// same name, or has still less behind it. So the time grows with the text and no faster (a request may be 12 MB, and
/// every text that goes into the record passes here).
fn headed(text: &str, head: &'static str) -> Vec<(usize, usize, &'static str)> {
    let bytes = text.as_bytes();
    let run = |from: usize| from + bytes[from..].iter().take_while(|c| in_key(**c)).count();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(head) {
        let start = from + i;
        let rest = start + head.len();
        from = rest;
        if start > 0
            && bytes[start - 1].is_ascii_alphanumeric()
            && !after_written_break(text, start)
        {
            continue;
        }
        let mut end = run(rest);
        from = end;
        if end - rest < SHORTEST {
            continue;
        }
        // A signed text (JWT) has parts with dots between. A dot with nothing of a key behind it ends a sentence.
        while bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(|c| in_key(*c)) {
            end = run(end + 1);
        }
        from = end;
        if !is_a_name(head, &text[rest..end]) {
            out.push((start, end, head));
        }
    }
    out
}

/// Private keys as PEM blocks, from the BEGIN line to the END line; without one, to the last line of the key. A
/// certificate, a public key and a BEGIN line alone are none.
fn private_keys(text: &str) -> Vec<(usize, usize, &'static str)> {
    let mut out = Vec::new();
    for (start, _) in text.match_indices(BEGIN) {
        // The line's own words: `RSA PRIVATE KEY`, and the dashes that close it. The dashes are looked for first: the
        // next opening has some, so none of many in one long line is read to the line's end.
        let closed = |from: usize| {
            let n = text[from..].find("-----")?;
            let words = &text[from..from + n];
            (!words.contains('\n')).then_some((words, from + n + 5))
        };
        let Some((label, body)) = closed(start + BEGIN.len()) else {
            continue;
        };
        if !label.contains("PRIVATE KEY") {
            continue;
        }
        let long = |s: &str| {
            s.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')))
                .any(|run| run.len() >= SHORTEST)
        };
        let rest = &text[body..];
        let rest = &rest[..rest.find(BEGIN).unwrap_or(rest.len())];
        let end = match rest.find(END) {
            Some(n) if long(&rest[..n]) => {
                let at = body + n + END.len();
                closed(at).map_or(at, |(_, end)| end)
            }
            Some(_) => continue,
            None => {
                let mut end = body;
                // Each may have the mark of a list or of a quote before it.
                let lines = (rest[past_headers(rest)..].split_whitespace())
                    .filter(|l| !matches!(*l, "-" | "*" | ">"));
                for line in lines.take_while(|l| long(l)) {
                    // A piece of `text`: its place is how far it stands from the start.
                    end = line.as_ptr() as usize - text.as_ptr() as usize + line.len();
                }
                if end == body {
                    continue;
                }
                end
            }
        };
        out.push((start, end, BEGIN));
    }
    out
}

/// Where the header lines end that an old private key with a passphrase has behind its BEGIN line (`Proc-Type: ...`,
/// `DEK-Info: ...`). The lines may be written out in one, with `\n` between them, as a JSON file has them.
fn past_headers(body: &str) -> usize {
    let bytes = body.as_bytes();
    // The line from `at` on, and where the next begins.
    let line = |at: usize| {
        let mut end = at;
        while end < bytes.len() && bytes[end] != b'\n' && !bytes[end..].starts_with(b"\\n") {
            end += 1;
        }
        let next = match bytes.get(end) {
            None => end,
            Some(b'\n') => end + 1,
            Some(_) => end + 2,
        };
        (body[at..end].trim().trim_end_matches("\\r"), next)
    };
    // The rest of the BEGIN line.
    let (rest, mut at) = line(0);
    if !rest.is_empty() {
        return 0;
    }
    loop {
        let (text, next) = line(at);
        let header = text.split_once(':').is_some_and(|(word, _)| {
            !word.is_empty() && word.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        });
        if !header {
            return at;
        }
        at = next;
    }
}

/// A title with no key in it. It is often the start of `whole`, cut short: then also not the piece of a key that the cut
/// went through, which is too short to be known by itself.
pub fn redact_title<'a>(title: &'a str, whole: &str) -> std::borrow::Cow<'a, str> {
    let said = title.trim_end_matches('…').trim_end();
    let Some(from) = whole.find(said).filter(|_| !said.is_empty()) else {
        return redact(title);
    };
    let to = from + said.len();
    match find(whole)
        .iter()
        .find(|k| k.start < to && to < k.end && from <= k.start)
    {
        Some(key) => format!("{}{TOKEN_REMOVED}", redact(&said[..key.start - from])).into(),
        None => redact(title),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters and digits as a generator gives them, put together here so that no scan of this repository stops on one.
    fn random(n: usize) -> String {
        "q7Zk2Xw9Lm4Rt8Vb3Np6Hs1Yd5Gc0Jf"
            .chars()
            .cycle()
            .take(n)
            .collect()
    }

    /// One of each kind, with the beginning it goes by.
    fn each() -> Vec<(&'static str, String)> {
        let mut all: Vec<(&'static str, String)> = [
            ("sk-ant-", "sk-ant-api03-", 93),
            ("ya29.", "ya29.", 60),
            ("gho_", "gho_", 36),
            ("ghu_", "ghu_", 36),
            ("ghp_", "ghp_", 36),
            ("github_pat_", "github_pat_", 59),
            ("ghs_", "ghs_", 36),
            ("ghr_", "ghr_", 76),
            ("sk-proj-", "sk-proj-", 120),
            ("sk-", "sk-", 48),
            ("sk-", "sk-or-v1-", 64),
            ("glpat-", "glpat-", 20),
            ("xoxb-", "xoxb-2847195063-", 24),
            ("xoxp-", "xoxp-2847195063-", 24),
            ("xoxa-", "xoxa-2-", 24),
            ("xapp-", "xapp-1-A0-", 40),
            ("AIza", "AIza", 35),
            ("npm_", "npm_", 36),
            ("hf_", "hf_", 34),
            ("sk_live_", "sk_live_", 99),
            ("rk_live_", "rk_live_", 99),
            ("sk_test_", "sk_test_", 24),
            ("rk_test_", "rk_test_", 99),
        ]
        .map(|(head, start, n)| (head, format!("{start}{}", random(n))))
        .into();
        // With no long run in them: one of GitLab's, and a UUID behind `sk-`.
        let r = random(31);
        all.push((
            "glpat-",
            format!("glpat-{}-{}_{}", &r[..7], &r[7..14], &r[14..18]),
        ));
        all.push((
            "sk-",
            format!("sk-{}", "3f2b8c1e-7d4a-4f6b-9c2d-1e5a7b9c3d4f"),
        ));
        all.push(("AKIA", format!("AKIA{}", "IOSFODNNABCDEFGH")));
        let part = |n| format!("eyJ{}", random(n));
        all.push(("eyJ", format!("{}.{}.{}", part(17), part(60), random(43))));
        all.push(("-----BEGIN", pem("RSA PRIVATE KEY")));
        all.push(("-----BEGIN", pem("OPENSSH PRIVATE KEY")));
        all
    }

    /// The line a PEM block opens (`BEGIN`) or closes (`END`) with. Put together here too: the check before a push refuses
    /// the opening line of a private key wherever it is written out.
    fn edge(word: &str, label: &str) -> String {
        format!("-----{word} {label}-----")
    }

    fn pem(label: &str) -> String {
        let line = random(64);
        let (opens, closes) = (edge("BEGIN", label), edge("END", label));
        format!("{opens}\n{line}\n{line}\nAb/+c=\n{closes}")
    }

    #[test]
    fn every_kind_is_found_whole_wherever_it_stands() {
        for (head, key) in each() {
            for (before, after) in [
                ("", ""),
                ("Use my key ", " for the upload, please."),
                ("The key is ", ". Then go on."),
                ("KEY=", "\nOTHER=1"),
                ("{\"token\": \"", "\"}"),
                ("élan: '", "' – voilà"),
                // Written out, as a printf command or a JSON file has them.
                ("say a\\n", "\\nand b"),
                ("a\\r\\n", "\\r\\n"),
                ("a\\t", "\\tb"),
            ] {
                let text = format!("{before}{key}{after}");
                let found = find(&text);
                assert_eq!(found.len(), 1, "{text}: {found:?}");
                assert_eq!(&text[found[0].start..found[0].end], key, "{text}");
                assert_eq!(found[0].head, head, "{text}");
                assert_eq!(redact(&text), format!("{before}{TOKEN_REMOVED}{after}"));
            }
            // The rule of the settings file, which is wider, knows it too.
            assert!(crate::mcp::looks_like_key(&key), "{key}");
        }
    }

    #[test]
    fn two_keys_are_two_and_only_a_sign_in_is_one() {
        let (a, b) = (format!("npm_{}", random(36)), format!("gho_{}", random(36)));
        let text = format!("{a} and {b}");
        let found = find(&text);
        assert_eq!(found.len(), 2);
        assert!(!found[0].is_sign_in() && found[1].is_sign_in());
    }

    #[test]
    fn a_name_a_number_and_a_checksum_are_no_key() {
        let hex = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        let (opens, closes) = (edge("BEGIN", "PRIVATE KEY"), edge("END", "PRIVATE KEY"));
        for text in [
            // By length alone these would be.
            &hex[..40],
            hex,
            &format!("sha256:{hex}  workroom-0.0.1-x86_64-unknown-linux-gnu.tar.gz"),
            "sha512-z4PhNX7vuL3xVChQ1m2AB9Yg5AULVxXcg/SpIdNs6c5H0NE8XYXysP+DGNKHfuwvY7kxvUdBeoGlODJ6+SfaPg==",
            "3f2b8c1e-7d4a-4f6b-9c2d-1e5a7b9c3d4f",
            "crates/workroom/src/engine/finish_combine_with_everything_that_came_meanwhile_2026_12_24.rs",
            "the-quarterly-report-for-the-northern-region-final-version-3.docx",
            // The beginning of one, in an ordinary name.
            "npm_config_registry_of_the_team",
            "npm_lifecycle_script=build",
            "hf_hub_download_and_cache_the_model",
            "sk-toggleable-content-label-arrow",
            "sk-your-api-key-goes-here",
            "disk-usage-of-the-whole-machine-today",
            "Tasks weighs_what_its_test_file_took",
            "a sk- key, an AKIA key, eyJ, npm_ and hf_",
            "sk_test_mode_of_the_payment_page",
            "sk_live_your_key_goes_here",
            "task_test_q7Zk2Xw9Lm4Rt8Vb3Np6Hs1Yd5",
            // Parts that are no words do not make a key.
            "dependabot/npm_and_yarn/npm_and_yarn-ee9dc8fcc2",
            "hf_Qwen3-Coder-30B-A3B-Instruct",
            "npm_package_name=myApp2go",
            "sk_test_scenario_3ds_required",
            "sk-container-id-1-abc12de",
            // No private key.
            &format!("{opens} is how the file starts, and {closes} how it ends"),
            &format!("It says: expected {opens}"),
            &pem("CERTIFICATE"),
            &pem("PUBLIC KEY"),
        ] {
            assert_eq!(find(text), [], "{text}");
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn a_private_key_cut_short_is_taken_to_its_last_line() {
        let line = random(64);
        let (opens, closes) = (edge("BEGIN", "PRIVATE KEY"), edge("END", "PRIVATE KEY"));
        let text = format!("{opens}\n{line}\n{line}\nand that is all");
        let found = find(&text);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].end..], "\nand that is all");
        let listed = format!("- {opens}\n- {line}\n- {line}\n- no more");
        assert_eq!(redact(&listed), format!("- {TOKEN_REMOVED}\n- no more"));
        // As a JSON file spells it, in one line.
        let text = format!("\"{opens}\\n{line}\\n{closes}\\n\"");
        assert_eq!(redact(&text), format!("\"{TOKEN_REMOVED}\\n\""));
        // The old form with a passphrase: what it is locked with stands before the key, up to an empty line.
        for newline in ["\n", "\r\n", "\\n", "\\r\\n"] {
            let (kind, lock) = ("Proc-Type: 4,ENCRYPTED", "DEK-Info: AES-128-CBC,0A1B2C");
            let text = [&*opens, kind, lock, "", &line, &line].join(newline);
            assert_eq!(redact(&text), TOKEN_REMOVED, "{text}");
        }
        let text = format!("{opens}\nNote: that is how it starts\n\nand no more");
        assert_eq!(find(&text), []);
    }

    #[test]
    fn a_title_cut_in_the_middle_of_a_key_keeps_no_piece_of_it() {
        let key = format!("npm_{}", random(36));
        let whole = format!("Use {key} for it");
        for cut in [9, 20, 30, 44] {
            for mark in ["", "…"] {
                let title = format!("{}{mark}", &whole[..cut]);
                let said = redact_title(&title, &whole);
                assert!(
                    said.starts_with("Use [") && !said.contains("npm_"),
                    "{said}"
                );
            }
        }
        assert_eq!(redact_title("Use the key", &whole), "Use the key");
        assert_eq!(redact_title("…", &whole), "…");
        assert_eq!(
            redact_title(&whole, "x"),
            format!("Use {TOKEN_REMOVED} for it")
        );
    }

    /// Texts of some MB (a request may be 12) that hold one beginning after another. Read again from each, any of them
    /// takes minutes; read once, about a second in a debug build. The limit is wide, for a machine with other work.
    #[test]
    fn the_time_grows_with_the_text_and_no_faster() {
        use std::sync::mpsc::channel;
        use std::time::{Duration, Instant};
        let opens = edge("BEGIN", "PRIVATE KEY");
        let texts = [
            ("one beginning after another", 3, "sk-".to_string()),
            ("a name of beginnings", 3, "npm_ab_".into()),
            ("a sign-in's beginning", 3, "sk-ant-".into()),
            ("a text of many parts", 3, format!("eyJ{}.", random(17))),
            ("openings that never close", 12, "-----BEGIN ".into()),
            ("openings in one line", 12, format!("{opens} ")),
            ("openings with a header", 12, format!("{opens}\\nA: b\\n")),
        ];
        let until = Instant::now() + Duration::from_secs(60);
        let looks = texts.map(|(what, mb, part)| {
            let (done, over) = channel();
            std::thread::spawn(move || {
                let text = part.repeat(mb * 1_000_000 / part.len());
                let _ = done.send(redact(&text).len());
            });
            (what, over)
        });
        let slow: Vec<&str> = looks
            .iter()
            .filter(|(_, over)| {
                let left = until.saturating_duration_since(Instant::now());
                over.recv_timeout(left).is_err()
            })
            .map(|(what, _)| *what)
            .collect();
        assert!(slow.is_empty(), "not read within a minute: {slow:?}");
    }
}
