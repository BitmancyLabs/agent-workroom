//! What a search found, as it may be handed on: titles and addresses from the raw answer alone, and the summary a model
//! wrote, with every address cut out of it that is not among them. A summary is a model's words, and can name a place
//! nobody found.
//!
//! Programs and files have dots in their names too (`os.path`, `README.md`). A name alone, with no `https://` or `www.`
//! before it and no link to it, is an address only when a path, a port or a query follows it, or when it ends as sites
//! do ([`SITES`]): one with a rarer ending stays. So does a name in another script without `https://`; no page is read by
//! one either (`proxy::WebAddress`).
//!
//! Area: Project setup.

use super::*;
use proxy::WebAddress;

const MOST_HITS: usize = 20;
const MOST_TITLE: usize = 300;
const MOST_TEXT: usize = 1500;
const MOST_SUMMARY: usize = 8000;
/// What stands in the summary where an address was.
const LEFT_OUT: &str = "[address left out]";
/// Endings by which people know the address of a site. None that files have too (md, rs, py, sh), and none that is as
/// common in a program's names (app, info).
const SITES: [&str; 24] = [
    "com", "org", "net", "edu", "gov", "io", "dev", "ai", "co", "eu", "uk", "de", "fr", "nl", "es",
    "it", "ch", "se", "us", "ca", "au", "jp", "cn", "ru",
];

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Hit {
    pub title: String,
    pub address: String,
    /// What the page says, where the program gave it.
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Answer {
    /// The words that were searched.
    pub words: String,
    pub hits: Vec<Hit>,
    pub summary: String,
}

impl Answer {
    /// The answer within its limits: results with an address that can be read, each title on one line, and the summary
    /// without an address that is not among them.
    pub fn checked(self) -> Answer {
        let whole = |hit: Hit| {
            let title = crate::web::seen(&hit.title);
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(Hit {
                title: start(&title, MOST_TITLE),
                address: WebAddress::parse(&hit.address).ok()?.to_string(),
                text: hit.text.map(|t| start(&crate::web::seen(&t), MOST_TEXT)),
            })
        };
        let hits: Vec<Hit> = self
            .hits
            .into_iter()
            .filter_map(whole)
            .take(MOST_HITS)
            .collect();
        // Before the addresses are looked for: a sign nobody sees can stand in the middle of one.
        let summary = start(crate::web::seen(&self.summary).trim(), MOST_SUMMARY);
        Answer {
            words: self.words,
            summary: cleaned(&summary, &hits),
            hits,
        }
    }

    /// The results as `web_search` gives them, the first `most`.
    pub fn listed(&self, most: usize) -> String {
        let one = |h: &Hit| json!({"title": h.title, "url": h.address, "content": h.text});
        let list: Vec<Value> = self.hits.iter().map(one).collect();
        crate::web::listed(&list, most, "")
    }
}

fn start(text: &str, most: usize) -> String {
    let (start, cut) = crate::web::start_of(text, most);
    format!("{start}{}", if cut { "..." } else { "" })
}

/// `summary` with each address in it that is a result's written as the result has it, and each other one cut out. Of a
/// Markdown link to such a one its words stay.
fn cleaned(summary: &str, hits: &[Hit]) -> String {
    let known: Vec<WebAddress> = hits
        .iter()
        .filter_map(|h| WebAddress::parse(&h.address).ok())
        .collect();
    let (mut out, mut rest) = (String::new(), summary);
    while let Some(first) = rest.chars().next() {
        let Some(address) = address_at(rest, &out) else {
            // On to the next place where one can begin: after a sign, which may be Markdown's, or after the word.
            let name = rest.find(|c| !in_name(c)).unwrap_or(rest.len());
            let sign = rest[..name].find(|c: char| !c.is_ascii_alphanumeric());
            let next = sign.map_or(name, |at| at + 1);
            let (passed, more) = rest.split_at(next.max(first.len_utf8()));
            out.push_str(passed);
            rest = more;
            continue;
        };
        if let Some((end, kept)) = among(address, &known) {
            out.push_str(&kept);
            rest = &rest[end..];
            continue;
        }
        let end = address.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/' && c != ']');
        rest = &rest[end.len()..];
        let close = rest
            .find([')', '\n'])
            .filter(|at| rest[*at..].starts_with(')'));
        if let (Some(words), Some(close)) = (linked(&out), close) {
            let (lead, words) = words.rsplit_once('[').unwrap_or(("", words));
            out = format!("{lead}{words}");
            rest = &rest[close + 1..];
        } else {
            out.push_str(LEFT_OUT);
        }
    }
    out
}

/// A letter of a site's name as it is written in a text; Markdown may put a `\` before a sign.
fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '\\')
}

/// Where `before` ends inside the target of a Markdown link: what stands before that target.
fn linked(before: &str) -> Option<&str> {
    let (words, target) = before.rsplit_once("](")?;
    (!target.trim_start().contains([')', ' ', '\n'])).then_some(words)
}

