//! What a formula comes to: the arithmetic, comparisons and everyday functions of Excel. A formula is read into its parts
//! first ([`read`]): one that is not written as Excel writes them is refused, since Excel calls the whole workbook
//! damaged for it. What is written well but not known here is said to be so ([`Got::Unknown`]) and never guessed.

use std::cell::{Cell as Count, RefCell};
use std::collections::{HashMap, HashSet};

use crate::excel::{column_of, number, Cell, Sheet, MOST_FORMULA, MOST_WORDS};
use crate::functions::{may_be_given, may_be_used, plain_name, stored_name, takes_cells};

/// What a cell or a part of a formula comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Empty,
    Number(f64),
    Yes(bool),
    Words(String),
    /// Excel's own word for what is wrong, such as `#DIV/0!`.
    Wrong(&'static str),
    /// It was not worked out, and why.
    Unknown(String),
}

const DIVIDED: &str = "#DIV/0!";
const KIND: &str = "#VALUE!";
const PLACE: &str = "#REF!";
const SIZE: &str = "#NUM!";

/// How deep a formula may go into itself (Excel's own limit), and how deep working one out may go: each step takes room
/// on the stack. Past [`FIRST_ALONE`] a formula it leads to is worked out first, by itself ([`Book::cell`]).
const DEEPEST: usize = 64;
const DEEPEST_IN_ALL: usize = 800;
const FIRST_ALONE: usize = 100;
/// How much all formulas of a book may read in all: a cell counts as one, with long words as more.
const MOST_READS: usize = 5_000_000;
/// How many bytes of words all formulas of a book may come to: a short formula can repeat a long text.
const MOST_SAID: usize = 2 << 20;

impl Got {
    pub fn said(&self) -> String {
        match self {
            Got::Empty => "0".into(),
            Got::Number(n) => number(*n),
            Got::Yes(true) => "TRUE".into(),
            Got::Yes(false) => "FALSE".into(),
            Got::Words(w) => w.clone(),
            Got::Wrong(e) => (*e).into(),
            Got::Unknown(_) => "?".into(),
        }
    }

    /// As a number in arithmetic.
    fn number(&self) -> Result<f64, Got> {
        match self {
            Got::Empty => Ok(0.0),
            Got::Number(n) => Ok(*n),
            Got::Yes(b) => Ok(f64::from(u8::from(*b))),
            Got::Words(w) => match plain_number(w.trim()) {
                Some(n) => Ok(n),
                // `1,250`, `12%`, `€80`, `5 Jan`: whether it is a number is up to the computer that opens the file.
                None if w.contains(|c: char| c.is_ascii_digit()) => Err(Got::Unknown(format!(
                    "it counts with the words {:?}",
                    w.chars().take(30).collect::<String>()
                ))),
                None => Err(Got::Wrong(KIND)),
            },
            other => Err(other.clone()),
        }
    }

    fn yes(&self) -> Result<bool, Got> {
        match self {
            Got::Words(w) if w.eq_ignore_ascii_case("true") => Ok(true),
            Got::Words(w) if w.eq_ignore_ascii_case("false") => Ok(false),
            Got::Words(_) => Err(Got::Wrong(KIND)),
            other => other.number().map(|n| n != 0.0),
        }
    }

    /// As words, for `&`.
    fn words(&self) -> Result<String, Got> {
        match self {
            Got::Empty => Ok(String::new()),
            Got::Wrong(_) | Got::Unknown(_) => Err(self.clone()),
            other => Ok(other.said()),
        }
    }

    fn failed(&self) -> bool {
        matches!(self, Got::Wrong(_) | Got::Unknown(_))
    }
}

/// A number as every computer reads it: digits, one point, a sign and an exponent.
fn plain_number(text: &str) -> Option<f64> {
    let known = |c: char| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'e' | 'E');
    let n: f64 = text.chars().all(known).then(|| text.parse().ok())??;
    n.is_finite().then_some(n)
}

/// A formula, read.
#[derive(Clone, Debug)]
pub struct Formula {
    whole: Part,
    /// As the file has it: no spaces, names in capitals, each sheet's name in quotes, and the functions newer than the
    /// file format under the names it has for them.
    pub stored: String,
    /// The sheets it names.
    pub sheets: Vec<String>,
}

#[derive(Clone, Debug)]
enum Part {
    Is(Got),
    /// A cell, by its sheet (none for the formula's own), row and column.
    Cell(Option<String>, usize, usize),
    /// Cells side by side: the sheet, the rows from and to (none for whole columns), the columns from and to.
    Cells(Option<String>, Option<(usize, usize)>, (usize, usize)),
    /// Parts with a sign between each two, worked out from the left.
    Row(Box<Part>, Vec<(&'static str, Part)>),
    Minus(Box<Part>),
    /// With so many `%` after it.
    Share(Box<Part>, i32),
    /// A function by its name; what it is not given (`IF(A1,,2)`) is none.
    Call(String, Vec<Option<Part>>),
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Words(String),
    /// A name, a cell or a function: letters, digits, `_`, `.` and `$`.
    Name(String),
    /// The sheet before a `!`.
    Sheet(String),
    Sign(&'static str),
}

/// The signs of a formula, the longer ones first.
const SIGNS: [&str; 17] = [
    "<=", ">=", "<>", "+", "-", "*", "/", "^", "&", "=", "<", ">", "%", "(", ")", ",", ":",
];
/// The signs that stand between two parts, those that bind least first.
const BETWEEN: [&[&str]; 5] = [
    &["<=", ">=", "<>", "=", "<", ">"],
    &["&"],
    &["+", "-"],
    &["*", "/"],
    &["^"],
];

/// The tokens of a formula, each with the text it was written as.
fn tokens(text: &str) -> Result<Vec<(Token, &str)>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (token, end) = if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
            continue;
        } else if c == '"' || c == '\'' {
            quoted(rest, c)?
        } else if c.is_ascii_digit()
            || (c == '.' && rest[1..].starts_with(|d: char| d.is_ascii_digit()))
        {
            let end = number_end(rest);
            let n = rest[..end].parse().ok().filter(|n: &f64| n.is_finite());
            let n = n.ok_or_else(|| format!("{} is no number", &rest[..end]))?;
            (Token::Number(n), end)
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let end = rest
                .find(|d: char| !(d.is_alphanumeric() || matches!(d, '_' | '.' | '$')))
                .unwrap_or(rest.len());
            let name = rest[..end].to_string();
            match rest[end..].starts_with('!') {
                true => (Token::Sheet(name), end + 1),
                false => (Token::Name(name), end),
            }
        } else if let Some(sign) = SIGNS.iter().find(|s| rest.starts_with(**s)) {
            (Token::Sign(sign), sign.len())
        } else if c == ';' {
            return Err("what a function is given is parted by a comma, not a ;".into());
        } else {
            return Err(format!("{c:?} cannot be used in a formula here"));
        };
        out.push((token, &rest[..end]));
        rest = &rest[end..];
    }
    Ok(out)
}

/// Words in `"`, or a sheet's name in `'`: a doubled quote inside stands for one. What it is, and where it ends.
fn quoted(text: &str, quote: char) -> Result<(Token, usize), String> {
    let (mut said, mut at) = (String::new(), 1);
    while let Some(c) = text[at..].chars().next() {
        at += c.len_utf8();
        if c != quote {
            said.push(c);
        } else if text[at..].starts_with(quote) {
            said.push(quote);
            at += 1;
        } else if quote == '"' {
            // Excel's own limit.
            return match said.encode_utf16().count() > 255 {
                true => Err("words in a formula are at most 255 characters".into()),
                false => Ok((Token::Words(said), at)),
            };
        } else if text[at..].starts_with('!') {
            return Ok((Token::Sheet(said), at + 1));
        } else {
            return Err("' stands only around a sheet's name, before a !".into());
        }
    }
    Err(format!("a {quote} is not closed"))
}

