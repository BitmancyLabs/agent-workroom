//! `make_word_file` and `make_excel_file`, on Workroom's own server, for every agent: the agent gives its text or its
//! rows, Workroom makes the file (the `office` package) and puts it into the agent's work copy. Without them an agent
//! writes a program to make such a file, which the person is asked to allow as a command they cannot judge, and which
//! needs packages the sandbox does not have.
//!
//! - It is a change of a file like one with Claude Code's own `Write`, and is decided as that ([`Engine::allowed`]): the
//!   same rule, the same card with the path and what goes into the file, refused where nothing may be changed.
//! - The work copy is the agent's, who can put a link anywhere in it at any time: each folder on the way is opened from
//!   the one before with no link followed ([`fence::sys`]), and the file appears whole, under a name of its own first.
//! - A file is replaced only when it was made here and no other program saved it since ([`::office::made_here`]): the
//!   text of a document says nothing of what a person did to its looks, so theirs is never made anew.

use super::allowed::{Called, Wish};
use super::gate::Looked;
use super::*;
use ::office::{excel, word};
use fence::sys;
use std::ffi::OsStr;
use std::os::fd::OwnedFd;

pub(super) const INSTRUCTIONS: &str =
    "make_word_file and make_excel_file make a Word document or an Excel workbook \
in your work copy from text or rows you give: use them instead of writing a program for it.";

const WORD: &str = "make_word_file";
/// How many of a workbook's results the agent is told.
const MOST_RESULTS: usize = 60;

/// How much of the card the names of sheets and the looks of columns may take, in bytes: it shows 6000 in all.
const MOST_IN_ALL: usize = 4000;

/// The tools, as `tools/list` gives them.
pub(super) fn tools() -> Vec<Value> {
    let path = |example: &str| json!({"type": "string", "description": format!("where it goes in your work copy, such as {example:?}; its folder is made when it is not there")});
    vec![
        json!({
            "name": WORD,
            "description": "Make a Word document (.docx) in your work copy from Markdown: headings, bold and italic, lists, tables (<br> starts a new line in a cell), links, quotes. Give the whole text; no program and no package is needed. One call takes about 250 KB. To change one you made here, make it again under the same path. One the person made or saved is not replaced: give yours a new name.",
            "inputSchema": {"type": "object", "properties": {
                "path": path("Launch plan.docx"),
                "text": {"type": "string", "description": "the document's text, in Markdown"},
                "page": {"type": "string", "enum": ["a4", "letter"], "description": "the paper (a4 when not given; letter for readers in the US and Canada)"},
            }, "required": ["path", "text"], "additionalProperties": false},
        }),
        json!({
            "name": "make_excel_file",
            "description": "Make an Excel workbook (.xlsx) in your work copy from rows of cells; no program and no package is needed. A cell is a number, text, true or false, null for an empty one, a date as \"2026-12-24\", a percentage as \"12.5%\", or a formula as \"=SUM(B2:B9)\" or \"='Price list'!C4*2\". Use formulas for what is worked out from other cells. Give amounts as plain numbers and say how a column is shown with formats. You are told what the formulas come to: check it. The first row is the heading, bold and always in sight. To change one you made here, make it again under the same path, with all its sheets. One call takes about 250 KB. One the person made or saved is not replaced: give yours a new name.",
            "inputSchema": {"type": "object", "properties": {
                "path": path("Budget.xlsx"),
                "sheets": {"type": "array", "minItems": 1, "maxItems": excel::MOST_SHEETS, "items": {"type": "object", "properties": {
                    "name": {"type": "string", "description": "the sheet's name, at most 31 characters"},
                    "rows": {"type": "array", "items": {"type": "array", "items": {"type": ["string", "number", "boolean", "null"]}}, "description": "the rows from the top, each a list of its cells from column A on"},
                    "formats": {"type": "object", "additionalProperties": {"type": "string"}, "description": "how a column's numbers are shown, by its letter, as Excel writes it, with words in quotes: {\"B\": \"#,##0.00 \\\"€\\\"\", \"C\": \"0.0%\"}"},
                    "header": {"type": "boolean", "description": "false when the first row is no heading"},
                }, "required": ["name", "rows"], "additionalProperties": false}},
            }, "required": ["path", "sheets"], "additionalProperties": false},
        }),
    ]
}

