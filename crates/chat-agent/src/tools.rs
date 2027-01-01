//! Model only's tools: a basic tool loop around the bare model, which stays no agent program. A model that a person runs on their own
//! server, or reaches with a key, can read, search and change the files of the task's work copy and run commands
//! there, as Claude Code, OpenCode and Goose let a model do, through the OpenAI chat API's tools (`tools`,
//! `tool_calls`), which llama.cpp (with `--jinja`), vLLM, Ollama, LM Studio and the providers speak.
//!
//! - Everything runs where the chat agent runs: inside the session's sandbox, on the work copy. Nothing here widens
//!   what the sandbox shows or reaches; a path outside it is not there, and the network is the sandbox's own.
//! - A change (`write_file`, `edit_file`) and a command (`run_command`) are asked about first, as any ACP agent
//!   asks (`session/request_permission`), so Workroom's rules answer or the person does. Reading, listing and
//!   searching ask nothing, as in the other agents.
//! - Each call is shown as it starts and as it ends (`tool_call`, `tool_call_update`), with what it gave back.
//! - What a tool gives back to the model is cut at [`MOST_BACK`] characters, a command's run at
//!   [`COMMAND_SECONDS`], so one call cannot fill the model's room or hold the turn for ever.

use crate::api::EXTRA;
use crate::chat::EXTRA_FROM;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The most model requests one prompt makes before it stops and says so: a loop that never ends is cut.
pub(super) const MOST_STEPS: usize = 80;
/// The most characters a tool gives back to the model.
pub(super) const MOST_BACK: usize = 30_000;
/// The most lines `read_file` gives at once.
const MOST_LINES: usize = 2000;
/// How long a command may run.
pub(super) const COMMAND_SECONDS: u64 = 300;
/// The most entries `list_files` and matches `search` give.
const MOST_LISTED: usize = 500;
const MOST_MATCHES: usize = 200;
/// Names of folders a search does not go into when what is in them shows that a program made it
/// (`worktree::made_by_a_tool`): large, and not the person's work. What was passed over is said with what was found.
const MADE: [&str; 5] = ["node_modules", "target", ".venv", "__pycache__", "dist"];

/// The tools, as the OpenAI chat API takes them (`tools`).
pub(super) fn definitions() -> Value {
    let tool = |name: &str, about: &str, props: Value, required: &[&str]| {
        json!({"type": "function", "function": {"name": name, "description": about,
            "parameters": {"type": "object", "properties": props, "required": required}}})
    };
    let path =
        json!({"type": "string", "description": "A path in the working folder, relative to it"});
    json!([
        tool("read_file", "Read a text file. Gives numbered lines; for a long file, read it in parts with offset and limit.",
            json!({"path": path, "offset": {"type": "integer", "description": "The first line to read, from 1"},
                   "limit": {"type": "integer", "description": "How many lines to read"}}), &["path"]),
        tool("list_files", "List what is in a folder: files, and folders with a / after their name.",
            json!({"path": {"type": "string", "description": "A folder, relative to the working folder; . for the working folder itself"}}), &[]),
        tool("search", "Find the lines that contain some text, in every file under a folder (case sensitive).",
            json!({"text": {"type": "string", "description": "The text to find"},
                   "path": {"type": "string", "description": "Where to look, relative to the working folder; . by default"}}), &["text"]),
        tool("write_file", "Write a whole file, making it or replacing what is in it. Its folders are made if needed.",
            json!({"path": path, "content": {"type": "string", "description": "Everything the file holds"}}), &["path", "content"]),
        tool("edit_file", "Change part of a file: old_text, which must be in the file exactly once, becomes new_text.",
            json!({"path": path, "old_text": {"type": "string"}, "new_text": {"type": "string"}}), &["path", "old_text", "new_text"]),
        tool("run_command", "Run a shell command in the working folder and get what it printed and its exit code.",
            json!({"command": {"type": "string", "description": "The command, as typed in a terminal"}}), &["command"]),
    ])
}

/// What the model is told when it has tools, before the conversation.
pub(super) fn guide(cwd: &Path) -> String {
    format!(
        "You are an agent working in the folder {}. With your tools you can read, search and change its files and \
         run commands there; the person sees each step, and may be asked before a change or a command. Use paths \
         relative to that folder. Look before you change, work in small steps, check what you changed, and when \
         you are done say plainly what you did.",
        cwd.display()
    )
}

/// One call the model asked for: its id, the tool's name and its arguments as the model wrote them (JSON).
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Call {
    pub id: String,
    pub name: String,
    pub args: String,
    /// The server's own part of the call ([`EXTRA`]), as it came.
    pub extra: Option<Value>,
}

