//! What a Word document says: its headings, paragraphs, lists and tables, in order, and what else is in it.

use std::collections::HashMap;

use super::xml::{attr, on, unescape, Piece, Pieces};
use super::{zip::Package, Room, Unread};

/// How deep paragraphs (a text box in one) and tables stand in one another before a file is no document.
const DEEPEST: usize = 24;
/// The most cells of a table's row (Word's own limit is 63).
const CELLS: usize = 100;
/// The most styles, lists and links of a document that are looked up.
const KNOWN: usize = 20_000;
/// The most text of the notes, comments, headers and footers, each, and how many headers and footers are read.
const BESIDE: usize = 128 << 10;
const EDGES: usize = 6;

/// What a line of a document is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    #[default]
    Text,
    /// 0 is the document's title, 1 to 9 a heading.
    Heading(u8),
    /// A list's item: how deep it stands, and its number in a numbered list.
    Item(u8, Option<u32>),
    /// A row of a table; `first` when it is the table's first.
    Row { first: bool },
}

/// Text that looks one way: bold, slanted, or a link to somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
struct Run {
    bold: bool,
    slanted: bool,
    link: Option<String>,
    text: String,
}

/// One line of a document: a paragraph, or a row of a table with its cells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub form: Form,
    cells: Vec<Vec<Run>>,
}

impl Line {
    /// Its words alone; a row's cells with tabs between them.
    pub fn words(&self) -> String {
        let cell = |runs: &Vec<Run>| -> String {
            let all: String = runs.iter().map(|r| r.text.as_str()).collect();
            match self.form {
                Form::Row { .. } => all.trim().replace('\t', " "),
                _ => all,
            }
        };
        self.cells.iter().map(cell).collect::<Vec<_>>().join("\t")
    }

    /// As Markdown: what [`crate::word`] makes a document from.
    pub fn markdown(&self) -> String {
        // A heading and a table's first row are bold by what they are.
        let looks = !matches!(self.form, Form::Heading(_) | Form::Row { first: true });
        let cell = |runs: &Vec<Run>| {
            let mut out = String::new();
            for run in runs {
                run.markdown(looks, &mut out);
            }
            out
        };
        match self.form {
            Form::Text => cell(&self.cells[0]),
            Form::Heading(level) => {
                let text = cell(&self.cells[0]).replace('\n', " ");
                format!("{} {}", "#".repeat(level.clamp(1, 6).into()), text.trim())
            }
            Form::Item(deep, number) => {
                let mark = number.map_or("-".into(), |n| format!("{n}."));
                let text = cell(&self.cells[0]);
                format!("{}{mark} {}", "   ".repeat(deep.into()), text.trim())
            }
            Form::Row { first } => {
                let tidy = |c| cell(c).trim().replace('|', "\\|").replace('\n', " / ");
                let row: Vec<String> = self.cells.iter().map(tidy).collect();
                let mut out = format!("| {} |", row.join(" | "));
                if first {
                    out.push_str(&format!("\n|{}", " --- |".repeat(row.len())));
                }
                out
            }
        }
    }
}

impl Run {
    fn markdown(&self, looks: bool, out: &mut String) {
        // The marks stand at the words, not at the spaces around them.
        let words = self.text.trim();
        if words.is_empty() {
            return out.push_str(&self.text);
        }
        let at = self.text.find(words).unwrap_or(0);
        out.push_str(&self.text[..at]);
        let mark = match (looks, self.bold, self.slanted) {
            (true, true, true) => "***",
            (true, true, false) => "**",
            (true, false, true) => "*",
            _ => "",
        };
        out.push_str(mark);
        match &self.link {
            Some(to) => out.push_str(&format!("[{words}]({to})")),
            None => out.push_str(words),
        }
        out.push_str(mark);
        out.push_str(&self.text[at + words.len()..]);
    }
}

