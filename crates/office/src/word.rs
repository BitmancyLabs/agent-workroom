//! A Word document from Markdown: headings, paragraphs, bold, italic, struck out, lists in lists, links, tables, quotes
//! and code. The looks are Word's own named styles, so a person changes them all at once in Word.

use pulldown_cmark::{Alignment, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};

use crate::{package, xml, zip, XML};

/// The most Markdown one document is made from, in bytes.
pub const MOST_TEXT: usize = 256 << 10;
/// Word's own limit.
const MOST_COLUMNS: usize = 63;
/// How deep a list may stand in lists, or a quote in quotes; deeper ones look like this one.
const DEEPEST: usize = 8;

/// The paper it is set for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    A4,
    Letter,
}

impl Page {
    /// Its width and height in twentieths of a point.
    fn size(self) -> (u32, u32) {
        match self {
            Page::A4 => (11906, 16838),
            Page::Letter => (12240, 15840),
        }
    }
}

/// The margin on every side, in twentieths of a point.
const MARGIN: u32 = 1440;
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The document's bytes, or why none can be made.
pub fn document(markdown: &str, page: Page) -> Result<Vec<u8>, String> {
    if markdown.len() > MOST_TEXT {
        return Err(format!("the text is longer than {MOST_TEXT} bytes"));
    }
    if markdown.trim().is_empty() {
        return Err("the text is empty".into());
    }
    let mut w = Writer {
        width: page.size().0 - 2 * MARGIN,
        ..Writer::default()
    };
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(markdown, options) {
        w.take(event);
    }
    w.end_paragraph();
    if w.too_wide {
        return Err(format!("a table has at most {MOST_COLUMNS} columns"));
    }
    let (wide, high) = page.size();
    let body = format!(
        "{XML}<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\"><w:body>{}<w:sectPr><w:pgSz w:w=\"{wide}\" w:h=\"{high}\"/>\
         <w:pgMar w:top=\"{MARGIN}\" w:right=\"{MARGIN}\" w:bottom=\"{MARGIN}\" w:left=\"{MARGIN}\" w:header=\"708\" \
         w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        w.body
    );
    const KIND: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let main = "word/document.xml";
    let (styles_kind, lists_kind, settings_kind) = (
        format!("{KIND}.styles+xml"),
        format!("{KIND}.numbering+xml"),
        format!("{KIND}.settings+xml"),
    );
    let others = [
        ("word/styles.xml".to_string(), styles_kind.as_str()),
        ("word/numbering.xml".to_string(), lists_kind.as_str()),
        ("word/settings.xml".to_string(), settings_kind.as_str()),
    ];
    let mut parts = vec![(zip::FIRST.to_string(), crate::app_part())];
    parts.extend(package(main, &format!("{KIND}.document.main+xml"), &others));
    parts.push((main.into(), body));
    parts.push(("word/_rels/document.xml.rels".into(), w.relations()));
    parts.push(("word/styles.xml".into(), styles()));
    parts.push(("word/numbering.xml".into(), numbering(&w.numbered)));
    // Without it Word opens the document in a mode for old ones.
    let settings = format!(
        "{XML}<w:settings xmlns:w=\"{W}\"><w:compat><w:compatSetting w:name=\"compatibilityMode\" \
         w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"
    );
    parts.push(("word/settings.xml".into(), settings));
    Ok(zip::pack(&parts))
}

/// A list the text stands in: its number among the document's numbered lists, or none for one with bullets; and whether
/// its item still has to show its mark.
struct List {
    numbered: Option<usize>,
    mark: bool,
}

#[derive(Default)]
struct Writer {
    body: String,
    /// The paragraph being written: its runs, once it has begun.
    runs: Option<String>,
    heading: usize,
    lists: Vec<List>,
    /// Where each numbered list begins to count.
    numbered: Vec<u64>,
    quotes: usize,
    code: bool,
    bold: usize,
    italic: usize,
    struck: usize,
    /// The addresses linked to; the first is `rId4`.
    links: Vec<String>,
    in_link: bool,
    /// Of the table being written: how each column stands, which cell is next, and whether this is its first row.
    columns: Vec<Alignment>,
    cell: usize,
    head: bool,
    in_table: bool,
    /// The room for text across the page, in twentieths of a point.
    width: u32,
    /// The words are those of a picture, which is not put in: they stand in its place.
    picture: bool,
    /// In a comment of HTML, which is not shown.
    comment: bool,
    too_wide: bool,
}

