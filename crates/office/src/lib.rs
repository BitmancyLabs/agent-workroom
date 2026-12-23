//! Makes and reads the two kinds of office file people hand to each other: a Word document (.docx) from Markdown
//! ([`word`]), an Excel workbook (.xlsx) from rows of cells ([`excel`]), and what either kind says, whoever made it
//! ([`read`]).
//!
//! Both are zip files of XML (ECMA-376). Only what a plain, tidy document or table needs is written: headings, lists,
//! tables, links; numbers, dates, formulas, number formats. Nothing here opens a file (it is given the bytes), runs a
//! program or uses a network, and every size is bounded.

pub mod excel;
mod formula;
mod functions;
pub mod read;
pub mod word;
mod zip;

/// What the files name as the program that made them.
const MAKER: &str = "Workroom";

/// How much of a file's start [`made_here`] looks at, in bytes.
pub const LOOKED_AT: usize = 1024;

/// Whether [`word`] or [`excel`] made the file, and no other program saved it since: then making it anew loses nothing a
/// person set in it. Its first part names its maker, and is stored as it is; every office program writes its own.
pub fn made_here(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(LOOKED_AT)];
    let (name, maker) = (
        zip::FIRST.as_bytes(),
        format!("<Application>{MAKER}</Application>"),
    );
    let has = |what: &[u8]| start.windows(what.len()).any(|w| w == what);
    start.starts_with(b"PK\x03\x04") && has(name) && has(maker.as_bytes())
}

/// The part that names the maker ([`made_here`]).
fn app_part() -> String {
    format!(
        "{XML}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\">\
         <Application>{MAKER}</Application></Properties>"
    )
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Text as it stands in XML. Characters XML does not allow are left out.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// The package's own two parts: the kinds of its parts, and where the main one is.
fn package(main: &str, main_type: &str, others: &[(String, &str)]) -> [(String, String); 2] {
    const BASE: &str = "http://schemas.openxmlformats.org";
    let mut types = format!(
        "{XML}<Types xmlns=\"{BASE}/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
         <Override PartName=\"/{main}\" ContentType=\"{main_type}\"/>",
        zip::FIRST
    );
    for (part, kind) in others {
        types.push_str(&format!(
            "<Override PartName=\"/{part}\" ContentType=\"{kind}\"/>"
        ));
    }
    types.push_str("</Types>");
    let rels = format!(
        "{XML}<Relationships xmlns=\"{BASE}/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{BASE}/officeDocument/2006/relationships/officeDocument\" Target=\"{main}\"/>\
         <Relationship Id=\"rId2\" Type=\"{BASE}/officeDocument/2006/relationships/extended-properties\" Target=\"{}\"/>\
         </Relationships>",
        zip::FIRST
    );
    [
        ("[Content_Types].xml".into(), types),
        ("_rels/.rels".into(), rels),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_made_here_and_not_saved_by_another_program_is_known_as_one() {
        let made = word::document("# Hello", word::Page::A4).unwrap();
        assert!(made_here(&made));
        assert!(!made_here(b""));
        assert!(!made_here(b"PK\x03\x04 a file of another program"));
        let theirs = String::from_utf8_lossy(&made)
            .replace("<Application>Workroom<", "<Application>Another<");
        assert!(!made_here(theirs.as_bytes()));
    }

    #[test]
    fn text_is_safe_in_xml() {
        assert_eq!(
            xml("a<b> & \"c\"\u{0}\u{b}\n"),
            "a&lt;b&gt; &amp; &quot;c&quot;\n"
        );
    }
}
