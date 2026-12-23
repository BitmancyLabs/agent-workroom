//! What a Word document (.docx) or an Excel workbook (.xlsx) says: for the preview in Review & finish and on the page's
//! files ([`read`]), where someone whose project is a folder of everyday files sees what an agent changed in them
//! without opening a program, and for an agent, as text it works from ([`say`]).
//!
//! The reading itself is the `office` package's (`office::read`), which bounds what a file can make Workroom hold. Here
//! it is bounded once more to what is shown or said.

use ::office::read::excel::{Book, How, Row};
use ::office::read::word::{self, Form, Line};
use ::office::read::{clip, Unread};
use serde_json::{json, Value};

/// The most paragraphs, sheets, rows and columns shown.
pub(super) const PARAGRAPHS: usize = 3000;
pub(super) const SHEETS: usize = 20;
const ROWS: usize = 500;
pub(super) const COLUMNS: usize = 60;
/// The most text one file is shown as, in bytes: a small file can name one long string in every cell.
const TEXT: usize = 4 << 20;
/// The most columns of a sheet, and the most text of one file, that an agent is told, over all it asks for.
const COLUMNS_SAID: usize = 200;
const SAID: usize = 16 << 20;
/// How many rows of a sheet are looked at for how wide it is, before the first is said.
const LOOKED_AT: usize = 100;

/// Which kind of office file a path is, by its name. One with macros (.docm, .xlsm) is the same kind: they are not run.
pub(super) fn kind_of(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".docx") || p.ends_with(".docm") {
        Some("document")
    } else if p.ends_with(".xlsx") || p.ends_with(".xlsm") {
        Some("sheets")
    } else {
        None
    }
}

/// The preview of an office file's bytes: `{"kind": "document", "paragraphs": [...], "forms": [...]}`, where a form
/// says of the paragraph at its place that it is a heading (`h1`), a list's item (`li0`, by its depth; `li0 3` for the third of a numbered one) or a row of a
/// table (`row`, its cells with tabs between), or `{"kind": "sheets", "sheets": [{"name", "rows", "more_rows",
/// "hidden", "unread"}]}`; `{"kind": "unreadable"}` when it is not one.
pub(super) fn read(path: &str, bytes: &[u8]) -> Value {
    let got = match kind_of(path) {
        Some("document") => document(bytes),
        Some("sheets") => workbook(bytes),
        _ => Err(Unread::Damaged),
    };
    got.unwrap_or_else(|why| json!({"kind": "unreadable", "why": why.why()}))
}

fn document(bytes: &[u8]) -> Result<Value, Unread> {
    let (mut paragraphs, mut forms) = (Vec::new(), Vec::new());
    word::read(bytes, TEXT, &mut |line| {
        paragraphs.push(line.words());
        forms.push(match line.form {
            Form::Text => String::new(),
            Form::Heading(n) => format!("h{n}"),
            Form::Item(deep, None) => format!("li{deep}"),
            Form::Item(deep, Some(n)) => format!("li{deep} {n}"),
            Form::Row { .. } => "row".into(),
        });
        paragraphs.len() < PARAGRAPHS
    })?;
    Ok(json!({"kind": "document", "paragraphs": paragraphs, "forms": forms}))
}

fn workbook(bytes: &[u8]) -> Result<Value, Unread> {
    let book = Book::open(bytes)?;
    let mut room = TEXT;
    let how = How {
        columns: COLUMNS,
        formulas: false,
    };
    let sheets: Vec<Value> = (0..book.sheets.len().min(SHEETS))
        .map(|n| {
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut more = 0;
            let read = book.read(n, how, &mut |row| {
                let size: usize = row.cells.iter().map(|(_, text)| text.len()).sum();
                // Rows are counted on past the last one shown, for how many more there are.
                if row.number > ROWS || size > room {
                    more = more.max(row.number.saturating_sub(ROWS)).max(1);
                    return true;
                }
                room -= size;
                if rows.len() < row.number {
                    rows.resize(row.number, Vec::new());
                }
                let to = &mut rows[row.number - 1];
                for (column, text) in row.cells {
                    if to.len() < column {
                        to.resize(column, String::new());
                    }
                    to[column - 1] = text;
                }
                true
            });
            let about = &book.sheets[n];
            json!({"name": about.name, "rows": rows, "more_rows": more, "hidden": about.hidden,
                "unread": read.is_err()})
        })
        .collect();
    Ok(json!({"kind": "sheets", "sheets": sheets}))
}