/// A file made: its bytes, what the person is shown of it, and what the agent is told besides that it is there.
struct File {
    kind: &'static str,
    bytes: Vec<u8>,
    shown: String,
    more: String,
}

fn word_file(args: &Value) -> Result<File, String> {
    let text = args["text"]
        .as_str()
        .ok_or("text: the document's text, in Markdown")?;
    let page = match args["page"].as_str().unwrap_or("a4") {
        p if p.eq_ignore_ascii_case("letter") => word::Page::Letter,
        p if p.eq_ignore_ascii_case("a4") => word::Page::A4,
        _ => return Err("page: a4 or letter".into()),
    };
    Ok(File {
        kind: "Word document",
        bytes: word::document(text, page).map_err(|e| format!("text: {e}"))?,
        shown: text.into(),
        more: String::new(),
    })
}

fn excel_file(args: &Value) -> Result<File, String> {
    // Some models give a list as the text of one.
    let parsed = args["sheets"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    let sheets = parsed
        .as_ref()
        .unwrap_or(&args["sheets"])
        .as_array()
        .ok_or("sheets: a list of sheets, each with a name and rows")?;
    let sheets: Vec<excel::Sheet> = sheets.iter().map(sheet).collect::<Result<_, _>>()?;
    let made = excel::workbook(&sheets)?;
    let mut more = String::new();
    if !made.results.is_empty() {
        let said: Vec<String> = made
            .results
            .iter()
            .take(MOST_RESULTS)
            .map(|(at, got)| format!("{at} = {}", clip(got, 80)))
            .collect();
        let left = made.results.len() - said.len();
        more = format!("\nIts formulas come to: {}", said.join("; "));
        if left > 0 {
            more.push_str(&format!("; and {left} more"));
        }
    }
    if !made.remarks.is_empty() {
        more.push_str(&format!(
            "\nLook at these again:\n- {}",
            made.remarks.join("\n- ")
        ));
    }
    Ok(File {
        kind: "Excel workbook",
        bytes: made.bytes,
        shown: shown(&sheets)?,
        more,
    })
}

fn sheet(said: &Value) -> Result<excel::Sheet, String> {
    let name = said["name"].as_str().ok_or("sheets: each has a name")?;
    let rows = said["rows"]
        .as_array()
        .ok_or_else(|| format!("{name}: rows is a list of rows, each a list of cells"))?;
    let mut sheet = excel::Sheet {
        name: name.into(),
        header: said["header"] != false,
        ..excel::Sheet::default()
    };
    for (n, row) in rows.iter().enumerate() {
        let cells = row
            .as_array()
            .ok_or_else(|| format!("{name}, row {}: a list of cells", n + 1))?;
        let cells: Result<_, _> = cells.iter().map(cell).collect();
        sheet
            .rows
            .push(cells.map_err(|e| format!("{name}, row {}: {e}", n + 1))?);
    }
    for (column, format) in said["formats"].as_object().into_iter().flatten() {
        let at = excel::column_of(column)
            .ok_or_else(|| format!("{name}: formats goes by a column's letter, not {column:?}"))?;
        let format = format
            .as_str()
            .ok_or_else(|| format!("{name}, column {column}: a number format is text"))?;
        sheet.formats.insert(at, format.into());
    }
    Ok(sheet)
}

fn cell(said: &Value) -> Result<excel::Cell, String> {
    use excel::Cell;
    match said {
        Value::Null => Ok(Cell::Empty),
        Value::Bool(b) => Ok(Cell::Yes(*b)),
        // Excel keeps 15 digits of a number: a longer one names something (an order, an account) and stays as it is.
        Value::Number(n) if n.to_string().trim_start_matches('-').len() > 15 && !n.is_f64() => {
            Ok(Cell::Words(n.to_string()))
        }
        Value::Number(n) => Ok(Cell::Number(n.as_f64().unwrap_or(f64::NAN))),
        // As in Excel itself, a ' in front keeps as text what would be something else.
        Value::String(s) => Ok(match s.strip_prefix('\'') {
            Some(text) if !matches!(Cell::typed(text), Cell::Words(_)) => Cell::Words(text.into()),
            _ => Cell::typed(s),
        }),
        _ => Err("a cell is a number, text, true, false or null".into()),
    }
}

/// What a workbook holds as the person reads it on the card: each sheet's rows, formulas as they were written.
fn shown(sheets: &[excel::Sheet]) -> Result<String, String> {
    Ok(format!("{}\n{}", in_all(sheets)?, all_rows(sheets)))
}

/// Each sheet's name, how long it is and how its columns are shown. The card cuts a long workbook, so this comes first,
/// and is never so long that it would be cut itself.
fn in_all(sheets: &[excel::Sheet]) -> Result<String, String> {
    let mut out = String::new();
    for sheet in sheets {
        let rows = sheet.rows.len();
        let s = if rows == 1 { "" } else { "s" };
        out.push_str(&format!("Sheet {}: {rows} row{s}", sheet.name));
        // Columns shown alike stand together.
        let mut formats: Vec<(&String, Vec<String>)> = Vec::new();
        for (column, format) in &sheet.formats {
            let column = excel::letters(*column);
            match formats.iter_mut().find(|(f, _)| *f == format) {
                Some((_, columns)) => columns.push(column),
                None => formats.push((format, vec![column])),
            }
        }
        for (format, columns) in formats {
            out.push_str(&format!("; {} shown as {format}", columns.join(", ")));
        }
        out.push('\n');
    }
    match out.len() > MOST_IN_ALL {
        true => Err(
            "the sheets' names and number formats are too many to show to the person: use fewer"
                .into(),
        ),
        false => Ok(out),
    }
}

fn all_rows(sheets: &[excel::Sheet]) -> String {
    use excel::Cell;
    let mut out = String::new();
    for (n, sheet) in sheets.iter().enumerate() {
        out.push_str(if n > 0 { "\n" } else { "" });
        if sheets.len() > 1 {
            out.push_str(&format!("Sheet: {}\n", sheet.name));
        }
        for row in &sheet.rows {
            let cells: Vec<String> = row
                .iter()
                .map(|cell| match cell {
                    Cell::Empty => String::new(),
                    Cell::Number(n) => excel::number(*n),
                    Cell::Percent(n) => format!("{}%", excel::number(n * 100.0)),
                    Cell::Date(day) => excel::date(*day),
                    Cell::Yes(b) => b.to_string(),
                    Cell::Words(w) => w.clone(),
                    Cell::Formula(f) => format!("={f}"),
                })
                .collect();
            out.push_str(cells.join(" | ").trim_end_matches([' ', '|']));
            out.push('\n');
        }
    }
    out
}

/// The folders and the name of `asked` in the work copy, which ends in `ending` (added when it has none). The work copy
/// may go by more than one path, `roots`.
fn place(roots: [&Path; 2], asked: &str, ending: &str) -> Result<Vec<String>, String> {
    let asked = asked.trim();
    let inside = match Path::new(asked).is_absolute() {
        true => roots
            .iter()
            .find_map(|root| Path::new(asked).strip_prefix(root).ok())
            .ok_or_else(|| format!("path: {asked:?} is not in your work copy"))?,
        false => Path::new(asked),
    };
    let mut parts = Vec::new();
    for part in inside.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(name) => {
                let name = name.to_string_lossy();
                if name.starts_with('.') || name.len() > 200 || name.contains(char::is_control) {
                    return Err(format!("path: {name:?} cannot be part of it"));
                }
                parts.push(name.into_owned());
            }
            _ => return Err(format!("path: {asked:?} is not in your work copy")),
        }
    }
    let name = parts.last_mut().ok_or("path: the file's name")?;
    if !name.to_ascii_lowercase().ends_with(ending) {
        if Path::new(name.as_str()).extension().is_some_and(|e| {
            ["doc", "docx", "xls", "xlsx", "csv", "pdf", "md", "txt"]
                .contains(&&*e.to_string_lossy())
        }) {
            return Err(format!("path: the file's name ends in {ending}"));
        }
        name.push_str(ending);
    }
    Ok(parts)
}