/// Where a number at the start of `text` ends: digits, a point, and an exponent.
fn number_end(text: &str) -> usize {
    let end = text
        .find(|d: char| !d.is_ascii_digit() && d != '.')
        .unwrap_or(text.len());
    let after = &text.as_bytes()[end..];
    if !matches!(after.first(), Some(b'e' | b'E')) {
        return end;
    }
    let signed = usize::from(matches!(after.get(1), Some(b'+' | b'-')));
    let digits = after[1 + signed..]
        .iter()
        .take_while(|b| b.is_ascii_digit());
    match digits.count() {
        0 => end,
        n => end + 1 + signed + n,
    }
}

/// Excel's own last row and column, from 0: a name past them is a name and no cell.
const LAST_ROW: usize = 1_048_575;
const LAST_COLUMN: usize = 16_383;

fn column(name: &str) -> Option<usize> {
    column_of(name.strip_prefix('$').unwrap_or(name)).filter(|c| *c <= LAST_COLUMN)
}

/// A cell's row and column by its name (`B4`, `$B$4`), each from 0.
fn place(name: &str) -> Option<(usize, usize)> {
    let digits = name.find(|c: char| c.is_ascii_digit())?;
    let (letters, row) = name.split_at(digits);
    let row: usize = row.parse().ok()?;
    let column = column(letters.strip_suffix('$').unwrap_or(letters))?;
    (1..=LAST_ROW + 1).contains(&row).then(|| (row - 1, column))
}

/// Read a formula, given without its `=`; or why Excel would not take it.
pub fn read(text: &str) -> Result<Formula, String> {
    let tokens = tokens(text)?;
    let mut reader = Reader {
        tokens: &tokens,
        depth: 0,
        sheets: Vec::new(),
    };
    let whole = reader.between(0)?;
    if let Some((_, text)) = reader.tokens.first() {
        return Err(format!("{text:?} does not belong where it stands"));
    }
    let sheets = reader.sheets;
    let stored = tokens.iter().enumerate().map(|(n, (token, text))| {
        let called = matches!(tokens.get(n + 1), Some((Token::Sign("("), _)));
        match token {
            Token::Sheet(name) => format!("'{}'!", name.replace('\'', "''")),
            Token::Name(name) if called => stored_name(&plain_name(name)),
            Token::Name(name) => name.to_ascii_uppercase(),
            _ => text.to_string(),
        }
    });
    let stored: String = stored.collect();
    // Longer than it was given: with `_xlfn.` and the quotes around sheets.
    if stored.encode_utf16().count() > MOST_FORMULA {
        return Err("it is too long".into());
    }
    Ok(Formula {
        whole,
        stored,
        sheets,
    })
}

struct Reader<'t> {
    /// What is not read yet.
    tokens: &'t [(Token, &'t str)],
    depth: usize,
    sheets: Vec<String>,
}

impl Reader<'_> {
    fn sign(&mut self, any: &[&str]) -> Option<&'static str> {
        match self.tokens {
            [(Token::Sign(s), _), rest @ ..] if any.contains(s) => {
                self.tokens = rest;
                Some(s)
            }
            _ => None,
        }
    }

    /// Parts with the signs of [`BETWEEN`] from `level` on between them.
    fn between(&mut self, level: usize) -> Result<Part, String> {
        let Some(signs) = BETWEEN.get(level) else {
            return self.signed();
        };
        let first = self.between(level + 1)?;
        let mut more = Vec::new();
        while let Some(sign) = self.sign(signs) {
            more.push((sign, self.between(level + 1)?));
        }
        Ok(match more.is_empty() {
            true => first,
            false => Part::Row(Box::new(first), more),
        })
    }

    /// In Excel a sign before a number binds closer than `^`: `-2^2` is 4.
    fn signed(&mut self) -> Result<Part, String> {
        let mut minus = 0;
        while let Some(sign) = self.sign(&["+", "-"]) {
            minus += usize::from(sign == "-");
        }
        let mut part = self.single()?;
        let mut shares = 0;
        while self.sign(&["%"]).is_some() {
            shares += 1;
        }
        if shares > 0 {
            part = Part::Share(Box::new(part), shares);
        }
        // Two of them change nothing of a number, but make one of what is none yet: `--(A2="x")`.
        let times = if minus == 0 { 0 } else { 2 - minus % 2 };
        Ok((0..times).fold(part, |part, _| Part::Minus(Box::new(part))))
    }

    fn inside<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(format!("it goes more than {DEEPEST} deep"));
        }
        let got = read(self)?;
        self.depth -= 1;
        Ok(got)
    }

    fn single(&mut self) -> Result<Part, String> {
        let [(token, text), rest @ ..] = self.tokens else {
            return Err("something is missing at its end".into());
        };
        self.tokens = rest;
        match token {
            Token::Number(n) => Ok(Part::Is(Got::Number(*n))),
            Token::Words(w) => Ok(Part::Is(Got::Words(w.clone()))),
            Token::Sign("(") => {
                let part = self.inside(|r| r.between(0))?;
                self.closed()?;
                Ok(part)
            }
            Token::Sheet(sheet) => {
                self.sheets.push(sheet.clone());
                match self.tokens {
                    [(Token::Name(name), _), rest @ ..] => {
                        self.tokens = rest;
                        self.cells(Some(sheet.clone()), name)?
                            .ok_or_else(|| format!("{name} is no cell of {sheet}"))
                    }
                    _ => Err(format!("a cell of {sheet} is missing")),
                }
            }
            Token::Name(name) if self.sign(&["("]).is_some() => {
                self.inside(|r| r.called(plain_name(name)))
            }
            Token::Name(name) => Ok(match name.to_ascii_uppercase().as_str() {
                "TRUE" => Part::Is(Got::Yes(true)),
                "FALSE" => Part::Is(Got::Yes(false)),
                _ => match self.cells(None, name)? {
                    Some(cells) => cells,
                    None => {
                        return Err(format!(
                            "{name} is no cell and no function; words stand in \", a sheet's name with a space in '"
                        ))
                    }
                },
            }),
            Token::Sign(_) => Err(format!("something is missing before {text:?}")),
        }
    }

    fn closed(&mut self) -> Result<(), String> {
        self.sign(&[")"])
            .map(|_| ())
            .ok_or_else(|| "a ( is not closed".into())
    }

    /// A cell, or the cells from it to another (`B2:B9`, `B:B`); none when the name is none of a cell.
    fn cells(&mut self, sheet: Option<String>, name: &str) -> Result<Option<Part>, String> {
        if self.sign(&[":"]).is_none() {
            return Ok(place(name).map(|(row, column)| Part::Cell(sheet, row, column)));
        }
        let [(Token::Name(to), _), rest @ ..] = self.tokens else {
            return Err(format!("the cell after {name}: is missing"));
        };
        self.tokens = rest;
        let order = |a: usize, b: usize| (a.min(b), a.max(b));
        match (place(name), place(to), column(name), column(to)) {
            (Some(a), Some(b), ..) => Ok(Some(Part::Cells(
                sheet,
                Some(order(a.0, b.0)),
                order(a.1, b.1),
            ))),
            (_, _, Some(a), Some(b)) => Ok(Some(Part::Cells(sheet, None, order(a, b)))),
            _ => Err(format!("{name}:{to} names no cells")),
        }
    }

    /// What the function `name` is given, and the `)` after it.
    fn called(&mut self, name: String) -> Result<Part, String> {
        may_be_used(&name)?;
        let mut given = Vec::new();
        if self.sign(&[")"]).is_none() {
            loop {
                let left_out = matches!(self.tokens, [(Token::Sign("," | ")"), _), ..]);
                given.push(match left_out {
                    true => None,
                    false => Some(self.between(0)?),
                });
                if self.sign(&[","]).is_none() {
                    break;
                }
            }
            self.closed()?;
        }
        may_be_given(&name, given.len())?;
        for (n, part) in given.iter().enumerate() {
            // What these come to can be cells again.
            let leads = |name: &str| {
                [
                    "CHOOSE", "IF", "IFS", "INDEX", "OFFSET", "SWITCH", "XLOOKUP",
                ]
                .contains(&name)
            };
            let cells = match part {
                None | Some(Part::Cell(..) | Part::Cells(..)) => true,
                Some(Part::Call(name, _)) => leads(name),
                _ => false,
            };
            if takes_cells(&name, n) && !cells {
                return Err(format!("{name} looks through cells, such as A2:A9"));
            }
        }
        Ok(Part::Call(name, given))
    }
}

