//! A project's files, as a Claude project's Context tab holds them: files the person adds for every task of the
//! project to read (a brief, a spreadsheet, notes), and files its tasks deliver (a report, a summary).
//!
//! **Where they are.** A folder of Workroom's own per project, outside every sandbox and every work copy
//! (`HOME/files/PROJECT/`), with a row each in `project_files` that says who added it and when. Nothing of it is
//! committed, and an agent's own commands cannot read or change it: only the tools below do, and only that project's.
//!
//! **Who reads and adds them.** The person, on the project's page: they add a file (sent whole, at most [`MAX_FILE`]
//! bytes), download one and take one away. The agents of the project's tasks and its coordinator, with Workroom's own
//! server: `project_files` lists them, `project_file_read` reads a text file or what a Word document or an Excel
//! workbook says, `project_file_save` delivers a file of the agent's work copy into them. A file is not bound into the sandbox: the folder is in Workroom's data folder,
//! which no sandbox shows, and the tools are the one way in.
//!
//! Each change is in the record: `file.add` (with the SHA-256 of the bytes) and `file.remove`, by the agent or the
//! person. Not a setting: "Before you start" does not change.

use super::per_turn::PerTurn;
use super::*;
use base64ct::{Base64, Encoding};

/// The largest file in bytes (sent in one request as base64, within the page's body limit), how many files a
/// project holds and how many bytes in all.
pub(super) const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 200;
const MAX_TOTAL: u64 = 200 * 1024 * 1024;
/// How much of a text file one `project_file_read` gives, in bytes; the rest with `offset`.
const MAX_READ: usize = 64 * 1024;
/// How many files one turn may save.
const MAX_PER_TURN: usize = 12;
/// How many of the files an agent is told the names of each turn.
const MAX_TOLD: usize = 30;

/// What the server's instructions say of the tools.
pub(super) const INSTRUCTIONS: &str = "project_files, project_file_read and project_file_save reach this project's \
files: what the person added for every task to read, and what tasks delivered. Read the ones that bear on your work; \
save a finished deliverable (a report, a summary, an export) from your work copy with project_file_save, so the \
person finds it on the project's page.";

/// The tools, as `tools/list` gives them.
pub(super) fn file_tools() -> Vec<Value> {
    let name = json!({"type": "string", "description": "the file's name as project_files lists it, such as \"brief.md\""});
    vec![
        json!({
            "name": "project_files",
            "description": "List this project's files: each one's name, size, whether it can be read as text, and who added it (the person, or a task).",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        }),
        json!({
            "name": "project_file_read",
            "description": format!("Read a file of this project's files as text, {MAX_READ} bytes at a time from offset (0 first): a text file, or what a Word document (.docx) or an Excel workbook (.xlsx) says. Another kind of file cannot be read this way."),
            "inputSchema": {
                "type": "object",
                "properties": {"name": name, "offset": {"type": "integer", "minimum": 0, "description": "where to start, in bytes (default 0)"}},
                "required": ["name"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "project_file_save",
            "description": format!("Deliver a file of your work copy into this project's files, so the person and later tasks find it: a finished report, summary or export. A file of the same name is replaced. At most {MAX_FILE} bytes; never secrets."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "the file in your work copy: a path from its top, or its whole path"},
                    "name": {"type": "string", "description": "the name to keep it by (default: the file's own name): letters, digits, spaces, - _ and ."},
                },
                "required": ["path"],
                "additionalProperties": false,
            },
        }),
    ]
}

/// A file's name as the folder keeps it, or why it cannot be one: a plain name, no path.
pub(super) fn file_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    let ok = !name.is_empty()
        && name.len() <= 120
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '));
    if ok {
        Ok(name.to_string())
    } else {
        Err("name: a file name such as \"brief.md\" or \"Q4 sales.csv\": letters, digits, spaces, - _ and ., at most 120 characters, no folder".into())
    }
}

/// Whether bytes read as text: UTF-8 with no NUL.
fn is_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}

/// What a file says, as text an agent reads: a text file as it is, a Word document's or an Excel workbook's words (no
/// layout). None for any other file.
fn words_of(name: &str, bytes: &[u8]) -> Option<String> {
    if is_text(bytes) {
        return Some(String::from_utf8_lossy(bytes).into_owned());
    }
    office::text(name, bytes)
}

/// The saves each running turn has made.
static SAVES: PerTurn = PerTurn::at_most(MAX_PER_TURN);

