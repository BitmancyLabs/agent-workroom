//! What an Excel workbook holds: its sheets, each row by row, as the text its cells show.

use super::formats::{dressed, looks, Look};
use super::xml::{attr, unescape, Piece, Pieces};
use super::{clip, zip::Package, Unread};

/// The most sheets read, and the longest name of one in bytes (Excel's own limit is 31 characters).
pub const SHEETS: usize = 200;
const NAME: usize = 200;
/// The most strings a workbook's cells share.
const STRINGS: usize = 1 << 20;
/// The longest text of a cell in bytes: Excel's own limit is 32,767 characters.
const CELL: usize = 64 << 10;

pub struct About {
    pub name: String,
    /// Out of sight in Excel until somebody asks for it.
    pub hidden: bool,
    part: String,
}

/// An opened workbook.
pub struct Book<'a> {
    package: Package<'a>,
    pub sheets: Vec<About>,
    strings: Vec<String>,
    looks: Vec<Look>,
    from_1904: bool,
}

/// How a sheet is read.
#[derive(Clone, Copy, Debug)]
pub struct How {
    /// Cells further right than this many columns are left out.
    pub columns: usize,
    /// Whether a cell's formula is given beside its value.
    pub formulas: bool,
}

/// One row with something in it: its number from 1, its cells by their column from 1, and whether there are more to the
/// right than were asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub number: usize,
    pub cells: Vec<(usize, String)>,
    pub wider: bool,
}