impl Call {
    /// The call as the conversation keeps it (`tool_calls` of the assistant's message), asked for by the API at
    /// `chat_path`.
    pub(super) fn to_json(&self, chat_path: Option<&str>) -> Value {
        let mut call = json!({"id": self.id, "type": "function", "function": {"name": self.name, "arguments": self.args}});
        if let Some(extra) = &self.extra {
            call[EXTRA] = extra.clone();
            call[EXTRA_FROM] = json!(chat_path);
        }
        call
    }
}

/// What is shown and asked of a call before it runs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shown {
    /// ACP's kind: `read`, `search`, `edit` or `execute`.
    pub kind: &'static str,
    pub title: String,
    pub raw: Value,
    /// The file or folder it is about, a full path, when there is one.
    pub path: Option<PathBuf>,
    /// Asked about first: a change or a command.
    pub ask: bool,
}

pub(super) fn args_of(call: &Call) -> Result<Value, String> {
    let text = if call.args.trim().is_empty() {
        "{}"
    } else {
        call.args.as_str()
    };
    serde_json::from_str::<Value>(text)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| {
            format!(
                "the arguments of {} are not a JSON object: {}",
                call.name,
                clip(&call.args, 200)
            )
        })
}

fn text_arg(a: &Value, key: &str) -> Result<String, String> {
    a[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{key} is missing (a string)"))
}

/// A path the model gave, as a full path: from the working folder unless it is one already.
pub(super) fn full(cwd: &Path, given: &str) -> PathBuf {
    let given = given.trim();
    if given.is_empty() || given == "." {
        return cwd.to_path_buf();
    }
    let p = Path::new(given);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// What a call is, before it runs, or why it cannot run (a tool that is not there, arguments that are not right).
pub(super) fn shown(call: &Call, cwd: &Path) -> Result<Shown, String> {
    let a = args_of(call)?;
    let at = |key: &str| text_arg(&a, key).map(|p| full(cwd, &p));
    Ok(match call.name.as_str() {
        "read_file" => {
            let p = at("path")?;
            Shown { kind: "read", title: format!("Read {}", shown_path(cwd, &p)), raw: json!({"path": p}), path: Some(p), ask: false }
        }
        "list_files" => {
            let p = full(cwd, a["path"].as_str().unwrap_or("."));
            Shown { kind: "read", title: format!("List {}", shown_path(cwd, &p)), raw: json!({"path": p}), path: Some(p), ask: false }
        }
        "search" => {
            let text = text_arg(&a, "text")?;
            let p = full(cwd, a["path"].as_str().unwrap_or("."));
            Shown { kind: "search", title: format!("Search for {:?} in {}", clip(&text, 80), shown_path(cwd, &p)),
                raw: json!({"text": text, "path": p}), path: Some(p), ask: false }
        }
        "write_file" => {
            let p = at("path")?;
            let content = text_arg(&a, "content")?;
            Shown { kind: "edit", title: format!("Write {}", shown_path(cwd, &p)),
                raw: json!({"path": p, "content": clip(&content, 4000)}), path: Some(p), ask: true }
        }
        "edit_file" => {
            let p = at("path")?;
            let (old, new) = (text_arg(&a, "old_text")?, text_arg(&a, "new_text")?);
            Shown { kind: "edit", title: format!("Edit {}", shown_path(cwd, &p)),
                raw: json!({"path": p, "old_text": clip(&old, 2000), "new_text": clip(&new, 2000)}), path: Some(p), ask: true }
        }
        "run_command" => {
            let command = text_arg(&a, "command")?;
            if command.trim().is_empty() {
                return Err("command is empty".into());
            }
            Shown { kind: "execute", title: clip(&command, 200), raw: json!({"command": command}), path: None, ask: true }
        }
        other => return Err(format!("there is no tool called {other:?}: the tools are read_file, list_files, search, write_file, edit_file and run_command")),
    })
}

/// A path as the person reads it: from the working folder when it is in it.
fn shown_path(cwd: &Path, p: &Path) -> String {
    match p.strip_prefix(cwd) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".into(),
        Ok(rest) => rest.display().to_string(),
        Err(_) => p.display().to_string(),
    }
}

/// Runs a call and gives back what the model is told: its result, or why it failed. `stop` is asked now and then
/// while a command runs; a true answer ends the command.
pub(super) fn run(call: &Call, cwd: &Path, stop: &dyn Fn() -> bool) -> Result<String, String> {
    let a = args_of(call)?;
    let at = |key: &str| text_arg(&a, key).map(|p| full(cwd, &p));
    let out = match call.name.as_str() {
        "read_file" => {
            let p = at("path")?;
            let text = std::fs::read(&p).map_err(|e| format!("{}: {e}", shown_path(cwd, &p)))?;
            if text.iter().take(8000).any(|b| *b == 0) {
                return Err(format!("{} is not a text file", shown_path(cwd, &p)));
            }
            let text = String::from_utf8_lossy(&text);
            let first = a["offset"].as_u64().unwrap_or(1).max(1) as usize;
            let most = a["limit"]
                .as_u64()
                .map_or(MOST_LINES, |n| (n as usize).clamp(1, MOST_LINES));
            let lines: Vec<&str> = text.lines().collect();
            let mut out = String::new();
            for (n, line) in lines.iter().enumerate().skip(first - 1).take(most) {
                out.push_str(&format!("{:>6}\t{line}\n", n + 1));
            }
            let last = (first - 1 + most).min(lines.len());
            if last < lines.len() {
                out.push_str(&format!(
                    "(lines {first} to {last} of {}; read on with offset {})\n",
                    lines.len(),
                    last + 1
                ));
            }
            if lines.is_empty() {
                out.push_str("(the file is empty)\n");
            }
            out
        }
        "list_files" => {
            let p = full(cwd, a["path"].as_str().unwrap_or("."));
            let mut names: Vec<String> = std::fs::read_dir(&p)
                .map_err(|e| format!("{}: {e}", shown_path(cwd, &p)))?
                .flatten()
                .map(|e| {
                    let dir = e.file_type().is_ok_and(|t| t.is_dir());
                    format!(
                        "{}{}",
                        e.file_name().to_string_lossy(),
                        if dir { "/" } else { "" }
                    )
                })
                .collect();
            names.sort();
            let n = names.len();
            names.truncate(MOST_LISTED);
            let mut out = names.join("\n");
            if n > MOST_LISTED {
                out.push_str(&format!(
                    "\n({n} in all; the first {MOST_LISTED} are shown)"
                ));
            }
            if n == 0 {
                out = "(the folder is empty)".into();
            }
            out
        }
        "search" => {
            let text = text_arg(&a, "text")?;
            if text.is_empty() {
                return Err("text is empty".into());
            }
            let p = full(cwd, a["path"].as_str().unwrap_or("."));
            let (mut found, mut passed) = (Vec::new(), Vec::new());
            search(&p, &text, cwd, &mut found, &mut passed, 0);
            // Said first: what is found may be cut at its end.
            let not_in = if passed.is_empty() {
                String::new()
            } else {
                let n = passed.len();
                passed.truncate(10);
                format!(
                    "(not looked in, as folders a program made: {}{}; name one as the path to search it)\n",
                    passed.join(", "),
                    if n > 10 {
                        format!(" and {} more", n - 10)
                    } else {
                        String::new()
                    }
                )
            };
            not_in
                + &if found.is_empty() {
                    format!("{text:?} is in no file under {}", shown_path(cwd, &p))
                } else {
                    let more = found.len() >= MOST_MATCHES;
                    let mut out = found.join("\n");
                    if more {
                        out.push_str(&format!("\n(the first {MOST_MATCHES} lines found; look in a smaller folder for more)"));
                    }
                    out
                }
        }
        "write_file" => {
            let p = at("path")?;
            let content = text_arg(&a, "content")?;
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("{}: {e}", shown_path(cwd, dir)))?;
            }
            let was = p.exists();
            std::fs::write(&p, &content).map_err(|e| format!("{}: {e}", shown_path(cwd, &p)))?;
            format!(
                "{} {} ({} lines)",
                if was { "Replaced" } else { "Made" },
                shown_path(cwd, &p),
                content.lines().count()
            )
        }
        "edit_file" => {
            let p = at("path")?;
            let (old, new) = (text_arg(&a, "old_text")?, text_arg(&a, "new_text")?);
            if old.is_empty() {
                return Err("old_text is empty: to make a file, use write_file".into());
            }
            let text =
                std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", shown_path(cwd, &p)))?;
            match text.matches(&old).count() {
                0 => return Err(format!("old_text is not in {}: read it again and copy the text exactly", shown_path(cwd, &p))),
                1 => {}
                n => return Err(format!("old_text is in {} {n} times: give more of the text around it, so it is there once", shown_path(cwd, &p))),
            }
            std::fs::write(&p, text.replacen(&old, &new, 1))
                .map_err(|e| format!("{}: {e}", shown_path(cwd, &p)))?;
            format!("Changed {}", shown_path(cwd, &p))
        }
        "run_command" => command(&text_arg(&a, "command")?, cwd, stop)?,
        _ => return Err(shown(call, cwd).err().unwrap_or_default()),
    };
    Ok(clip(&out, MOST_BACK))
}

