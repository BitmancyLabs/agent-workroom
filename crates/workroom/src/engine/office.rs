//! What a Word document (.docx) or an Excel workbook (.xlsx) says, for Review & finish's preview: a document's
//! paragraphs, and a workbook's sheets as rows of cell text. Someone whose project is a folder of everyday files reads
//! what the agent changed in them without opening a program, and without a diff of zipped XML.
//!
//! Both are zip files of XML. They are read here with the deflate Workroom already has (`miniz_oxide`) and a small XML
//! scanner, not a package of their own: only the text is wanted, never the layout. What is read is bounded (the file,
//! each part unzipped, the rows and columns shown), so a crafted file cannot make Workroom use much memory.

use serde_json::{json, Value};

/// The most one part of the file may unzip to.
const PART: usize = 32 << 20;
/// The most paragraphs, sheets, rows and columns shown.
pub(super) const PARAGRAPHS: usize = 3000;
pub(super) const SHEETS: usize = 20;
const ROWS: usize = 500;
pub(super) const COLUMNS: usize = 60;
/// The most text one file is read as, in bytes: a small file can name one long string in every cell.
const TEXT: usize = 4 << 20;
/// The most a workbook's list of sheets may unzip to, the most strings its cells share, and the longest name of a sheet
/// in bytes (Excel's own limit is 31 characters).
const LISTS: usize = 8 << 20;
const STRINGS: usize = 1 << 20;
const NAME: usize = 200;

/// Which kind of office file a path is, by its name.
pub(super) fn kind_of(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".docx") {
        Some("document")
    } else if p.ends_with(".xlsx") {
        Some("sheets")
    } else {
        None
    }
}

/// The preview of an office file's bytes: `{"kind": "document", "paragraphs": [...]}` or
/// `{"kind": "sheets", "sheets": [{"name", "rows", "more_rows"}]}`; `{"kind": "unreadable"}` when it is not one.
pub(super) fn read(path: &str, bytes: &[u8]) -> Value {
    let got = match kind_of(path) {
        Some("document") => document(bytes).map(|p| json!({"kind": "document", "paragraphs": p})),
        Some("sheets") => workbook(bytes).map(|s| json!({"kind": "sheets", "sheets": s})),
        _ => None,
    };
    got.unwrap_or_else(|| json!({"kind": "unreadable"}))
}

/// What an office file says as plain text, for an agent that cannot open it: a document's paragraphs, or a workbook's
/// sheets, each under its name, a line a row with tabs between the cells. None when it is not one.
pub(super) fn text(path: &str, bytes: &[u8]) -> Option<String> {
    match kind_of(path)? {
        "document" => document(bytes).map(|p| p.join("\n\n")),
        _ => workbook(bytes).map(|sheets| {
            let said = |s: &Value| {
                let mut out = format!("Sheet: {}", s["name"].as_str().unwrap_or(""));
                for row in s["rows"].as_array().into_iter().flatten() {
                    let cells: Vec<&str> = row
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|c| c.as_str().unwrap_or(""))
                        .collect();
                    out.push('\n');
                    out.push_str(&cells.join("\t"));
                }
                match s["more_rows"].as_u64() {
                    Some(n) if n > 0 => out.push_str(&format!("\n(and {n} more rows)")),
                    _ => {}
                }
                out
            };
            sheets.iter().map(said).collect::<Vec<_>>().join("\n\n")
        }),
    }
}

/// The paragraphs of a .docx's main text, empty ones left out. A tab is a tab and a line break a new line.
fn document(bytes: &[u8]) -> Option<Vec<String>> {
    let xml = part(bytes, "word/document.xml", PART)?;
    let mut out = Vec::new();
    let mut para = String::new();
    let mut room = TEXT;
    let mut in_text = false;
    for t in Tokens::new(&xml) {
        match t {
            Token::Open(name, _, empty) => match name {
                "w:t" if !empty => in_text = true,
                "w:tab" => para.push('\t'),
                "w:br" | "w:cr" => para.push('\n'),
                _ => {}
            },
            Token::Close(name) => match name {
                "w:t" => in_text = false,
                "w:p" => {
                    let p = std::mem::take(&mut para);
                    if !p.trim().is_empty() {
                        room = room.saturating_sub(p.len());
                        out.push(p);
                        if out.len() >= PARAGRAPHS || room == 0 {
                            break;
                        }
                    }
                }
                _ => {}
            },
            Token::Text(s) if in_text && para.len() < room => {
                para.push_str(clip(&unescape(s), room))
            }
            Token::Text(_) => {}
        }
    }
    if !para.trim().is_empty() && out.len() < PARAGRAPHS && room > 0 {
        out.push(para);
    }
    Some(out)
}

