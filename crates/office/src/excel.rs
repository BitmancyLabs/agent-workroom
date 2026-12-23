//! An Excel workbook from rows of cells: numbers, dates, words and formulas, with a bold first row that stays in sight.
//!
//! A formula's result is worked out here too where that can be done ([`crate::formula`]) and stored beside it, as Excel
//! does: a preview, a phone or a mail program shows only stored results. Excel works all of them out anew as it opens
//! the file.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::formula::{self, At, Book, Formula, Got};
use crate::{package, xml, zip, XML};

/// The most sheets, rows and columns of one workbook, and cells of all its sheets.
pub const MOST_SHEETS: usize = 30;
pub const MOST_ROWS: usize = 20_000;
pub const MOST_COLUMNS: usize = 200;
pub const MOST_CELLS: usize = 100_000;
/// Excel's own limits on a cell's text and a formula.
pub(crate) const MOST_WORDS: usize = 32_767;
pub(crate) const MOST_FORMULA: usize = 8_192;
/// A column is as wide as its longest words, between these many characters; longer ones go on over more lines.
const NARROW: usize = 9;
const WIDE: usize = 48;
/// Excel takes about 200 number formats of a file's own.
const MOST_FORMATS: usize = 200;
/// How much of a result in words is told, in characters.
const MOST_TOLD: usize = 80;
/// How many remarks on one workbook are given.
const MOST_REMARKS: usize = 12;

/// What stands in a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Number(f64),
    /// A share of one, shown as a percentage.
    Percent(f64),
    /// A day, as Excel counts them.
    Date(f64),
    Yes(bool),
    Words(String),
    /// Without its `=`.
    Formula(String),
}

impl Cell {
    /// What a person who types `text` into a cell means by it: a formula, a date (2026-12-24), a percentage, a number,
    /// or words. A number that begins with 0 (a postcode, a phone number) and a very long one stay words, as they stand.
    pub fn typed(text: &str) -> Cell {
        let t = text.trim();
        if t.is_empty() {
            return Cell::Empty;
        }
        if let Some(formula) = t.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
            return Cell::Formula(formula.trim().to_string());
        }
        if let Some(day) = day_of(t) {
            return Cell::Date(day);
        }
        if let Some(n) = t.strip_suffix('%').and_then(|n| plain_number(n.trim_end())) {
            return Cell::Percent(n / 100.0);
        }
        match plain_number(t) {
            Some(n) => Cell::Number(n),
            None => Cell::Words(text.to_string()),
        }
    }
}

fn plain_number(t: &str) -> Option<f64> {
    let digits = t.strip_prefix('-').unwrap_or(t);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let all = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let zero_first = whole.len() > 1 && whole.starts_with('0');
    // Excel keeps 15 digits of a number.
    if !all(whole) || !all(part) || zero_first || whole.len() + part.len() > 15 {
        return None;
    }
    t.parse().ok()
}

/// `YYYY-MM-DD` as the day's number in Excel, which counts from 1900-01-01 as 1 and believes that 1900 had a 29
/// February: days before March 1900 stay words.
fn day_of(t: &str) -> Option<f64> {
    let b = t.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let part = |from: usize, to: usize| -> Option<i64> {
        let s = &t.get(from..to)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let long = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let days = *long.get(usize::try_from(month - 1).ok()?)?;
    if !(1900..=9999).contains(&year) || !(1..=days).contains(&day) {
        return None;
    }
    let before = |y: i64| y * 365 + y / 4 - y / 100 + y / 400;
    let this_year: i64 = long[..(month - 1) as usize].iter().sum::<i64>() + day;
    let n = before(year - 1) - before(1899) + this_year + 1;
    (n > 60).then_some(n as f64)
}

/// A day by its number, as `YYYY-MM-DD`: what [`Cell::typed`] takes for a day.
pub fn date(day: f64) -> String {
    // Days since 0000-03-01, in years that begin in March, so that the leap day is a year's last (Howard Hinnant's
    // `civil_from_days`). Excel's day 61 is 1900-03-01.
    let days = day as i64 - 61 + 693_960;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let day = of_year - (153 * from_march + 2) / 5 + 1;
    let month = (from_march + 2) % 12 + 1;
    let year = year + era * 400 + i64::from(month < 3);
    format!("{year:04}-{month:02}-{day:02}")
}

/// One sheet.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    /// Whether the first row names the columns: bold, and in sight while the rest is scrolled.
    pub header: bool,
    /// How a column's numbers are shown, by its number from 0, in Excel's own words (`0.00`, `#,##0 "€"`).
    pub formats: BTreeMap<usize, String>,
}

