//! A page of the web as text: its title, headings, lists, code and links, without its scripts and styles. A small
//! reader of HTML of our own, made for reading and not for showing: it goes through the page once, never fails, and
//! where a page is broken it gives what it can.

use proxy::{Web, WebAddress, WebAnswer, WebAsk, MAX_REDIRECTS, WEB_TIME};

/// Read the page at `address`: what was found, in words for the agent, and the text of the web that goes with them; or
/// why there is none. Redirects are followed within the site only. For one to another site that is all there is to
/// say, with the address it leads to as the text: the person allowed this address, so the agent asks for that one.
pub fn read_page(web: &Web, address: &WebAddress) -> Result<(String, String), String> {
    let answer = web.ask(&WebAsk {
        address,
        post: None,
        headers: &[(
            "Accept",
            "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5",
        )],
        reach: proxy::Reach::Public,
        redirects: MAX_REDIRECTS,
        time: WEB_TIME,
        enough: &|_| false,
        wanted: &|| true,
    })?;
    if let Some(to) = &answer.leads_to {
        let away = if address.same_site(to) {
            "from https to plain http"
        } else {
            "to another site"
        };
        return Ok((
            format!(
                "No page was read: {address} leads {away}, to the address below, and the person was asked about \
                 this one only. If you still need it, call read_web_page with that address"
            ),
            to.to_string(),
        ));
    }
    if !(200..300).contains(&answer.status) {
        return Err(format!(
            "{} answered {} and gave no page",
            answer.address, answer.status
        ));
    }
    let mut text = text_of(&answer)?;
    if text.trim().is_empty() {
        return Err(format!(
            "{} has no text to read (a page that is made by its scripts, perhaps: they are not run)",
            answer.address
        ));
    }
    if answer.cut {
        text.push_str("\n(The page is longer; the rest was not read.)");
    }
    Ok((format!("The text of the page {}", answer.address), text))
}

/// The text of an answer, by the kind it says it is.
fn text_of(answer: &WebAnswer) -> Result<String, String> {
    if let Some(packed) = answer
        .header("content-encoding")
        .filter(|e| !e.is_empty() && !e.eq_ignore_ascii_case("identity"))
    {
        return Err(format!(
            "{} sent its page compressed ({packed}) though it was asked not to",
            answer.address
        ));
    }
    let said = answer
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = said.split(';').next().unwrap_or("").trim().to_string();
    let start = &answer.body[..answer.body.len().min(1024)];
    let looks_html = start.trim_ascii_start().starts_with(b"<");
    let html = kind.contains("html") || (kind.is_empty() && looks_html);
    let plain = kind.starts_with("text/")
        || ["json", "xml", "javascript", "yaml", "toml"]
            .iter()
            .any(|k| kind.ends_with(k))
        || (kind.is_empty() && !start.contains(&0));
    if !html && !plain {
        return Err(format!(
            "{} is {}, not a page of text, so it was not read",
            answer.address,
            super::start_of(&kind, 100).0
        ));
    }
    let start = String::from_utf8_lossy(start).to_ascii_lowercase();
    let named = charset(&said).or_else(|| html.then(|| charset(&start)).flatten());
    let text = match named.as_deref() {
        Some("iso-8859-1" | "latin1" | "windows-1252" | "us-ascii") => {
            answer.body.iter().map(|b| char::from(*b)).collect()
        }
        _ => String::from_utf8_lossy(&answer.body).into_owned(),
    };
    Ok(if html {
        html_text(&text, &answer.address)
    } else {
        text
    })
}

/// The word after `charset=`.
fn charset(text: &str) -> Option<String> {
    let after = text.split("charset=").nth(1)?;
    let word: String = after
        .trim_start_matches(['"', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    (!word.is_empty()).then_some(word)
}

/// Elements whose inside is not read as text of the page.
const LEFT_OUT: [&str; 8] = [
    "script", "style", "noscript", "template", "svg", "iframe", "textarea", "title",
];

/// Elements that begin and end on a line of their own.
const BLOCKS: [&str; 24] = [
    "address",
    "article",
    "aside",
    "body",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "header",
    "hr",
    "main",
    "nav",
    "option",
    "section",
    "summary",
    "table",
    "thead",
    "tr",
];

/// The page's text as it is put together.
#[derive(Default)]
struct Out {
    text: String,
    /// Inside `pre`: spaces and line ends are kept.
    kept: bool,
    /// A space is due before the next word.
    space: bool,
}

impl Out {
    /// Begin a new line, with `blank` a blank one before it.
    fn line(&mut self, blank: bool) {
        self.space = false;
        if self.text.is_empty() {
            return;
        }
        if !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        if blank && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
    }

    /// A mark of ours, after the space that is due.
    fn mark(&mut self, mark: &str) {
        if std::mem::take(&mut self.space) && !self.text.ends_with(['\n', ' ']) {
            self.text.push(' ');
        }
        self.text.push_str(mark);
    }

    /// Words of the page.
    fn words(&mut self, words: &str) {
        for c in words.chars() {
            if self.kept {
                self.text.push(c);
            } else if c.is_whitespace() {
                self.space = !self.text.is_empty();
            } else {
                self.mark("");
                self.text.push(c);
            }
        }
    }
}

/// One tag: its name in lower case, whether it closes, and the text of its attributes.
struct Tag<'a> {
    name: String,
    closes: bool,
    attributes: &'a str,
}

/// The tag that begins at the start of `html` (a `<`), and where it ends. None when it never does.
fn tag(html: &str) -> Option<(Tag<'_>, usize)> {
    let closes = html[1..].starts_with('/');
    let from = if closes { 2 } else { 1 };
    let name_end = html[from..]
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .map(|i| from + i)?;
    let mut quote = None;
    for (i, b) in html.bytes().enumerate().skip(name_end) {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') if html.as_bytes()[i - 1] == b'=' => quote = Some(b),
            (None, b'>') => {
                return Some((
                    Tag {
                        name: html[from..name_end].to_ascii_lowercase(),
                        closes,
                        attributes: &html[name_end..i],
                    },
                    i + 1,
                ))
            }
            _ => {}
        }
    }
    None
}