/// The sheets of an .xlsx, in the workbook's order, each as rows of cell text from A1.
fn workbook(bytes: &[u8]) -> Option<Vec<Value>> {
    let book = part(bytes, "xl/workbook.xml", LISTS)?;
    let rels = part(bytes, "xl/_rels/workbook.xml.rels", LISTS);
    let strings = part(bytes, "xl/sharedStrings.xml", PART).map(|s| shared_strings(&s));
    let strings = strings.unwrap_or_default();
    // Each relationship's id and where its part is, relative to xl/ (or from the zip's root when it starts with /).
    let targets: Vec<(String, String)> = rels
        .as_deref()
        .map(|r| {
            Tokens::new(r)
                .filter_map(|t| match t {
                    Token::Open("Relationship", a, _) => Some((attr(a, "Id")?, attr(a, "Target")?)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut sheets = Vec::new();
    let mut room = TEXT;
    for (i, t) in Tokens::new(&book)
        .filter_map(|t| match t {
            Token::Open("sheet", a, _) => Some(a),
            _ => None,
        })
        .take(SHEETS)
        .enumerate()
    {
        let name = attr(t, "name").unwrap_or_else(|| format!("Sheet {}", i + 1));
        let id = attr(t, "r:id");
        let part = id
            .and_then(|id| {
                targets
                    .iter()
                    .find(|(r, _)| *r == id)
                    .map(|(_, p)| p.clone())
            })
            .map(|p| match p.strip_prefix('/') {
                Some(root) => root.to_string(),
                None => format!("xl/{p}"),
            })
            .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", i + 1));
        let Some(xml) = self::part(bytes, &part, PART) else {
            continue;
        };
        let (rows, more) = sheet(&xml, &strings, &mut room);
        sheets.push(json!({"name": clip(&name, NAME), "rows": rows, "more_rows": more}));
    }
    Some(sheets)
}

/// The workbook's shared strings, in order: each `<si>`'s text runs joined (phonetic guides left out).
fn shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut in_t, mut in_ph) = (false, false);
    for t in Tokens::new(xml) {
        if out.len() >= STRINGS {
            break;
        }
        match t {
            Token::Open("t", _, false) => in_t = true,
            Token::Open("rPh", _, false) => in_ph = true,
            Token::Close("t") => in_t = false,
            Token::Close("rPh") => in_ph = false,
            Token::Close("si") => out.push(std::mem::take(&mut cur)),
            Token::Open("si", _, true) => out.push(String::new()),
            Token::Text(s) if in_t && !in_ph => cur.push_str(&unescape(s)),
            _ => {}
        }
    }
    out
}

/// A sheet's rows of cell text, by each cell's place (`r="C4"`), up to [`ROWS`] rows and [`COLUMNS`] columns, with
/// how many rows more it has. Trailing empty cells are left off each row.
fn sheet(xml: &str, strings: &[String], room: &mut usize) -> (Vec<Vec<String>>, usize) {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut more = 0usize;
    let (mut row_no, mut col_no) = (0usize, 0usize);
    let mut kind = String::new();
    let mut value = String::new();
    let (mut in_v, mut in_t, mut in_cell) = (false, false, false);
    for t in Tokens::new(xml) {
        match t {
            Token::Open("row", a, _) => {
                row_no = attr(a, "r")
                    .and_then(|r| r.parse().ok())
                    .unwrap_or(row_no + 1);
                col_no = 0;
            }
            Token::Open("c", a, empty) => {
                let place = attr(a, "r").and_then(|r| cell_place(&r));
                if let Some((r, c)) = place {
                    row_no = r;
                    col_no = c;
                } else {
                    col_no += 1;
                }
                kind = attr(a, "t").unwrap_or_default();
                value.clear();
                in_cell = !empty;
            }
            Token::Open("v", _, false) if in_cell => in_v = true,
            Token::Open("t", _, false) if in_cell => in_t = true,
            Token::Close("v") => in_v = false,
            Token::Close("t") => in_t = false,
            Token::Text(s) if in_v || in_t => value.push_str(&unescape(s)),
            Token::Close("c") if in_cell => {
                in_cell = false;
                let text = match kind.as_str() {
                    "s" => value
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| strings.get(i))
                        .map_or("", String::as_str),
                    "b" if value.trim() == "1" => "TRUE",
                    "b" => "FALSE",
                    _ => value.as_str(),
                };
                if text.is_empty() || row_no == 0 || col_no == 0 || col_no > COLUMNS {
                    continue;
                }
                if row_no > ROWS {
                    more = more.max(row_no - ROWS);
                    continue;
                }
                if text.len() > *room {
                    more = more.max(1);
                    continue;
                }
                *room -= text.len();
                if rows.len() < row_no {
                    rows.resize(row_no, Vec::new());
                }
                let row = &mut rows[row_no - 1];
                if row.len() < col_no {
                    row.resize(col_no, String::new());
                }
                row[col_no - 1] = text.to_string();
            }
            _ => {}
        }
    }
    (rows, more)
}

/// `"C4"` as (row 4, column 3).
fn cell_place(r: &str) -> Option<(usize, usize)> {
    let letters = r.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let col = r[..letters].chars().fold(0usize, |n, c| {
        n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1)
    });
    let row = r[letters..].parse().ok()?;
    Some((row, col))
}

/// One part of an office file as text, at most `most` bytes: it is UTF-8 as Word and Excel write it, else none.
fn part(zip: &[u8], name: &str, most: usize) -> Option<String> {
    String::from_utf8(unzip(zip, name, most)?).ok()
}

/// One file out of a zip, unzipped: stored or deflated, at most `most` bytes. None when the zip or the entry is not
/// one this reads (zip64, encrypted, another method).
fn unzip(zip: &[u8], name: &str, most: usize) -> Option<Vec<u8>> {
    let u16_at = |i: usize| {
        zip.get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let u32_at = |i: usize| {
        zip.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    // The end of central directory record: within the last 64 KB and its 22 bytes.
    let from = zip.len().saturating_sub(22 + 65535);
    let end = (from..=zip.len().checked_sub(22)?)
        .rev()
        .find(|&i| u32_at(i) == Some(0x0605_4b50))?;
    let count = u16_at(end + 10)?;
    let mut at = u32_at(end + 16)?;
    for _ in 0..count {
        if u32_at(at)? != 0x0201_4b50 {
            return None;
        }
        let (flags, method) = (u16_at(at + 8)?, u16_at(at + 10)?);
        let (packed, size) = (u32_at(at + 20)?, u32_at(at + 24)?);
        let (n, extra, comment) = (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?);
        let local = u32_at(at + 42)?;
        let entry = zip.get(at + 46..at + 46 + n)?;
        at += 46 + n + extra + comment;
        if entry != name.as_bytes() {
            continue;
        }
        if flags & 1 != 0 || size > most || u32_at(local)? != 0x0403_4b50 {
            return None;
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let data = zip.get(start..start.checked_add(packed)?)?;
        return match method {
            0 => Some(data.to_vec()),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, most).ok(),
            _ => None,
        };
    }
    None
}

/// A piece of XML: a tag that opens (its name, its attributes' text, and whether it closes itself), one that closes,
/// or text between tags. Declarations, comments and CDATA's markers are passed over.
#[derive(Debug, PartialEq)]
enum Token<'a> {
    Open(&'a str, &'a str, bool),
    Close(&'a str),
    Text(&'a str),
}

struct Tokens<'a> {
    xml: &'a str,
    at: usize,
}

impl<'a> Tokens<'a> {
    fn new(xml: &'a str) -> Self {
        Tokens { xml, at: 0 }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;
    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.xml.get(self.at..)?;
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let n = rest.find('<').unwrap_or(rest.len());
                self.at += n;
                return Some(Token::Text(&rest[..n]));
            }
            let (skip_to, plain) = if rest.starts_with("<!--") {
                ("-->", false)
            } else if rest.starts_with("<![CDATA[") {
                let end = rest.find("]]>").unwrap_or(rest.len());
                self.at += (end + 3).min(rest.len());
                return Some(Token::Text(&rest[9.min(end)..end]));
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                (">", false)
            } else {
                (">", true)
            };
            let end = rest.find(skip_to).map_or(rest.len(), |e| e + skip_to.len());
            self.at += end;
            if !plain {
                continue;
            }
            let inner = rest[1..end.saturating_sub(1).max(1)].trim_end();
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Token::Close(name.trim()));
            }
            let empty = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let split = inner
                .find(|c: char| c.is_whitespace())
                .unwrap_or(inner.len());
            return Some(Token::Open(&inner[..split], &inner[split..], empty));
        }
    }
}