/// A workbook made: its bytes, what each formula comes to (`Sheet!B4` and its result, as words), and what the one who
/// asked should look at again.
pub struct Made {
    pub bytes: Vec<u8>,
    pub results: Vec<(String, String)>,
    pub remarks: Vec<String>,
}

/// A column's letters by its number from 0: `A`, `Z`, `AA`.
pub fn letters(column: usize) -> String {
    let (mut n, mut out) = (column + 1, Vec::new());
    while n > 0 {
        out.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    out.iter().rev().map(|b| *b as char).collect()
}

/// A column's number from 0 by its letters; none for what names no column of a workbook made here.
pub fn column_of(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 3 || !letters.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return None;
    }
    let n = letters.bytes().fold(0usize, |n, b| {
        n * 26 + usize::from(b.to_ascii_uppercase() - b'A') + 1
    });
    Some(n - 1)
}

/// The workbook, or why none can be made.
pub fn workbook(sheets: &[Sheet]) -> Result<Made, String> {
    let formulas = check(sheets)?;
    let book = Book::new(sheets, &formulas);
    let (mut looks, mut results, mut remarks) = (Looks::default(), Vec::new(), Vec::new());
    let mut pages = Vec::new();
    // The formulas that come to a day.
    let mut days = HashSet::new();
    for (n, sheet) in sheets.iter().enumerate() {
        pages.push(page(
            n,
            sheet,
            &book,
            &mut looks,
            &mut days,
            &mut results,
            &mut remarks,
        ));
    }
    if remarks.len() > MOST_REMARKS {
        let more = remarks.len() - MOST_REMARKS;
        remarks.truncate(MOST_REMARKS);
        remarks.push(format!("and {more} more cells like these"));
    }

    const KIND: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let (sheet_kind, looks_kind) = (
        format!("{KIND}.worksheet+xml"),
        format!("{KIND}.styles+xml"),
    );
    let mut others = vec![("xl/styles.xml".to_string(), looks_kind.as_str())];
    let (mut list, mut rels) = (String::new(), String::new());
    for (n, sheet) in sheets.iter().enumerate() {
        let id = n + 1;
        others.push((format!("xl/worksheets/sheet{id}.xml"), sheet_kind.as_str()));
        list.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>",
            xml(&sheet.name)
        ));
        rels.push_str(&format!(
            "<Relationship Id=\"rId{id}\" Type=\"{R}/worksheet\" Target=\"worksheets/sheet{id}.xml\"/>"
        ));
    }
    let main = "xl/workbook.xml";
    let mut parts = vec![(zip::FIRST.to_string(), crate::app_part())];
    parts.extend(package(main, &format!("{KIND}.sheet.main+xml"), &others));
    parts.push((
        main.into(),
        format!(
            "{XML}<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><bookViews><workbookView/></bookViews><sheets>{list}</sheets><calcPr fullCalcOnLoad=\"1\"/></workbook>"
        ),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!(
            "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}\
             <Relationship Id=\"rId{}\" Type=\"{R}/styles\" Target=\"styles.xml\"/></Relationships>",
            sheets.len() + 1
        ),
    ));
    parts.push(("xl/styles.xml".into(), looks.part()));
    for (n, page) in pages.into_iter().enumerate() {
        parts.push((format!("xl/worksheets/sheet{}.xml", n + 1), page));
    }
    Ok(Made {
        bytes: zip::pack(&parts),
        results,
        remarks,
    })
}

