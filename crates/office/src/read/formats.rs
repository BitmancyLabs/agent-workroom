//! How a workbook says that a number is a day, a time or a percentage: a cell holds the number alone (46392), and its
//! number format what it stands for. Shown is what the number stands for, never less than it holds: a figure is not
//! rounded as its format would, since two figures that differ must not look the same. The day of the week and the
//! currency's sign are shown where the format has them.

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

/// How a cell shows its number: what the number stands for, and what its format puts with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub stands: Stands,
    /// The format names the day of the week (`ddd`).
    weekday: bool,
    /// The currency, and whether it stands after the sum.
    money: Option<(String, bool)>,
    /// How many decimals the format always shows.
    decimals: usize,
}

impl Look {
    /// The format has this text beside the digits: kept where it is a currency's sign.
    fn pays_in(&mut self, text: &str, after: bool) {
        const SIGNS: &str = "$€£¥₹₩₽₺₫₪฿₴₦";
        let mut chars = text.chars();
        if chars.next().is_some_and(|c| SIGNS.contains(c)) && chars.next().is_none() {
            self.money.get_or_insert((text.to_string(), after));
        }
    }
}

/// The most looks a workbook's cells are read as having (Excel's own limit).
const LOOKS: usize = 65_490;
/// The last day Excel has: 9999-12-31.
const LAST: f64 = 2_958_466.0;
/// How many days later a workbook begins to count that counts from 1904.
const FROM_1904: f64 = 1462.0;