/// Why a file is not put where it was asked for.
enum Not {
    Theirs,
    Failed(String),
}

impl From<std::io::Error> for Not {
    fn from(e: std::io::Error) -> Not {
        Not::Failed(e.to_string())
    }
}

/// The folder the file goes into, opened with no link followed from the top of the work copy on; made where it is not
/// there and `make` says so, none otherwise.
fn folder(root: &Path, folders: &[String], make: bool) -> Result<Option<OwnedFd>, Not> {
    let mut at = sys::open_dir_readable(root)?;
    for name in folders {
        let name = OsStr::new(name);
        if sys::meta_at(&at, name)?.is_none() {
            if !make {
                return Ok(None);
            }
            match sys::mkdir_at(&at, name, 0o755) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
        }
        let pin = sys::pin_at(&at, name)?;
        if sys::meta_of(&pin)?.kind != sys::Kind::Dir {
            return Err(Not::Failed(format!("{name:?} is not a folder")));
        }
        at = sys::open_pinned_dir(&pin)?;
    }
    Ok(Some(at))
}

/// Whether a file is there that may be replaced; an error when one is there that may not.
fn replaces(dir: &OwnedFd, name: &str) -> Result<bool, Not> {
    use std::io::Read;
    let name = OsStr::new(name);
    match sys::meta_at(dir, name)? {
        None => return Ok(false),
        Some(m) if m.kind != sys::Kind::File => return Err(Not::Theirs),
        Some(_) => {}
    }
    let pin = sys::pin_at(dir, name)?;
    if sys::meta_of(&pin)?.kind != sys::Kind::File {
        return Err(Not::Theirs);
    }
    let mut start = Vec::new();
    sys::open_pinned_file(&pin)?
        .take(::office::LOOKED_AT as u64)
        .read_to_end(&mut start)?;
    match ::office::made_here(&start) {
        true => Ok(true),
        false => Err(Not::Theirs),
    }
}