/// The value of an attribute.
fn attribute(tag: &Tag, name: &str) -> Option<String> {
    let mut rest = tag.attributes;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim_end();
        let key = key.rsplit(char::is_whitespace).next().unwrap_or("");
        let value = rest[eq + 1..].trim_start();
        let (value, after) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
            _ => value.split_once(char::is_whitespace).unwrap_or((value, "")),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(entities(value));
        }
        rest = after;
    }
    None
}

/// Where `</name` begins in `html`, in any letter case.
fn close_of(html: &str, name: &str) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut at = 0;
    while let Some(i) = html[at..].find("</") {
        let start = at + i;
        let word = bytes.get(start + 2..start + 2 + name.len())?;
        if word.eq_ignore_ascii_case(name.as_bytes()) {
            return Some(start);
        }
        at = start + 2;
    }
    None
}

/// The page's title and its text. When the page says which part is its own (`main`, else `article`), and that part
/// has something to read, the menus and lists of links around it are left out.
fn html_text(html: &str, base: &WebAddress) -> String {
    let mut out = Out::default();
    let mut title = String::new();
    // The address the open link leads to, and how long the text was after its `[`.
    let mut link: Option<(String, usize)> = None;
    // The first `main` and the first `article`: where each begins and ends in the text.
    let mut parts: [(&str, Option<usize>, Option<usize>); 2] =
        [("main", None, None), ("article", None, None)];
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.words(&entities(&rest[..at]));
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        let next = rest[1..].trim_start_matches('/').chars().next();
        if !next.is_some_and(|c| c.is_ascii_alphabetic()) {
            if matches!(next, Some('!' | '?')) {
                rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            } else {
                out.words("<");
                rest = &rest[1..];
            }
            continue;
        }
        let Some((tag, end)) = tag(rest) else {
            rest = "";
            break;
        };
        rest = &rest[end..];
        let name = tag.name.as_str();
        if !tag.closes && LEFT_OUT.contains(&name) && !tag.attributes.ends_with('/') {
            let inside = close_of(rest, name).unwrap_or(rest.len());
            if name == "title" && title.is_empty() {
                let mut words = Out::default();
                words.words(&entities(&rest[..inside]));
                title = words.text;
            }
            rest = &rest[inside..];
            continue;
        }
        if name == "a" {
            close_link(&mut out, &mut link);
            let to = attribute(&tag, "href").filter(|h| !tag.closes && !h.trim().starts_with('#'));
            if let Some(to) = to.and_then(|h| base.join(&h).ok()) {
                out.mark("[");
                link = Some((to.to_string(), out.text.len()));
            }
            continue;
        }
        let part = parts.iter_mut().find(|p| p.0 == name);
        match (part, tag.closes) {
            (Some(part), false) if part.1.is_none() => {
                close_link(&mut out, &mut link);
                out.line(true);
                part.1 = Some(out.text.len());
            }
            (Some(part), true) if part.1.is_some() && part.2.is_none() => {
                close_link(&mut out, &mut link);
                part.2 = Some(out.text.len());
            }
            _ => {}
        }
        match name {
            "br" => out.line(false),
            "p" | "ul" | "ol" | "blockquote" => out.line(true),
            "li" if !tag.closes => {
                out.line(false);
                out.mark("- ");
            }
            "td" | "th" if tag.closes => out.mark(" | "),
            "pre" => {
                out.line(!tag.closes);
                out.text.push_str("```\n");
                out.kept = !tag.closes;
            }
            "img" => {
                if let Some(alt) = attribute(&tag, "alt").filter(|a| !a.trim().is_empty()) {
                    out.mark("(image: ");
                    out.words(super::start_of(alt.trim(), 300).0);
                    out.space = false;
                    out.mark(") ");
                }
            }
            _ => {
                let level = name
                    .strip_prefix('h')
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=6).contains(n));
                if let Some(level) = level {
                    out.line(true);
                    if !tag.closes {
                        out.mark(&format!("{} ", "#".repeat(level)));
                    }
                } else if BLOCKS.contains(&name) {
                    out.line(false);
                }
            }
        }
    }
    out.words(&entities(rest));
    close_link(&mut out, &mut link);
    let own = parts.iter().find_map(|(_, from, to)| {
        let part = out.text.get((*from)?..to.unwrap_or(out.text.len()))?.trim();
        (part.chars().count() >= 200).then_some(part)
    });
    let text = own.unwrap_or(out.text.trim());
    if title.is_empty() {
        text.to_string()
    } else {
        format!("Title: {title}\n\n{text}")
    }
}