/// An attribute's value from a tag's attribute text, unescaped.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    loop {
        let i = rest.find(name)?;
        let before_ok = i == 0 || rest[..i].ends_with(char::is_whitespace);
        let after = rest[i + name.len()..].trim_start();
        if let Some(v) = after.strip_prefix('=').filter(|_| before_ok) {
            let v = v.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(unescape(&v[1..1 + end]));
            }
        }
        rest = &rest[i + name.len()..];
    }
}

/// The start of a text, at most `most` bytes and never the middle of a character.
fn clip(s: &str, most: usize) -> &str {
    let mut end = most.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// XML's five named entities and numbered characters, as text.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // An entity is short: looked for only near its `&`, so a text of nothing but `&` is read in one pass.
        let Some(end) = rest.bytes().take(11).position(|b| b == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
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
            json!({"kind": "document", "paragraphs": ["Field notes", "It rained twice\t& then <snowed>", "Cell one"]})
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
                {"name": "Budget & plan", "more_rows": 400, "rows": [["Item", "Cost"], ["Rent", "1200.5", "", "TRUE"], [], ["", "", "note"]]},
                {"name": "Empty", "more_rows": 0, "rows": []},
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
            Some("Sheet: Prices\nRefill\t14")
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
        assert!(said.len() < TEXT + (1 << 20), "{}", said.len());
        assert!(said.contains("more rows"), "what is left out is said");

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
        assert_eq!(cell_place("AA10"), Some((10, 27)));
        assert_eq!(attr(r#" xt="no" t="s""#, "t"), Some("s".into()));
        assert_eq!(unescape("&#65;&#x42;&bogus; &"), "AB&bogus; &");
    }
}