const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Where `_x0041_` and the like stand in a text: Excel reads such as the character of that number.
fn coded(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.match_indices('_').map(|(at, _)| at).filter(|at| {
        let b = &text.as_bytes()[*at..];
        b.len() >= 7
            && b[1].eq_ignore_ascii_case(&b'x')
            && b[2..6].iter().all(u8::is_ascii_hexdigit)
            && b[6] == b'_'
    })
}

/// A cell's words as the workbook has them: what [`coded`] finds stays as it is when its first `_` is itself written so.
fn words(text: &str) -> String {
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for at in coded(text) {
        out.push_str(&text[done..at]);
        out.push_str("_x005F_");
        done = at + 1;
    }
    out.push_str(&text[done..]);
    xml(&out)
}

/// Office programs differ in how they read such a one outside of a cell's words.
fn no_coded(text: &str) -> Result<(), String> {
    match coded(text).next() {
        Some(at) => Err(format!(
            "{} cannot stand here: Excel reads it as one character",
            &text[at..at + 7]
        )),
        None => Ok(()),
    }
}

/// The formulas of the sheets, read; or why these sheets make no workbook that Excel opens.
fn check(sheets: &[Sheet]) -> Result<HashMap<At, Formula>, String> {
    if sheets.is_empty() || sheets.len() > MOST_SHEETS {
        return Err(format!("a workbook has 1 to {MOST_SHEETS} sheets"));
    }
    let mut names: Vec<String> = Vec::new();
    let mut cells = 0;
    let mut formulas = HashMap::new();
    for (n, sheet) in sheets.iter().enumerate() {
        let name = &sheet.name;
        let bad = |c: char| {
            c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') || "[]:*?/\\".contains(c)
        };
        let quoted = name.starts_with('\'') || name.ends_with('\'');
        if name.trim().is_empty()
            || name.encode_utf16().count() > 31
            || name.contains(bad)
            || quoted
        {
            return Err(format!(
                "{name:?} cannot name a sheet: 1 to 31 characters, none of [ ] : * ? / \\, and no ' at its ends"
            ));
        }
        no_coded(name).map_err(|why| format!("sheet {name:?}: {why}"))?;
        let small = name.to_lowercase();
        if small == "history" {
            return Err("Excel keeps the name History for itself: give the sheet another".into());
        }
        if names.contains(&small) {
            return Err(format!("two sheets are named {name:?}"));
        }
        names.push(small);
        if sheet.rows.len() > MOST_ROWS {
            return Err(format!("{name}: a sheet has at most {MOST_ROWS} rows"));
        }
        for (r, row) in sheet.rows.iter().enumerate() {
            if row.len() > MOST_COLUMNS {
                return Err(format!(
                    "{name}, row {}: a row has at most {MOST_COLUMNS} cells",
                    r + 1
                ));
            }
            cells += row.len();
            for (c, cell) in row.iter().enumerate() {
                let at = || format!("{name}!{}{}", letters(c), r + 1);
                match cell {
                    Cell::Words(w) if w.encode_utf16().count() > MOST_WORDS => {
                        return Err(format!(
                            "{}: a cell holds at most {MOST_WORDS} characters",
                            at()
                        ));
                    }
                    Cell::Formula(f) => {
                        if f.chars().count() > MOST_FORMULA {
                            return Err(format!("{}: the formula is too long", at()));
                        }
                        let read = no_coded(f)
                            .and_then(|()| formula::read(f))
                            .map_err(|why| format!("{} (={}): {why}", at(), clip(f)))?;
                        let there = |name: &String| {
                            let small = name.to_lowercase();
                            sheets.iter().any(|s| s.name.to_lowercase() == small)
                        };
                        if let Some(name) = read.sheets.iter().find(|name| !there(name)) {
                            return Err(format!(
                                "{}: the workbook has no sheet {name:?}, and a formula here reads no other file",
                                at()
                            ));
                        }
                        formulas.insert((n, r, c), read);
                    }
                    Cell::Number(n) | Cell::Percent(n) if !n.is_finite() => {
                        return Err(format!("{}: that is no number Excel can hold", at()));
                    }
                    _ => {}
                }
            }
        }
        for (c, f) in &sheet.formats {
            no_coded(f)
                .and_then(|()| format_of(f))
                .map_err(|why| format!("{name}, format of column {}: {why}", letters(*c)))?;
        }
    }
    let formats: HashSet<&String> = sheets.iter().flat_map(|s| s.formats.values()).collect();
    if formats.len() > MOST_FORMATS {
        return Err(format!(
            "a workbook has at most {MOST_FORMATS} number formats"
        ));
    }
    if cells > MOST_CELLS {
        return Err(format!(
            "a workbook made here has at most {MOST_CELLS} cells"
        ));
    }
    Ok(formulas)
}