impl Engine {
    fn files_dir(&self, project_id: i64) -> PathBuf {
        self.home.join("files").join(project_id.to_string())
    }

    /// Does the agent of this task have the file tools? As the memory tools: Workroom's server and a project.
    pub(super) fn files_for(&self, task_id: i64) -> bool {
        self.memory_for(task_id)
    }

    fn files_owner(&self, project_id: i64) -> R<()> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "quick chats have no project files"));
        }
        Ok(())
    }

    /// The files of a project, by name: each a plain file of its folder with its row (a link, a folder or a file with
    /// no row put there is left out), with who added it.
    fn files_of(&self, project_id: i64) -> Vec<Value> {
        let dir = self.files_dir(project_id);
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT f.name, f.bytes, f.sha256, f.by, f.task_id, f.text, f.ts, COALESCE(t.title, '') AS task_title \
                     FROM project_files f LEFT JOIN tasks t ON t.id = f.task_id WHERE f.project_id = ?1 ORDER BY f.name",
                    params![project_id],
                )
            })
            .unwrap_or_default();
        rows.into_iter()
            .filter(|r| {
                let name = r["name"].as_str().unwrap_or("");
                file_name(name).ok().as_deref() == Some(name)
                    && std::fs::symlink_metadata(dir.join(name))
                        .is_ok_and(|m| m.file_type().is_file())
            })
            .map(|mut r| {
                r["text"] = json!(r["text"] == json!(1));
                r
            })
            .collect()
    }

    /// One file's bytes, or a refusal that says it is not there.
    fn file_bytes(&self, project_id: i64, name: &str) -> R<(String, Vec<u8>)> {
        let name = file_name(name).map_err(|e| no(400, e))?;
        if !self
            .files_of(project_id)
            .iter()
            .any(|f| f["name"] == json!(name))
        {
            return Err(no(404, format!("the project has no file {name:?}")));
        }
        let bytes = std::fs::read(self.files_dir(project_id).join(&name))
            .map_err(|e| no(500, format!("{name} could not be read: {e}")))?;
        Ok((name, bytes))
    }

    /// Keep a file whole, as the person or a task's agent (`task_id`, 0 for the person); written to the record first.
    fn file_keep(
        &self,
        project_id: i64,
        name: &str,
        bytes: &[u8],
        actor: &str,
        task_id: i64,
    ) -> R<()> {
        let name = file_name(name).map_err(|e| no(400, e))?;
        if bytes.len() > MAX_FILE {
            return Err(no(
                413,
                format!("a project's file is at most {MAX_FILE} bytes"),
            ));
        }
        let _one = lock(&self.keeping);
        let dir = self.files_dir(project_id);
        let path = dir.join(&name);
        let there = std::fs::symlink_metadata(&path).ok();
        if there.as_ref().is_some_and(|m| !m.file_type().is_file()) {
            return Err(no(
                409,
                format!("{name} is not a plain file in the project's folder of files"),
            ));
        }
        let files = self.files_of(project_id);
        let old = files.iter().find(|f| f["name"] == json!(name));
        if old.is_none() && files.len() >= MAX_FILES {
            return Err(no(
                429,
                format!("the project holds {MAX_FILES} files already: take one away first"),
            ));
        }
        let total: u64 = files
            .iter()
            .filter(|f| f["name"] != json!(name))
            .map(|f| f["bytes"].as_u64().unwrap_or(0))
            .sum();
        if total + bytes.len() as u64 > MAX_TOTAL {
            return Err(no(
                429,
                format!(
                    "the project's files would pass {MAX_TOTAL} bytes in all: take some away first"
                ),
            ));
        }
        let sha = ledger::hex::sha256_hex(bytes);
        if old.is_some_and(|f| f["sha256"] == json!(sha)) {
            return Ok(());
        }
        let mut detail =
            json!({"project": project_id, "name": name, "bytes": bytes.len(), "sha256": sha});
        if task_id > 0 {
            detail["task"] = json!(task_id);
        }
        self.rec(actor, "file.add", &format!("project/{project_id}"), detail)
            .map_err(|e| {
                no(
                    500,
                    format!("the change could not be written to the record: {e}"),
                )
            })?;
        crate::fsutil::private_dir(&self.home.join("files")).map_err(|e| no(500, e))?;
        crate::fsutil::private_dir(&dir).map_err(|e| no(500, e))?;
        crate::fsutil::write_atomic(&path, bytes, crate::fsutil::WriteOpts::PRIVATE)
            .map_err(|e| no(500, format!("{name} could not be saved: {e}")))?;
        let by = if task_id > 0 { "task" } else { "person" };
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO project_files (project_id, name, bytes, sha256, by, task_id, text, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                 ON CONFLICT (project_id, name) DO UPDATE SET bytes = ?3, sha256 = ?4, by = ?5, task_id = ?6, text = ?7, ts = ?8",
                params![project_id, name, bytes.len() as i64, sha, by, task_id, is_text(bytes) as i64, now()],
            )
        })?;
        self.emit(0, 0, "state", json!({"files": project_id}));
        Ok(())
    }

    /// Take a file away, as the person.
    fn file_remove(&self, project_id: i64, name: &str, actor: &str) -> R<()> {
        let (name, _) = self.file_bytes(project_id, name)?;
        self.rec(
            actor,
            "file.remove",
            &format!("project/{project_id}"),
            json!({"project": project_id, "name": name}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        std::fs::remove_file(self.files_dir(project_id).join(&name))
            .map_err(|e| no(500, format!("{name} could not be taken away: {e}")))?;
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM project_files WHERE project_id = ?1 AND name = ?2",
                params![project_id, name],
            )
        })?;
        self.emit(0, 0, "state", json!({"files": project_id}));
        Ok(())
    }

    /// `GET /api/projects/N/files`: the files, and the limits.
    pub fn project_files(&self, project_id: i64) -> R<Value> {
        self.files_owner(project_id)?;
        Ok(
            json!({"files": self.files_of(project_id), "max_file": MAX_FILE, "max_files": MAX_FILES, "max_total": MAX_TOTAL}),
        )
    }

    /// `GET /api/projects/N/files/NAME`: one file, its bytes as base64 (`data`), and its text when it is text.
    pub fn project_file(&self, project_id: i64, name: &str) -> R<Value> {
        self.files_owner(project_id)?;
        let (name, bytes) = self.file_bytes(project_id, name)?;
        Ok(json!({"name": name, "bytes": bytes.len(), "data": Base64::encode_string(&bytes)}))
    }

    /// `GET /api/projects/N/files/NAME/shown`: the file as the page shows it when the person opens it.
    pub fn project_file_shown(&self, project_id: i64, name: &str) -> R<Value> {
        self.files_owner(project_id)?;
        let (name, bytes) = self.file_bytes(project_id, name)?;
        Ok(work_file::opened(&name, &bytes))
    }

    /// `POST /api/projects/N/files` `{"name", "data"}` (base64): the person adds a file, or replaces one.
    pub fn add_file_by_person(&self, project_id: i64, body: &Value) -> R<Value> {
        self.files_owner(project_id)?;
        let usage = || no(400, "send {\"name\": \"NAME\", \"data\": \"BASE64\"}");
        let name = body["name"].as_str().ok_or_else(usage)?;
        let data = body["data"].as_str().ok_or_else(usage)?;
        if data.len() / 4 * 3 > MAX_FILE + 3 {
            return Err(no(
                413,
                format!("a project's file is at most {MAX_FILE} bytes"),
            ));
        }
        let bytes =
            Base64::decode_vec(data).map_err(|_| no(400, "data: the file's bytes, as base64"))?;
        self.file_keep(project_id, name, &bytes, "person", 0)?;
        self.project_files(project_id)
    }

    /// `POST /api/projects/N/files/remove` `{"name"}`: the person takes a file away.
    pub fn remove_file_by_person(&self, project_id: i64, body: &Value) -> R<Value> {
        self.files_owner(project_id)?;
        let name = body["name"]
            .as_str()
            .ok_or_else(|| no(400, "send {\"name\": \"NAME\"}"))?;
        self.file_remove(project_id, name, "person")?;
        self.project_files(project_id)
    }

    /// The folder the agent of a task works in now: its sandbox's work copy while a session is live, else the task's
    /// worktree.
    fn work_folder(&self, task_id: i64) -> Option<PathBuf> {
        let live = self
            .running_session(task_id)
            .ok()
            .flatten()
            .and_then(|s| s["id"].as_i64())
            .and_then(|sid| lock(&self.live).get(&sid).cloned());
        if let Some(live) = live {
            return Some(lock(&live.fence).work_copy().to_path_buf());
        }
        let t = self.task(task_id).ok()?;
        (!t.worktree.is_empty()).then(|| PathBuf::from(t.worktree))
    }

    /// One of the file tools, called by the agent of `task_id` in its turn `turn_id`.
    pub(super) fn files_call(
        &self,
        task_id: i64,
        turn_id: i64,
        tool: &str,
        args: &Value,
    ) -> R<String> {
        let project_id = self
            .memory_project(task_id)
            .filter(|_| self.files_for(task_id))
            .ok_or_else(|| no(404, format!("there is no tool {tool:?} here")))?;
        let arg = |key: &str| args[key].as_str().unwrap_or("");
        match tool {
            "project_files" => {
                let files = self.files_of(project_id);
                if files.is_empty() {
                    return Ok("The project has no files yet. Deliver a finished report or export with project_file_save.".into());
                }
                Ok(files
                    .iter()
                    .map(|f| self.file_line(f))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "project_file_read" => {
                let (name, bytes) = self.file_bytes(project_id, arg("name"))?;
                let Some(words) = words_of(&name, &bytes) else {
                    return Err(no(
                        409,
                        format!(
                            "{name} is not text ({} bytes), so it cannot be read with this tool",
                            bytes.len()
                        ),
                    ));
                };
                let bytes = words.into_bytes();
                let from = args["offset"].as_u64().unwrap_or(0) as usize;
                if from > bytes.len() {
                    return Err(no(400, format!("offset: {name} has {} bytes", bytes.len())));
                }
                let mut to = (from + MAX_READ).min(bytes.len());
                // Never in the middle of a character.
                while to < bytes.len() && (bytes[to] & 0xC0) == 0x80 {
                    to -= 1;
                }
                let mut from = from;
                while from < to && (bytes[from] & 0xC0) == 0x80 {
                    from += 1;
                }
                let text = String::from_utf8_lossy(&bytes[from..to]);
                Ok(if to < bytes.len() {
                    format!(
                        "{text}\n\n(bytes {from} to {to} of {}: read on with offset {to})",
                        bytes.len()
                    )
                } else {
                    text.into_owned()
                })
            }
            "project_file_save" => {
                if self.access_of(turn_id).tries() {
                    return Err(no(
                        409,
                        "this turn tries things in a copy, and nothing of it is kept: no file is saved to the project from \
                         it. Say in your last message what the next step needs to know",
                    ));
                }
                if !SAVES.one_more(turn_id) {
                    return Err(no(
                        429,
                        format!("one turn saves at most {MAX_PER_TURN} files"),
                    ));
                }
                let root = self
                    .work_folder(task_id)
                    .and_then(|r| std::fs::canonicalize(r).ok())
                    .ok_or_else(|| no(409, "this task has no work copy to save a file from"))?;
                let asked = arg("path").trim();
                if asked.is_empty() {
                    return Err(no(400, "path: the file in your work copy"));
                }
                let path = if Path::new(asked).is_absolute() {
                    PathBuf::from(asked)
                } else {
                    root.join(asked)
                };
                let bytes = read_inside(&root, &path).map_err(|e| match e {
                    Inside::Missing => {
                        no(404, format!("there is no file {asked:?} in your work copy"))
                    }
                    Inside::Outside => {
                        no(400, format!("{asked:?} is not a file of your work copy"))
                    }
                    Inside::TooLarge => {
                        no(413, format!("a project's file is at most {MAX_FILE} bytes"))
                    }
                    Inside::Unread(e) => no(500, format!("{asked:?} could not be read: {e}")),
                })?;
                let real = std::fs::canonicalize(&path).unwrap_or(path);
                let name = match arg("name").trim() {
                    "" => real
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    given => given.to_string(),
                };
                let name = file_name(&name).map_err(|e| no(400, e))?;
                let actor = self.agent_actor(task_id);
                self.file_keep(project_id, &name, &bytes, &actor, task_id)?;
                Ok(format!("Saved {name} ({} bytes) in the project's files; the person finds it on the project's page.", bytes.len()))
            }
            _ => Err(no(404, format!("there is no tool {tool:?} here"))),
        }
    }

    /// A file as one line for an agent: its name, size, whether it is text, and who added it.
    fn file_line(&self, f: &Value) -> String {
        let by = match f["by"].as_str() {
            Some("task") => match f["task_title"].as_str().unwrap_or("") {
                "" => format!("delivered by task {}", f["task_id"]),
                t => format!("delivered by task {} ({t})", f["task_id"]),
            },
            _ => "added by the person".into(),
        };
        format!(
            "- {} ({} bytes{}, {by})",
            f["name"].as_str().unwrap_or(""),
            f["bytes"],
            if f["text"] == json!(true)
                || office::kind_of(f["name"].as_str().unwrap_or("")).is_some()
            {
                ", text"
            } else {
                ""
            }
        )
    }

    /// What an agent of the project is told of its files at the start of each turn: their names, and how to reach
    /// them. Nothing without the tools or with no files.
    pub(in crate::engine) fn files_note(&self, ctx: &TurnCtx) -> Option<String> {
        if !self.files_for(ctx.task_id) {
            return None;
        }
        let project_id = self.memory_project(ctx.task_id)?;
        let files = self.files_of(project_id);
        if files.is_empty() {
            return None;
        }
        let lines: Vec<String> = files
            .iter()
            .take(MAX_TOLD)
            .map(|f| self.file_line(f))
            .collect();
        let more = files.len().saturating_sub(MAX_TOLD);
        Some(format!(
            "\n\nThe project's files (read a text, Word or Excel one with project_file_read; they are not in your work copy):\n{}{}",
            lines.join("\n"),
            if more > 0 { format!("\n- and {more} more: project_files lists them all") } else { String::new() }
        ))
    }
}

/// Why a file of the work copy was not read.
pub(super) enum Inside {
    Missing,
    Outside,
    TooLarge,
    Unread(std::io::Error),
}

/// The bytes of a plain file that is in `root` (a real path), at most [`MAX_FILE`]. The agent can change its work copy
/// while this reads, so the place is judged on the file as opened, never on its path: the last part of the path is
/// opened without following a link, and the opened file's real place, as the kernel says it (`/proc/self/fd`), must be
/// in `root`. A path changed between a check and the read cannot then lead out of the work copy.
pub(super) fn read_inside(root: &Path, path: &Path) -> Result<Vec<u8>, Inside> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Inside::Missing,
            _ => Inside::Outside,
        })?;
    let real = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(|_| Inside::Outside)?;
    let meta = file.metadata().map_err(Inside::Unread)?;
    if !real.starts_with(root) || !meta.file_type().is_file() {
        return Err(Inside::Outside);
    }
    if meta.len() > MAX_FILE as u64 {
        return Err(Inside::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(Inside::Unread)?;
    if bytes.len() > MAX_FILE {
        return Err(Inside::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_is_a_plain_name_of_the_folder() {
        for good in ["brief.md", "Q4 sales.csv", "a_b-c.tar.gz", "README"] {
            assert_eq!(file_name(good).as_deref(), Ok(good), "{good}");
        }
        for bad in [
            "",
            ".env",
            "../x",
            "a/b.md",
            "a\\b",
            "x..y",
            "naïve.md",
            &"x".repeat(121),
        ] {
            assert!(file_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn only_a_plain_file_inside_the_work_copy_is_read() {
        let base = std::env::temp_dir().join(format!("wr-files-{}", std::process::id()));
        let root = base.join("work");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/report.md"), "done\n").unwrap();
        std::fs::write(base.join("secret.txt"), "key\n").unwrap();
        std::os::unix::fs::symlink(base.join("secret.txt"), root.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(&base, root.join("up")).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        assert_eq!(
            read_inside(&root, &root.join("sub/report.md")).ok(),
            Some(b"done\n".to_vec())
        );
        // A link to a file outside, a folder link that leads out, and a path with .. are refused.
        assert!(matches!(
            read_inside(&root, &root.join("link.txt")),
            Err(Inside::Outside)
        ));
        assert!(matches!(
            read_inside(&root, &root.join("up/secret.txt")),
            Err(Inside::Outside)
        ));
        assert!(matches!(
            read_inside(&root, &root.join("../secret.txt")),
            Err(Inside::Outside)
        ));
        assert!(matches!(
            read_inside(&root, &root.join("sub")),
            Err(Inside::Outside)
        ));
        assert!(matches!(
            read_inside(&root, &root.join("nothing.md")),
            Err(Inside::Missing)
        ));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn text_is_utf8_with_no_nul() {
        assert!(is_text("hello, wörld\n".as_bytes()));
        assert!(!is_text(b"\x00abc"));
        assert!(!is_text(b"\xff\xfe"));
    }
}
