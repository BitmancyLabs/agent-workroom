//! The characters of a text that a reader would not see, and the text with them written out.

/// A character that is there and that nobody sees, or that changes the order in which the others are read. The page has
/// the same list (web-app/src/lib/unseen.ts).
pub fn unseen(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Each character of a text, with whether a reader would not see it. The joiners that some scripts are written with, and
/// the one that makes a sign a picture, are part of the character before them: one of them after a letter that is not
/// ASCII is no hidden word. So is the picture sign (`U+FE0F`) itself between the two: a heart on fire is a heart, that
/// sign, a joiner and a fire. In a key such as `1` in a box it stands between the digit and the box.
///
/// `exact`: a command or a path, where the joiners are not taken for a part of anything.
pub fn each(text: &str, exact: bool) -> impl Iterator<Item = (char, bool)> + '_ {
    // `joined`: the character before, or the one before that where a picture sign that is part of it stands between.
    let (mut before, mut joined) = (' ', ' ');
    let mut rest = text.chars();
    std::iter::from_fn(move || {
        let c = rest.next()?;
        let shows = |to: char| !to.is_ascii() && !unseen(to);
        let key =
            matches!(before, '0'..='9' | '#' | '*') && rest.clone().next() == Some('\u{20e3}');
        let part = match c {
            '\u{fe0f}' => shows(before) || key,
            '\u{200c}' | '\u{200d}' => !exact && shows(joined),
            _ => false,
        };
        if c != '\u{fe0f}' || !part {
            joined = c;
        }
        before = c;
        Some((c, unseen(c) && !part))
    })
}

/// The first character of a text that a reader would not see.
pub fn hidden(text: &str) -> Option<char> {
    each(text, false)
        .find(|(_, hidden)| *hidden)
        .map(|(c, _)| c)
}

/// A text with every character a reader would not see written out (`<U+200B>`), and line ends as one character: for
/// words that are not refused for one, and that a person reads before somebody else is given them.
pub fn written_out(text: &str) -> String {
    write_out(&text.replace("\r\n", "\n"), false)
}

/// The same of a command or a path, to its last character: what runs is what is read.
pub fn written_out_exactly(text: &str) -> String {
    write_out(text, true)
}

fn write_out(text: &str, exact: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for (c, hidden) in each(text, exact) {
        if hidden {
            out.push_str(&format!("<U+{:04X}>", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_reader_would_not_see_is_written_out() {
        for (text, written) in [
            ("one\r\n\ttwo", "one\n\ttwo"),
            (
                "a\u{200b}b\u{202e}c\u{0}\rd",
                "a<U+200B>b<U+202E>c<U+0000><U+000D>d",
            ),
            // A joiner that makes one sign of two is seen as part of them; after a plain letter it is not.
            (
                "\u{1f469}\u{200d}\u{1f4bb} a\u{200d}",
                "\u{1f469}\u{200d}\u{1f4bb} a<U+200D>",
            ),
            // So are a picture sign between them (a heart on fire) and one in a key; a second one is not, nor one alone.
            (
                "\u{2764}\u{fe0f}\u{200d}\u{1f525} 1\u{fe0f}\u{20e3}",
                "\u{2764}\u{fe0f}\u{200d}\u{1f525} 1\u{fe0f}\u{20e3}",
            ),
            (
                "\u{2764}\u{fe0f}\u{fe0f}\u{200d} 1\u{fe0f}\u{200d}",
                "\u{2764}\u{fe0f}<U+FE0F><U+200D> 1<U+FE0F><U+200D>",
            ),
        ] {
            let out = written_out(text);
            assert_eq!(out, written);
            assert_eq!(hidden(&out), None);
        }
        assert_eq!(
            written_out_exactly("\u{1f469}\u{200d}\u{1f4bb} a\r\nb"),
            "\u{1f469}<U+200D>\u{1f4bb} a<U+000D>\nb"
        );
    }

    /// The page writes out the same characters: its list is read here, each `[0x.., 0x..]` from and to.
    #[test]
    fn the_page_has_the_same_list() {
        let page = include_str!("../web-app/src/lib/unseen.ts");
        let list = page.split_once("const UNSEEN = [").unwrap().1;
        let ends: Vec<u32> = list
            .split_once("];")
            .unwrap()
            .0
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|n| u32::from_str_radix(n.strip_prefix("0x")?, 16).ok())
            .collect();
        for c in '\0'..=char::MAX {
            let there = ends.chunks(2).any(|r| (r[0]..=r[1]).contains(&(c as u32)));
            assert_eq!(there, unseen(c), "U+{:04X}", c as u32);
        }
    }
}
