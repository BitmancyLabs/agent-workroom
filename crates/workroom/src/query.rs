//! The part of an address after its `?`, and a form as a browser sends it: written and read.

/// `text` with each `%XX` as the byte it stands for, and each `+` as a space.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(a), Some(b)) => {
                    out.push(a * 16 + b);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `text` as a value in an address's query.
pub fn in_query(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `fields` as a form's body, or as what stands after the `?` of an address.
pub fn form(fields: &[(&str, &str)]) -> String {
    let one = |(name, value): &(&str, &str)| format!("{}={}", in_query(name), in_query(value));
    fields.iter().map(one).collect::<Vec<_>>().join("&")
}

/// The fields of a query, in their order.
pub fn fields(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name), percent_decode(value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_the_same() {
        let all = [("a b", "https://x.example/?q=1&r=\u{e9}+%"), ("c", "")];
        let text = form(&all);
        assert_eq!(
            text,
            "a%20b=https%3A%2F%2Fx.example%2F%3Fq%3D1%26r%3D%C3%A9%2B%25&c="
        );
        let read = fields(&text);
        assert!(all.iter().zip(&read).all(|(a, b)| a.0 == b.0 && a.1 == b.1));
        assert_eq!(
            fields("&d&e=1+2"),
            [("d".into(), String::new()), ("e".into(), "1 2".into())]
        );
    }
}