/// The sheets a formula reads, and what was worked out already.
pub struct Book<'a> {
    sheets: &'a [Sheet],
    formulas: &'a HashMap<At, Formula>,
    done: RefCell<HashMap<At, Got>>,
    /// The cells whose formulas are being worked out now, to see one that leads back to itself.
    open: RefCell<Vec<At>>,
    /// The formula to be worked out before the one asked for, when that leads too deep.
    first: Count<Option<At>>,
    /// How many rows and columns each sheet has.
    sizes: Vec<(usize, usize)>,
    depth: Count<usize>,
    reads: Count<usize>,
    said: Count<usize>,
}

/// A cell by its sheet, row and column, each from 0.
pub type At = (usize, usize, usize);

/// What a function is given, worked out: one thing, or cells.
enum Given {
    One(Got),
    Cells(Area),
}

/// Cells side by side: a sheet, its first and last row, its first and last column.
#[derive(Clone, Copy, Debug)]
struct Area {
    sheet: usize,
    rows: (usize, usize),
    columns: (usize, usize),
}

type Out = Result<Got, Got>;

const ROUND: &str = "it leads back to itself";
const DEEP: &str = "it goes too deep";

fn several() -> Got {
    Got::Unknown("it works with several cells at once".into())
}

impl<'a> Book<'a> {
    /// `formulas` holds each formula of the sheets, read.
    pub fn new(sheets: &'a [Sheet], formulas: &'a HashMap<At, Formula>) -> Book<'a> {
        Book {
            sheets,
            formulas,
            done: RefCell::default(),
            open: RefCell::default(),
            first: Count::new(None),
            sizes: sheets
                .iter()
                .map(|s| {
                    let wide = s.rows.iter().map(Vec::len).max();
                    (s.rows.len(), wide.unwrap_or(0))
                })
                .collect(),
            depth: Count::new(0),
            reads: Count::new(0),
            said: Count::new(0),
        }
    }

    /// The formula of the cell as the file has it.
    pub fn stored(&self, at: At) -> &str {
        self.formulas.get(&at).map_or("", |f| &f.stored)
    }

    /// Whether the cell's formula comes to a day: another cell that is one, that with days added or taken away, the
    /// first or last of several, or what a function makes that gives days. `days` holds the formulas known to.
    pub fn is_day(&self, at: At, days: &HashSet<At>) -> bool {
        let formula = self.formulas.get(&at);
        formula.is_some_and(|f| self.gives_day(at.0, &f.whole, days))
    }

    fn gives_day(&self, own: usize, part: &Part, days: &HashSet<At>) -> bool {
        let day = |at: At| {
            let row = self.sheets[at.0].rows.get(at.1);
            matches!(row.and_then(|r| r.get(at.2)), Some(Cell::Date(_))) || days.contains(&at)
        };
        match part {
            Part::Cell(sheet, row, column) => {
                day((self.sheet(own, sheet).unwrap_or(own), *row, *column))
            }
            // The first of them says what they are.
            Part::Cells(sheet, rows, columns) => {
                let sheet = self.sheet(own, sheet).unwrap_or(own);
                let (from, to) = rows.unwrap_or((0, LAST_ROW));
                let mut below = from..(to + 1).min(self.sizes[sheet].0);
                let held = |row: &usize| {
                    let cell = self.sheets[sheet].rows[*row].get(columns.0);
                    !matches!(cell, None | Some(Cell::Empty | Cell::Words(_)))
                };
                below
                    .find(held)
                    .is_some_and(|row| day((sheet, row, columns.0)))
            }
            Part::Row(first, more) => {
                let added = |(sign, part): &(&str, Part)| {
                    ["+", "-"].contains(sign) && !self.gives_day(own, part, days)
                };
                self.gives_day(own, first, days) && more.iter().all(added)
            }
            Part::Call(name, given) => match name.as_str() {
                "DATE" | "DATEVALUE" | "EDATE" | "EOMONTH" | "NOW" | "TODAY" | "WORKDAY"
                | "WORKDAY.INTL" => true,
                "MAX" | "MIN" => given
                    .iter()
                    .flatten()
                    .all(|part| self.gives_day(own, part, days)),
                _ => false,
            },
            _ => false,
        }
    }

    /// What the cell comes to. A formula that leads through very many others is worked out from their far end on.
    pub fn cell(&self, at: At) -> Got {
        let mut asked = vec![at];
        loop {
            let at = asked[asked.len() - 1];
            let got = self.here(at);
            match self.first.take() {
                // Each formula asked for waits for the next: one that comes again waits for itself.
                Some(first) if asked.contains(&first) => {
                    let got = Got::Unknown(ROUND.into());
                    self.done.borrow_mut().insert(first, got);
                }
                Some(first) => asked.push(first),
                None => {
                    asked.pop();
                    if asked.is_empty() {
                        return got;
                    }
                }
            }
        }
    }

    fn here(&self, at: At) -> Got {
        let (sheet, row, column) = at;
        let cell = self.sheets[sheet].rows.get(row).and_then(|r| r.get(column));
        let long = match cell {
            Some(Cell::Words(w)) => w.len() / 64,
            _ => 0,
        };
        if let Err(got) = self.read(1 + long) {
            return got;
        }
        match cell {
            None | Some(Cell::Empty) => return Got::Empty,
            Some(Cell::Number(n) | Cell::Percent(n) | Cell::Date(n)) => return Got::Number(*n),
            Some(Cell::Yes(b)) => return Got::Yes(*b),
            Some(Cell::Words(w)) => return Got::Words(w.clone()),
            Some(Cell::Formula(_)) => {}
        }
        if let Some(got) = self.done.borrow().get(&at) {
            let long = match got {
                Got::Words(w) => w.len() / 64,
                _ => 0,
            };
            return self.read(long).map_or_else(|over| over, |()| got.clone());
        }
        let Some(formula) = self.formulas.get(&at) else {
            return Got::Unknown("it could not be read".into());
        };
        if self.open.borrow().contains(&at) {
            return Got::Unknown(ROUND.into());
        }
        if self.depth.get() > FIRST_ALONE {
            self.first.set(Some(at));
        }
        if self.first.get().is_some() {
            return Got::Unknown(DEEP.into());
        }
        self.open.borrow_mut().push(at);
        let got = match self.part(sheet, &formula.whole) {
            Ok(Got::Number(n)) if !n.is_finite() => Got::Wrong(SIZE),
            // An empty cell read by a formula is 0.
            Ok(Got::Empty) => Got::Number(0.0),
            Ok(Got::Words(w)) => {
                self.said.set(self.said.get() + w.len());
                match self.said.get() > MOST_SAID {
                    true => Got::Unknown("the formulas come to too many words".into()),
                    false => Got::Words(w),
                }
            }
            Ok(got) | Err(got) => got,
        };
        self.open.borrow_mut().pop();
        // What was left for later is worked out again.
        if self.first.get().is_none() {
            self.done.borrow_mut().insert(at, got.clone());
        }
        got
    }

    /// Count what is read, or say that it is too much.
    fn read(&self, much: usize) -> Result<(), Got> {
        self.reads.set(self.reads.get() + much);
        match self.reads.get() > MOST_READS {
            true => Err(Got::Unknown("the formulas read too many cells".into())),
            false => Ok(()),
        }
    }

    /// What a part of a formula of the sheet `own` comes to.
    fn part(&self, own: usize, part: &Part) -> Out {
        if self.first.get().is_some() {
            return Err(Got::Unknown(DEEP.into()));
        }
        self.depth.set(self.depth.get() + 1);
        let got = if self.depth.get() > DEEPEST_IN_ALL {
            Err(Got::Unknown(DEEP.into()))
        } else {
            self.worked_out(own, part)
        };
        self.depth.set(self.depth.get() - 1);
        got
    }

    fn worked_out(&self, own: usize, part: &Part) -> Out {
        match part {
            Part::Is(Got::Wrong(e)) => Err(Got::Wrong(e)),
            Part::Is(got) => Ok(got.clone()),
            Part::Cell(sheet, row, column) => {
                let got = self.here((self.sheet(own, sheet)?, *row, *column));
                match got.failed() {
                    true => Err(got),
                    false => Ok(got),
                }
            }
            // Cells where one thing is wanted: only what a newer Excel makes of them.
            Part::Cells(..) => Err(several()),
            Part::Row(first, more) => {
                let mut left = self.part(own, first)?;
                for (sign, right) in more {
                    left = self.two(&left, sign, &self.part(own, right)?)?;
                }
                Ok(left)
            }
            Part::Minus(part) => Ok(Got::Number(-self.part(own, part)?.number()?)),
            Part::Share(part, times) => {
                let n = self.part(own, part)?.number()?;
                Ok(Got::Number(n / 100f64.powi(*times)))
            }
            Part::Call(name, given) => {
                let given = given.iter().map(|g| match g {
                    None => Ok(Given::One(Got::Empty)),
                    // What a function makes of a cell is not what it makes of the same thing written into it.
                    Some(Part::Cell(sheet, row, column)) => Ok(Given::Cells(Area {
                        sheet: self.sheet(own, sheet)?,
                        rows: (*row, *row),
                        columns: (*column, *column),
                    })),
                    Some(Part::Cells(sheet, rows, columns)) => {
                        let sheet = self.sheet(own, sheet)?;
                        Ok(Given::Cells(Area {
                            sheet,
                            rows: rows.unwrap_or((0, LAST_ROW)),
                            columns: *columns,
                        }))
                    }
                    Some(part) => self.part(own, part).map(Given::One),
                });
                match self.function(name, &given.collect::<Vec<_>>()) {
                    Ok(Got::Number(n)) if !n.is_finite() => Err(Got::Wrong(SIZE)),
                    got => got,
                }
            }
        }
    }

    fn sheet(&self, own: usize, named: &Option<String>) -> Result<usize, Got> {
        let Some(name) = named else {
            return Ok(own);
        };
        let small = name.to_lowercase();
        let at = self
            .sheets
            .iter()
            .position(|s| s.name.to_lowercase() == small);
        at.ok_or(Got::Wrong(PLACE))
    }

    fn each(&self, area: Area, mut f: impl FnMut(Got) -> Result<(), Got>) -> Result<(), Got> {
        // Nothing stands past the last row and column of the sheet.
        let (rows, columns) = self.sizes[area.sheet];
        for row in area.rows.0..(area.rows.1 + 1).min(rows) {
            for column in area.columns.0..(area.columns.1 + 1).min(columns) {
                f(self.here((area.sheet, row, column)))?;
            }
        }
        Ok(())
    }

    /// The numbers a function that counts them is given: of cells only those that hold one, as Excel does.
    fn numbers(&self, given: &[Result<Given, Got>]) -> Result<Vec<f64>, Got> {
        let mut out = Vec::new();
        for g in given {
            match g {
                Err(got) => return Err(got.clone()),
                Ok(Given::One(got)) => out.push(got.number()?),
                Ok(Given::Cells(area)) => self.each(*area, |got| {
                    match got {
                        Got::Number(n) => out.push(n),
                        got if got.failed() => return Err(got),
                        _ => {}
                    }
                    Ok(())
                })?,
            }
        }
        Ok(out)
    }

    fn function(&self, name: &str, given: &[Result<Given, Got>]) -> Out {
        let one = |n: usize| -> Out {
            match given.get(n) {
                Some(Ok(Given::One(got))) => Ok(got.clone()),
                Some(Ok(Given::Cells(a))) if a.rows.0 == a.rows.1 && a.columns.0 == a.columns.1 => {
                    let got = self.here((a.sheet, a.rows.0, a.columns.0));
                    match got.failed() {
                        true => Err(got),
                        false => Ok(got),
                    }
                }
                Some(Ok(Given::Cells(_))) => Err(several()),
                Some(Err(got)) => Err(got.clone()),
                None => Err(Got::Unknown(format!("{name} is given too little"))),
            }
        };
        let numbers = || self.numbers(given);
        let some = |all: Vec<f64>, f: fn(f64, f64) -> f64| all.into_iter().reduce(f).unwrap_or(0.0);
        match name {
            "SUM" => Ok(Got::Number(numbers()?.iter().sum())),
            "PRODUCT" => Ok(Got::Number(some(numbers()?, |a, b| a * b))),
            "MIN" => Ok(Got::Number(some(numbers()?, f64::min))),
            "MAX" => Ok(Got::Number(some(numbers()?, f64::max))),
            "AVERAGE" => {
                let all = numbers()?;
                if all.is_empty() {
                    return Err(Got::Wrong(DIVIDED));
                }
                Ok(Got::Number(all.iter().sum::<f64>() / all.len() as f64))
            }
            "COUNT" | "COUNTA" => {
                let mut n = 0;
                for g in given {
                    match g {
                        Ok(Given::Cells(area)) => self.each(*area, |got| {
                            if matches!(got, Got::Unknown(_)) {
                                return Err(got);
                            }
                            n += u32::from(match name {
                                "COUNT" => matches!(got, Got::Number(_)),
                                _ => got != Got::Empty,
                            });
                            Ok(())
                        })?,
                        // What is written into the function counts as a number when it can be read as one.
                        Ok(Given::One(got)) if name == "COUNT" => match got.number() {
                            Err(Got::Unknown(why)) => return Err(Got::Unknown(why)),
                            got => n += u32::from(got.is_ok()),
                        },
                        Err(Got::Unknown(why)) => return Err(Got::Unknown(why.clone())),
                        Err(_) if name == "COUNT" => {}
                        _ => n += 1,
                    }
                }
                Ok(Got::Number(f64::from(n)))
            }
            "ABS" => Ok(Got::Number(one(0)?.number()?.abs())),
            "INT" => Ok(Got::Number(one(0)?.number()?.floor())),
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                let (n, digits) = (one(0)?.number()?, one(1)?.number()?.trunc());
                if digits.abs() > 15.0 {
                    return Err(Got::Unknown("it rounds further than numbers go".into()));
                }
                // As it is read, not as it is kept: 1.005 rounds to 1.01.
                let by = 10f64.powf(digits);
                if !(n * by).is_finite() {
                    return Ok(Got::Number(n));
                }
                let moved: f64 = format!("{:.14e}", n * by).parse().unwrap_or(n * by);
                let whole = match name {
                    "ROUND" => moved.abs().round().copysign(moved),
                    "ROUNDUP" => moved.abs().ceil().copysign(moved),
                    _ => moved.trunc(),
                };
                Ok(Got::Number(whole / by))
            }
            "IF" => match (one(0)?.yes()?, given.len()) {
                (true, _) => one(1),
                (false, 2) => Ok(Got::Yes(false)),
                (false, _) => one(2),
            },
            "IFERROR" => match one(0) {
                Err(Got::Wrong(_)) => one(1),
                other => other,
            },
            "NOT" => Ok(Got::Yes(!one(0)?.yes()?)),
            "AND" | "OR" => {
                let mut all = Vec::new();
                for g in given {
                    match g {
                        Ok(Given::One(got)) => all.push(got.yes()?),
                        // Of cells only yes, no and numbers count.
                        Ok(Given::Cells(area)) => self.each(*area, |got| {
                            match got {
                                Got::Yes(_) | Got::Number(_) => all.push(got.yes()?),
                                got if got.failed() => return Err(got),
                                _ => {}
                            }
                            Ok(())
                        })?,
                        Err(got) => return Err(got.clone()),
                    }
                }
                if all.is_empty() {
                    return Err(Got::Wrong(KIND));
                }
                Ok(Got::Yes(if name == "AND" {
                    all.iter().all(|b| *b)
                } else {
                    all.contains(&true)
                }))
            }
            "SUMIF" | "COUNTIF" => self.those(name, given, &one(1)?),
            _ => Err(Got::Unknown(format!("{name} is not known here"))),
        }
    }

    /// `COUNTIF(cells, which)` and `SUMIF(cells, which, numbers)`.
    fn those(&self, name: &str, given: &[Result<Given, Got>], which: &Got) -> Out {
        let area = |n: usize| match given.get(n) {
            Some(Ok(Given::Cells(a))) => Ok(*a),
            _ => Err(Got::Unknown(format!("{name} is not given cells"))),
        };
        let looked = area(0)?;
        let counted = if given.len() > 2 { area(2)? } else { looked };
        let which = Which::of(which).ok_or_else(|| {
            Got::Unknown(format!("what {name} looks for can be read in several ways"))
        })?;
        let unsure = || {
            Got::Unknown(format!(
                "{name} meets words that can be read in several ways"
            ))
        };
        // The cells past what either sheet holds are all empty, and are counted without being looked at.
        let (across, down) = (
            looked.columns.1 - looked.columns.0 + 1,
            looked.rows.1 - looked.rows.0 + 1,
        );
        let held = |a: Area| {
            let (rows, columns) = self.sizes[a.sheet];
            let left = |all: usize, from: usize| all.saturating_sub(from);
            (left(columns, a.columns.0), left(rows, a.rows.0))
        };
        let (one, other) = (held(looked), held(counted));
        let (wide, long) = (across.min(one.0.max(other.0)), down.min(one.1.max(other.1)));
        let (mut sum, mut count) = (0.0, 0);
        if which.fits(&Got::Empty).ok_or_else(unsure)? {
            count = across * down - wide * long;
        }
        for row in 0..long {
            for column in 0..wide {
                let here =
                    self.here((looked.sheet, looked.rows.0 + row, looked.columns.0 + column));
                if let Got::Unknown(_) = here {
                    return Err(here);
                }
                if let (Got::Words(a), Which::Is(_, Got::Words(b))) = (&here, &which) {
                    self.read((a.len() + b.len()) / 16)?;
                }
                if !which.fits(&here).ok_or_else(unsure)? {
                    continue;
                }
                count += 1;
                if name == "COUNTIF" {
                    continue;
                }
                let amount = self.here((
                    counted.sheet,
                    counted.rows.0 + row,
                    counted.columns.0 + column,
                ));
                match amount {
                    Got::Number(n) => sum += n,
                    got if got.failed() => return Err(got),
                    _ => {}
                }
            }
        }
        Ok(Got::Number(if name == "SUMIF" {
            sum
        } else {
            count as f64
        }))
    }

    /// `left SIGN right`.
    fn two(&self, left: &Got, sign: &str, right: &Got) -> Out {
        if BETWEEN[0].contains(&sign) {
            if let (Got::Words(a), Got::Words(b)) = (left, right) {
                self.read((a.len() + b.len()) / 16)?;
            }
            return compare(left, right, sign).map(Got::Yes);
        }
        if sign == "&" {
            let words = left.words()? + &right.words()?;
            self.read(words.len() / 16)?;
            // No cell holds more, and words doubled again and again would fill the memory.
            return match words.len() > MOST_WORDS {
                true => Err(Got::Wrong(KIND)),
                false => Ok(Got::Words(words)),
            };
        }
        let (a, b) = (left.number()?, right.number()?);
        let n = match sign {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" if b == 0.0 => return Err(Got::Wrong(DIVIDED)),
            "/" => a / b,
            "^" if a == 0.0 && b == 0.0 => return Err(Got::Wrong(SIZE)),
            _ => a.powf(b),
        };
        // What is left of two numbers that are the same to the 15 digits Excel keeps is 0: 0.1+0.2-0.3.
        let sums = ["+", "-"].contains(&sign);
        if sums && n.abs() < 1e-15 * a.abs().max(b.abs()) {
            return Ok(Got::Number(0.0));
        }
        match n.is_finite() {
            true => Ok(Got::Number(n)),
            false => Err(Got::Wrong(SIZE)),
        }
    }
}