/// The start of a formula, to name it by.
fn clip(formula: &str) -> String {
    match formula.char_indices().nth(80) {
        Some((at, _)) => format!("{}…", &formula[..at]),
        None => formula.into(),
    }
}

/// What one part of a number format holds, up to a `;`: numbers, days and text cannot be shown by one.
#[derive(Default)]
struct Holds {
    digits: bool,
    days: bool,
    text: bool,
    /// `General`: a number as it is.
    general: bool,
    colour: bool,
    condition: Option<String>,
    /// Digits after an `E`.
    power: bool,
    fraction: bool,
    /// The commas one after the other: each leaves out three digits.
    left_out: usize,
}

impl Holds {
    fn kinds(&self) -> usize {
        [self.digits, self.days, self.text, self.general]
            .iter()
            .filter(|k| **k)
            .count()
    }

    /// Whether this part, the `n`th of `all`, would hide what a cell holds: it shows words in place of the number (or a
    /// 0 for all that is smaller than a billion), and is for more than one number.
    fn hides(&self, n: usize, all: &[Holds]) -> bool {
        let shows = self.kinds() > 0 && self.left_out <= 3;
        // The fourth part is for words, as is one with `@`; the last one before gets every number left.
        let last = all.iter().take(3).rposition(|p| !p.text) == Some(n);
        if shows || self.text || n > 2 {
            return false;
        }
        let conditions: Vec<&str> = all.iter().filter_map(|p| p.condition.as_deref()).collect();
        match &self.condition {
            // Words for one number, such as `[=0]"none"`.
            Some(c) => !c.starts_with('=') || last,
            // The third part is for 0, as long as the first two are for what is above and below it.
            None => {
                n < 2
                    || !(conditions.len() < 2
                        || matches!(conditions[..], [">0", "<0"] | ["<0", ">0"]))
            }
        }
    }
}

