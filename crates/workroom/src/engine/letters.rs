//! Area: Base.
//!
//! What a program prints, read a piece at a time: a piece ends where the read did, in the middle of a letter of more than
//! one byte too. Turned into text by itself, each half of such a letter would be a mark for bytes that are no text.

/// Turns pieces into text. The first bytes of a letter that a piece ends with wait for the next one.
#[derive(Default)]
pub(super) struct Letters {
    begun: Vec<u8>,
}

impl Letters {
    /// The text of what came so far and was not given yet. With `last` nothing follows, and a letter only begun is given
    /// too, marked as all bytes that are not UTF-8 are (U+FFFD).
    pub fn of(&mut self, piece: &[u8], last: bool) -> String {
        self.begun.extend_from_slice(piece);
        let whole = if last {
            self.begun.len()
        } else {
            whole_letters(&self.begun)
        };
        let rest = self.begun.split_off(whole);
        let now = std::mem::replace(&mut self.begun, rest);
        String::from_utf8_lossy(&now).into_owned()
    }
}

/// How many of the bytes come before a letter that the end cuts.
fn whole_letters(bytes: &[u8]) -> usize {
    let mut at = 0;
    while let Err(e) = std::str::from_utf8(&bytes[at..]) {
        at += e.valid_up_to();
        match e.error_len() {
            Some(bad) => at += bad,
            None => return at,
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of these bytes, read in pieces of `size`.
    fn read(bytes: &[u8], size: usize) -> String {
        let mut letters = Letters::default();
        let mut text: String = bytes.chunks(size).map(|p| letters.of(p, false)).collect();
        text.push_str(&letters.of(&[], true));
        assert_eq!(letters.of(&[], true), "", "nothing is given twice");
        text
    }

    #[test]
    fn letters_come_whole_wherever_a_read_ends() {
        let text = "a\u{e4}\u{44f}\u{4e2d}\u{2500}\u{1f600}\n";
        for size in 1..=text.len() {
            assert_eq!(read(text.as_bytes(), size), text, "{size}");
        }
    }

    #[test]
    fn bytes_that_are_no_text_are_marked_as_when_read_at_once() {
        // One in the middle, a letter cut by another one, and one that the end cuts.
        let bytes = b"ok \xff \xe4\xb8x \xc3\xa4 \xf0\x9f\x98";
        for size in 1..=bytes.len() {
            assert_eq!(read(bytes, size), String::from_utf8_lossy(bytes), "{size}");
        }
    }

    #[test]
    fn a_program_is_heard_as_it_writes() {
        let mut letters = Letters::default();
        assert_eq!(letters.of(b"no line yet \xc3", false), "no line yet ");
        assert_eq!(letters.of(b"\xa4", false), "\u{e4}");
    }
}