/// The looks of a workbook's cells (`s="3"` on a cell is the fourth), in its order.
pub fn looks(styles: &str) -> Vec<Look> {
    let mut own = std::collections::HashMap::new();
    let mut out = Vec::new();
    let mut cells = false;
    for t in Pieces::new(styles) {
        match t {
            Piece::Open("numFmt", a, _) if own.len() < LOOKS => {
                if let (Some(id), Some(code)) = (attr(a, "numFmtId"), attr(a, "formatCode")) {
                    own.insert(id, look(&code));
                }
            }
            Piece::Open("cellXfs", _, empty) => cells = !empty,
            Piece::Close("cellXfs") => cells = false,
            Piece::Open("xf", a, _) if cells && out.len() < LOOKS => {
                let id = attr(a, "numFmtId").unwrap_or_default();
                let built_in = || Look {
                    stands: built_in(&id),
                    ..Look::default()
                };
                out.push(own.get(&id).cloned().unwrap_or_else(built_in));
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

/// What a format of the workbook's own says, by its letters: those in quotes, after a `\` or `_`, and in brackets (a
/// colour, a language) say nothing of what the number stands for, but `[h]` does. A currency may stand in any of them.
fn look(code: &str) -> Look {
    let mut chars = code.chars().peekable();
    let (mut day, mut time, mut percent, mut hours) = (false, false, false, false);
    let (mut digits, mut point) = (false, false);
    let mut out = Look::default();
    while let Some(c) = chars.next() {
        match c {
            // Only the first part counts: the next ones are for numbers below zero, zero and words.
            ';' => break,
            '"' => {
                let inside: String = chars.by_ref().take_while(|c| *c != '"').collect();
                out.pays_in(inside.trim(), digits);
            }
            '\\' => {
                if let Some(c) = chars.next() {
                    out.pays_in(c.encode_utf8(&mut [0; 4]), digits);
                }
            }
            '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                // `[$€-407]`: a currency, and the language it is written for. `[$-409]` is a language alone.
                if let Some(money) = inside.strip_prefix('$') {
                    let name = money.split('-').next().unwrap_or("").trim();
                    if !name.is_empty() && name.chars().count() <= 5 {
                        out.money.get_or_insert((name.to_string(), digits));
                    }
                }
                let inside = inside.to_ascii_lowercase();
                hours = hours
                    || !inside.is_empty()
                        && ["h", "m", "s"]
                            .iter()
                            .any(|u| inside.trim_matches(|c| u.starts_with(c)).is_empty());
            }
            '%' => percent = true,
            '0' | '#' | '?' => {
                digits = true;
                out.decimals += usize::from(point && c == '0' && out.decimals < 10);
            }
            '.' => point = true,
            'd' | 'D' => {
                day = true;
                let mut run = 1;
                while chars.next_if(|c| matches!(c, 'd' | 'D')).is_some() {
                    run += 1;
                }
                out.weekday = out.weekday || run > 2;
            }
            'y' | 'Y' => day = true,
            'h' | 'H' | 's' | 'S' => time = true,
            'm' | 'M' if !time => day = day || !code.contains([':', 'h', 'H', 's', 'S']),
            _ => out.pays_in(c.encode_utf8(&mut [0; 4]), digits),
        }
    }
    out.stands = match (day, time) {
        _ if hours => Stands::Hours,
        (true, true) => Stands::Moment,
        (true, false) => Stands::Day,
        (false, true) => Stands::Time,
        _ if percent => Stands::Percent,
        _ => Stands::Number,
    };
    out
}

/// A cell's number as its look shows it: what it stands for ([`shown`]), with the day of the week and the currency where
/// the format has them. A sum gets the decimals of its format (`$24.00`), and keeps those it has more of.
pub fn dressed(value: &str, look: &Look, from_1904: bool) -> String {
    let plain = shown(value, look.stands, from_1904);
    let Some(n) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else {
        return plain;
    };
    match look.stands {
        Stands::Day | Stands::Moment if look.weekday && plain.get(4..5) == Some("-") => {
            let serial = n + if from_1904 { FROM_1904 } else { 0.0 };
            // Before March 1900 Excel's days are not the calendar's.
            if serial < 61.0 {
                return plain;
            }
            let name = ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"][serial as usize % 7];
            format!("{name} {plain}")
        }
        Stands::Number => {
            let Some((money, after)) = &look.money else {
                return plain;
            };
            let (minus, sum) = match plain.strip_prefix('-') {
                Some(sum) => ("-", sum),
                None => ("", plain.as_str()),
            };
            if !sum.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return plain;
            }
            let has = sum.split_once('.').map_or(0, |(_, d)| d.len());
            let point = if has == 0 && look.decimals > 0 {
                "."
            } else {
                ""
            };
            let zeros = "0".repeat(look.decimals.saturating_sub(has));
            // A name in letters (USD) stands apart from the sum, a sign before it does not.
            let word = money.chars().all(char::is_alphabetic);
            match (after, word) {
                (true, _) => format!("{minus}{sum}{point}{zeros} {money}"),
                (false, true) => format!("{money} {minus}{sum}{point}{zeros}"),
                (false, false) => format!("{minus}{money}{sum}{point}{zeros}"),
            }
        }
        _ => plain,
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
            assert_eq!(look(code).stands, what, "{code}");
        }
    }

    #[test]
    fn the_weekday_and_the_currency_are_shown_where_the_format_has_them() {
        for (value, code, said) in [
            ("46392", "ddd d mmm", "Tue 2027-01-05"),
            ("46392.75", "dddd dd/mm/yyyy hh:mm", "Tue 2027-01-05 18:00"),
            ("46392", "dd/mm/yyyy", "2027-01-05"),
            ("46392", "d \"ddd\"", "2027-01-05"),
            ("30", "ddd", "1900-01-30"),
            ("99999999", "ddd", "99999999"),
            ("24", "\"$\"#,##0.00_);[Red]\\(\"$\"#,##0.00\\)", "$24.00"),
            ("24.125", "$#,##0.00", "$24.125"),
            ("-1200.5", "\\$#,##0.00", "-$1200.50"),
            ("24", "#,##0\\ [$€-407]", "24 €"),
            ("24", "[$USD]\\ #,##0.00", "USD 24.00"),
            ("24", "_-* #,##0.00\\ \"€\"_-", "24.00 €"),
            ("24", "0.00 \"days\"", "24"),
            ("24", "[$-409]0.00", "24"),
            ("0.5", "0%", "50%"),
            ("1E-7", "$0.00", "1E-7"),
            ("n/a", "$0.00", "n/a"),
        ] {
            assert_eq!(dressed(value, &look(code), false), said, "{value} {code}");
        }
        assert_eq!(dressed("44930", &look("ddd"), true), "Tue 2027-01-05");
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