/// What COUNTIF and SUMIF look for.
enum Which {
    /// Cells with nothing in them, or also those with words of no length; or all the others.
    Nothing {
        also_words: bool,
    },
    Something,
    Is(&'static str, Got),
}

impl Which {
    /// None when it can be read in several ways, or as a pattern.
    fn of(said: &Got) -> Option<Which> {
        let said = match said {
            Got::Empty => return Some(Which::Is("=", Got::Number(0.0))),
            Got::Words(w) => w,
            other => return Some(Which::Is("=", other.clone())),
        };
        let signs = ["<=", ">=", "<>", "=", "<", ">"];
        let sign = signs.iter().find(|s| said.starts_with(**s));
        let rest = &said[sign.map_or(0, |s| s.len())..];
        if rest.is_empty() {
            return match sign {
                None => Some(Which::Nothing { also_words: true }),
                Some(&"=") => Some(Which::Nothing { also_words: false }),
                Some(&"<>") => Some(Which::Something),
                _ => None,
            };
        }
        let than = match Cell::typed(rest) {
            // Words keep the spaces around them; whether a number does is up to Excel.
            Cell::Number(_) | Cell::Percent(_) | Cell::Date(_) if rest != rest.trim() => {
                return None
            }
            Cell::Number(n) | Cell::Percent(n) | Cell::Date(n) => Got::Number(n),
            _ if rest.eq_ignore_ascii_case("true") => Got::Yes(true),
            _ if rest.eq_ignore_ascii_case("false") => Got::Yes(false),
            _ if rest.contains(['*', '?', '~']) || may_be_a_number(rest) => return None,
            _ => Got::Words(rest.into()),
        };
        Some(Which::Is(sign.unwrap_or(&"="), than))
    }

