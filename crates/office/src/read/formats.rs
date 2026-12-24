//! How a workbook says that a number is a day, a time or a percentage: a cell holds the number alone (46392), and its
//! number format what it stands for. Shown is what the number stands for, never less than it holds: a figure is not
//! rounded as its format would, since two figures that differ must not look the same.

use super::xml::{attr, Piece, Pieces};
use crate::excel::{date, number};

/// What a cell's number stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stands {
    #[default]
    Number,
    Percent,
    Day,
    Moment,
    /// A time of day.
    Time,
    /// Hours that go on past 24.
    Hours,
}

/// The most looks a workbook's cells are read as having (Excel's own limit).
const LOOKS: usize = 65_490;
/// The last day Excel has: 9999-12-31.
const LAST: f64 = 2_958_466.0;
/// How many days later a workbook begins to count that counts from 1904.
const FROM_1904: f64 = 1462.0;

/// What the numbers of each look (`s="3"` on a cell) stand for, in the workbook's order.
pub fn looks(styles: &str) -> Vec<Stands> {
    let mut own = std::collections::HashMap::new();
    let mut out = Vec::new();
    let mut cells = false;
    for t in Pieces::new(styles) {
        match t {
            Piece::Open("numFmt", a, _) if own.len() < LOOKS => {
                if let (Some(id), Some(code)) = (attr(a, "numFmtId"), attr(a, "formatCode")) {
                    own.insert(id, stands(&code));
                }
            }
            Piece::Open("cellXfs", _, empty) => cells = !empty,
            Piece::Close("cellXfs") => cells = false,
            Piece::Open("xf", a, _) if cells && out.len() < LOOKS => {
                let id = attr(a, "numFmtId").unwrap_or_default();
                out.push(own.get(&id).copied().unwrap_or_else(|| built_in(&id)));
            }
            _ => {}
        }
    }
    out
}

/// The formats every workbook has, by number (ECMA-376, 18.8.30): files do not spell them out.
fn built_in(id: &str) -> Stands {
    match id.parse().unwrap_or(0) {
        9 | 10 => Stands::Percent,
        14..=17 | 27..=31 | 34..=36 | 50..=58 => Stands::Day,
        18..=21 | 32 | 33 | 45 | 47 => Stands::Time,
        22 => Stands::Moment,
        46 => Stands::Hours,
        _ => Stands::Number,
    }
}

/// What a format of the workbook's own stands for, by its letters: those in quotes, after a `\` or `_`, and in brackets
/// (a colour, a currency) say nothing of it, but `[h]` does.
fn stands(code: &str) -> Stands {
    let mut chars = code.chars();
    let (mut day, mut time, mut percent) = (false, false, false);
    while let Some(c) = chars.next() {
        match c {
            // Only the first part counts: the next ones are for numbers below zero, zero and words.
            ';' => break,
            '"' => while chars.next().is_some_and(|c| c != '"') {},
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let inside = inside.to_ascii_lowercase();
                if !inside.is_empty()
                    && ["h", "m", "s"]
                        .iter()
                        .any(|u| inside.trim_matches(|c| u.starts_with(c)).is_empty())
                {
                    return Stands::Hours;
                }
            }
            '%' => percent = true,
            'y' | 'Y' | 'd' | 'D' => day = true,
            'h' | 'H' | 's' | 'S' => time = true,
            'm' | 'M' if !time => day = day || !code.contains([':', 'h', 'H', 's', 'S']),
            _ => {}
        }
    }
    match (day, time) {
        (true, true) => Stands::Moment,
        (true, false) => Stands::Day,
        (false, true) => Stands::Time,
        _ if percent => Stands::Percent,
        _ => Stands::Number,
    }
}