/// What is known of a document beside its text.
#[derive(Debug, Default, PartialEq)]
pub struct Beside {
    /// Its paper, such as `A4, upright`.
    pub paper: String,
    pub pictures: usize,
    /// Its headers, footers, notes and comments, those there are.
    pub more: Vec<(&'static str, Vec<Line>)>,
}

/// Reads the document: each line goes to `take`, until that wants no more or `most` bytes of text were read. Beside it,
/// whether all of it was read.
pub fn read(
    bytes: &[u8],
    most: usize,
    take: &mut dyn FnMut(Line) -> bool,
) -> Result<(Beside, bool), Unread> {
    let package = Package::open(bytes)?;
    let text = package.part("word/document.xml")?;
    let lists = Lists::of(&package);
    let read = |part: &str, text: &str, most: usize, take: &mut dyn FnMut(Line) -> bool| {
        let mut reader = Reader::new(&lists, links(&package, part), most);
        let all = reader.read(text, take)?;
        Ok((reader.paper, reader.pictures, all))
    };
    let (paper, pictures, all) = read("document", &text, most, take)?;
    drop(text);
    let mut more = Vec::new();
    // Only when the whole of it was wanted: beside a text's first part they would be read for nothing.
    if all {
        for (title, part) in [
            ("Headers", "header"),
            ("Footers", "footer"),
            ("Footnotes", "footnotes"),
            ("Endnotes", "endnotes"),
            ("Comments", "comments"),
        ] {
            let mut lines: Vec<Line> = Vec::new();
            for name in parts(&package, part) {
                let Ok(text) = package.part(&format!("word/{name}.xml")) else {
                    continue;
                };
                // The same header stands on the first page and on the others.
                let mut take = |line: Line| {
                    if !lines.contains(&line) {
                        lines.push(line);
                    }
                    lines.len() < 1000
                };
                let _ = read(name, &text, BESIDE, &mut take)?;
            }
            if !lines.is_empty() {
                more.push((title, lines));
            }
        }
    }
    let beside = Beside {
        paper,
        pictures,
        more,
    };
    Ok((beside, all))
}

/// The document's parts of a kind: `header` is `header1`, `header2` and so on.
fn parts<'a>(package: &Package<'a>, kind: &str) -> Vec<&'a str> {
    let named = |name: &'a str| {
        let name = name.strip_prefix("word/")?.strip_suffix(".xml")?;
        let rest = name.strip_prefix(kind)?;
        rest.bytes().all(|b| b.is_ascii_digit()).then_some(name)
    };
    package.names().filter_map(named).take(EDGES).collect()
}

/// Where the links of a part lead, by their ids: only those to the web or a mail address.
fn links(package: &Package, part: &str) -> HashMap<String, String> {
    let Ok(rels) = package.part(&format!("word/_rels/{part}.xml.rels")) else {
        return HashMap::new();
    };
    let link = |t| match t {
        Piece::Open("Relationship", a, _) if attr(a, "Type")?.ends_with("/hyperlink") => {
            let to = attr(a, "Target")?;
            let known = ["https://", "http://", "mailto:"];
            let plain = to.len() < 2000 && !to.contains([' ', '(', ')', '\n']);
            (plain && known.iter().any(|k| to.starts_with(k))).then_some((attr(a, "Id")?, to))
        }
        _ => None,
    };
    Pieces::new(&rels).filter_map(link).take(KNOWN).collect()
}

/// What the document's named styles and lists say of a paragraph.
#[derive(Default)]
struct Lists {
    styles: HashMap<String, Style>,
    /// A list's own number, and the design it follows.
    follows: HashMap<String, String>,
    /// The depths of a design that are numbered, not marked with a dot.
    numbered: HashMap<(String, u8), bool>,
}

#[derive(Default)]
struct Style {
    based: Option<String>,
    heading: Option<u8>,
    list: Option<String>,
    deep: Option<u8>,
}

impl Lists {
    fn of(package: &Package) -> Lists {
        let mut out = Lists::default();
        if let Ok(xml) = package.part("word/styles.xml") {
            out.read_styles(&xml);
        }
        if let Ok(xml) = package.part("word/numbering.xml") {
            out.read_lists(&xml);
        }
        out
    }

    fn read_styles(&mut self, xml: &str) {
        let mut at: Option<(String, Style)> = None;
        for t in Pieces::new(xml) {
            match (t, &mut at) {
                (Piece::Open("w:style", a, false), _) => {
                    at = attr(a, "w:styleId").map(|id| (id, Style::default()));
                }
                (Piece::Open("w:name", a, _), Some((_, s))) => {
                    // The names of Word's own styles are English in every language's file.
                    let name = attr(a, "w:val").unwrap_or_default().to_ascii_lowercase();
                    s.heading = match name.strip_prefix("heading ") {
                        Some(n) => n.parse().ok().filter(|n| (1..=9).contains(n)),
                        None => (name == "title").then_some(0),
                    };
                }
                (Piece::Open("w:basedOn", a, _), Some((_, s))) => s.based = attr(a, "w:val"),
                (Piece::Open("w:numId", a, _), Some((_, s))) => s.list = attr(a, "w:val"),
                (Piece::Open("w:ilvl", a, _), Some((_, s))) => s.deep = deep(a),
                (Piece::Close("w:style"), _) if self.styles.len() < KNOWN => {
                    self.styles.extend(at.take());
                }
                _ => {}
            }
        }
    }