    /// Whether a cell is one of them; none when that depends on the computer that opens the file.
    fn fits(&self, here: &Got) -> Option<bool> {
        let (sign, than) = match self {
            Which::Nothing { also_words } => {
                let no_words = matches!(here, Got::Words(w) if w.is_empty());
                return Some(*here == Got::Empty || (*also_words && no_words));
            }
            Which::Something => return Some(*here != Got::Empty),
            Which::Is(sign, than) => (*sign, than),
        };
        if std::mem::discriminant(here) == std::mem::discriminant(than) {
            return compare(here, than, sign).ok();
        }
        // The number 5 is also looked for in words that say 5.
        if let (Got::Words(w), Got::Number(_), "=" | "<>") = (here, than, sign) {
            if may_be_a_number(w) {
                return None;
            }
        }
        Some(sign == "<>")
    }
}

/// Whether some computer may read these words as a number or a day: `5`, `1,250`, `€80`, `24/12`, `5 Jan`.
fn may_be_a_number(words: &str) -> bool {
    let months = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let known = |part: &str| {
        let small = part.to_lowercase();
        part.is_empty()
            || ["e", "am", "pm"].contains(&small.as_str())
            || (part.len() <= 9 && months.iter().any(|m| small.starts_with(m)))
    };
    words.len() <= 60
        && words.contains(|c: char| c.is_ascii_digit())
        && words.split(|c: char| !c.is_alphabetic()).all(known)
}

/// `left SIGN right`, as Excel compares: numbers before words before yes and no, words without their case.
fn compare(left: &Got, right: &Got, sign: &str) -> Result<bool, Got> {
    use std::cmp::Ordering;
    for side in [left, right] {
        if side.failed() {
            return Err(side.clone());
        }
    }
    // An empty cell is what the other side would be with nothing in it.
    let filled = |a: &Got, b: &Got| match (a, b) {
        (Got::Empty, Got::Words(_)) => Got::Words(String::new()),
        (Got::Empty, Got::Yes(_)) => Got::Yes(false),
        (Got::Empty, _) => Got::Number(0.0),
        (a, _) => a.clone(),
    };
    let (a, b) = (filled(left, right), filled(right, left));
    let rank = |g: &Got| match g {
        Got::Number(_) => 0,
        Got::Words(_) => 1,
        _ => 2,
    };
    let order = match (&a, &b) {
        (Got::Number(x), Got::Number(y)) => {
            // Equal to the 15 digits Excel keeps, which is looked at only when they are close.
            let close = (x - y).abs() <= 1e-13 * x.abs().max(y.abs());
            if x == y || (close && number(*x) == number(*y)) {
                Ordering::Equal
            } else {
                x.partial_cmp(y).unwrap_or(Ordering::Equal)
            }
        }
        (Got::Words(x), Got::Words(y)) => {
            let (x, y) = (x.to_lowercase(), y.to_lowercase());
            // Which comes first in the alphabet differs from language to language, but not for plain letters.
            let plain = |w: &str| w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ');
            if x != y && !["=", "<>"].contains(&sign) && !(plain(&x) && plain(&y)) {
                return Err(Got::Unknown(
                    "which words come first depends on the language".into(),
                ));
            }
            x.cmp(&y)
        }
        (Got::Yes(x), Got::Yes(y)) => x.cmp(y),
        _ => rank(&a).cmp(&rank(&b)),
    };
    Ok(match sign {
        "=" => order == Ordering::Equal,
        "<>" => order != Ordering::Equal,
        "<" => order == Ordering::Less,
        ">" => order == Ordering::Greater,
        "<=" => order != Ordering::Greater,
        _ => order != Ordering::Less,
    })
}

/// A cell's name by its row and column from 0.
#[cfg(test)]
fn name(row: usize, column: usize) -> String {
    format!("{}{}", crate::excel::letters(column), row + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(name: &str, rows: &[&[&str]]) -> Sheet {
        let rows = rows
            .iter()
            .map(|r| r.iter().map(|c| Cell::typed(c)).collect())
            .collect();
        Sheet {
            name: name.into(),
            rows,
            ..Sheet::default()
        }
    }

    /// What `formula` comes to beside a small price list.
    fn comes_to(formula: &str) -> String {
        let list = sheet(
            "Price list",
            &[
                &["Item", "Price", "Kind"],
                &["Candle", "24", "wax"],
                &["Refill", "12.5", "wax"],
                &["Jar", "", "glass"],
                &["Note", "none", ""],
            ],
        );
        let own = sheet(
            "Sums",
            &[
                &[formula, "5", "=B1*2", "2026-03-01", "1", "=1=1"],
                &["", "", "", "2025-12-31", "4"],
                &["", "", "", "2026-01-01", "8", "€80"],
                &["", "", "", "later", "16", "=1=2"],
            ],
        );
        let sheets = [list, own];
        let formulas = match all_read(&sheets) {
            Ok(formulas) => formulas,
            Err(why) => return format!("refused: {why}"),
        };
        match Book::new(&sheets, &formulas).cell((1, 0, 0)) {
            Got::Unknown(why) => format!("unknown: {why}"),
            got => got.said(),
        }
    }

    fn all_read(sheets: &[Sheet]) -> Result<HashMap<At, Formula>, String> {
        let mut out = HashMap::new();
        for (n, sheet) in sheets.iter().enumerate() {
            for (r, row) in sheet.rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if let Cell::Formula(f) = cell {
                        out.insert((n, r, c), read(f)?);
                    }
                }
            }
        }
        Ok(out)
    }