fn search(
    at: &Path,
    text: &str,
    cwd: &Path,
    found: &mut Vec<String>,
    passed: &mut Vec<String>,
    depth: usize,
) {
    if found.len() >= MOST_MATCHES || depth > 20 {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(at) else {
        return;
    };
    if meta.is_dir() {
        let Ok(entries) = std::fs::read_dir(at) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            if name == ".git" {
                continue;
            }
            let asked = MADE.contains(&name.as_str())
                || worktree::may_be_built(&shown_path(cwd, &e.path()));
            if asked && worktree::made_by_a_tool(&e.path()) {
                passed.push(shown_path(cwd, &e.path()));
                continue;
            }
            search(&e.path(), text, cwd, found, passed, depth + 1);
        }
    } else if meta.is_file() && meta.len() <= 4 << 20 {
        let Ok(bytes) = std::fs::read(at) else { return };
        if bytes.iter().take(8000).any(|b| *b == 0) {
            return;
        }
        for (n, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if line.contains(text) {
                found.push(format!(
                    "{}:{}: {}",
                    shown_path(cwd, at),
                    n + 1,
                    clip(line.trim_end(), 300)
                ));
                if found.len() >= MOST_MATCHES {
                    return;
                }
            }
        }
    }
}

/// Runs a command with the shell, in the working folder, and gives what it printed and how it ended.
fn command(line: &str, cwd: &Path, stop: &dyn Fn() -> bool) -> Result<String, String> {
    let shell = ["/bin/bash", "/usr/bin/bash", "/bin/sh"]
        .into_iter()
        .find(|s| Path::new(s).exists())
        .unwrap_or("sh");
    let mut child = Command::new(shell)
        .arg("-c")
        .arg(line)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("the command could not start: {e}"))?;
    // Both outputs are read as they come, so a command that prints a lot is not stopped by a full pipe.
    let read = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(mut r) = r {
                let _ = r.by_ref().take(4 << 20).read_to_end(&mut all);
                let _ = std::io::copy(&mut r, &mut std::io::sink());
            }
            all
        })
    };
    let out = read(
        child
            .stdout
            .take()
            .map(|r| Box::new(r) as Box<dyn Read + Send>),
    );
    let err = read(
        child
            .stderr
            .take()
            .map(|r| Box::new(r) as Box<dyn Read + Send>),
    );
    let began = Instant::now();
    let mut ended_by = None;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if stop() {
            ended_by = Some("stopped, as the person asked");
        } else if began.elapsed() > Duration::from_secs(COMMAND_SECONDS) {
            ended_by = Some("stopped: it ran longer than the time a command has");
        }
        if ended_by.is_some() {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    let mut said = String::from_utf8_lossy(&out).to_string();
    let err = String::from_utf8_lossy(&err);
    if !err.trim().is_empty() {
        if !said.is_empty() && !said.ends_with('\n') {
            said.push('\n');
        }
        said.push_str(&err);
    }
    let end = match (status, ended_by) {
        (Some(s), _) => match s.code() {
            Some(0) => "exit code 0".to_string(),
            Some(n) => format!("exit code {n}"),
            None => "ended by a signal".to_string(),
        },
        (None, Some(why)) => why.to_string(),
        (None, None) => "ended".to_string(),
    };
    Ok(format!(
        "{}\n({end})",
        tail(said.trim_end(), MOST_BACK - 100)
    ))
}