impl<'a> Book<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, Unread> {
        let package = Package::open(bytes)?;
        let list = package.part("xl/workbook.xml")?;
        let rels = package.part("xl/_rels/workbook.xml.rels").ok();
        // Where each sheet is, by the id the list names it with: beside the list, or from the top when it starts with /.
        let relation = |t| match t {
            Piece::Open("Relationship", a, _) => Some((attr(a, "Id")?, attr(a, "Target")?)),
            _ => None,
        };
        let places: Vec<(String, String)> = rels
            .as_deref()
            .map(|r| Pieces::new(r).filter_map(relation).take(2000).collect())
            .unwrap_or_default();
        let mut sheets = Vec::new();
        let mut from_1904 = false;
        for t in Pieces::new(&list) {
            match t {
                Piece::Open("workbookPr", a, _) => {
                    from_1904 = matches!(attr(a, "date1904").as_deref(), Some("1" | "true"));
                }
                Piece::Open("sheet", a, _) if sheets.len() < SHEETS => {
                    let n = sheets.len() + 1;
                    let id = attr(a, "r:id");
                    let place = places.iter().find(|(r, _)| Some(r) == id.as_ref());
                    let name = attr(a, "name").unwrap_or_else(|| format!("Sheet {n}"));
                    sheets.push(About {
                        name: clip(&name, NAME).to_string(),
                        hidden: attr(a, "state").is_some_and(|s| s != "visible"),
                        part: match place {
                            Some((_, p)) => p
                                .strip_prefix('/')
                                .map_or_else(|| format!("xl/{p}"), str::to_string),
                            None => format!("xl/worksheets/sheet{n}.xml"),
                        },
                    });
                }
                _ => {}
            }
        }
        // A workbook with nothing in words has no such part; one that is too large to read is said to be so.
        let strings = match package.part("xl/sharedStrings.xml") {
            Err(Unread::TooLarge) => return Err(Unread::TooLarge),
            part => part.map(|s| shared(&s)).unwrap_or_default(),
        };
        let styles = package.part("xl/styles.xml");
        let looks = styles.map(|s| looks(&s)).unwrap_or_default();
        Ok(Book {
            package,
            sheets,
            strings,
            looks,
            from_1904,
        })
    }

    /// Whether what it shows is more than its cells: how many charts and pictures it has.
    pub fn drawn(&self) -> (usize, usize) {
        let count = |start: &str| {
            self.package
                .names()
                .filter(|n| n.starts_with(start))
                .count()
        };
        (count("xl/charts/chart"), count("xl/media/"))
    }

    /// Reads a sheet's rows that have something in them, each given to `take` until that wants no more.
    pub fn read(
        &self,
        sheet: usize,
        how: How,
        take: &mut dyn FnMut(Row) -> bool,
    ) -> Result<(), Unread> {
        let about = self.sheets.get(sheet).ok_or(Unread::Damaged)?;
        let xml = self.package.part(&about.part)?;
        let mut row = Row::default();
        let mut cell = Cell::default();
        let (mut row_no, mut col_no) = (0usize, 0usize);
        let mut into = Into::Nothing;
        // How a word is pronounced stands beside it, as text of its own.
        let mut beside = false;
        for t in Pieces::new(&xml) {
            match t {
                Piece::Open("row", a, _) => {
                    let said = attr(a, "r").and_then(|r| r.parse().ok());
                    row_no = said.unwrap_or(row_no + 1);
                    col_no = 0;
                }
                Piece::Open("c", a, empty) => {
                    match attr(a, "r").and_then(|r| place(&r)) {
                        Some((r, c)) => (row_no, col_no) = (r, c),
                        None => col_no += 1,
                    }
                    cell = Cell {
                        open: !empty,
                        kind: attr(a, "t").unwrap_or_default(),
                        look: attr(a, "s").and_then(|s| s.parse().ok()).unwrap_or(0),
                        ..Cell::default()
                    };
                }
                Piece::Open("rPh", _, false) => beside = true,
                Piece::Close("rPh") => beside = false,
                Piece::Open("v" | "t", _, false) if cell.open && !beside => into = Into::Value,
                Piece::Open("f", _, false) if cell.open => into = Into::Formula,
                Piece::Close("v" | "t" | "f") => into = Into::Nothing,
                Piece::Text(s) => match into {
                    Into::Value => push(&mut cell.value, s),
                    Into::Formula => push(&mut cell.formula, s),
                    Into::Nothing => {}
                },
                Piece::Close("c") if cell.open => {
                    let done = std::mem::take(&mut cell);
                    let text = self.text(done, how.formulas);
                    if text.is_empty() || row_no == 0 || col_no == 0 {
                        continue;
                    }
                    if row.number != row_no {
                        let done = std::mem::take(&mut row);
                        if done.number > 0 && !take(done) {
                            return Ok(());
                        }
                        row.number = row_no;
                    }
                    // (Cells that all say they are the same one are no way around the limit.)
                    if col_no > how.columns || row.cells.len() >= how.columns {
                        row.wider = true;
                    } else {
                        row.cells.push((col_no, text));
                    }
                }
                _ => {}
            }
        }
        if row.number > 0 {
            take(row);
        }
        Ok(())
    }

    /// What a cell shows.
    fn text(&self, cell: Cell, formulas: bool) -> String {
        let Cell {
            kind,
            look,
            value,
            formula,
            ..
        } = cell;
        let value = match kind.as_str() {
            "s" => {
                let n = value.trim().parse::<usize>().ok();
                n.and_then(|n| self.strings.get(n)).cloned()
            }
            "b" => Some(if value.trim() == "1" { "TRUE" } else { "FALSE" }.to_string()),
            "" | "n" if !value.is_empty() => {
                let plain = Look::default();
                let look = self.looks.get(look).unwrap_or(&plain);
                Some(dressed(&value, look, self.from_1904))
            }
            _ => Some(value),
        };
        let value = value.unwrap_or_default();
        // A program that does not count, such as one that only writes files, leaves a formula without its result.
        match (formula.is_empty(), value.is_empty()) {
            (true, _) => value,
            (false, true) => format!("={formula}"),
            (false, false) if formulas => format!("{value} (={formula})"),
            _ => value,
        }
    }
}

#[derive(Default)]
struct Cell {
    open: bool,
    kind: String,
    look: usize,
    value: String,
    formula: String,
}

#[derive(Clone, Copy)]
enum Into {
    Nothing,
    Value,
    Formula,
}

fn push(to: &mut String, text: &str) {
    if to.len() < CELL {
        to.push_str(clip(&unescape(clip(text, CELL * 2)), CELL - to.len()));
    }
}

/// The workbook's shared strings, in order: each one's pieces joined (how a word is pronounced left out).
fn shared(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut in_text, mut beside) = (false, false);
    for t in Pieces::new(xml) {
        if out.len() >= STRINGS {
            break;
        }
        match t {
            Piece::Open("t", _, false) => in_text = true,
            Piece::Open("rPh", _, false) => beside = true,
            Piece::Close("t") => in_text = false,
            Piece::Close("rPh") => beside = false,
            Piece::Close("si") => out.push(std::mem::take(&mut cur)),
            Piece::Open("si", _, true) => out.push(String::new()),
            Piece::Text(s) if in_text && !beside => push(&mut cur, s),
            _ => {}
        }
    }
    out
}

/// `"C4"` as (row 4, column 3).
fn place(at: &str) -> Option<(usize, usize)> {
    let letters = at.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters > 3 {
        return None;
    }
    let column = crate::excel::column_of(&at[..letters])? + 1;
    Some((at[letters..].parse().ok()?, column))
}