    #[test]
    fn a_formula_comes_to_what_excel_says() {
        for (formula, want) in [
            ("=1+2*3", "7"),
            ("=(1+2)*3", "9"),
            ("=-2^2", "4"),
            ("=2^3^2", "64"),
            ("=10%*50", "5"),
            ("=0.1+0.2", "0.3"),
            ("=1/0", "#DIV/0!"),
            ("=1.5e3+.5", "1500.5"),
            ("=\"a\"&\"\"\"b\"&1", "a\"b1"),
            ("=1=1", "TRUE"),
            ("=\"A\"=\"a\"", "TRUE"),
            ("=2<>2", "FALSE"),
            ("=\"a\">1", "TRUE"),
            ("=B1+C1", "15"),
            ("=$B$1", "5"),
            ("=Z9", "0"),
            ("='Price list'!B2", "24"),
            ("='price LIST'!B2*2", "48"),
            ("=Other!B2", "#REF!"),
            ("=SUM('Price list'!B2:B5)", "36.5"),
            ("=SUM('Price list'!B:B)", "36.5"),
            ("=SUM('Price list'!B5:B2,1,2)", "39.5"),
            ("=AVERAGE('Price list'!B2:B5)", "18.25"),
            ("=AVERAGE('Price list'!A2:A5)", "#DIV/0!"),
            ("=MIN('Price list'!B2:B5)", "12.5"),
            ("=MAX('Price list'!B2:B5)-1", "23"),
            ("=COUNT('Price list'!B1:B5)", "2"),
            ("=COUNTA('Price list'!B1:B5)", "4"),
            (
                "=SUMIF('Price list'!C2:C5,\"wax\",'Price list'!B2:B5)",
                "36.5",
            ),
            ("=COUNTIF('Price list'!B2:B5,\">=20\")", "1"),
            ("=COUNTIF('Price list'!C2:C5,\"<>wax\")", "2"),
            ("='Price list'!A2+1", "#VALUE!"),
            ("=IF(B1>4,\"many\",\"few\")", "many"),
            ("=IF(B1>4,1,1/0)", "1"),
            ("=IF(B1<4,1/0,2)", "2"),
            ("=IF(B1<4,1)", "FALSE"),
            ("=IFERROR(1/0,\"none\")", "none"),
            ("=IFERROR(SUM(1,(2/0)),7)+1", "8"),
            ("=AND(1,B1=5)", "TRUE"),
            ("=OR(FALSE,B1=4)", "FALSE"),
            ("=NOT(TRUE)", "FALSE"),
            ("=ROUND(1.005,2)", "1.01"),
            ("=ROUND(-2.5,0)", "-3"),
            ("=ROUND(1234,-2)", "1200"),
            ("=ROUNDUP(1.21,1)", "1.3"),
            ("=ROUNDDOWN(1.29,1)", "1.2"),
            ("=INT(-1.5)", "-2"),
            ("=ABS(-3)", "3"),
            ("=PRODUCT(2,3)", "6"),
            ("=--F1", "1"),
            ("=ROUND(1E300,10)", "1E300"),
            ("=IFERROR(SUM(1E308,1E308),0)", "0"),
            ("=IF(--F1=1,\"yes\",\"no\")", "yes"),
            ("=--\"x\"", "#VALUE!"),
            ("=COUNTIF('Price list'!C2:C50,\"\")", "46"),
            ("=COUNTIF('Price list'!C2:C50,\"<>wax\")", "47"),
            ("=COUNTIF('Price list'!C:D,\"=\")", "2097148"),
            ("=SUMIF('Price list'!D8:D20,\"\",E1:E13)", "29"),
            ("=COUNTIF('Price list'!C2:C5,\" wax\")", "0"),
            ("=\"b c\">\"B 2\"", "TRUE"),
            ("=\"\u{e9}\"=\"\u{c9}\"", "TRUE"),
            ("=IF(B1<4,1,)", "0"),
            ("=AVERAGE(B1,Z1)", "5"),
            ("=MIN(B1,Z1)", "5"),
            ("=PRODUCT(B1,Z1)", "5"),
            ("=SUM(B1,'Price list'!A2,TRUE,\"2\")", "8"),
            ("=SUM(B1,\"x\")", "#VALUE!"),
            ("=MAX('Price list'!A1,B1)", "5"),
            ("=AND('Price list'!A1,TRUE)", "TRUE"),
            ("=OR('Price list'!A1:A5)", "#VALUE!"),
            ("=COUNT(B1,Z1,\"5\",\"x\",TRUE,1/0)", "3"),
            ("=COUNTA(B1,Z1,\"\",1/0)", "3"),
            ("=COUNTIF('Price list'!B2:B5,\"<>\")", "3"),
            ("=COUNTIF('Price list'!B2:B5,\"\")", "1"),
            ("=COUNTIF('Price list'!B2:B5,\"=\")", "1"),
            ("=COUNTIF('Price list'!B2,24)", "1"),
            ("=COUNTIF(D1:D4,\">=2026-01-01\")", "2"),
            ("=SUMIF(D1:D4,\"<2026-01-01\",E1:E4)", "4"),
            ("=COUNTIF(F1:F4,\"true\")", "1"),
            ("=COUNTIF(E1:E4,\"<>7\")", "4"),
            ("=ROUND(123456789012345,0)", "123456789012345"),
            ("=ROUND(-0.4,0)", "0"),
            ("=-Z1", "0"),
            ("=Z1", "0"),
            ("=0.1+0.2-0.3", "0"),
            ("=0^0", "#NUM!"),
            ("=10^300", "1E300"),
            ("=\"nan\"+1", "#VALUE!"),
            ("=--3", "3"),
            ("=50%%", "0.005"),
            ("=_xlfn.SUM(1,2)", "3"),
            ("=sum(1,true)", "2"),
        ] {
            assert_eq!(comes_to(formula), want, "{formula}");
        }
    }