/// At most `most` characters of `text`, its start kept.
pub(super) fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let cut: String = text.chars().take(most).collect();
    format!("{cut}\n(cut: {} characters in all)", text.chars().count())
}

/// At most `most` characters of `text`, its end kept: what a command printed last is what says how it ended.
fn tail(text: &str, most: usize) -> String {
    let n = text.chars().count();
    if n <= most {
        return text.to_string();
    }
    let kept: String = text.chars().skip(n - most).collect();
    format!("(the first {} characters are left out)\n{kept}", n - most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: Value) -> Call {
        Call {
            id: "c1".into(),
            name: name.into(),
            args: args.to_string(),
            extra: None,
        }
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wr-chat-tools-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.txt"), "one\ntwo needle\nthree\n").unwrap();
        d
    }

    #[test]
    fn a_search_looks_in_a_persons_folder_whatever_it_is_called_and_says_what_it_passed_over() {
        let d = folder("own");
        let put = |file: &str, text: &str| {
            std::fs::create_dir_all(d.join(file).parent().unwrap()).unwrap();
            std::fs::write(d.join(file), text).unwrap();
        };
        put("target/groups.md", "needle: parents\n");
        put("dist/list.txt", "needle: shops\n");
        put("node_modules/letter.txt", "needle: dear\n");
        let look = |args: Value| run(&call("search", args), &d, &|| false).unwrap();
        let out = look(json!({"text": "needle"}));
        for file in [
            "target/groups.md",
            "dist/list.txt",
            "node_modules/letter.txt",
        ] {
            assert!(out.contains(&format!("{file}:1: needle")), "{out}");
        }
        assert!(!out.contains("not looked in"), "{out}");
        put("web/node_modules/p/package.json", "{\"needle\": 1}\n");
        let out = look(json!({"text": "needle"}));
        assert!(
            !out.contains("package.json") && out.contains("a program made: web/node_modules;"),
            "{out}"
        );
        assert!(
            look(json!({"text": "needle", "path": "web/node_modules"})).contains("package.json:1:")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reading_listing_and_searching_ask_nothing_and_changes_and_commands_ask_first() {
        let d = folder("asks");
        let never = || false;
        for (name, args, kind, ask) in [
            ("read_file", json!({"path": "src/a.txt"}), "read", false),
            ("list_files", json!({}), "read", false),
            ("search", json!({"text": "needle"}), "search", false),
            (
                "write_file",
                json!({"path": "b.txt", "content": "x"}),
                "edit",
                true,
            ),
            (
                "edit_file",
                json!({"path": "src/a.txt", "old_text": "two", "new_text": "2"}),
                "edit",
                true,
            ),
            (
                "run_command",
                json!({"command": "echo hi"}),
                "execute",
                true,
            ),
        ] {
            let s = shown(&call(name, args), &d).unwrap();
            assert_eq!((s.kind, s.ask), (kind, ask), "{name}");
        }
        assert!(run(
            &call(
                "read_file",
                json!({"path": "src/a.txt", "offset": 2, "limit": 1})
            ),
            &d,
            &never
        )
        .unwrap()
        .contains("2\ttwo needle"));
        assert_eq!(
            run(&call("list_files", json!({"path": "."})), &d, &never).unwrap(),
            "src/"
        );
        assert!(run(&call("search", json!({"text": "needle"})), &d, &never)
            .unwrap()
            .starts_with("src/a.txt:2: two needle"));
        run(
            &call(
                "edit_file",
                json!({"path": "src/a.txt", "old_text": "two", "new_text": "2"}),
            ),
            &d,
            &never,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("src/a.txt")).unwrap(),
            "one\n2 needle\nthree\n"
        );
        assert!(run(
            &call(
                "edit_file",
                json!({"path": "src/a.txt", "old_text": "zzz", "new_text": "y"})
            ),
            &d,
            &never
        )
        .unwrap_err()
        .contains("not in src/a.txt"));
        run(
            &call(
                "write_file",
                json!({"path": "new/b.txt", "content": "hello\n"}),
            ),
            &d,
            &never,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("new/b.txt")).unwrap(),
            "hello\n"
        );
        let ran = run(
            &call(
                "run_command",
                json!({"command": "echo out; echo err >&2; exit 3"}),
            ),
            &d,
            &never,
        )
        .unwrap();
        assert!(
            ran.contains("out") && ran.contains("err") && ran.ends_with("(exit code 3)"),
            "{ran}"
        );
        let stopped = run(
            &call("run_command", json!({"command": "sleep 20"})),
            &d,
            &|| true,
        )
        .unwrap();
        assert!(
            stopped.contains("stopped, as the person asked"),
            "{stopped}"
        );
        assert!(shown(&call("delete_everything", json!({})), &d)
            .unwrap_err()
            .contains("no tool called"));
        assert!(shown(
            &Call {
                id: "x".into(),
                name: "read_file".into(),
                args: "not json".into(),
                extra: None,
            },
            &d
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_a_tool_gives_back_is_cut_to_its_room() {
        assert_eq!(clip("abc", 5), "abc");
        assert!(clip(&"x".repeat(50), 10).starts_with("xxxxxxxxxx\n(cut: 50"));
        assert!(tail(&"ab".repeat(10), 4).ends_with("abab"));
        assert_eq!(definitions().as_array().unwrap().len(), 6);
    }
}
