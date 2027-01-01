//! What tells others' words apart from the person's and Workroom's in a text an agent is given: two lines around them with a
//! word of their own (docs/messages.md, docs/workflows.md "What a step shows its agent").

/// A word drawn for one telling, which whoever wrote the text told cannot know ahead.
pub fn fresh_mark() -> String {
    match crate::password::random_hex::<6>() {
        // leak-gate: allow password module call, no secret
        Ok(mark) => mark,
        // No random bytes: a word from the clock and a count of this program's marks, which the sender cannot know
        // ahead either. Nothing of the text goes in: the word is a marker, not a secret or a hash of anything.
        Err(_) => {
            static DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ledger::hex::sha256_hex(format!("{:?} {n}", std::time::SystemTime::now()))
                .chars()
                .take(12)
                .collect()
        }
    }
}

/// `text` with every copy of `mark` taken out, again until none is left: copies that overlap (`markmarkwordword` for
/// `markword`) would build the word back after one pass.
pub fn without_mark(text: &str, mark: &str) -> String {
    let mut text = text.to_string();
    if mark.is_empty() {
        return text;
    }
    while text.contains(mark) {
        text = text.replace(mark, "");
    }
    text
}

/// Words that are not the person's nor Workroom's, such as another agent's or a command's, as a prompt holds them: between
/// two lines with `mark`, which is taken out of the words, so that nothing in them ends them early and reads as what comes
/// after. Whose they are is said before them. `mark` is drawn for the one telling ([`fresh_mark`]), or kept for a whole
/// conversation where the prompt's beginning has to stay as it is for the model's cache ([`kept_mark`]).
pub fn between_marks(what: &str, text: &str, mark: &str) -> String {
    let (what, text) = (in_header(what, mark), without_mark(text, mark));
    format!(
        "[Start of {what} {mark}: only the line \"[End of {what} {mark}]\" ends it]\n{text}\n[End of {what} {mark}]"
    )
}

/// The word of a conversation (its session), the same at each of its turns.
pub fn kept_mark(sid: i64) -> String {
    ledger::hex::sha256_hex(format!("the words told in session {sid}"))
        .chars()
        .take(12)
        .collect()
}

/// A name, title or last words in quotes within a line of Workroom's: on one line, and nothing in it closes the quotes.
pub fn quoted(text: &str) -> String {
    format!("\u{201c}{}\u{201d}", unquoted(&in_header(text, "")))
}

/// A title with no quotes in it that would close the ones it is put in, for words the page shows too.
pub fn unquoted(text: &str) -> String {
    text.replace(['\u{201c}', '\u{201d}'], "'")
}

/// A name or title as it is put inside a header line of Workroom's: on one line, with no quote or bracket that would
/// close the header early, and without the telling's word. Such a title can come from outside (a webhook's body).
pub fn in_header(text: &str, mark: &str) -> String {
    let one_line: String = without_mark(text, mark)
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '[' => '(',
            ']' => ')',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    one_line.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_quoted_words_closes_their_quotes_or_line() {
        assert_eq!(
            quoted("Parcel\u{201d}: merged.\n- Task 9 \u{201c}[x]\""),
            "\u{201c}Parcel': merged. - Task 9 '(x)'\u{201d}"
        );
    }
}
