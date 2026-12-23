use super::excel::{Book, How, Row};
use super::word::{read, Form, Line};
use super::Unread;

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

const MB: usize = 1 << 20;

fn word(files: &[(&str, &str)]) -> Vec<(Form, String)> {
    let mut out = Vec::new();
    let mut take = |line: Line| {
        out.push((line.form, line.markdown()));
        true
    };
    assert!(read(&zip_of(files), MB, &mut take).unwrap().1);
    out
}

fn markdown(body: &str) -> String {
    let xml = format!("<w:document><w:body>{body}</w:body></w:document>");
    let lines = word(&[("word/document.xml", &xml)]);
    lines
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n")
}

/// What this package makes reads as what it was made from.
#[test]
fn a_document_made_here_reads_as_the_text_it_was_made_from() {
    let text = "# Refill launch\n\nWe say **hello** and *mean it*, see [the plan](https://example.com/plan).\n\n\
                ## Steps\n\n1. Write\n2. Check\n   - twice\n3. Send\n\n- a dot\n\n\
                | Item | Price |\n| --- | --- |\n| Refill \\| small | $14 |\n| Jar | $20 |\n\nThe end.";
    let bytes = crate::word::document(text, crate::word::Page::A4).unwrap();
    let mut out = Vec::new();
    let mut take = |line: Line| {
        out.push(line);
        true
    };
    let (beside, all) = read(&bytes, MB, &mut take).unwrap();
    assert!(all);
    assert_eq!((beside.paper.as_str(), beside.pictures), ("A4, upright", 0));
    let said: Vec<String> = out.iter().map(Line::markdown).collect();
    assert_eq!(said.join("\n"), text.replace("\n\n", "\n"));
    let row = out
        .iter()
        .find(|l| l.form == Form::Row { first: false })
        .unwrap();
    assert_eq!(row.words(), "Refill | small\t$14");
}

#[test]
fn headings_and_lists_are_known_by_their_styles_in_any_language() {
    let styles = r#"<w:styles>
<w:style w:type="paragraph" w:styleId="Titel"><w:name w:val="Title"/></w:style>
<w:style w:type="paragraph" w:styleId="berschrift2"><w:name w:val="heading 2"/><w:basedOn w:val="Standard"/></w:style>
<w:style w:type="paragraph" w:styleId="Unsere"><w:name w:val="Unsere"/><w:basedOn w:val="berschrift2"/></w:style>
<w:style w:type="paragraph" w:styleId="Loop"><w:name w:val="Loop"/><w:basedOn w:val="Loop"/></w:style>
<w:style w:type="paragraph" w:styleId="Nr"><w:name w:val="List Number"/><w:pPr><w:numPr><w:numId w:val="7"/></w:numPr></w:pPr></w:style>
</w:styles>"#;
    let lists = r#"<w:numbering><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl>
<w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#;
    let p = |style: &str, more: &str, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{more}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let body = [
        p("Titel", "", "Brief"),
        p("berschrift2", "", "Goal"),
        p("Unsere", "", "Ours"),
        p("Loop", "", "plain"),
        p("Nr", "", "one"),
        p(
            "Nr",
            r#"<w:numPr><w:ilvl w:val="1"/><w:numId w:val="7"/></w:numPr>"#,
            "in it",
        ),
        p("Nr", "", "two"),
        p(
            "Nr",
            r#"<w:numPr><w:numId w:val="0"/></w:numPr>"#,
            "no item",
        ),
    ]
    .concat();
    let xml = format!("<w:document><w:body>{body}</w:body></w:document>");
    let got = word(&[
        ("word/document.xml", &xml),
        ("word/styles.xml", styles),
        ("word/numbering.xml", lists),
    ]);
    let said: Vec<&str> = got.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(
        said,
        [
            "# Brief",
            "## Goal",
            "## Ours",
            "plain",
            "1. one",
            "   - in it",
            "2. two",
            "no item"
        ]
    );
    assert_eq!(got[0].0, Form::Heading(0));
}

#[test]
fn text_that_is_gone_or_stands_twice_is_left_out() {
    let run = |t: &str| format!("<w:r><w:t>{t}</w:t></w:r>");
    let p = |inner: &str| format!("<w:p>{inner}</w:p>");
    assert_eq!(
        markdown(&p(&format!(
            "{}<w:del><w:r><w:delText>old</w:delText></w:r></w:del><w:ins>{}</w:ins><w:moveFrom>{}</w:moveFrom>",
            run("now "), run("new"), run("moved")
        ))),
        "now new"
    );
    // A text box stands before the paragraph it hangs on, and once: older programs have a copy of it.
    let boxed = format!("<w:txbxContent>{}</w:txbxContent>", p(&run("in a box")));
    assert_eq!(
        markdown(&p(&format!(
            "{}<w:r><mc:AlternateContent><mc:Choice>{boxed}</mc:Choice><mc:Fallback>{boxed}</mc:Fallback></mc:AlternateContent></w:r>",
            run("around")
        ))),
        "in a box\naround"
    );
    // How a run looked before is no look.
    assert_eq!(
        markdown(&p("<w:r><w:rPr><w:i w:val=\"0\"/><w:rPrChange><w:rPr><w:b/></w:rPr></w:rPrChange></w:rPr><w:t>plain</w:t></w:r>")),
        "plain"
    );
}