/// End the open link with the address it leads to; one with no words is taken out.
fn close_link(out: &mut Out, link: &mut Option<(String, usize)>) {
    if let Some((to, from)) = link.take() {
        if out.text.len() == from {
            out.text.pop();
        } else {
            out.text.push_str(&format!("]({to})"));
        }
    }
}

/// `text` with its entities (`&amp;`, `&#8217;`) as the characters they are.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest name known here is short: a `&` alone is text, and is not looked past.
        let end = rest
            .bytes()
            .take(12)
            .position(|b| b == b';')
            .filter(|end| *end > 1);
        match end.and_then(|end| Some((entity(&rest[1..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let n = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(n);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "laquo" => '\u{ab}',
        "raquo" => '\u{bb}',
        "bull" => '\u{2022}',
        "middot" => '\u{b7}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "deg" => '\u{b0}',
        "times" => '\u{d7}',
        "larr" => '\u{2190}',
        "rarr" => '\u{2192}',
        "euro" => '\u{20ac}',
        "pound" => '\u{a3}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(html: &str) -> String {
        html_text(html, &WebAddress::parse("https://a.example/b/c").unwrap())
    }

    #[test]
    fn a_page_becomes_its_title_headings_lists_code_and_links() {
        let said = text(
            "<!doctype html><html><head><title>A &amp; B</title><style>p{}</style>\
             <script>if (a < b) alert('</p>')</script></head><body><!-- <p>no</p> -->\
             <h1>Head\n line</h1><p>One <b>two</b>&nbsp;three&#8217;s &bogus; <a href=\"/x?a=1&amp;b=2\">there</a>.</p>\
             <ul><li>first<li><a href='#top'>second</a></ul><a href=\"d\"><img src=x></a>\
             <pre>a  b\n  c</pre><table><tr><td>1</td><td>2</td></tr></table>5 < 6<br>end \
             <a href=javascript:x>js</a></body></html>",
        );
        assert_eq!(
            said,
            "Title: A & B\n\n# Head line\n\nOne two three\u{2019}s &bogus; [there](https://a.example/x?a=1&b=2).\n\n\
             - first\n- second\n\n```\na  b\n  c\n```\n1 | 2 | \n5 < 6\nend js"
        );
    }

    #[test]
    fn the_pages_own_part_is_taken_when_it_says_which() {
        let own = "word ".repeat(60);
        let page =
            format!("<nav><a href=/m>Menu</a></nav><main><p>{own}</p></main><footer>Foot</footer>");
        let said = text(&page);
        assert!(!said.contains("Menu") && !said.contains("Foot"), "{said}");
        // An empty one says nothing of where the text is.
        assert!(text("<main></main><p>Outside</p>").contains("Outside"));
    }

    #[test]
    fn a_broken_page_gives_what_it_can_and_a_hostile_one_ends_soon() {
        assert_eq!(text("a <b"), "a");
        assert_eq!(text("a <p title=\"x>b"), "a");
        assert_eq!(text("a <script>b"), "a");
        assert_eq!(text("</"), "</");
        assert_eq!(text("<\u{e9}>"), "<\u{e9}>");
        assert_eq!(text("&&#x110000;&#xzz;"), "&&#x110000;&#xzz;");
        let started = std::time::Instant::now();
        for piece in [
            "<",
            "<a",
            "<a href=x>",
            "&",
            "<svg>",
            "<!--",
            "<main>",
            "<p =",
            "</",
        ] {
            text(&piece.repeat(300_000));
        }
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }

    #[test]
    fn only_text_is_read_and_by_the_letters_it_says() {
        let answer = |kind: &str, body: &[u8]| WebAnswer {
            address: WebAddress::parse("https://a.example/").unwrap(),
            status: 200,
            headers: vec![("content-type".into(), kind.into())],
            body: body.to_vec(),
            cut: false,
            leads_to: None,
        };
        assert_eq!(
            text_of(&answer("text/html; charset=ISO-8859-1", b"caf\xe9")).unwrap(),
            "caf\u{e9}"
        );
        assert_eq!(
            text_of(&answer("application/json", b"{\"a\": \"<b>\"}")).unwrap(),
            "{\"a\": \"<b>\"}"
        );
        let why = text_of(&answer("application/pdf", b"%PDF")).unwrap_err();
        assert!(why.contains("application/pdf, not a page of text"), "{why}");
        let mut packed = answer("text/html", b"x");
        packed
            .headers
            .push(("content-encoding".into(), "gzip".into()));
        assert!(text_of(&packed).unwrap_err().contains("compressed"));
    }
}
