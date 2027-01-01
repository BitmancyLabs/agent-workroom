//! Texts as the program's messages write them: lists in a sentence ("a, b and c", "a, b or c"), and a long text cut
//! for showing.

/// "a, b and c"; one item alone; nothing for none.
pub fn and_list<S: AsRef<str>>(items: &[S]) -> String {
    joined(items, "and")
}

/// "a, b or c"; one item alone; nothing for none.
pub fn or_list<S: AsRef<str>>(items: &[S]) -> String {
    joined(items, "or")
}

fn joined<S: AsRef<str>>(items: &[S], last_word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [rest @ .., last] => {
            let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} {last_word} {}", rest.join(", "), last.as_ref())
        }
    }
}

/// Cut a text for showing, on a character boundary, and say how much was cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut at = max;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}… ({}{CLIPPED}", &text[..at], text.len() - at)
}

/// How a text that was cut for length ends ([`clip`]).
pub const CLIPPED: &str = " more bytes not shown)";

/// Cut a text for showing by its middle, keeping its start and its end, on character boundaries. For what a
/// program said when it failed: the start says what failed, and the end often says why (a model server's error
/// comes last, after the words the program puts before it).
pub fn clip_ends(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut head = max / 2;
    while head > 0 && !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - (max - max / 2);
    while tail < text.len() && !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{} … ({} bytes not shown) … {}",
        text[..head].trim_end(),
        tail - head,
        text[tail..].trim_start()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_as_a_sentence_does() {
        assert_eq!(and_list::<&str>(&[]), "");
        assert_eq!(and_list(&["a"]), "a");
        assert_eq!(and_list(&["a", "b"]), "a and b");
        assert_eq!(
            and_list(&["a".to_string(), "b".into(), "c".into()]),
            "a, b and c"
        );
        assert_eq!(or_list(&["x", "y", "z"]), "x, y or z");
    }
}