/// A part of what a file says, as an agent reads it: from `offset` on, so many bytes.
pub(super) struct Part {
    skip: usize,
    room: usize,
    said: usize,
    pub text: String,
    /// There is more after it.
    pub more: bool,
}

impl Part {
    pub fn new(offset: usize, most: usize) -> Part {
        Part {
            skip: offset,
            room: most,
            said: 0,
            text: String::new(),
            more: false,
        }
    }

    /// Say more; false when the part is full and nothing further is wanted.
    fn say(&mut self, text: &str) -> bool {
        // Where the part begins in this text, never in the middle of a character.
        let mut from = self.skip.saturating_sub(self.said).min(text.len());
        while !text.is_char_boundary(from) {
            from += 1;
        }
        self.said += text.len();
        let fits = clip(&text[from..], self.room - self.text.len());
        self.text.push_str(fits);
        self.more = self.more || from + fits.len() < text.len();
        !self.more
    }

    /// Whether what is said so far is all that is told of any one file.
    fn too_far(&self) -> bool {
        self.said > SAID
    }
}

/// What an office file says as text, into `part`: a document as Markdown, a workbook's sheets (or the one asked for)
/// each under its name, a line a row, with the row's number and tabs between the cells. Returns what else is to be known
/// of it, in a few words, or why it cannot be read.
pub(super) fn say(
    path: &str,
    bytes: &[u8],
    sheet: Option<&str>,
    formulas: bool,
    part: &mut Part,
) -> Result<String, String> {
    match kind_of(path) {
        Some("document") => say_document(bytes, part).map_err(|e| e.why().into()),
        Some("sheets") => say_workbook(bytes, sheet, formulas, part),
        _ => Err("it is not a Word document (.docx) or an Excel workbook (.xlsx)".into()),
    }
}

fn say_document(bytes: &[u8], part: &mut Part) -> Result<String, Unread> {
    let mut last = Form::Text;
    let mut say = |part: &mut Part, line: &Line| {
        // A list's items and a table's rows stand together, everything else apart.
        let together = matches!(
            (last, line.form),
            (Form::Item(..), Form::Item(..)) | (_, Form::Row { first: false })
        );
        last = line.form;
        let between = match (part.said, together) {
            (0, _) => "",
            (_, true) => "\n",
            _ => "\n\n",
        };
        part.say(&format!("{between}{}", line.markdown())) && !part.too_far()
    };
    let (beside, all) = word::read(bytes, SAID, &mut |line| say(part, &line))?;
    for (title, lines) in &beside.more {
        if !part.say(&format!("\n\n[{title}]")) || !lines.iter().all(|line| say(part, line)) {
            break;
        }
    }
    let mut about = Vec::new();
    if !beside.paper.is_empty() {
        about.push(beside.paper);
    }
    about.extend(not_shown(&[(beside.pictures, "picture")]));
    if !all && !part.more {
        about.push("too long to be read to its end".into());
    }
    Ok(about.join(", "))
}

/// `2 charts and 1 picture that are not shown here`.
fn not_shown(what: &[(usize, &str)]) -> Option<String> {
    let some = what.iter().filter(|(n, _)| *n > 0);
    let said: Vec<String> = some
        .map(|(n, one)| format!("{n} {one}{}", if *n == 1 { "" } else { "s" }))
        .collect();
    let are = if said == ["1 picture"] || said == ["1 chart"] {
        "is"
    } else {
        "are"
    };
    (!said.is_empty()).then(|| format!("{} that {are} not shown here", said.join(" and ")))
}