/// What follows the `://` that `text` begins with.
fn past_scheme(text: &str) -> Option<&str> {
    [':', '/', '/'].iter().try_fold(text, |rest, sign| {
        rest.trim_start_matches('\\').strip_prefix(*sign)
    })
}

/// What follows the number in brackets (IPv6) that `host` begins with.
fn past_number(host: &str) -> Option<&str> {
    let number = host.trim_start_matches('\\').strip_prefix('[')?;
    let end = number.find(|c: char| !c.is_ascii_alphanumeric() && !":.%\\".contains(c))?;
    number[end..].strip_prefix(']')
}

/// The address `text` begins with, with or without `https://`, as far as it may reach. `before` is what stands before it.
fn address_at<'a>(text: &'a str, before: &str) -> Option<&'a str> {
    if !text.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let (name, after) = text.split_at(text.find(|c| !in_name(c)).unwrap_or(text.len()));
    let host = past_scheme(after);
    if host.is_none() {
        let plain = name.replace('\\', "");
        let plain = plain.trim_end_matches(['.', '-', '_']);
        let (front, ending) = plain.rsplit_once('.')?;
        let site = ending.len() > 1
            && ending.starts_with(|c: char| c.is_ascii_alphabetic())
            && front.split('.').all(|part| !part.is_empty());
        if !site && plain.parse::<std::net::Ipv4Addr>().is_err() {
            return None;
        }
        let mut signs = after.chars();
        let goes_on = match (signs.next(), signs.next()) {
            (Some('/'), _) => true,
            (Some(':'), Some(c)) => c.is_ascii_digit(),
            // Not the end of a question.
            (Some('?'), Some(c)) => c.is_alphanumeric(),
            _ => false,
        };
        if !goes_on {
            let plain = plain.to_ascii_lowercase();
            let ending = ending.split('-').next().unwrap_or("").to_ascii_lowercase();
            let named = plain.starts_with("www.") || SITES.contains(&ending.as_str());
            return (named || linked(before).is_some()).then_some(name);
        }
    }
    let rest = host.and_then(past_number).unwrap_or(text);
    let mut open = 0;
    let end = rest.find(|c: char| {
        open += i32::from(c == '(') - i32::from(c == ')');
        let sign = !c.is_ascii() && !c.is_alphanumeric();
        open < 0 || sign || c.is_whitespace() || "<>\"`|[]{}".contains(c)
    });
    let end = end.unwrap_or(rest.len());
    Some(&text[..text.len() - rest.len() + end])
}