    fn read_lists(&mut self, xml: &str) {
        let (mut design, mut list, mut level) = (String::new(), String::new(), 0);
        for t in Pieces::new(xml) {
            if self.numbered.len() + self.follows.len() > KNOWN {
                break;
            }
            let Piece::Open(name, a, _) = t else { continue };
            match name {
                "w:abstractNum" => design = attr(a, "w:abstractNumId").unwrap_or_default(),
                "w:lvl" => level = deep(a).unwrap_or(0),
                "w:numFmt" => {
                    let dot = matches!(attr(a, "w:val").as_deref(), Some("bullet" | "none"));
                    self.numbered.insert((design.clone(), level), !dot);
                }
                "w:num" => list = attr(a, "w:numId").unwrap_or_default(),
                "w:abstractNumId" => {
                    let design = attr(a, "w:val").unwrap_or_default();
                    self.follows.insert(list.clone(), design);
                }
                _ => {}
            }
        }
    }

    /// What `says` finds in a style or the ones it is based on.
    fn style<T>(&self, id: &str, says: impl Fn(&Style) -> Option<T>) -> Option<T> {
        let mut at = self.styles.get(id);
        for _ in 0..10 {
            let style = at?;
            if let Some(found) = says(style) {
                return Some(found);
            }
            at = self.styles.get(style.based.as_ref()?);
        }
        None
    }
}

/// How deep a list's item stands (`w:ilvl`), nine at most.
fn deep(attrs: &str) -> Option<u8> {
    let n: u8 = attr(attrs, "w:val")
        .or_else(|| attr(attrs, "w:ilvl"))?
        .parse()
        .ok()?;
    Some(n.min(8))
}

#[derive(Default)]
struct Paragraph {
    style: String,
    outline: Option<u8>,
    list: Option<String>,
    deep: Option<u8>,
    runs: Vec<Run>,
}

#[derive(Default)]
struct Table {
    begun: bool,
    row: Vec<Vec<Run>>,
    cell: Vec<Run>,
    /// How many columns the cell stands over.
    over: usize,
}

struct Reader<'a> {
    lists: &'a Lists,
    links: HashMap<String, String>,
    room: Room,
    paragraphs: Vec<Paragraph>,
    tables: Vec<Table>,
    /// The number each list has come to, at each depth.
    counted: HashMap<(String, u8), u32>,
    /// How the text looks now: a run's bold and slant, a link's address.
    now: Run,
    in_run: bool,
    /// Who wrote the comment that begins.
    by: Option<String>,
    paper: String,
    pictures: usize,
}

/// Text that stands a second time, or no longer: the same drawing for older programs, what was taken out or moved away
/// with changes tracked, and how something looked before.
const PASSED_OVER: [&str; 5] = [
    "mc:Fallback",
    "w:del",
    "w:moveFrom",
    "w:rPrChange",
    "w:pPrChange",
];

impl<'a> Reader<'a> {
    fn new(lists: &'a Lists, links: HashMap<String, String>, most: usize) -> Self {
        Reader {
            lists,
            links,
            room: Room(most),
            paragraphs: Vec::new(),
            tables: Vec::new(),
            counted: HashMap::new(),
            now: Run::default(),
            in_run: false,
            by: None,
            paper: String::new(),
            pictures: 0,
        }
    }