fn say_workbook(
    bytes: &[u8],
    sheet: Option<&str>,
    formulas: bool,
    part: &mut Part,
) -> Result<String, String> {
    let book = Book::open(bytes).map_err(|e| e.why())?;
    let named = |s: &str| {
        let same = |of: &::office::read::excel::About| of.name.to_lowercase() == s.to_lowercase();
        let names = || {
            let names = book.sheets.iter().take(30).map(|s| format!("{:?}", s.name));
            names.collect::<Vec<_>>().join(", ")
        };
        let at = book.sheets.iter().position(same);
        at.ok_or_else(|| format!("sheet: it has none called {s:?}, but {}", names()))
    };
    let wanted = match sheet {
        Some(s) => {
            let at = named(s)?;
            at..at + 1
        }
        None => 0..book.sheets.len(),
    };
    let how = How {
        columns: COLUMNS_SAID,
        formulas,
    };
    for n in wanted {
        let about = &book.sheets[n];
        let hidden = if about.hidden { ", hidden" } else { "" };
        let between = if part.said > 0 { "\n\n" } else { "" };
        let title = format!(
            "{between}Sheet {:?} ({} of {}{hidden})",
            about.name,
            n + 1,
            book.sheets.len()
        );
        // The first rows wait until it is known how many columns to name above them.
        let mut first: Vec<Row> = Vec::new();
        let mut named = false;
        let mut go_on = part.say(&title);
        if go_on {
            let read = book.read(n, how, &mut |row| {
                if !named {
                    first.push(row);
                    if first.len() < LOOKED_AT {
                        return true;
                    }
                    named = true;
                    go_on = rows(&std::mem::take(&mut first), true, part);
                } else {
                    go_on = rows(&[row], false, part);
                }
                go_on
            });
            if !named && go_on {
                go_on = match (&read, first.is_empty()) {
                    (Err(why), _) => part.say(&format!("\n(not read: {})", why.why())),
                    (_, true) => part.say("\n(empty)"),
                    _ => rows(&first, true, part),
                };
            }
        }
        if !go_on {
            break;
        }
    }
    let (charts, pictures) = book.drawn();
    let sheets = book.sheets.len();
    let mut about = vec![format!(
        "{sheets} sheet{}",
        if sheets == 1 { "" } else { "s" }
    )];
    about.extend(not_shown(&[(charts, "chart"), (pictures, "picture")]));
    if part.too_far() && !part.more {
        about.push("too long to be read to its end".into());
    }
    Ok(about.join(", "))
}

/// Say rows of a sheet, the first ones below their columns' letters. False when no more is wanted.
fn rows(rows: &[Row], first: bool, part: &mut Part) -> bool {
    let mut out = String::new();
    if first {
        let widest = rows
            .iter()
            .filter_map(|r| r.cells.iter().map(|c| c.0).max());
        out.push('\n');
        for column in 0..widest.max().unwrap_or(0) {
            out.push('\t');
            out.push_str(&::office::excel::letters(column));
        }
    }
    for row in rows {
        out.push_str(&format!("\n{}", row.number));
        let mut at = 0;
        for (column, text) in &row.cells {
            // A line is a row, and a tab goes to the next cell.
            let text = text.replace(['\t', '\r'], " ").replace('\n', " / ");
            out.push_str(&"\t".repeat(column.saturating_sub(at)));
            out.push_str(&text);
            at = at.max(*column);
        }
        if row.wider {
            out.push_str("\t(more columns to the right)");
        }
        // As far as is wanted, not all of a hundred long rows at once.
        if !part.say(&std::mem::take(&mut out)) || part.too_far() {
            return false;
        }
    }
    part.say(&out)
}