/// Put the file into the work copy, whole or not at all. Whether it replaced one made here before.
fn put(root: &Path, parts: &[String], bytes: &[u8]) -> Result<bool, Not> {
    use std::io::Write;
    let (name, folders) = parts.split_last().ok_or(Not::Failed("no name".into()))?;
    let dir = folder(root, folders, true)?.ok_or(Not::Failed("no folder".into()))?;
    let replaced = replaces(&dir, name)?;
    let mark = crate::password::random_hex::<8>().map_err(Not::Failed)?;
    let first = format!(".{mark}.tmp");
    let (first, name) = (OsStr::new(&first), OsStr::new(name));
    let done = (|| {
        sys::create_at(&dir, first, 0o644)?.write_all(bytes)?;
        if replaced {
            sys::rename_at(&dir, first, &dir, name)
        } else {
            sys::rename_new_at(&dir, first, &dir, name)
        }
    })();
    if let Err(e) = done {
        let _ = sys::unlink_at(&dir, first);
        // Something came to be there since it was looked at.
        return Err(match e.kind() {
            std::io::ErrorKind::AlreadyExists => Not::Theirs,
            _ => e.into(),
        });
    }
    Ok(replaced)
}

impl Engine {
    /// `make_word_file` or `make_excel_file`: made, allowed by a rule or the person, and put into the work copy.
    pub(super) fn office_call(&self, called: &Called, name: &str, args: &Value) -> R<String> {
        let (file, ending) = match name {
            WORD => (word_file(args), ".docx"),
            _ => (excel_file(args), ".xlsx"),
        };
        let file = file.map_err(|e| no(400, e))?;
        let live = lock(&self.live).get(&called.sid).cloned();
        let named = live.map(|live| lock(&live.fence).work_copy().to_path_buf());
        let named = named.ok_or_else(|| no(409, "no turn of yours is running"))?;
        let root = std::fs::canonicalize(&named)
            .map_err(|e| no(409, format!("your work copy could not be opened: {e}")))?;
        let asked = args["path"].as_str().unwrap_or("");
        let parts = place([&named, &root], asked, ending).map_err(|e| no(400, e))?;
        let path = parts.join("/");
        let refused = |why: Not| {
            match why {
            Not::Theirs => no(
                409,
                format!(
                    "Nothing was saved: {path} is there already and was not made with this tool, or was saved by \
                     another program since, so making it anew could lose what is in it. Give yours another name."
                ),
            ),
            Not::Failed(why) => no(500, format!("Nothing was saved: {path}: {why}")),
        }
        };
        // What cannot be done is not asked of the person.
        let (last, folders) = parts.split_last().unwrap_or((&path, &[]));
        if let Some(dir) = folder(&root, folders, false).map_err(refused)? {
            replaces(&dir, last).map_err(refused)?;
        }
        self.allowed(
            called,
            Wish {
                tool: "Write".into(),
                what: clip(&path, 500),
                input: json!({"file_path": path, "content": file.shown}),
                names: Looked::Paths {
                    paths: vec![path.clone()],
                    title: String::new(),
                },
                description: format!("Workroom makes the {} from what is below.", file.kind),
                edit: true,
                undone: "Nothing was saved",
            },
        )?;
        let replaced = put(&root, &parts, &file.bytes).map_err(refused)?;
        let how = if replaced { "Made anew" } else { "Made" };
        Ok(format!(
            "{how}: {path}, a {} ({} bytes), in your work copy.{}",
            file.kind,
            file.bytes.len(),
            file.more
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(args: Value) -> File {
        excel_file(&args).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn a_workbook_is_read_as_it_was_asked_for() {
        let sheets = json!([{"name": "Costs", "formats": {"b": "0.00"}, "rows": [
            ["Item", "Cost", "Day"], ["Wax", 12.5, "2026-12-24"], ["'2026-12-24", null, true], ["Total", "=SUM(B2:B3)", "12.5%"],
            [1234567890123456789_i64, "'tis", "'=x"],
        ]}]);
        let of = file(json!({"sheets": sheets}));
        assert_eq!(
            of.shown,
            "Sheet Costs: 5 rows; B shown as 0.00\n\nItem | Cost | Day\nWax | 12.5 | 2026-12-24\n2026-12-24 |  | true\nTotal | =SUM(B2:B3) | 12.5%\n\
             1234567890123456789 | 'tis | =x\n"
        );
        assert_eq!(of.more, "\nIts formulas come to: Costs!B4 = 12.5");
        assert_eq!(file(json!({"sheets": sheets.to_string()})).bytes, of.bytes);
        // What was made is read again by what reads the person's files.
        let read = office::text("a.xlsx", &of.bytes).unwrap();
        assert!(read.contains("Total\t12.5"), "{read}");
    }

    #[test]
    fn all_of_a_long_workbook_is_handed_to_the_card_and_its_sheets_are_named_first() {
        let rows: Vec<Value> = (0..2000)
            .map(|n| json!([format!("row {n} of many")]))
            .collect();
        let formats = json!({"B": "0.00", "D": "0.00", "C": "0\"0\""});
        let of = file(
            json!({"sheets": [{"name": "A", "rows": rows}, {"name": "B", "rows": [["last"]], "formats": formats}]}),
        );
        assert!(of.shown.starts_with(
            "Sheet A: 2000 rows\nSheet B: 1 row; B, D shown as 0.00; C shown as 0\"0\"\n\nSheet: A\n"
        ));
        assert!(of.shown.contains("row 1999 of many") && of.shown.ends_with("Sheet: B\nlast\n"));
        let long = |n: usize| (n, format!("0 \"{}\"", "x".repeat(n)));
        let formats: serde_json::Map<String, Value> = (1..70)
            .map(|n| (excel::letters(n), json!(long(n).1)))
            .collect();
        let many: Vec<Value> = ["A", "B"]
            .iter()
            .map(|name| json!({"name": name, "rows": [], "formats": formats}))
            .collect();
        let why = excel_file(&json!({"sheets": many})).err().expect("refused");
        assert!(why.contains("too many to show"), "{why}");
    }

    #[test]
    fn what_is_wrong_with_a_workbook_is_said_with_its_place() {
        for (sheets, said) in [
            (json!(null), "sheets: a list"),
            (json!([{"rows": []}]), "each has a name"),
            (json!([{"name": "A"}]), "A: rows is a list"),
            (json!([{"name": "A", "rows": ["x"]}]), "A, row 1: a list"),
            (
                json!([{"name": "A", "rows": [[["x"]]]}]),
                "A, row 1: a cell is",
            ),
            (
                json!([{"name": "A", "rows": [], "formats": {"1": "0"}}]),
                "a column's letter",
            ),
            (
                json!([{"name": "A", "rows": [], "formats": {"B": 2}}]),
                "A, column B",
            ),
        ] {
            let why = excel_file(&json!({"sheets": sheets}))
                .err()
                .expect("refused");
            assert!(why.contains(said), "{said}: {why}");
        }
        assert!(word_file(&json!({"text": "a", "page": "a5"})).is_err());
        assert!(word_file(&json!({"text": 1})).is_err());
    }

    #[test]
    fn a_file_goes_only_into_the_work_copy_and_not_among_hidden_ones() {
        let roots = [Path::new("/w/t1"), Path::new("/real/t1")];
        let at = |asked: &str| place(roots, asked, ".docx").map(|p| p.join("/"));
        for (asked, want) in [
            ("Plan.docx", "Plan.docx"),
            (" ./a/b/Plan.DOCX ", "a/b/Plan.DOCX"),
            ("Plan v1.2", "Plan v1.2.docx"),
            ("/w/t1/a/Plan", "a/Plan.docx"),
            ("/real/t1/Plan.docx", "Plan.docx"),
        ] {
            assert_eq!(at(asked).as_deref(), Ok(want), "{asked}");
        }
        for bad in [
            "",
            ".",
            "/",
            "../x.docx",
            "a/../../x.docx",
            "/etc/x.docx",
            "/w/t10/x.docx",
            ".git/x.docx",
            "a/.x.docx",
            "x.xlsx",
            "x.md",
            "a\nb.docx",
        ] {
            assert!(at(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_file_is_put_whole_replaces_only_one_made_here_and_follows_no_link() {
        let dir = testdir::TestDir::new("workroom-office", "put");
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let (work, out) = (root.join("work"), root.join("out"));
        std::fs::create_dir(&work).unwrap();
        std::fs::create_dir(&out).unwrap();
        let made = |text: &str| word_file(&json!({"text": text})).ok().unwrap().bytes;
        let put = |at: &str, bytes: &[u8]| {
            let parts: Vec<String> = at.split('/').map(String::from).collect();
            put(&work, &parts, bytes)
        };
        assert!(matches!(put("a/b/x.docx", &made("one")), Ok(false)));
        assert!(matches!(put("a/b/x.docx", &made("two")), Ok(true)));
        assert_eq!(std::fs::read(work.join("a/b/x.docx")).unwrap(), made("two"));
        assert_eq!(std::fs::read_dir(work.join("a/b")).unwrap().count(), 1);

        std::fs::write(work.join("theirs.docx"), "PK theirs").unwrap();
        assert!(matches!(put("theirs.docx", &made("x")), Err(Not::Theirs)));
        std::fs::create_dir(work.join("folder.docx")).unwrap();
        assert!(matches!(put("folder.docx", &made("x")), Err(Not::Theirs)));
        assert_eq!(
            std::fs::read(work.join("theirs.docx")).unwrap(),
            b"PK theirs"
        );

        std::os::unix::fs::symlink(&out, work.join("way")).unwrap();
        std::fs::write(out.join("y.docx"), made("out")).unwrap();
        std::os::unix::fs::symlink(out.join("y.docx"), work.join("y.docx")).unwrap();
        assert!(put("way/x.docx", &made("x")).is_err());
        assert!(matches!(put("y.docx", &made("x")), Err(Not::Theirs)));
        assert!(put("theirs.docx/x.docx", &made("x")).is_err());
        assert_eq!(std::fs::read(out.join("y.docx")).unwrap(), made("out"));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    }
}