    #[test]
    fn what_is_not_known_is_said_and_never_guessed() {
        for (formula, why) in [
            ("=VLOOKUP(1,A1:B2,2)", "VLOOKUP is not known here"),
            (
                "=\"\u{e9}\"<\"f\"",
                "which words come first depends on the language",
            ),
            ("=SUM(1,VLOOKUP(1,A1:B2,2))", "VLOOKUP is not known here"),
            ("=IFERROR(XLOOKUP(1,2,3),0)", "XLOOKUP is not known here"),
            (
                "='Price list'!B2:B5*2",
                "it works with several cells at once",
            ),
            ("=A1", "it leads back to itself"),
            (
                "=COUNTIF('Price list'!A1:A5,\"C*\")",
                "what COUNTIF looks for can be read in several ways",
            ),
            (
                "=COUNTIF('Price list'!A1:A5,\"5 Jan\")",
                "what COUNTIF looks for can be read in several ways",
            ),
            (
                "=COUNTIF(F1:F4,80)",
                "COUNTIF meets words that can be read in several ways",
            ),
            ("=F3+1", "it counts with the words \"€80\""),
            ("=\"12%\"+1", "it counts with the words \"12%\""),
        ] {
            assert_eq!(comes_to(formula), format!("unknown: {why}"), "{formula}");
        }
    }

    #[test]
    fn what_excel_would_not_take_is_refused_with_why() {
        for (formula, why) in [
            ("1+", "something is missing at its end"),
            ("(1", "a ( is not closed"),
            ("1 2", "\"2\" does not belong"),
            ("SUM(1,2", "a ( is not closed"),
            ("1)", "\")\" does not belong"),
            ("*2", "something is missing before \"*\""),
            ("\"a", "a \" is not closed"),
            ("'a'", "only around a sheet's name"),
            ("{1,2}", "'{' cannot be used"),
            ("SUM(1;2)", "a comma, not a ;"),
            ("B2:", "the cell after B2: is missing"),
            ("SUM(B2:3)", "the cell after B2: is missing"),
            ("SUM(B2:x9y)", "names no cells"),
            ("$A$", "is no cell"),
            ("Sums!", "a cell of Sums is missing"),
            ("Sums!x_y", "is no cell of Sums"),
            ("Price list!B2", "a sheet's name with a space in '"),
            ("ROUND(1)", "ROUND is given 1 things and takes 2"),
            ("VLOOKUP(1)", "VLOOKUP is given 1 things and takes 3 to 4"),
            ("SUMIFS(5,5,5)", "SUMIFS looks through cells"),
            ("ROW(5)", "ROW looks through cells"),
            ("SUBTOTAL(9,A1,5)", "SUBTOTAL looks through cells"),
            ("1E999", "1E999 is no number"),
            ("nothing", "nothing is no cell and no function"),
            ("R1C1", "R1C1 is no cell"),
            ("SUMME(A1:A3)", "Excel has no function SUMME"),
            ("COM.MICROSOFT.WEBSERVICE(A1)", "Excel has no function"),
            ("_xlfn._xlfn.WEBSERVICE(A1)", "from outside the workbook"),
            (
                "_xlws._xlfn._xlws.INDIRECT(A1)",
                "from outside the workbook",
            ),
            ("SUM()", "SUM is given 0 things"),
            ("1.2.3", "1.2.3 is no number"),
            ("FILTER(A1:A9,B1:B9)", "a formula of its own"),
            ("_xlfn._xlws.sort(A1:A9)", "a formula of its own"),
            (
                "WEBSERVICE(\"https://a.example\")",
                "from outside the workbook",
            ),
            ("1+_xlfn.webservice (A1)", "from outside the workbook"),
            ("cmd|'/c calc'!A1", "'|' cannot be used"),
            ("DDE(\"a\",\"b\",\"c\")", "from outside the workbook"),
            ("INDIRECT(\"[a.xlsx]S!A1\")", "from outside the workbook"),
            ("COUNTIF(5,5)", "COUNTIF looks through cells"),
            ("SUMIF(A1:A3,1,2)", "SUMIF looks through cells"),
            ("[Other.xlsx]S!A1", "'[' cannot be used"),
        ] {
            let said = read(formula)
                .err()
                .unwrap_or_else(|| panic!("{formula} was taken"));
            assert!(said.contains(why), "{formula}: {said}");
        }
        assert!(read(&format!("\"{}\"", "x".repeat(256))).is_err());
        for deep in ["(", "SUM(", "-("] {
            let (deep, shut) = (deep.repeat(3000), ")".repeat(3000));
            assert!(read(&format!("{deep}1{shut}"))
                .unwrap_err()
                .contains("deep"));
        }
        assert!(read("\"a|b [c] WEBSERVICE(\"&HYPERLINK(\"https://a.example\")").is_ok());
    }

