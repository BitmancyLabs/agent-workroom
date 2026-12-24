//! `read_office_file`, on Workroom's own server, for every agent: what a Word document or an Excel workbook says, as
//! text. An agent's own tools read text files only. Without this one it writes a program that unzips the file, which
//! the person is asked to allow as a command they cannot judge, for no more than looking at a file.
//!
//! - It reads what the agent's sandbox shows it and nothing else: its work copy, and the folders shared with it below
//!   [`shares::SHARE_ROOT`]. So it asks for nothing: any program of the agent's could read the same bytes. Each folder
//!   on the way is opened from the one before with no link followed ([`fence::sys`]), since the agent can put a link in
//!   its work copy at any time and Workroom sees more of the machine than it does.
//! - The file may be anybody's. How much of it is read is bounded ([`MOST_FILE`], `office::read`), one file is read at a
//!   time, no macro or formula runs, nothing it names is fetched, and what it says is handed over marked as what a file
//!   says ([`crate::web::marked_file`]).

use super::*;
use fence::sys;
use std::ffi::OsStr;
use std::path::Component;

pub(super) const INSTRUCTIONS: &str =
    "read_office_file tells you what a Word document or an Excel workbook in your work copy or a shared folder says: \
use it rather than a command or a program of your own, which leaves out notes, comments, headers or dates unless it \
looks for each, and may need the person to allow it.";

/// The largest file read, in bytes.
const MOST_FILE: u64 = 25 << 20;
/// How much text one call gives, in bytes: under what the agent on a bare model takes of a tool's result, with the
/// words around it.
const MOST_TEXT: usize = 28_000;

/// One file is read at a time, whoever asks: what a file unzips to is bounded, and this bounds it for all of them.
static READING: Mutex<()> = Mutex::new(());

/// The tool, as `tools/list` gives it.
pub(super) fn tool() -> Value {
    json!({
        "name": "read_office_file",
        "description": format!("Read what a Word document (.docx) or an Excel workbook (.xlsx) says; no program is needed. A document comes as Markdown (headings, lists, tables, links), with its headers, footers, notes and comments at the end, its paper size, and how many pictures it has. A workbook comes sheet by sheet: the columns' letters, then a line a row, with the row's number and tabs between the cells; dates as 2026-12-31. At most {MOST_TEXT} bytes at a time: read on with offset."),
        "inputSchema": {"type": "object", "properties": {
            "path": {"type": "string", "description": format!("the file: a path in your work copy, such as \"Brief.docx\", or in a folder shared with you, such as \"{}/NAME/Prices.xlsx\"", shares::SHARE_ROOT)},
            "sheet": {"type": "string", "description": "only this sheet of a workbook, by its name"},
            "formulas": {"type": "boolean", "description": "true to see the formula beside each result in a workbook"},
            "offset": {"type": "integer", "minimum": 0, "description": "where to start, in bytes (default 0)"},
        }, "required": ["path"], "additionalProperties": false},
    })
}

/// Where a file is: the folder of this machine to start from, and the names from there on.
#[derive(Debug, PartialEq)]
struct Place {
    root: PathBuf,
    names: Vec<String>,
}

/// The place of `asked`, given the paths the work copy goes by (the first is its real one) and the folders shared with
/// the agent, by their names below [`shares::SHARE_ROOT`].
fn place(
    work: [&Path; 2],
    shared: &[(String, PathBuf)],
    asked: &str,
) -> Result<Place, &'static str> {
    const ELSEWHERE: &str =
        "it is not in your work copy or a folder shared with you. Copy it into your work copy to read it";
    let asked = Path::new(asked);
    let below = |inside: &Path| -> Result<Vec<String>, &'static str> {
        let mut names = Vec::new();
        for part in inside.components() {
            match part {
                Component::CurDir => {}
                Component::Normal(name) => {
                    names.push(name.to_str().ok_or(ELSEWHERE)?.to_string());
                }
                _ => return Err(ELSEWHERE),
            }
        }
        Ok(names)
    };
    let (root, names) = if asked.is_relative() {
        (work[0].to_path_buf(), below(asked)?)
    } else if let Some(inside) = work.iter().find_map(|w| asked.strip_prefix(w).ok()) {
        (work[0].to_path_buf(), below(inside)?)
    } else {
        let inside = asked.strip_prefix(shares::SHARE_ROOT);
        let mut names = below(inside.map_err(|_| ELSEWHERE)?)?;
        let folder = shared.iter().find(|(name, _)| Some(name) == names.first());
        let (_, folder) = folder.ok_or(ELSEWHERE)?;
        names.remove(0);
        (folder.clone(), names)
    };
    if names.is_empty() {
        return Err("it is a folder, not a file");
    }
    Ok(Place { root, names })
}