    /// Whether all of the text was read.
    fn read(&mut self, xml: &str, take: &mut dyn FnMut(Line) -> bool) -> Result<bool, Unread> {
        let mut over: Option<(&str, usize)> = None;
        let mut in_text = false;
        for t in Pieces::new(xml) {
            if let Some((name, deep)) = &mut over {
                match t {
                    Piece::Open(n, _, false) if n == *name => *deep += 1,
                    Piece::Close(n) if n == *name => *deep -= 1,
                    _ => {}
                }
                if *deep == 0 {
                    over = None;
                }
                continue;
            }
            match t {
                Piece::Open(name, _, false) if PASSED_OVER.contains(&name) => {
                    over = Some((name, 1));
                }
                Piece::Open("w:t", _, empty) => in_text = !empty,
                Piece::Close("w:t") => in_text = false,
                Piece::Text(s) if in_text => {
                    if !self.text(&unescape(s)) {
                        // What stands so far is still a line.
                        self.paragraphs
                            .drain(..self.paragraphs.len().saturating_sub(1));
                        self.tables.clear();
                        if let Some(line) = self.end_paragraph() {
                            take(line);
                        }
                        return Ok(false);
                    }
                }
                Piece::Text(_) => {}
                Piece::Open(name, a, empty) => self.open(name, a, empty)?,
                Piece::Close(name) => {
                    if let Some(line) = self.close(name) {
                        if !take(line) {
                            return Ok(false);
                        }
                    }
                }
            }
        }
        // A file cut in the middle of a paragraph.
        self.tables.clear();
        while !self.paragraphs.is_empty() {
            if let Some(line) = self.end_paragraph() {
                if !take(line) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// More text of the paragraph; false when no more is read.
    fn text(&mut self, text: &str) -> bool {
        if self.paragraphs.is_empty() {
            self.paragraphs.push(Paragraph::default());
        }
        let Some(p) = self.paragraphs.last_mut() else {
            return true;
        };
        let same = |r: &Run| {
            (r.bold, r.slanted, &r.link) == (self.now.bold, self.now.slanted, &self.now.link)
        };
        if !p.runs.last().is_some_and(same) {
            // Each piece costs room of its own: a file of tiny ones with long addresses is no way around the limit.
            let cost = 64 + self.now.link.as_ref().map_or(0, String::len);
            self.room.0 = self.room.0.saturating_sub(cost);
            p.runs.push(Run {
                text: String::new(),
                ..self.now.clone()
            });
        }
        match p.runs.last_mut() {
            Some(run) => self.room.add(&mut run.text, text),
            None => true,
        }
    }

    fn open(&mut self, name: &str, a: &str, empty: bool) -> Result<(), Unread> {
        let val = || attr(a, "w:val");
        match name {
            "w:p" if !empty => {
                if self.paragraphs.len() >= DEEPEST {
                    return Err(Unread::Damaged);
                }
                self.paragraphs.push(Paragraph::default());
            }
            "w:tbl" if !empty => {
                if self.tables.len() >= DEEPEST {
                    return Err(Unread::Damaged);
                }
                self.tables.push(Table::default());
            }
            "w:r" => {
                self.in_run = !empty;
                (self.now.bold, self.now.slanted) = (false, false);
            }
            "w:b" if self.in_run => self.now.bold = on(a, "w:val"),
            "w:i" if self.in_run => self.now.slanted = on(a, "w:val"),
            "w:hyperlink" if !empty => {
                self.now.link = attr(a, "r:id").and_then(|id| self.links.get(&id).cloned());
            }
            "w:tab" if self.in_run => drop(self.text("\t")),
            "w:br" | "w:cr" if self.in_run => drop(self.text("\n")),
            "w:noBreakHyphen" if self.in_run => drop(self.text("-")),
            "w:drawing" | "w:pict" => self.pictures += usize::from(!empty),
            "w:pgSz" => self.paper = paper(a),
            "w:comment" => self.by = attr(a, "w:author"),
            "w:tr" => {
                if let Some(t) = self.tables.last_mut() {
                    t.row.clear();
                }
            }
            "w:tc" => {
                if let Some(t) = self.tables.last_mut() {
                    t.cell.clear();
                    t.over = 1;
                }
            }
            "w:gridSpan" => {
                if let Some(t) = self.tables.last_mut() {
                    t.over = val().and_then(|n| n.parse().ok()).unwrap_or(1).min(CELLS);
                }
            }
            _ if !self.in_run => {
                let Some(p) = self.paragraphs.last_mut() else {
                    return Ok(());
                };
                match name {
                    "w:pStyle" => p.style = val().unwrap_or_default(),
                    "w:outlineLvl" => p.outline = val().and_then(|n| n.parse().ok()),
                    "w:numId" => p.list = val(),
                    "w:ilvl" => p.deep = deep(a),
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, name: &str) -> Option<Line> {
        match name {
            "w:r" => self.in_run = false,
            "w:hyperlink" => self.now.link = None,
            "w:p" => return self.end_paragraph(),
            "w:tc" => {
                let t = self.tables.last_mut()?;
                let cell = std::mem::take(&mut t.cell);
                if t.row.len() < CELLS {
                    t.row.push(cell);
                    let to = (t.row.len() + t.over.saturating_sub(1)).min(CELLS);
                    t.row.resize(to, Vec::new());
                }
            }
            "w:tr" => {
                let t = self.tables.last_mut()?;
                let row = std::mem::take(&mut t.row);
                let line = Line {
                    form: Form::Row { first: !t.begun },
                    cells: row,
                };
                if line.words().trim().is_empty() {
                    return None;
                }
                t.begun = true;
                // A table in a table's cell: its rows are lines of that cell.
                let n = self.tables.len();
                if n < 2 {
                    return Some(line);
                }
                let text = line.words().replace('\t', ", ");
                let run = Run {
                    text,
                    ..Run::default()
                };
                self.tables[n - 2].add(vec![run]);
            }
            "w:tbl" => drop(self.tables.pop()),
            _ => {}
        }
        None
    }

    fn end_paragraph(&mut self) -> Option<Line> {
        let mut p = self.paragraphs.pop()?;
        if p.runs.iter().all(|r| r.text.trim().is_empty()) {
            return None;
        }
        if let Some(by) = self.by.take().filter(|by| !by.is_empty()) {
            let run = Run {
                text: format!("{}: ", super::clip(&by, 200)),
                ..Run::default()
            };
            p.runs.insert(0, run);
        }
        if let Some(t) = self.tables.last_mut() {
            t.add(p.runs);
            return None;
        }
        Some(Line {
            form: self.form(&p),
            cells: vec![p.runs],
        })
    }

    fn form(&mut self, p: &Paragraph) -> Form {
        let heading = p
            .outline
            .filter(|n| *n < 9)
            .map(|n| n + 1)
            .or_else(|| self.lists.style(&p.style, |s| s.heading));
        if let Some(level) = heading {
            return Form::Heading(level);
        }
        let list = p.list.clone();
        let list = list.or_else(|| self.lists.style(&p.style, |s| s.list.clone()));
        // Number 0 takes a paragraph out of its style's list.
        let Some(list) = list.filter(|l| l != "0") else {
            return Form::Text;
        };
        let deep = p.deep.or_else(|| self.lists.style(&p.style, |s| s.deep));
        let deep = deep.unwrap_or(0);
        let design = self.lists.follows.get(&list);
        let numbered = design.and_then(|d| self.lists.numbered.get(&(d.clone(), deep)));
        if !numbered.copied().unwrap_or(false) {
            return Form::Item(deep, None);
        }
        // An item further out begins the lists in it anew.
        for below in deep + 1..9 {
            self.counted.remove(&(list.clone(), below));
        }
        let n = self.counted.entry((list, deep)).or_insert(0);
        *n += 1;
        Form::Item(deep, Some(*n))
    }
}

impl Table {
    /// One more paragraph of the cell.
    fn add(&mut self, runs: Vec<Run>) {
        if let Some(last) = self.cell.last_mut() {
            last.text.push('\n');
        }
        self.cell.extend(runs);
    }
}

/// The paper a document is set for, as a person names it.
fn paper(attrs: &str) -> String {
    let side = |name| attr(attrs, name).and_then(|n| n.parse::<u32>().ok());
    let (Some(wide), Some(high)) = (side("w:w"), side("w:h")) else {
        return String::new();
    };
    let (short, long) = (wide.min(high), wide.max(high));
    let known = [
        ("A3", 16838, 23811),
        ("A4", 11906, 16838),
        ("A5", 8391, 11906),
        ("Letter", 12240, 15840),
        ("Legal", 12240, 20160),
    ];
    let is = |(_, s, l): &&(&str, u32, u32)| short.abs_diff(*s) < 40 && long.abs_diff(*l) < 40;
    // A twentieth of a point is 1/1440 inch.
    let mm = |n: u32| (f64::from(n) * 25.4 / 1440.0).round();
    let name = match known.iter().find(is) {
        Some((name, ..)) => (*name).to_string(),
        None => format!("{} by {} mm", mm(short), mm(long)),
    };
    let stands = if wide > high { "sideways" } else { "upright" };
    format!("{name}, {stands}")
}
