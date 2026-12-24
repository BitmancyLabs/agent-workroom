//! A small scanner of the XML in office files: tags and the text between them, in one pass and without a tree.

/// A piece of XML: a tag that opens (its name, its attributes' text, and whether it closes itself), one that closes,
/// or text between tags. Declarations, comments and CDATA's markers are passed over.
#[derive(Debug, PartialEq)]
pub(super) enum Piece<'a> {
    Open(&'a str, &'a str, bool),
    Close(&'a str),
    Text(&'a str),
}

pub(super) struct Pieces<'a> {
    xml: &'a str,
    at: usize,
}

impl<'a> Pieces<'a> {
    pub(super) fn new(xml: &'a str) -> Self {
        Pieces { xml, at: 0 }
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;
    fn next(&mut self) -> Option<Piece<'a>> {
        loop {
            let rest = self.xml.get(self.at..)?;
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let n = rest.find('<').unwrap_or(rest.len());
                self.at += n;
                return Some(Piece::Text(&rest[..n]));
            }
            let (skip_to, plain) = if rest.starts_with("<!--") {
                ("-->", false)
            } else if rest.starts_with("<![CDATA[") {
                let end = rest.find("]]>").unwrap_or(rest.len());
                self.at += (end + 3).min(rest.len());
                return Some(Piece::Text(&rest[9.min(end)..end]));
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                (">", false)
            } else {
                (">", true)
            };
            let end = rest.find(skip_to).map_or(rest.len(), |e| e + skip_to.len());
            self.at += end;
            if !plain {
                continue;
            }
            let inner = rest[1..end.saturating_sub(1).max(1)].trim_end();
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Piece::Close(name.trim()));
            }
            let empty = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let split = inner
                .find(|c: char| c.is_whitespace())
                .unwrap_or(inner.len());
            return Some(Piece::Open(&inner[..split], &inner[split..], empty));
        }
    }
}

/// An attribute's value from a tag's attribute text, unescaped.
pub(super) fn attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    loop {
        let i = rest.find(name)?;
        let before_ok = i == 0 || rest[..i].ends_with(char::is_whitespace);
        let after = rest[i + name.len()..].trim_start();
        if let Some(v) = after.strip_prefix('=').filter(|_| before_ok) {
            let v = v.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(unescape(&v[1..1 + end]));
            }
        }
        rest = &rest[i + name.len()..];
    }
}

/// XML's five named entities and numbered characters, as text.
pub(super) fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // An entity is short: looked for only near its `&`, so a text of nothing but `&` is read in one pass.
        let Some(end) = rest.bytes().take(11).position(|b| b == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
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

/// Whether a switch such as `<w:b/>` is on: it is, unless its value says no.
pub(super) fn on(attrs: &str, name: &str) -> bool {
    !matches!(
        attr(attrs, name).as_deref(),
        Some("0" | "false" | "off" | "none")
    )
}