/// Is `text`, or what is left of it without the signs at its end, the address of a result? Where it ends, and the
/// address as the result has it. The bare name of a result's site stays as it is.
fn among(text: &str, known: &[WebAddress]) -> Option<(usize, String)> {
    let page = |a: &WebAddress| {
        let text = a.to_string();
        let text = text.split_once("://").map_or("", |(_, t)| t);
        let text = text.strip_prefix("www.").unwrap_or(text);
        text.trim_end_matches(['/', '.']).to_string()
    };
    let mut end = text.len();
    loop {
        let plain = text[..end].replace('\\', "");
        let bare = !plain.contains([':', '/', '?', '#']);
        let whole = if plain.contains("://") {
            plain
        } else {
            format!("https://{plain}")
        };
        if let Ok(address) = WebAddress::parse(&whole) {
            if let Some(k) = known.iter().find(|k| page(k) == page(&address)) {
                return Some((end, k.to_string()));
            }
            if bare && known.iter().any(|k| k.same_site(&address)) {
                return Some((end, text[..end].to_string()));
            }
        }
        let last = text[..end].chars().next_back()?;
        if last.is_alphanumeric() {
            return None;
        }
        end -= last.len_utf8();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(title: &str, address: &str) -> Hit {
        Hit {
            title: title.into(),
            address: address.into(),
            text: None,
        }
    }

    fn answer(hits: Vec<Hit>, summary: &str) -> Answer {
        let words = "tides".to_string();
        let summary = summary.to_string();
        Answer {
            words,
            hits,
            summary,
        }
        .checked()
    }

    #[test]
    fn an_address_that_is_not_among_the_results_is_cut_out_of_the_summary() {
        let good = "https://www.good.example/a_(b)";
        for (said, left) in [
            (
                "See https://evil.example/x, then go.",
                "See [address left out], then go.",
            ),
            (
                "See evil.example/x?q=1 or www.evil.example.",
                "See [address left out] or [address left out].",
            ),
            ("Ask evil.com: now", "Ask [address left out]: now"),
            (
                "The [tide *table*](https://evil.example/x) says",
                "The tide *table* says",
            ),
            ("A [b](<http://evil.example/x> \"t\") c", "A b c"),
            ("([b](evil.example/x))and", "(b)and"),
            (
                "[good.example/a_(b)](https://evil.example)",
                "https://www.good.example/a_(b)",
            ),
            (
                "<HTTPS://evil.example> **evil\\.com**",
                "<[address left out]> **[address left out]**",
            ),
            (
                "See...evil.com e\u{200b}vil.com",
                "See...[address left out] [address left out]",
            ),
            (
                "ftp://evil.example/x http://192.0.2.1/ 192.0.2.1:80",
                "[address left out] [address left out] [address left out]",
            ),
            (
                "https://good.example/other good.example.evil.com",
                "[address left out] [address left out]",
            ),
            ("https://good.example@evil.com/", "[address left out]"),
            ("詳細はevil.comを参照。", "詳細は[address left out]を参照。"),
            // A result's own, however it is written, is written as the result has it; its site's name stays.
            (
                "(http://good.example/a_(b)).",
                "(https://www.good.example/a_(b)).",
            ),
            (
                "[b](https://www.good.example/a_(b)#made-up), Good.example.",
                "[b](https://www.good.example/a_(b)), Good.example.",
            ),
            // No addresses.
            (
                "Python 3.14.0rc1, e.g. `~/.config/systemd/user/`, a.service, [Service] x=1",
                "Python 3.14.0rc1, e.g. `~/.config/systemd/user/`, a.service, [Service] x=1",
            ),
        ] {
            assert_eq!(answer(vec![hit("t", good)], said).summary, left, "{said}");
        }
    }

    #[test]
    fn an_address_is_seen_behind_a_sign_of_markdown_and_with_a_number_for_its_host() {
        let good = "https://www.good.example/a_(b)";
        let six = "http://[2001:db8::2]/x";
        let hits = vec![hit("t", good), hit("t", six)];
        let wrong: Vec<String> = [
            (
                "_https://evil.app_ -https://evil.app",
                "_[address left out]_ -[address left out]",
            ),
            (
                "_www.evil.rs_ -www.evil.rs",
                "_[address left out]_ -[address left out]",
            ),
            (
                "a_www.evil.rs \\_evil.com\\_",
                "a_[address left out] \\_[address left out]\\_",
            ),
            (
                "_evil.com_ -evil.com",
                "_[address left out]_ -[address left out]",
            ),
            (
                "_evil.com/path_ -evil.rs/x",
                "_[address left out]_ -[address left out]",
            ),
            (
                "_https://good.example/a_(b)_",
                "_https://www.good.example/a_(b)_",
            ),
            ("-good.example/a_(b)", "-https://www.good.example/a_(b)"),
            (
                "http://[2001:db8::1]/x (http://[2001:db8::1]).",
                "[address left out] ([address left out]).",
            ),
            (
                "[a](http://[2001:db8::1]:80/x) http://[2001:db8::2]/x",
                "a http://[2001:db8::2]/x",
            ),
            (
                "https:\\/\\/evil.app http:\\/\\/\\[2001:db8::1\\]/x",
                "[address left out] [address left out]",
            ),
            ("https:\\/\\/good.example\\/a\\_(b)", good),
            (
                "_os.path_ -main.rs snake_case.py",
                "_os.path_ -main.rs snake_case.py",
            ),
        ]
        .into_iter()
        .map(|(said, left)| (said, left, answer(hits.clone(), said).summary))
        .filter(|(_, left, got)| left != got)
        .map(|(said, _, got)| format!("{said} => {got}"))
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn names_a_programmer_writes_stay_and_what_is_written_as_an_address_does_not() {
        let said =
            "In v3.14, call `os.path` as README.md: says (or src/main.rs), not node.js. Or run.sh?";
        assert_eq!(answer(vec![], said).summary, said);
        for (said, left) in [
            ("Ask example.com.", "Ask [address left out]."),
            ("An Example.COM-based one", "An [address left out] one"),
            // An ending that files have too: cut by what stands around the name.
            (
                "evil.rs/x evil.rs:80 evil.rs?q=1",
                "[address left out] [address left out] [address left out]",
            ),
            (
                "http://evil.rs www.evil.rs",
                "[address left out] [address left out]",
            ),
            ("[a](evil.rs) [b](<evil.rs>) [c]( //evil.rs \"t\")", "a b c"),
        ] {
            assert_eq!(answer(vec![], said).summary, left, "{said}");
        }
    }

    #[test]
    fn results_have_a_web_address_a_title_of_one_line_and_an_end() {
        let mut hits = vec![
            hit(
                "a\nURL: https://evil.example/\u{202e}",
                "https://a.example/1",
            ),
            hit("b", "javascript:alert(1)"),
            hit("c", "file:///etc/passwd"),
            hit("d", "not an address"),
            hit(&"\u{e9}".repeat(5000), "http://b.example"),
        ];
        let all = answer(hits.clone(), &"\u{e9} ".repeat(50_000));
        assert_eq!(all.hits.len(), 2);
        assert_eq!(all.hits[0].title, "a URL: https://evil.example/");
        assert_eq!(all.hits[1].address, "http://b.example/");
        assert_eq!(all.hits[1].title.chars().count(), MOST_TITLE + 3);
        assert_eq!(all.summary.chars().count(), MOST_SUMMARY + 3);
        // No text was given: there is none.
        assert_eq!(
            all.listed(1),
            "Title: a URL: https://evil.example/\nURL: https://a.example/1\n"
        );
        hits.resize(100, hit("e", "https://e.example/"));
        assert_eq!(answer(hits, "").hits.len(), MOST_HITS);
    }
}