impl Writer {
    fn take(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) if self.code => {
                // A line of code is a line of the paragraph.
                for (n, line) in t.trim_end_matches('\n').split('\n').enumerate() {
                    if n > 0 {
                        self.line_break();
                    }
                    self.run(line, true);
                }
            }
            Event::Text(t) => self.run(&t, false),
            Event::Code(t) => self.run(&t, true),
            Event::SoftBreak => self.run(" ", false),
            Event::HardBreak => self.line_break(),
            Event::InlineHtml(t) | Event::Html(t) => self.html(&t),
            Event::Rule => {
                self.end_paragraph();
                self.body.push_str(
                    "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BFBFBF\"/>\
                     </w:pBdr></w:pPr></w:p>",
                );
            }
            Event::TaskListMarker(done) => {
                self.run(if done { "\u{2611} " } else { "\u{2610} " }, false)
            }
            _ => {}
        }
    }

    /// HTML in the Markdown, a line of it: a line break is one, a comment is nothing, anything else is shown as it was
    /// written.
    fn html(&mut self, text: &str) {
        let mut rest = text;
        while !rest.is_empty() {
            let (mark, other) = if self.comment {
                ("-->", 3)
            } else {
                ("<!--", 0)
            };
            let at = rest.find(mark);
            let (here, after) = rest.split_at(at.map_or(rest.len(), |at| at + other));
            if !self.comment {
                let tag = here.trim().to_ascii_lowercase().replace(' ', "");
                if ["<br>", "<br/>", "</br>"].contains(&tag.as_str()) {
                    self.line_break();
                } else if !tag.is_empty() {
                    self.run(&here.replace('\n', " "), false);
                }
            }
            if at.is_some() {
                self.comment = !self.comment;
            }
            rest = after;
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => self.begin(),
            Tag::Heading { level, .. } => {
                self.end_paragraph();
                self.heading = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                };
                self.begin();
            }
            Tag::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => {
                self.end_paragraph();
                self.code = true;
                self.begin();
            }
            Tag::List(first) => {
                self.end_paragraph();
                let numbered = first.map(|from| {
                    self.numbered.push(from);
                    self.numbered.len()
                });
                self.lists.push(List {
                    numbered,
                    mark: false,
                });
            }
            Tag::Item => {
                self.end_paragraph();
                if let Some(l) = self.lists.last_mut() {
                    l.mark = true;
                }
            }
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link {
                link_type: LinkType::Email,
                dest_url,
                ..
            } => self.link(&format!("mailto:{dest_url}")),
            Tag::Link { dest_url, .. } => self.link(&dest_url),
            Tag::Image { .. } => {
                self.picture = true;
                self.run("[Picture: ", false);
            }
            Tag::Table(columns) => {
                self.end_paragraph();
                self.table(columns);
            }
            Tag::TableHead => {
                self.head = true;
                self.row("<w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>");
            }
            Tag::TableRow => self.row("<w:trPr><w:cantSplit/></w:trPr>"),
            Tag::TableCell => self.start_cell(),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::Item => self.end_paragraph(),
            TagEnd::Heading(_) => {
                self.end_paragraph();
                self.heading = 0;
            }
            TagEnd::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes -= 1;
            }
            TagEnd::CodeBlock => {
                self.end_paragraph();
                self.code = false;
            }
            TagEnd::List(_) => {
                self.end_paragraph();
                self.lists.pop();
            }
            TagEnd::Emphasis => self.italic -= 1,
            TagEnd::Strong => self.bold -= 1,
            TagEnd::Strikethrough => self.struck -= 1,
            TagEnd::Link => {
                if std::mem::take(&mut self.in_link) {
                    self.runs().push_str("</w:hyperlink>");
                }
            }
            TagEnd::Image => {
                self.picture = false;
                self.run("]", false);
            }
            TagEnd::TableCell => {
                self.end_paragraph();
                self.body.push_str("</w:tc>");
                self.cell += 1;
            }
            TagEnd::TableHead => {
                self.body.push_str("</w:tr>");
                self.head = false;
            }
            TagEnd::TableRow => self.body.push_str("</w:tr>"),
            TagEnd::Table => {
                self.in_table = false;
                // Two tables with nothing between them would be one, and a document may not end with a table.
                self.body
                    .push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"0\"/></w:pPr></w:p>");
            }
            _ => {}
        }
    }

    fn begin(&mut self) {
        self.end_paragraph();
        self.runs = Some(String::new());
    }

    /// The runs of the paragraph being written; text that stands in none (a short list item's) begins one.
    fn runs(&mut self) -> &mut String {
        self.runs.get_or_insert_with(String::new)
    }

    fn line_break(&mut self) {
        self.runs().push_str("<w:r><w:br/></w:r>");
    }

    fn run(&mut self, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        let mut looks = String::new();
        if self.in_link {
            looks.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if code {
            looks.push_str(
                "<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>",
            );
        }
        if self.bold > 0 || (self.in_table && self.head) {
            looks.push_str("<w:b/>");
        }
        if self.italic > 0 {
            looks.push_str("<w:i/>");
        }
        if self.struck > 0 {
            looks.push_str("<w:strike/>");
        }
        if !looks.is_empty() {
            looks = format!("<w:rPr>{looks}</w:rPr>");
        }
        let run = format!(
            "<w:r>{looks}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
            xml(text)
        );
        self.runs().push_str(&run);
    }

    /// A link to a web page or a mail address. One to anything else (a file, a place in the document) is only its words.
    fn link(&mut self, to: &str) {
        if self.picture || !leads_there(to) {
            return;
        }
        self.links.push(to.to_string());
        let open = format!("<w:hyperlink r:id=\"rId{}\">", self.links.len() + 3);
        self.runs().push_str(&open);
        self.in_link = true;
    }

    fn end_paragraph(&mut self) {
        let Some(runs) = self.runs.take() else {
            return;
        };
        let mut about = String::new();
        let depth = self.lists.len();
        // The words of a table's cells stand as in any table, also where the table is part of a list or a quote.
        let listed = self.lists.last_mut().filter(|_| !self.in_table);
        let quotes = if self.in_table { 0 } else { self.quotes };
        if self.heading > 0 {
            about.push_str(&format!("<w:pStyle w:val=\"Heading{}\"/>", self.heading));
        } else if self.code {
            about.push_str("<w:pStyle w:val=\"Code\"/>");
        } else if quotes > 0 {
            about.push_str("<w:pStyle w:val=\"Quote\"/>");
        } else if listed.is_some() {
            about.push_str("<w:pStyle w:val=\"ListParagraph\"/>");
        }
        if let Some(list) = listed {
            let level = depth.min(DEEPEST) - 1;
            if std::mem::take(&mut list.mark) {
                let id = list.numbered.map_or(1, |n| n + 1);
                about.push_str(&format!(
                    "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
                ));
            } else {
                // A further paragraph of the item stands under its words.
                about.push_str(&format!("<w:ind w:left=\"{}\"/>", 720 * (level + 1)));
            }
        } else if quotes > 1 {
            let deep = quotes.min(DEEPEST);
            about.push_str(&format!("<w:ind w:left=\"{}\"/>", 567 * deep));
        }
        if self.in_table {
            about.push_str("<w:spacing w:before=\"40\" w:after=\"40\"/>");
            let column = self.cell;
            about.push_str(match self.columns.get(column) {
                Some(Alignment::Right) => "<w:jc w:val=\"right\"/>",
                Some(Alignment::Center) => "<w:jc w:val=\"center\"/>",
                _ => "",
            });
        }
        let about = if about.is_empty() {
            about
        } else {
            format!("<w:pPr>{about}</w:pPr>")
        };
        self.body.push_str(&format!("<w:p>{about}{runs}</w:p>"));
    }

    fn table(&mut self, columns: Vec<Alignment>) {
        let each = self.width / columns.len().max(1) as u32;
        let grid = format!("<w:gridCol w:w=\"{each}\"/>").repeat(columns.len());
        self.body.push_str(&format!(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr>\
             <w:tblGrid>{grid}</w:tblGrid>"
        ));
        self.too_wide |= columns.len() > MOST_COLUMNS;
        self.columns = columns;
        self.in_table = true;
    }

    fn row(&mut self, about: &str) {
        self.cell = 0;
        self.body.push_str("<w:tr>");
        self.body.push_str(about);
    }

    fn start_cell(&mut self) {
        let each = self.width / self.columns.len().max(1) as u32;
        let shade = if self.head {
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EDEDED\"/>"
        } else {
            ""
        };
        self.body.push_str(&format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"{each}\" w:type=\"dxa\"/>{shade}</w:tcPr>"
        ));
        self.begin();
    }

    fn relations(&self) -> String {
        const P: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        let mut out = format!(
            "{XML}<Relationships xmlns=\"{P}\"><Relationship Id=\"rId1\" Type=\"{R}/styles\" Target=\"styles.xml\"/>\
             <Relationship Id=\"rId2\" Type=\"{R}/numbering\" Target=\"numbering.xml\"/>\
             <Relationship Id=\"rId3\" Type=\"{R}/settings\" Target=\"settings.xml\"/>"
        );
        for (n, to) in self.links.iter().enumerate() {
            out.push_str(&format!(
                "<Relationship Id=\"rId{}\" Type=\"{R}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
                n + 4,
                xml(to)
            ));
        }
        out.push_str("</Relationships>");
        out
    }
}