/// A number format as the file has it, and whether it shows days or hours; or why Excel would not take it: it calls the
/// whole workbook damaged for one it cannot read. Signs of money and the like are put in quotes; words have to be in
/// quotes already.
fn format_of(said: &str) -> Result<(String, bool), String> {
    if said.trim().is_empty() || said.chars().count() > 80 || said.contains(char::is_control) {
        return Err("a number format has 1 to 80 characters, all on one line".into());
    }
    if said.eq_ignore_ascii_case("general") {
        return Ok(("General".into(), false));
    }
    let none = || format!("{said:?} is no number format");
    let (mut out, mut rest) = (String::new(), said);
    let (mut holds, mut parts) = (Holds::default(), Vec::new());
    // Whether a digit here is what a fraction is a part of: `# ?/16`.
    let mut under = false;
    while let Some(c) = rest.chars().next() {
        let whole = |end: char, what: &str| {
            let at = rest[1..].find(end).map(|at| at + 2);
            at.ok_or_else(|| format!("{what} is not closed in {said:?}"))
        };
        under = c == '/' && holds.digits || under && c.is_ascii_digit();
        if c != ',' && holds.left_out <= 3 {
            holds.left_out = 0;
        }
        let end = match c {
            '"' => whole('"', "a \"")?,
            '[' => {
                let end = whole(']', "a [")?;
                let before = match bracket(&rest[1..end - 1]) {
                    Some(Bracket::Colour) => std::mem::replace(&mut holds.colour, true),
                    Some(Bracket::Condition) => {
                        let said = rest[1..end - 1].replace(' ', "");
                        holds.condition.replace(said).is_some()
                    }
                    Some(Bracket::Money) => false,
                    Some(Bracket::Hours) => {
                        holds.days = true;
                        false
                    }
                    None => return Err(format!("{:?} is not known in a format", &rest[..end])),
                };
                if before {
                    return Err(none());
                }
                end
            }
            '\\' | '_' | '*' => match rest[1..].chars().next() {
                // A digit that fills the cell reads as part of the number.
                Some(next) if !(c == '*' && next.is_ascii_digit()) => 1 + next.len_utf8(),
                _ => return Err(format!("something is missing after {c:?} in {said:?}")),
            },
            '0' | '#' | '?' => {
                // Parts of a second: `ss.00`.
                let seconds = out.trim_end_matches('0').strip_suffix('.');
                let zeros = out.len() - out.trim_end_matches('0').len();
                let parts = seconds.is_some_and(|s| s.ends_with(['s', 'S', ']'])) && holds.days;
                if parts && zeros == 3 {
                    return Err(none());
                }
                holds.digits |= !(c == '0' && parts);
                1
            }
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' => {
                holds.days = true;
                1
            }
            '@' => {
                holds.text = true;
                1
            }
            _ if rest
                .get(..5)
                .is_some_and(|t| t.eq_ignore_ascii_case("am/pm")) =>
            {
                holds.days = true;
                5
            }
            'E' | 'e' if holds.digits && rest[1..].starts_with(['+', '-']) => {
                let again = std::mem::replace(&mut holds.power, true);
                if again || !rest[2..].starts_with(['0', '#', '?']) {
                    return Err(none());
                }
                2
            }
            ';' => {
                // Text has the last part.
                if holds.text || parts.len() == 3 {
                    return Err(none());
                }
                parts.push(std::mem::take(&mut holds));
                1
            }
            ',' => {
                holds.left_out += 1;
                1
            }
            '1'..='9' if under => 1,
            '/' if holds.digits => {
                if std::mem::replace(&mut holds.fraction, true) {
                    return Err(none());
                }
                1
            }
            _ if rest
                .get(..7)
                .is_some_and(|t| t.eq_ignore_ascii_case("general")) =>
            {
                if std::mem::replace(&mut holds.general, true) {
                    return Err(none());
                }
                7
            }
            _ if rest.get(..3).is_some_and(|t| t.eq_ignore_ascii_case("a/p")) => {
                holds.days = true;
                3
            }
            ' ' | '.' | '%' | '/' | '-' | '+' | '(' | ')' | ':' | '$' => 1,
            c if c.is_alphabetic() || c.is_control() => {
                return Err(format!(
                    "words in a number format stand in quotes, such as 0.00 \"EUR\", not as in {said:?}"
                ));
            }
            c => {
                out.push_str(&format!("\"{c}\""));
                rest = &rest[c.len_utf8()..];
                continue;
            }
        };
        if holds.kinds() > 1 || (holds.general && ".,/%".contains(c)) {
            return Err(none());
        }
        out.push_str(&rest[..end]);
        rest = &rest[end..];
    }
    parts.push(holds);
    // Two parts may have a condition; the third is for all others.
    if parts.iter().filter(|p| p.condition.is_some()).count() > 2 {
        return Err(none());
    }
    if parts.iter().enumerate().any(|(n, p)| p.hides(n, &parts)) {
        return Err(format!(
            "{said:?} does not show the number: 0 or # stands for it"
        ));
    }
    // Excel's own limit, with the quotes put in.
    if out.encode_utf16().count() > 255 {
        return Err("the number format is too long".into());
    }
    let days = parts.iter().any(|p| p.days);
    Ok((out, days))
}

/// What may stand in [ ].
enum Bracket {
    /// A sign of money with where it is from.
    Money,
    Colour,
    Condition,
    /// Hours, minutes or seconds past a day's end.
    Hours,
}