/// The bytes of the plain file at `place`, with no link followed from its first folder on, or why not.
fn bytes_at(place: &Place) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let said = |e: std::io::Error| {
        match e.kind() {
        _ if sys::is_link_refusal(&e) => {
            "it is a link, or in a folder that is one, and links are not followed. Give the path of the file itself"
                .to_string()
        }
        std::io::ErrorKind::NotFound => "there is no such file".into(),
        _ => e.to_string(),
    }
    };
    let (name, folders) = place.names.split_last().ok_or("there is no such file")?;
    let mut at = sys::open_dir_readable(&place.root).map_err(said)?;
    for name in folders {
        let pin = sys::pin_at(&at, OsStr::new(name)).map_err(said)?;
        if sys::meta_of(&pin).map_err(said)?.kind != sys::Kind::Dir {
            return Err(format!("{name:?} is not a folder"));
        }
        at = sys::open_pinned_dir(&pin).map_err(said)?;
    }
    let pin = sys::pin_at(&at, OsStr::new(name)).map_err(said)?;
    // Judged before it is opened: a pipe or a device is never read.
    if sys::meta_of(&pin).map_err(said)?.kind != sys::Kind::File {
        return Err("it is not a plain file".into());
    }
    let mut bytes = Vec::new();
    let file = sys::open_pinned_file(&pin).map_err(said)?;
    // Read so far and no further, whatever its size is said to be: it may be written to meanwhile.
    file.take(MOST_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(said)?;
    if bytes.len() as u64 > MOST_FILE {
        return Err(format!(
            "it is larger than {} MB, the most that is read here",
            MOST_FILE >> 20
        ));
    }
    Ok(bytes)
}