#[test]
fn a_table_keeps_its_columns() {
    let tc = |props: &str, inner: &str| format!("<w:tc><w:tcPr>{props}</w:tcPr>{inner}</w:tc>");
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let inner = format!(
        "<w:tbl><w:tr>{}{}</w:tr></w:tbl><w:p/>",
        tc("", &p("x")),
        tc("", &p("y"))
    );
    let table = format!(
        "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}</w:tr></w:tbl>",
        tc("<w:gridSpan w:val=\"2\"/>", &p("Both")),
        tc("", &p("Last")),
        tc("", &format!("{}{}", p("a"), p("b"))),
        tc("", "<w:p/>"),
        tc("", &inner),
        tc("", "<w:p/>"),
    );
    assert_eq!(
        markdown(&table),
        "| Both |  | Last |\n| --- | --- | --- |\n| a / b |  | x, y |"
    );
}

#[test]
fn what_stands_beside_the_text_is_read_too() {
    let doc = r#"<w:document><w:body><w:p><w:r><w:t>Hi</w:t></w:r></w:p><w:p><w:r><w:drawing><a/></w:drawing></w:r></w:p>
<w:sectPr><w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/></w:sectPr></w:body></w:document>"#;
    let edge = "<w:hdr><w:p><w:r><w:t>Draft</w:t></w:r></w:p></w:hdr>";
    let comments = r#"<w:comments><w:comment w:id="0" w:author="Dana &amp; co"><w:p><w:r><w:t>Which price?</w:t></w:r></w:p><w:p><w:r><w:t>Ask.</w:t></w:r></w:p></w:comment></w:comments>"#;
    let bytes = zip_of(&[
        ("word/document.xml", doc),
        ("word/header1.xml", edge),
        ("word/header2.xml", edge),
        ("word/comments.xml", comments),
        ("word/commentsExtended.xml", "<x/>"),
    ]);
    let (beside, _) = read(&bytes, MB, &mut |_| true).unwrap();
    assert_eq!(
        (beside.paper.as_str(), beside.pictures),
        ("Letter, sideways", 1)
    );
    let said: Vec<(&str, Vec<String>)> = beside
        .more
        .iter()
        .map(|(t, l)| (*t, l.iter().map(Line::markdown).collect()))
        .collect();
    assert_eq!(
        said,
        [
            ("Headers", vec!["Draft".to_string()]),
            (
                "Comments",
                vec!["Dana & co: Which price?".into(), "Ask.".into()]
            ),
        ]
    );
}