fn bracket(inside: &str) -> Option<Bracket> {
    let small = inside.to_ascii_lowercase();
    let colours = ["black", "blue", "cyan", "green", "magenta", "red", "yellow"];
    let signs = ["<=", ">=", "<>", "=", "<", ">"];
    let than = signs.iter().find_map(|s| small.strip_prefix(s));
    let number = |t: &str| {
        t.chars().all(|c| c.is_ascii_digit() || "-.".contains(c)) && t.parse::<f64>().is_ok()
    };
    // Where it is from: a number of Excel's own list, or a language: `[$€-407]`, `[$-en-US]`.
    let from = inside.split_once('-').map_or("0", |(_, from)| from);
    let listed = (1..=8).contains(&from.len()) && from.bytes().all(|b| b.is_ascii_hexdigit());
    let mut parts = from.split('-');
    let language = parts
        .next()
        .is_some_and(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphabetic()))
        && parts
            .all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()));
    let known = listed || language;
    // White on white is not seen.
    let numbered = small.strip_prefix("color").and_then(|n| {
        let digits = n.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| n.parse().ok())?
    });
    if inside.starts_with('$') && !inside.contains(['"', '[']) && known {
        Some(Bracket::Money)
    } else if colours.contains(&small.as_str())
        || numbered.is_some_and(|n: u8| (1..=56).contains(&n) && n != 2)
    {
        Some(Bracket::Colour)
    } else if than.is_some_and(number) {
        Some(Bracket::Condition)
    } else if ["h", "hh", "m", "mm", "s", "ss"].contains(&small.as_str()) {
        Some(Bracket::Hours)
    } else {
        None
    }
}

/// How cells look: each look once, by its number.
#[derive(Default)]
struct Looks {
    formats: Vec<String>,
    /// The number format, bold, and whether long words go on over more lines.
    looks: Vec<(u32, bool, bool)>,
}

/// Excel's own numbers of the formats it knows without being told: a percentage, and a day as the reader's own
/// computer writes days.
const PERCENT: u32 = 9;
const PERCENT_PART: u32 = 10;
const DAY: u32 = 14;
/// The first number a format of the file's own may have.
const OWN: u32 = 164;

impl Looks {
    fn format(&mut self, words: &str) -> u32 {
        let at = self.formats.iter().position(|f| f == words);
        let at = at.unwrap_or_else(|| {
            self.formats.push(words.to_string());
            self.formats.len() - 1
        });
        OWN + at as u32
    }

    /// The look's number, 0 for a plain cell.
    fn of(&mut self, format: u32, bold: bool, wraps: bool) -> usize {
        let look = (format, bold, wraps);
        if look == (0, false, false) {
            return 0;
        }
        let at = self.looks.iter().position(|l| *l == look);
        at.unwrap_or_else(|| {
            self.looks.push(look);
            self.looks.len() - 1
        }) + 1
    }

    fn part(&self) -> String {
        let formats: String = (OWN..)
            .zip(&self.formats)
            .map(|(id, f)| format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", xml(f)))
            .collect();
        let formats = if formats.is_empty() {
            formats
        } else {
            format!(
                "<numFmts count=\"{}\">{formats}</numFmts>",
                self.formats.len()
            )
        };
        let looks: String = self
            .looks
            .iter()
            .map(|(format, bold, wraps)| {
                let b = u8::from(*bold);
                let (fill, edge) = (b * 2, b);
                let stands = if *wraps {
                    "<alignment vertical=\"top\" wrapText=\"1\"/>"
                } else {
                    "<alignment vertical=\"top\"/>"
                };
                format!(
                    "<xf numFmtId=\"{format}\" fontId=\"{b}\" fillId=\"{fill}\" borderId=\"{edge}\" xfId=\"0\" applyNumberFormat=\"1\" \
                     applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\">{stands}</xf>"
                )
            })
            .collect();
        format!(
            "{XML}<styleSheet xmlns=\"{S}\">{formats}<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font>\
             <font><b/><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts>\
             <fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>\
             <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFEDEDED\"/><bgColor indexed=\"64\"/></patternFill></fill></fills>\
             <borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border><border><left/><right/><top/>\
             <bottom style=\"thin\"><color rgb=\"FFBFBFBF\"/></bottom><diagonal/></border></borders>\
             <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
             <cellXfs count=\"{}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyAlignment=\"1\">\
             <alignment vertical=\"top\"/></xf>{looks}</cellXfs>\
             <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
            self.looks.len() + 1
        )
    }
}

/// A number as it is written in the file and said to the agent: no more digits than it has.
pub fn number(n: f64) -> String {
    // Excel keeps 15 digits: 0.1 + 0.2 is 0.3 to whoever reads it.
    let kept: f64 = format!("{n:.14e}").parse().unwrap_or(n);
    match kept.abs() {
        0.0 => "0".into(),
        // Without hundreds of zeros.
        a if !(1e-9..1e21).contains(&a) => format!("{kept:E}"),
        _ => kept.to_string(),
    }
}

/// Whether words look like an amount a formula cannot count with: `€24`, `1,250`, `24 USD`.
fn looks_like_an_amount(words: &str) -> bool {
    let digits = words.chars().filter(char::is_ascii_digit).count();
    let letters = words.chars().filter(|c| c.is_alphabetic()).count();
    let sign = words.contains(|c| "$€£¥₹".contains(c));
    let grouped = words.contains(',') || words.contains('.');
    let odd = |c: char| !(c.is_alphanumeric() || c.is_whitespace() || "$€£¥₹.,-+'".contains(c));
    let shaped = !words.contains(odd) && words.chars().count() <= 20;
    digits > 0
        && shaped
        && ((sign && letters == 0) || (grouped && letters == 0) || (sign && letters <= 3))
}

/// How many characters a number format puts beside the number: its words in quotes, and a month or a weekday in words.
fn said_beside(format: &str) -> usize {
    let first = format.split(';').next().unwrap_or("");
    let quoted: usize = first
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|w| w.chars().count())
        .sum();
    let small = first.to_lowercase();
    let named = ["mmm", "ddd"].iter().filter(|n| small.contains(*n)).count();
    quoted + named * 8
}