/// What an office file says as plain text, all that is told of one. None when it is not one that can be read.
pub(super) fn text(path: &str, bytes: &[u8]) -> Option<String> {
    let mut part = Part::new(0, TEXT);
    say(path, bytes, None, false, &mut part).ok()?;
    Some(part.text)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A zip of the given files, each deflated, the way Word and Excel write them.
    pub(crate) fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, text) in files {
            let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6);
            let local = out.len() as u32;
            let head = |sig: u32, central: bool| {
                let mut h = sig.to_le_bytes().to_vec();
                if central {
                    h.extend(20u16.to_le_bytes());
                }
                h.extend(20u16.to_le_bytes());
                h.extend(0u16.to_le_bytes());
                h.extend(8u16.to_le_bytes());
                h.extend([0u8; 8]);
                h.extend((packed.len() as u32).to_le_bytes());
                h.extend((text.len() as u32).to_le_bytes());
                h.extend((name.len() as u16).to_le_bytes());
                h.extend(0u16.to_le_bytes());
                h
            };
            out.extend(head(0x0403_4b50, false));
            out.extend(name.as_bytes());
            out.extend(&packed);
            let mut c = head(0x0201_4b50, true);
            // The comment's length, the disk, the internal and the external attributes.
            c.extend([0u8; 10]);
            c.extend(local.to_le_bytes());
            c.extend(name.as_bytes());
            central.extend(c);
        }
        let at = out.len() as u32;
        let size = central.len() as u32;
        out.extend(central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    #[test]
    fn a_documents_paragraphs_are_its_text() {
        let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="x"><w:body>
<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Field notes</w:t></w:r></w:p>
<w:p/>
<w:p><w:r><w:t xml:space="preserve">It rained </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>twice</w:t></w:r><w:r><w:tab/><w:t>&amp; then &lt;snowed&gt;</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cell one</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<!-- a comment <w:t>not text</w:t> -->
</w:body></w:document>"#;
        let got = read(
            "Notes.DOCX",
            &zip_of(&[
                ("[Content_Types].xml", "<Types/>"),
                ("word/document.xml", doc),
            ]),
        );
        assert_eq!(
            got,
            json!({"kind": "document", "paragraphs": ["Field notes", "It rained twice\t& then <snowed>", "Cell one"],
                "forms": ["", "", "row"]})
        );
    }

    #[test]
    fn a_workbooks_sheets_are_rows_of_cell_text() {
        let book = r#"<workbook><sheets><sheet name="Budget &amp; plan" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
        let rels = r#"<Relationships><Relationship Id="rId2" Type="w" Target="/xl/worksheets/sheet2.xml"/><Relationship Id="rId1" Type="w" Target="worksheets/sheet1.xml"/></Relationships>"#;
        let strings = r#"<sst><si><t>Item</t></si><si><r><t>Co</t></r><r><t>st</t></r><rPh><t>ignored</t></rPh></si><si/><si><t>Rent</t></si></sst>"#;
        let sheet1 = r#"<worksheet><sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
<row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><f>SUM(1,2)</f><v>1200.5</v></c><c r="D2" t="b"><v>1</v></c></row>
<row r="4"><c r="C4" t="inlineStr"><is><t>note</t></is></c></row>
<row r="900"><c r="A900"><v>1</v></c></row>
</sheetData></worksheet>"#;
        let zip = zip_of(&[
            ("xl/workbook.xml", book),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/sharedStrings.xml", strings),
            ("xl/worksheets/sheet1.xml", sheet1),
            (
                "xl/worksheets/sheet2.xml",
                "<worksheet><sheetData/></worksheet>",
            ),
        ]);
        let got = read("budget.xlsx", &zip);
        assert_eq!(
            got,
            json!({"kind": "sheets", "sheets": [
                {"name": "Budget & plan", "more_rows": 400, "hidden": false, "unread": false, "rows": [["Item", "Cost"], ["Rent", "1200.5", "", "TRUE"], [], ["", "", "note"]]},
                {"name": "Empty", "more_rows": 0, "hidden": false, "unread": false, "rows": []},
            ]})
        );
    }

    #[test]
    fn an_office_file_reads_as_plain_text() {
        let doc = zip_of(&[(
            "word/document.xml",
            "<w:document><w:body><w:p><w:r><w:t>Launch brief</w:t></w:r></w:p>\
             <w:p><w:r><w:t>Price: $34</w:t></w:r></w:p></w:body></w:document>",
        )]);
        assert_eq!(
            text("Launch brief.docx", &doc).as_deref(),
            Some("Launch brief\n\nPrice: $34")
        );
        let book = zip_of(&[
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Prices" sheetId="1"/></sheets></workbook>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Refill</t></is></c><c r="B1"><v>14</v></c></row></sheetData></worksheet>"#,
            ),
        ]);
        assert_eq!(
            text("prices.xlsx", &book).as_deref(),
            Some("Sheet \"Prices\" (1 of 1)\n\tA\tB\n1\tRefill\t14")
        );
        assert_eq!(text("prices.xlsx", b"not a zip"), None);
        assert_eq!(text("notes.md", b"notes"), None);
    }

    /// A few KB can say hundreds of MB (one long string named by every cell) or be slow to read (nothing but `&`): what
    /// is read of a file is bounded, and it is read in one pass.
    #[test]
    fn a_small_file_that_says_very_much_is_read_only_so_far() {
        let cell = |i: usize| {
            format!(
                r#"<c r="{}{}" t="s"><v>0</v></c>"#,
                (b'A' + (i % 26) as u8) as char,
                i / 26 + 1
            )
        };
        let cells: String = (0..26 * 100)
            .map(|i| {
                let open = if i % 26 == 0 { "<row>" } else { "" };
                let close = if i % 26 == 25 { "</row>" } else { "" };
                format!("{open}{}{close}", cell(i))
            })
            .collect();
        let sheets: String = (0..40)
            .map(|i| format!(r#"<sheet name="S{i}"/>"#))
            .collect();
        let long = "x".repeat(100_000);
        let part = format!("<worksheet><sheetData>{cells}</sheetData></worksheet>");
        let names: Vec<String> = (1..=40)
            .map(|i| format!("xl/worksheets/sheet{i}.xml"))
            .collect();
        let book = format!("<workbook><sheets>{sheets}</sheets></workbook>");
        let strings = format!("<sst><si><t>{long}</t></si></sst>");
        let mut files = vec![
            ("xl/workbook.xml", book.as_str()),
            ("xl/sharedStrings.xml", strings.as_str()),
        ];
        files.extend(names.iter().map(|n| (n.as_str(), part.as_str())));
        let said = text("big.xlsx", &zip_of(&files)).unwrap();
        assert_eq!(said.len(), TEXT);
        let shown = read("big.xlsx", &zip_of(&files));
        assert!(shown.to_string().len() < TEXT + (1 << 20));
        let last = shown["sheets"].as_array().unwrap().last().unwrap();
        assert_ne!(last["more_rows"], 0, "what is left out is said");

        // A sheet's name is no way round it, and a part that is not UTF-8 is not one of Excel's.
        let book = format!(r#"<workbook><sheets><sheet name="{long}"/></sheets></workbook>"#);
        let named = zip_of(&[
            ("xl/workbook.xml", &book),
            ("xl/worksheets/sheet1.xml", "<worksheet/>"),
        ]);
        assert!(text("named.xlsx", &named).unwrap().len() < 1000);

        let amps = format!(
            "<w:document><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:document>",
            "&".repeat(TEXT + 100_000)
        );
        let doc = zip_of(&[("word/document.xml", &amps)]);
        let began = std::time::Instant::now();
        assert_eq!(text("amps.docx", &doc).unwrap().len(), TEXT);
        assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    }

    #[test]
    fn what_is_not_an_office_file_is_said_so() {
        assert_eq!(read("a.docx", b"not a zip")["kind"], "unreadable");
        assert_eq!(
            read("a.xlsx", &zip_of(&[("word/document.xml", "<w:p/>")]))["kind"],
            "unreadable"
        );
        assert_eq!(kind_of("a.doc"), None);
        assert_eq!(kind_of("Macros.XLSM"), Some("sheets"));
        let locked = read("a.xlsx", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1");
        assert!(locked["why"].as_str().unwrap().contains("password"));
    }

    fn part(
        path: &str,
        bytes: &[u8],
        sheet: Option<&str>,
        offset: usize,
        most: usize,
    ) -> (String, bool, String) {
        let mut part = Part::new(offset, most);
        let about = say(path, bytes, sheet, false, &mut part).unwrap();
        (part.text, part.more, about)
    }

    #[test]
    fn a_long_file_is_said_part_by_part_and_none_of_it_twice_or_never() {
        let text = "# Brief\n\nThe caf\u{e9} opens at 9.\n\n- one\n- tw\u{f6}\n\n| a | b |\n| --- | --- |\n| 1 | \u{20ac}2 |\n\nEnd.";
        let bytes = ::office::word::document(text, ::office::word::Page::A4).unwrap();
        let (all, more, about) = part("a.docx", &bytes, None, 0, 9999);
        assert_eq!((all.as_str(), more), (text, false));
        assert_eq!(about, "A4, upright");
        for most in [7, 20] {
            let (mut got, mut more) = (String::new(), true);
            while more {
                let (text, on, _) = part("a.docx", &bytes, None, got.len(), most);
                assert!(!text.is_empty() && text.len() <= most);
                got.push_str(&text);
                more = on;
            }
            assert_eq!(got, all);
        }
        assert_eq!(
            part("a.docx", &bytes, None, 99_999, 50),
            (String::new(), false, about)
        );
    }

    #[test]
    fn a_workbook_is_said_sheet_by_sheet_with_its_rows_and_columns_named() {
        let book = r#"<workbook><sheets><sheet name="Plan"/><sheet name="Old" state="hidden"/><sheet name="None"/><sheet name="Gone"/></sheets></workbook>"#;
        let rows: String = (1..=150)
            .map(|n| format!(r#"<row r="{n}"><c r="B{n}"><v>{n}</v></c></row>"#))
            .collect();
        let plan = format!("<worksheet>{rows}</worksheet>");
        let old = r#"<worksheet><row r="3"><c r="A3" t="inlineStr"><is><t>two
lines</t></is></c><c r="GZ3"><v>1</v></c></row></worksheet>"#;
        let bytes = zip_of(&[
            ("xl/workbook.xml", book),
            ("xl/worksheets/sheet1.xml", &plan),
            ("xl/worksheets/sheet2.xml", old),
            ("xl/worksheets/sheet3.xml", "<worksheet/>"),
            ("xl/charts/chart1.xml", "<c/>"),
        ]);
        let (all, _, about) = part("p.xlsx", &bytes, None, 0, 99_999);
        assert_eq!(about, "4 sheets, 1 chart that is not shown here");
        assert!(
            all.starts_with("Sheet \"Plan\" (1 of 4)\n\tA\tB\n1\t\t1\n2\t\t2\n"),
            "{all}"
        );
        assert!(all.ends_with(
            "\n150\t\t150\n\nSheet \"Old\" (2 of 4, hidden)\n\tA\n3\ttwo / lines\t(more columns to the right)\
             \n\nSheet \"None\" (3 of 4)\n(empty)\n\nSheet \"Gone\" (4 of 4)\n(not read: it is damaged, or not the kind of file its name says)"
        ), "{all}");
        let (one, ..) = part("p.xlsx", &bytes, Some("old"), 0, 99_999);
        assert!(one.starts_with("Sheet \"Old\""), "{one}");
        let none = say("p.xlsx", &bytes, Some("New"), false, &mut Part::new(0, 9));
        assert!(none.unwrap_err().contains("\"Plan\", \"Old\""));
    }
}