/// Whether an address is one of the web or of mail, and written as one: Word calls a document damaged that links to
/// what is no address.
fn leads_there(to: &str) -> bool {
    let lower = to.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:"];
    let rest = known.iter().find_map(|k| lower.strip_prefix(k));
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>\"{}|\\^`[]".contains(c);
    rest.is_some_and(|r| r.starts_with(char::is_alphanumeric) && !r.contains(odd))
}

/// The lists: number 1 is every list with bullets, each numbered list has one of its own, so that it counts by itself.
fn numbering(numbered: &[u64]) -> String {
    let level = |n: usize, kind: &str, text: &str, font: &str| {
        format!(
            "<w:lvl w:ilvl=\"{n}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{kind}\"/><w:lvlText w:val=\"{text}\"/>\
             <w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{font}</w:lvl>",
            720 * (n + 1)
        )
    };
    let bullets: String = (0..=DEEPEST)
        .map(|n| level(n, "bullet", ["\u{2022}", "\u{25e6}", "\u{25aa}"][n % 3], ""))
        .collect();
    let numbers: String = (0..=DEEPEST)
        .map(|n| {
            let kind = ["decimal", "lowerLetter", "lowerRoman"][n % 3];
            level(n, kind, &format!("%{}.", n + 1), "")
        })
        .collect();
    let mut out = format!(
        "{XML}<w:numbering xmlns:w=\"{W}\"><w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>\
         {bullets}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>\
         {numbers}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>"
    );
    for (n, from) in numbered.iter().enumerate() {
        let starts: String = (0..=DEEPEST)
            .map(|l| format!("<w:lvlOverride w:ilvl=\"{l}\"><w:startOverride w:val=\"{from}\"/></w:lvlOverride>"))
            .collect();
        out.push_str(&format!(
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/>{starts}</w:num>",
            n + 2
        ));
    }
    out.push_str("</w:numbering>");
    out
}

/// Word's own names for the looks used, so that a person changes one and it changes everywhere.
fn styles() -> String {
    let heading = |n: usize, size: u32, before: u32| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"{before}\" w:after=\"80\"/>\
             <w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
            n - 1
        )
    };
    let edges: String = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .iter()
        .map(|side| {
            format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFBFBF\"/>")
        })
        .collect();
    format!(
        "{XML}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" \
         w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr>\
         <w:spacing w:after=\"140\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblCellMar>\
         <w:left w:w=\"108\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         {}{}{}{}\
         <w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"10\" w:color=\"BFBFBF\"/></w:pBdr><w:ind w:left=\"567\"/></w:pPr>\
         <w:rPr><w:i/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F5F5F5\"/></w:pPr><w:rPr><w:sz w:val=\"19\"/><w:szCs w:val=\"19\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0563C1\"/>\
         <w:u w:val=\"single\"/></w:rPr></w:style>\
         <w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/>\
         <w:tblPr><w:tblBorders>{edges}</w:tblBorders></w:tblPr></w:style></w:styles>",
        heading(1, 34, 240),
        heading(2, 28, 280),
        heading(3, 24, 220),
        heading(4, 22, 200),
    )
}

#[cfg(test)]
mod tests;