/// How many characters fit across a sheet of paper that stands upright.
const ACROSS: usize = 85;

#[allow(clippy::too_many_arguments)]
fn page(
    n: usize,
    sheet: &Sheet,
    book: &Book,
    looks: &mut Looks,
    days: &mut HashSet<At>,
    results: &mut Vec<(String, String)>,
    remarks: &mut Vec<String>,
) -> String {
    let columns = sheet.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widest = vec![0usize; columns];
    let mut rows = String::new();
    // Each column's own format, and whether it shows days.
    let formats: BTreeMap<usize, (u32, bool)> = sheet
        .formats
        .iter()
        .filter_map(|(c, f)| {
            format_of(f)
                .ok()
                .map(|(f, days)| (*c, (looks.format(&f), days)))
        })
        .collect();
    for (r, row) in sheet.rows.iter().enumerate() {
        let bold = sheet.header && r == 0;
        let mut cells = String::new();
        for (c, cell) in row.iter().enumerate() {
            let at = format!("{}{}", letters(c), r + 1);
            let named = format!("{}!{at}", sheet.name);
            let own = formats.get(&c).filter(|_| !bold).copied();
            // A day stays a day in a column whose numbers have a format.
            let of_day = own.filter(|(_, days)| *days).map_or(DAY, |(f, _)| f);
            let own = own.map(|(f, _)| f);
            let mut shown = String::new();
            let xml = match cell {
                Cell::Empty if !bold => continue,
                Cell::Empty => format!("<c r=\"{at}\" s=\"{}\"/>", looks.of(0, bold, false)),
                Cell::Number(v) | Cell::Percent(v) | Cell::Date(v) => {
                    let usual = match cell {
                        Cell::Percent(v) if ((v * 100.0).round() - v * 100.0).abs() > 1e-9 => {
                            PERCENT_PART
                        }
                        Cell::Percent(_) => PERCENT,
                        Cell::Date(_) => DAY,
                        _ => 0,
                    };
                    let look = match cell {
                        Cell::Date(_) => of_day,
                        _ => own.unwrap_or(usual),
                    };
                    shown = if usual == DAY {
                        "31/12/2026".into()
                    } else {
                        number(*v)
                    };
                    format!(
                        "<c r=\"{at}\" s=\"{}\"><v>{}</v></c>",
                        looks.of(look, bold, false),
                        number(*v)
                    )
                }
                Cell::Yes(b) => format!(
                    "<c r=\"{at}\" s=\"{}\" t=\"b\"><v>{}</v></c>",
                    looks.of(0, bold, false),
                    u8::from(*b)
                ),
                Cell::Words(w) => {
                    if !bold && looks_like_an_amount(w) {
                        remarks.push(format!(
                            "{named} holds {w:?} as words, which no formula counts: give the number alone, and how it is \
                             shown with formats"
                        ));
                    }
                    shown = w
                        .lines()
                        .max_by_key(|l| l.chars().count())
                        .unwrap_or("")
                        .into();
                    let wraps = w.contains('\n') || shown.chars().count() > WIDE;
                    format!(
                        "<c r=\"{at}\" s=\"{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                        looks.of(0, bold, wraps),
                        words(w)
                    )
                }
                Cell::Formula(f) => {
                    let got = book.cell((n, r, c));
                    let stored = book.stored((n, r, c));
                    let day = book.is_day((n, r, c), days);
                    if day {
                        days.insert((n, r, c));
                    }
                    let look = looks.of(if day { of_day } else { own.unwrap_or(0) }, bold, false);
                    let (kind, value) = match &got {
                        Got::Number(v) => ("", format!("<v>{}</v>", number(*v))),
                        Got::Yes(b) => (" t=\"b\"", format!("<v>{}</v>", u8::from(*b))),
                        Got::Words(w) => (" t=\"str\"", format!("<v>{}</v>", words(w))),
                        Got::Wrong(e) => (" t=\"e\"", format!("<v>{e}</v>")),
                        Got::Empty | Got::Unknown(_) => ("", String::new()),
                    };
                    match &got {
                        Got::Wrong(e) => remarks.push(format!("{named} (={}) gives {e}", clip(f))),
                        Got::Unknown(why) => remarks.push(format!(
                            "{named} (={}) was not worked out here: {why}. Excel does it when the file is opened",
                            clip(f)
                        )),
                        _ => {}
                    }
                    shown = match &got {
                        Got::Number(n) if day && (61.0..2_958_466.0).contains(n) => date(*n),
                        got => got.said().chars().take(MOST_TOLD).collect(),
                    };
                    results.push((named, shown.clone()));
                    format!(
                        "<c r=\"{at}\" s=\"{look}\"{kind}><f>{}</f>{value}</c>",
                        xml(stored)
                    )
                }
            };
            // A number with a format is often a little longer than its digits.
            let more = own.map_or(0, |_| {
                4 + sheet.formats.get(&c).map_or(0, |f| said_beside(f))
            });
            widest[c] = widest[c].max(shown.chars().count() + more);
            cells.push_str(&xml);
        }
        if !cells.is_empty() {
            rows.push_str(&format!("<row r=\"{}\">{cells}</row>", r + 1));
        }
    }
    // Printed as wide as the paper, however many pages long: Excel would print the columns that do not fit on pages of
    // their own.
    let across: usize = widest.iter().map(|w| (w + 2).clamp(NARROW, WIDE + 2)).sum();
    let turned = if across > ACROSS {
        "landscape"
    } else {
        "portrait"
    };
    let printed =
        format!("<pageSetup orientation=\"{turned}\" fitToWidth=\"1\" fitToHeight=\"0\"/>");
    let widths: String = widest
        .iter()
        .enumerate()
        .map(|(c, w)| {
            let (id, w) = (c + 1, (w + 2).clamp(NARROW, WIDE + 2));
            format!("<col min=\"{id}\" max=\"{id}\" width=\"{w}\" customWidth=\"1\"/>")
        })
        .collect();
    let widths = if widths.is_empty() {
        widths
    } else {
        format!("<cols>{widths}</cols>")
    };
    let stays = if sheet.header && sheet.rows.len() > 1 {
        "<pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/>"
    } else {
        ""
    };
    let open = if n == 0 { " tabSelected=\"1\"" } else { "" };
    format!(
        "{XML}<worksheet xmlns=\"{S}\"><sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><sheetViews><sheetView{open} workbookViewId=\"0\">{stays}</sheetView></sheetViews>\
         {widths}<sheetData>{rows}</sheetData>{printed}</worksheet>"
    )
}

#[cfg(test)]
mod tests;
