//! What an agent said, as one plain line, for the places that show a glance of it: an Overview card, a running row, a
//! notice. An agent writes Markdown, and there is no room to render it there: its marks (`**`, backticks, `#`) are
//! taken out and its words kept. A line too long ends in "…" at the end of a word; the whole of it is in the task.

/// The first line of `text` that says something, in plain words, at most `max` characters. A heading is passed over
/// when something follows it ("What happened" alone says nothing).
pub(super) fn line(text: &str, max: usize) -> String {
    let mut heading = String::new();
    let mut fenced = false;
    for raw in text.lines() {
        let l = raw.trim();
        if l.starts_with("```") || l.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        // A rule, a table's line of dashes, an empty line: no words in it.
        if !l.chars().any(char::is_alphanumeric) {
            continue;
        }
        if fenced {
            return shorten(l, max);
        }
        let words = plain(block(l));
        let title = l.trim_start_matches('#');
        if l.len() != title.len() && title.starts_with(' ') {
            if heading.is_empty() {
                heading = words;
            }
            continue;
        }
        return shorten(&words, max);
    }
    shorten(&heading, max)
}

/// One line of Markdown in plain words, whole: a heading or a list item without its mark, code, emphasis and links
/// without theirs.
pub(super) fn words(line: &str) -> String {
    plain(block(line.trim()))
}

/// `text` cut to at most `max` characters at the end of a word, with "…" where something was left out. Unlike `clip`
/// it does not count what is missing: for a person's glance, never for a record or an agent.
pub(super) fn shorten(text: &str, max: usize) -> String {
    let text = text.trim();
    let Some((at, _)) = text.char_indices().nth(max) else {
        return text.to_string();
    };
    let head = &text[..at];
    // One long word (a path, an address) is cut inside rather than dropped.
    let end = match head.rfind(char::is_whitespace) {
        Some(space) if space >= at / 2 => space,
        _ => at,
    };
    let head = head[..end].trim_end_matches(|c: char| c.is_whitespace() || ",;:([-–—".contains(c));
    format!("{head}…")
}

/// Names in words: "a, b and c".
pub(super) fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A line without the mark its block starts with: a quote, a heading, a list item, a box to tick.
fn block(line: &str) -> &str {
    let mut l = line;
    while let Some(rest) = l.strip_prefix('>') {
        l = rest.trim_start();
    }
    let title = l.trim_start_matches('#');
    if title.starts_with(' ') {
        l = title.trim_start();
    }
    for mark in ["- ", "* ", "+ "] {
        if let Some(rest) = l.strip_prefix(mark) {
            l = rest.trim_start();
            break;
        }
    }
    for tick in ["[ ] ", "[x] ", "[X] "] {
        if let Some(rest) = l.strip_prefix(tick) {
            l = rest.trim_start();
            break;
        }
    }
    l
}

/// The words of one line of Markdown: code, emphasis and links without their marks. A mark with no partner on the
/// line is a character like any other (`2 * 3`, `*.rs`), and so is an underscore inside a word (`run_check`).
fn plain(line: &str) -> String {
    let c: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' if c.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                out.push(c[i + 1]);
                i += 2;
            }
            '`' => {
                let n = run(&c, i);
                match (i + n..c.len()).find(|&j| c[j] == '`' && c[j - 1] != '`' && run(&c, j) == n)
                {
                    Some(end) => {
                        let code: String = c[i + n..end].iter().collect();
                        out.push_str(code.trim());
                        i = end + n;
                    }
                    None => {
                        out.extend(&c[i..i + n]);
                        i += n;
                    }
                }
            }
            '*' | '_' | '~' => {
                let n = run(&c, i);
                match closing(&c, i, n) {
                    Some(end) => {
                        out.push_str(&plain(&c[i + n..end].iter().collect::<String>()));
                        i = end + n;
                    }
                    None => {
                        out.extend(&c[i..i + n]);
                        i += n;
                    }
                }
            }
            '!' if c.get(i + 1) == Some(&'[') && link(&c, i + 1).is_some() => i += 1,
            '[' => match link(&c, i) {
                Some((words, end)) => {
                    out.push_str(&plain(&words));
                    i = end;
                }
                None => {
                    out.push('[');
                    i += 1;
                }
            },
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// How many times the character at `at` stands there in a row.
fn run(c: &[char], at: usize) -> usize {
    c[at..].iter().take_while(|&&x| x == c[at]).count()
}