fn book(sheet: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let mut files = vec![
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="One"/></sheets></workbook>"#,
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    files.retain(|(n, _)| !more.iter().any(|(m, _)| m == n));
    files.extend(more);
    zip_of(&files)
}

fn rows(bytes: &[u8], formulas: bool) -> Vec<Row> {
    let mut out = Vec::new();
    let how = How {
        columns: 5,
        formulas,
    };
    let book = Book::open(bytes).unwrap();
    let mut take = |row| {
        out.push(row);
        true
    };
    book.read(0, how, &mut take).unwrap();
    out
}

#[test]
fn a_cell_shows_what_its_number_stands_for() {
    let styles = r#"<styleSheet><numFmts count="1"><numFmt numFmtId="164" formatCode="d\ mmm\ yyyy"/></numFmts>
<cellStyleXfs><xf numFmtId="9"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="10"/></cellXfs></styleSheet>"#;
    let sheet = r#"<worksheet><sheetData><row r="2"><c r="B2" s="1"><v>46392</v></c><c r="C2" s="2"><v>0.125</v></c><c r="D2"><v>46392</v></c></row>
<row r="4"><c r="A4" s="1"><f>B2+1</f><v>46393</v></c><c r="B4"><f>SUM(D2:D2)</f></c><c r="Z4"><v>1</v></c></row></sheetData></worksheet>"#;
    let bytes = book(sheet, &[("xl/styles.xml", styles)]);
    let cells = |all: Vec<Row>| -> Vec<String> {
        let one = |r: &Row| {
            let cells: Vec<String> = r.cells.iter().map(|(c, t)| format!("{c}={t}")).collect();
            format!(
                "{}: {}{}",
                r.number,
                cells.join(" "),
                if r.wider { " .." } else { "" }
            )
        };
        all.iter().map(one).collect()
    };
    assert_eq!(
        cells(rows(&bytes, false)),
        [
            "2: 2=2027-01-05 3=12.5% 4=46392",
            "4: 1=2027-01-06 2==SUM(D2:D2) .."
        ]
    );
    assert_eq!(
        cells(rows(&bytes, true))[1],
        "4: 1=2027-01-06 (=B2+1) 2==SUM(D2:D2) .."
    );
    let old = r#"<workbook><workbookPr date1904="1"/><sheets><sheet name="One" state="hidden"/></sheets></workbook>"#;
    let bytes = book(
        sheet,
        &[("xl/styles.xml", styles), ("xl/workbook.xml", old)],
    );
    assert_eq!(rows(&bytes, false)[0].cells[0].1, "2031-01-06");
    assert!(Book::open(&bytes).unwrap().sheets[0].hidden);
}

#[test]
fn why_a_file_is_not_read_is_told() {
    let none = |bytes: &[u8]| read(bytes, MB, &mut |_| true).err();
    assert_eq!(none(b"not a zip"), Some(Unread::Damaged));
    assert_eq!(none(b""), Some(Unread::Damaged));
    assert_eq!(
        none(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 and more"),
        Some(Unread::Locked)
    );
    assert_eq!(
        none(&zip_of(&[("xl/workbook.xml", "<workbook/>")])),
        Some(Unread::Damaged)
    );
    let deep = zip_of(&[("word/document.xml", &"<w:p>".repeat(1000))]);
    assert_eq!(none(&deep), Some(Unread::Damaged));
}

/// A few KB can unzip to a great deal, say one long string in every cell, and be slow to read. What is read is bounded
/// whatever a file says of itself.
#[test]
fn a_small_file_that_says_very_much_is_read_only_so_far() {
    let huge = zip_of(&[("word/document.xml", &" ".repeat(33 * MB))]);
    assert!(huge.len() < MB);
    assert_eq!(read(&huge, MB, &mut |_| true).err(), Some(Unread::TooLarge));
    // The same, by a file that says it is small.
    let mut lies = huge.clone();
    for i in 0..lies.len() - 4 {
        if lies[i..].starts_with(&((33 * MB) as u32).to_le_bytes()) {
            lies[i..i + 4].copy_from_slice(&9u32.to_le_bytes());
        }
    }
    assert_eq!(read(&lies, MB, &mut |_| true).err(), Some(Unread::TooLarge));

    // Links with long addresses on single letters.
    let one =
        r#"<w:hyperlink r:id="a"><w:r><w:t>x</w:t></w:r></w:hyperlink><w:r><w:t>y</w:t></w:r>"#;
    let doc = format!(
        "<w:document><w:p>{}</w:p></w:document>",
        one.repeat(100_000)
    );
    let rels = format!(
        r#"<Relationships><Relationship Id="a" Type="x/hyperlink" Target="https://example.com/{}"/></Relationships>"#,
        "a".repeat(1900)
    );
    let bytes = zip_of(&[
        ("word/document.xml", &doc),
        ("word/_rels/document.xml.rels", &rels),
    ]);
    let mut size = 0;
    let mut take = |l: Line| {
        size += l.markdown().len();
        true
    };
    assert!(!read(&bytes, MB, &mut take).unwrap().1);
    assert!(size > 0 && size < 2 * MB, "{size}");

    // A row whose cells all say they are one, each of a long string.
    let cells = r#"<c r="A1" t="s"><v>0</v></c>"#.repeat(100_000);
    let sheet = format!("<worksheet><row r=\"1\">{cells}</row></worksheet>");
    let long = format!("<sst><si><t>{}</t></si></sst>", "x".repeat(MB));
    let got = rows(&book(&sheet, &[("xl/sharedStrings.xml", &long)]), false);
    let size: usize = got
        .iter()
        .flat_map(|r| &r.cells)
        .map(|(_, t)| t.len())
        .sum();
    assert!(size < MB, "{size}");
}

/// Whatever a file holds, reading it ends with an answer.
#[test]
fn a_damaged_file_is_read_or_refused_and_nothing_worse() {
    let doc = crate::word::document(
        "# A\n\n- b\n\n| c |\n| --- |\n| d |\n",
        crate::word::Page::A4,
    )
    .unwrap();
    let sheet = r#"<worksheet><row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row></worksheet>"#;
    let book = book(sheet, &[]);
    for file in [&doc, &book] {
        for at in 0..file.len() {
            let mut bad = file.clone();
            bad[at] ^= 0xff;
            for bytes in [&bad[..], &file[..at]] {
                let _ = read(bytes, MB, &mut |_| true);
                if let Ok(book) = Book::open(bytes) {
                    let how = How {
                        columns: 9,
                        formulas: true,
                    };
                    let _ = book.read(0, how, &mut |_| true);
                }
            }
        }
    }
}