    #[test]
    fn a_formula_is_stored_as_the_file_format_has_it() {
        for (formula, stored) in [
            ("sum( b2 : $b$9 ) * 1.50", "SUM(B2:$B$9)*1.50"),
            ("Q1!B2+'O''Neil'!c3", "'Q1'!B2+'O''Neil'!C3"),
            (
                "xlookup(1,A:A,B:B)&\" a  b\"",
                "_xlfn.XLOOKUP(1,A:A,B:B)&\" a  b\"",
            ),
            ("_xlfn.STDEV.S(A1:A3)", "_xlfn.STDEV.S(A1:A3)"),
            ("if(a1>=2,true,)", "IF(A1>=2,TRUE,)"),
        ] {
            assert_eq!(read(formula).unwrap().stored, stored);
        }
        assert_eq!(read("Q1!B2+q2!B2").unwrap().sheets, ["Q1", "q2"]);
    }

    #[test]
    fn a_long_chain_of_formulas_and_very_many_reads_end() {
        let mut rows: Vec<Vec<Cell>> = (0..3000)
            .map(|r| vec![Cell::Formula(format!("{}+1", name(r + 1, 0)))])
            .collect();
        let chain = [Sheet {
            name: "S".into(),
            rows: rows.clone(),
            ..Sheet::default()
        }];
        let formulas = all_read(&chain).unwrap();
        let first = Book::new(&chain, &formulas).cell((0, 0, 0));
        assert_eq!(first, Got::Number(3000.0));
        // From the last one up, each finds the one before worked out already.
        let book = Book::new(&chain, &formulas);
        for r in (0..3000).rev() {
            assert_eq!(book.cell((0, r, 0)), Got::Number((3000 - r) as f64));
        }
        for row in rows.iter_mut() {
            *row = vec![Cell::Formula("SUM(B1:B3000)".into()), Cell::Number(1.0)];
        }
        let many = [Sheet {
            name: "S".into(),
            rows,
            ..Sheet::default()
        }];
        let formulas = all_read(&many).unwrap();
        let book = Book::new(&many, &formulas);
        assert_eq!(book.cell((0, 0, 0)), Got::Number(3000.0));
        for r in 0..3000 {
            book.cell((0, r, 0));
        }
        assert!(book.reads.get() <= MOST_READS + 3_010);
    }

    #[test]
    fn a_long_ring_and_a_long_chain_with_two_ways_at_each_step_end() {
        let of = |last: &str| {
            let step = |r: usize| format!("SUM({0}+0,{0}+0)-{0}", name(r + 1, 0));
            let mut rows: Vec<Vec<Cell>> =
                (0..2000).map(|r| vec![Cell::Formula(step(r))]).collect();
            rows.push(vec![Cell::typed(last)]);
            let sheets = [Sheet {
                name: "S".into(),
                rows,
                ..Sheet::default()
            }];
            let formulas = all_read(&sheets).unwrap();
            let got = Book::new(&sheets, &formulas).cell((0, 0, 0));
            got
        };
        assert_eq!(of("7"), Got::Number(7.0));
        assert_eq!(of("=A1"), Got::Unknown(ROUND.into()));
        assert_eq!(of("=A1990"), Got::Unknown(ROUND.into()));
    }

    #[test]
    fn deep_formulas_in_a_long_chain_and_words_doubled_again_and_again_end() {
        // In a thread with the room a thread usually has.
        let work = || {
            let deep = |r: usize| {
                format!(
                    "{}{}+1{}",
                    "-(1*".repeat(60),
                    name(r + 1, 0),
                    ")".repeat(60)
                )
            };
            let doubled = |r: usize| format!("{0}&{0}", name(r + 1, 1));
            let mut rows: Vec<Vec<Cell>> = (0..400)
                .map(|r| vec![Cell::Formula(deep(r)), Cell::Formula(doubled(r))])
                .collect();
            rows.push(vec![Cell::Number(1.0), Cell::Words("word".into())]);
            let sheets = [Sheet {
                name: "S".into(),
                rows,
                ..Sheet::default()
            }];
            let formulas = all_read(&sheets).unwrap();
            let book = Book::new(&sheets, &formulas);
            assert!(matches!(book.cell((0, 0, 0)), Got::Number(_)));
            for r in (0..400).rev() {
                book.cell((0, r, 1));
            }
            assert_eq!(book.cell((0, 0, 1)), Got::Wrong(KIND));
        };
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(work)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn a_day_with_days_added_is_a_day() {
        let rows = &[&["2026-12-24", "=A1+7", "=B1", "=C1-A1", "=1+A1", "=A1*2"][..]];
        let sheets = [sheet("S", rows)];
        let formulas = all_read(&sheets).unwrap();
        let book = Book::new(&sheets, &formulas);
        let mut days = HashSet::new();
        for c in 1..6 {
            if book.is_day((0, 0, c), &days) {
                days.insert((0, 0, c));
            }
        }
        assert_eq!(days, HashSet::from([(0, 0, 1), (0, 0, 2)]));
    }

    #[test]
    fn long_words_looked_through_or_repeated_by_many_formulas_end_soon() {
        let started = std::time::Instant::now();
        let long = "É".repeat(16_000);
        let mut rows: Vec<Vec<Cell>> = (0..9_000)
            .map(|_| {
                vec![
                    Cell::Words("É".into()),
                    Cell::Formula("COUNTIF(A1:A9000,C1)".into()),
                    Cell::Words("x".into()),
                    Cell::Formula("C$1".into()),
                ]
            })
            .collect();
        rows[0][2] = Cell::Words(long);
        let sheets = [Sheet {
            name: "S".into(),
            rows,
            ..Sheet::default()
        }];
        let formulas = all_read(&sheets).unwrap();
        let book = Book::new(&sheets, &formulas);
        let mut said = 0;
        for r in 0..9_000 {
            book.cell((0, r, 1));
            said += book.cell((0, r, 3)).said().len();
        }
        assert!(said <= MOST_SAID + 9_000, "{said}");
        assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    }
}