/// Where the `n` marks that close the emphasis opened at `at` stand: the opening ones touch the word after them, the
/// closing ones the word before, and neither lies inside a word.
fn closing(c: &[char], at: usize, n: usize) -> Option<usize> {
    let mark = c[at];
    if n > 3 || (mark == '~' && n != 2) {
        return None;
    }
    let in_word = |j: Option<&char>| j.is_some_and(|x| x.is_alphanumeric());
    let opens =
        c.get(at + n).is_some_and(|x| !x.is_whitespace()) && !(at > 0 && in_word(c.get(at - 1)));
    if !opens {
        return None;
    }
    let mut j = at + n;
    while j < c.len() {
        if c[j] == '`' {
            // A mark inside code is not one: past the code, when it closes on this line.
            let k = run(c, j);
            j = (j + k..c.len())
                .find(|&e| c[e] == '`' && c[e - 1] != '`' && run(c, e) == k)
                .map_or(j + k, |e| e + k);
            continue;
        }
        if c[j] == mark {
            let k = run(c, j);
            if k == n && !c[j - 1].is_whitespace() && !in_word(c.get(j + k)) {
                return Some(j);
            }
            j += k;
            continue;
        }
        j += 1;
    }
    None
}

/// `[words](address)` at `at`: its words, and where it ends.
fn link(c: &[char], at: usize) -> Option<(String, usize)> {
    let mut depth = 0;
    let close = (at..c.len()).find(|&j| {
        depth += match c[j] {
            '[' => 1,
            ']' => -1,
            _ => 0,
        };
        depth == 0
    })?;
    if c.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..c.len()).find(|&j| c[j] == ')')?;
    Some((c[at + 1..close].iter().collect(), end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_go_and_the_words_stay() {
        for (said, shown) in [
            (
                "Yes — a mismatch between local `main`'s history and your `pre-push` hook (`push-check`), **not** a bug.",
                "Yes — a mismatch between local main's history and your pre-push hook (push-check), not a bug.",
            ),
            (
                "It is done, but **press \"Update from main\" before you press Finish.** Then go on.",
                "It is done, but press \"Update from main\" before you press Finish. Then go on.",
            ),
            ("- [x] *One* and __two__ and ~~three~~", "One and two and three"),
            ("> See [the `plan`](docs/plan.md) and ![a chart](x.png)", "See the plan and a chart"),
            ("***Both*** of them", "Both of them"),
            // Not marks: an underscore in a name, a star with no partner, a sum, code that holds stars.
            ("run_check and my_long_name stay", "run_check and my_long_name stay"),
            ("2 * 3 * 4 in *.rs", "2 * 3 * 4 in *.rs"),
            ("**kept** `a**b**c` as written", "kept a**b**c as written"),
            ("an open ** and a lone ` stay", "an open ** and a lone ` stay"),
            (r"a \*star\* told as one", "a *star* told as one"),
            ("list[0] and [a note]", "list[0] and [a note]"),
        ] {
            assert_eq!(line(said, 400), shown);
        }
    }

    #[test]
    fn the_line_is_the_first_that_says_something() {
        assert_eq!(
            line("## What happened\n\n---\nThe push was refused.\nMore.", 400),
            "The push was refused."
        );
        assert_eq!(line("\n# Only a heading\n", 400), "Only a heading");
        assert_eq!(line("```\n$ make ci\n```\nPassed.", 400), "$ make ci");
        assert_eq!(line("#29 is done", 400), "#29 is done");
        assert_eq!(line("", 400), "");
        assert_eq!(line("---\n***", 400), "");
    }

    #[test]
    fn a_long_line_ends_at_a_word_and_counts_nothing() {
        assert_eq!(
            line("The work is **finished and committed**, but wait", 30),
            "The work is finished and…"
        );
        assert_eq!(shorten("éééééééé", 3), "ééé…");
        assert_eq!(shorten("exactly", 7), "exactly");
    }
}