impl Engine {
    /// The call: what the file says, from an agent whose turn runs.
    pub(super) fn office_read_call(&self, sid: i64, args: &Value) -> R<String> {
        let live = lock(&self.live).get(&sid).cloned();
        let live = live.ok_or_else(|| no(409, "no turn of yours is running"))?;
        // The folders are those the sandbox was made with, not those shared since.
        let (named, shared) = {
            let fence = lock(&live.fence);
            let shared = fence.shown_below(shares::SHARE_ROOT);
            (fence.work_copy().to_path_buf(), shared)
        };
        let real = std::fs::canonicalize(&named)
            .map_err(|e| no(409, format!("your work copy could not be opened: {e}")))?;
        let asked = args["path"].as_str().unwrap_or("").trim();
        let refused = |why: &str| no(400, format!("{asked} cannot be read: {why}."));
        let place = place([&real, &named], &shared, asked).map_err(refused)?;
        if office::kind_of(asked).is_none() {
            return Err(refused(
                "this tool reads Word documents (.docx) and Excel workbooks (.xlsx). Read a text file with your own tools",
            ));
        }
        let offset = args["offset"].as_u64().unwrap_or(0) as usize;
        let sheet = args["sheet"].as_str().filter(|s| !s.is_empty());
        let mut part = office::Part::new(offset, MOST_TEXT);
        let about = {
            let _one = lock(&READING);
            let bytes = bytes_at(&place).map_err(|e| refused(&e))?;
            let formulas = args["formulas"] == true;
            office::say(asked, &bytes, sheet, formulas, &mut part).map_err(|e| refused(&e))?
        };
        if part.text.is_empty() && offset > 0 {
            return Err(refused("it ends before that offset"));
        }
        let mark = crate::password::random_hex::<8>().map_err(|e| no(500, e))?;
        let about = if about.is_empty() {
            about
        } else {
            format!(" ({about})")
        };
        let end = offset + part.text.len();
        let what = match (offset, part.more) {
            (0, false) => format!("All that {asked} says{about}"),
            (_, true) => format!("What {asked} says{about}, bytes {offset} to {end}"),
            _ => format!("What {asked} says{about}, from byte {offset} to its end"),
        };
        let mut said = crate::web::marked_file(&what, &part.text, &mark);
        if part.more {
            said.push_str(&format!(
                "\nThere is more: read on with offset {end}{}.",
                if sheet.is_some() {
                    " and the same sheet"
                } else {
                    ""
                }
            ));
        }
        Ok(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_path_is_in_the_work_copy_or_a_shared_folder_or_nowhere() {
        let shared = [("notes".to_string(), PathBuf::from("/srv/notes"))];
        let at = |asked: &str| {
            place([Path::new("/real/w"), Path::new("/w")], &shared, asked)
                .map(|p| format!("{} {}", p.root.display(), p.names.join("/")))
                .map_err(|e| e.split_whitespace().take(5).collect::<Vec<_>>().join(" "))
        };
        for (asked, there) in [
            ("a.docx", "/real/w a.docx"),
            ("./b c/a.docx", "/real/w b c/a.docx"),
            ("/w/b/a.docx", "/real/w b/a.docx"),
            ("/real/w/a.docx", "/real/w a.docx"),
            ("/opt/ref/notes/x/a.docx", "/srv/notes x/a.docx"),
        ] {
            assert_eq!(at(asked).as_deref(), Ok(there), "{asked}");
        }
        for asked in [
            "../a.docx",
            "b/../../a.docx",
            "/etc/a.docx",
            "/w/../a.docx",
            "/wx/a.docx",
            "/opt/ref/other/a.docx",
            "/opt/ref/notes/../a.docx",
            "/opt/ref/../a.docx",
            "/opt/reference/a.docx",
            "/opt/ref",
            "/srv/notes/a.docx",
        ] {
            assert_eq!(at(asked).unwrap_err(), "it is not in your", "{asked}");
        }
        for asked in ["", ".", "/w", "/opt/ref/notes"] {
            assert_eq!(at(asked).unwrap_err(), "it is a folder, not", "{asked:?}");
        }
    }

    #[test]
    fn a_link_leads_nowhere_and_only_a_plain_file_of_some_size_is_read() {
        let dir = std::env::temp_dir().join(format!("office-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, out) = (dir.join("work"), dir.join("theirs"));
        std::fs::create_dir_all(root.join("in")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        std::fs::write(out.join("secret.docx"), "secret").unwrap();
        std::fs::write(root.join("in/a.docx"), "mine").unwrap();
        symlink(out.join("secret.docx"), root.join("file.docx")).unwrap();
        symlink(&out, root.join("folder")).unwrap();
        symlink("in", root.join("near")).unwrap();
        let big = std::fs::File::create(root.join("big.docx")).unwrap();
        big.set_len(MOST_FILE + 1).unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            root.join("pipe.docx"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .unwrap();
        let read = |path: &str| {
            let names = path.split('/').map(str::to_string).collect();
            bytes_at(&Place {
                root: root.clone(),
                names,
            })
        };
        assert_eq!(read("in/a.docx").as_deref(), Ok(&b"mine"[..]));
        for (path, why) in [
            ("file.docx", "it is a link"),
            ("folder/secret.docx", "it is a link"),
            ("near/a.docx", "it is a link"),
            ("in/none.docx", "there is no such file"),
            ("in/a.docx/b.docx", "\"a.docx\" is not a folder"),
            ("in", "it is not a plain file"),
            ("pipe.docx", "it is not a plain file"),
            ("big.docx", "it is larger than 25 MB"),
        ] {
            let got = read(path).unwrap_err();
            assert!(got.starts_with(why), "{path}: {got}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