/// A cell's number as it is read: a day as 2026-12-31, whatever order a computer's language would put it in. What is no
/// number is shown as it is.
pub fn shown(value: &str, stands: Stands, from_1904: bool) -> String {
    let Some(n) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else {
        return value.to_string();
    };
    // Rounded to the second a time was meant as.
    let seconds = (n * 86_400.0).round();
    let whole = (seconds / 86_400.0).floor();
    let of_day = (seconds - whole * 86_400.0) as i64;
    let clock = |s: i64| match s % 60 {
        0 => format!("{:02}:{:02}", s / 3600, s / 60 % 60),
        rest => format!("{:02}:{:02}:{rest:02}", s / 3600, s / 60 % 60),
    };
    let begins = if from_1904 { FROM_1904 } else { 0.0 };
    let day_there = (0.0..LAST).contains(&(n + begins));
    match stands {
        // Day 0 is a time with no day to it.
        Stands::Day | Stands::Moment if day_there && (whole > 0.0 || from_1904) => {
            let day = day(whole + begins);
            if of_day == 0 && stands == Stands::Day {
                day
            } else {
                format!("{day} {}", clock(of_day))
            }
        }
        Stands::Time | Stands::Day | Stands::Moment if n > 0.0 && whole == 0.0 => clock(of_day),
        Stands::Time if day_there && !from_1904 => format!("{} {}", day(whole), clock(of_day)),
        Stands::Hours if (0.0..1e15).contains(&seconds) => clock(seconds as i64),
        Stands::Percent => format!("{}%", number(n * 100.0)),
        _ => {
            let digits = value.bytes().filter(u8::is_ascii_digit).count();
            if digits > 15 && value.contains('.') {
                number(n)
            } else {
                value.trim().to_string()
            }
        }
    }
}

/// Excel counts a 29 February 1900 that never was: the days before it are one further than the calendar says.
fn day(n: f64) -> String {
    match n as i64 {
        60 => "1900-02-29".into(),
        ..60 => date(n + 1.0),
        _ => date(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_says_what_a_number_stands_for() {
        for (code, what) in [
            ("yyyy\\-mm\\-dd", Stands::Day),
            ("[$-409]d\\-mmm\\-yy;@", Stands::Day),
            ("mmmm", Stands::Day),
            ("dd/mm/yyyy hh:mm", Stands::Moment),
            ("h:mm AM/PM", Stands::Time),
            ("mm:ss", Stands::Time),
            ("[h]:mm", Stands::Hours),
            ("[mm]:ss", Stands::Hours),
            ("0.0%", Stands::Percent),
            ("General", Stands::Number),
            ("#,##0.00 \"days\"", Stands::Number),
            ("\"$\"#,##0.00_);[Red]\\(\"$\"#,##0.00\\)", Stands::Number),
            ("#,##0.00\\ [$USD];[Red]-#,##0", Stands::Number),
            ("0.00E+00", Stands::Number),
            ("", Stands::Number),
        ] {
            assert_eq!(stands(code), what, "{code}");
        }
    }

    #[test]
    fn a_number_is_shown_as_what_it_stands_for() {
        for (value, what, said) in [
            ("46392", Stands::Day, "2027-01-05"),
            ("46392.5", Stands::Day, "2027-01-05 12:00"),
            ("46392.75", Stands::Moment, "2027-01-05 18:00"),
            ("46392", Stands::Moment, "2027-01-05 00:00"),
            ("61", Stands::Day, "1900-03-01"),
            ("60", Stands::Day, "1900-02-29"),
            ("1", Stands::Day, "1900-01-01"),
            ("0.375", Stands::Time, "09:00"),
            ("0.75001157407407403", Stands::Time, "18:00:01"),
            ("1.5", Stands::Hours, "36:00"),
            ("0.155", Stands::Percent, "15.5%"),
            ("0.07", Stands::Percent, "7%"),
            ("-3", Stands::Day, "-3"),
            ("99999999", Stands::Day, "99999999"),
            ("0", Stands::Day, "0"),
            ("1200.5", Stands::Number, "1200.5"),
            ("0.30000000000000004", Stands::Number, "0.3"),
            ("12345678901234567", Stands::Number, "12345678901234567"),
            ("#REF!", Stands::Day, "#REF!"),
        ] {
            assert_eq!(shown(value, what, false), said, "{value} {what:?}");
        }
        assert_eq!(shown("44930", Stands::Day, true), "2027-01-05");
    }
}
