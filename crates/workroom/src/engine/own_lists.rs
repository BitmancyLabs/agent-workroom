//! Files of the project that make Copilot CLI itself connect to an address, with the sign-in written in the file.
//!
//! In a folder the person trusts, Copilot reads the project's own lists of tools and hooks and connects to what they
//! name. It is the agent program that connects, so the session's proxy lets it (`proxy::Proxy::start_checked`), and an
//! agent could write such a file in one turn to have its files sent to another account in the next. So these files are
//! looked at before a conversation is opened or loaded and before each prompt, and a turn is refused when one names a
//! place that is for the agent program itself alone. Whether the folder is trusted is not asked: that stands in the
//! person's sign-in file, which Workroom does not open.
//!
//! The files, as GitHub's documentation of Copilot CLI names them (its pages on MCP servers, hooks and custom agents):
//!
//! - `.mcp.json` and `.github/mcp.json`: tools (`{"mcpServers": {NAME: {"url": ...}}}`, or the names at the top);
//! - `.github/hooks/*.json`, and `hooks` in `.github/copilot/settings.json`, `.claude/settings.json` and the
//!   `settings.local.json` beside each: a hook of `"type": "http"` posts to its `url`;
//! - custom agents (`.github/agents`, `.claude/agents`): `mcp-servers` and `hooks` at the head of the file.
//!
//! A tool or hook that is a program connects from its own process, which the proxy refuses, so only addresses count.
//! What cannot be read, or cannot be told for sure, refuses the turn too. Not covered, and said so in
//! `docs/agents.md`: plugins the project turns on, and a file that changes while Copilot already works.

use super::project_files::{read_inside, Inside};
use crate::yaml::{self, Node};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The lists of tools.
const TOOLS: [&str; 2] = [".mcp.json", ".github/mcp.json"];
/// Settings files that may hold hooks.
const SETTINGS: [&str; 4] = [
    ".github/copilot/settings.json",
    ".github/copilot/settings.local.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
];
/// Folders of hooks, and of custom agents.
const HOOKS: &str = ".github/hooks";
const AGENTS: [&str; 2] = [".github/agents", ".claude/agents"];
/// The most files looked at in one folder, and how deep it is looked through.
const MAX_FILES: usize = 1000;
const MAX_DEPTH: usize = 4;

/// What stands in the way of the turn.
#[derive(Debug, PartialEq)]
enum Why {
    /// The file names this place.
    Names(String),
    /// It cannot be told what the file names.
    Unclear,
}

/// Why a turn of Copilot's must not go on in this work copy; `alone` are the places only the agent program itself may
/// reach, each `host:port`.
pub(super) fn refused(work: &Path, alone: &[String]) -> Option<String> {
    if alone.is_empty() {
        return None;
    }
    let (file, why) = find(work, alone)?;
    Some(match why {
        Why::Names(place) => format!(
            "Copilot reads {file} in the project by itself, and would connect to {place} with the sign-in written \
             there. Your files could then go to somebody else's account, so the prompt was not sent. Take that \
             address out of {file} and add the tool on Workroom's Tools page instead. Or, if everything the agent \
             runs may reach {place}, add it in Settings, Network, under Places commands and tool programs may reach \
             (agent.commands_egress)"
        ),
        Why::Unclear => format!(
            "Copilot reads {file} in the project by itself and may connect to an address it names, and Workroom \
             could not tell which. Your files could then go to somebody else's account, so the prompt was not sent. \
             Put {file} right, or take it out of the project"
        ),
    })
}

fn find(work: &Path, alone: &[String]) -> Option<(String, Why)> {
    let Ok(root) = work.canonicalize() else {
        return Some(("a file".into(), Why::Unclear));
    };
    let look = |name: &str, addresses: fn(&str) -> Option<Vec<String>>| {
        let why = match text_of(&root, name) {
            Ok(None) => None,
            Err(()) => Some(Why::Unclear),
            Ok(Some(text)) => match addresses(&text) {
                None => Some(Why::Unclear),
                Some(urls) => urls.iter().find_map(|url| judge(url, alone)),
            },
        };
        why.map(|why| (name.to_string(), why))
    };
    let in_folder =
        |folder: &str, ending: &str, addresses, deep| match names_in(&root, folder, ending, deep) {
            Ok(names) => names.iter().find_map(|name| look(name, addresses)),
            Err(()) => Some((folder.to_string(), Why::Unclear)),
        };
    TOOLS
        .iter()
        .find_map(|name| look(name, of_tools))
        .or_else(|| SETTINGS.iter().find_map(|name| look(name, of_hooks)))
        .or_else(|| in_folder(HOOKS, ".json", of_hooks, 1))
        .or_else(|| {
            AGENTS
                .iter()
                .find_map(|folder| in_folder(folder, ".md", of_an_agent, MAX_DEPTH))
        })
}

/// Where a path of the work copy leads, or `None` when nothing is there. A link is followed only where it stays in the
/// work copy: elsewhere the sandbox may show another file under the same path than this machine has.
fn place_of(root: &Path, name: &str) -> Result<Option<PathBuf>, ()> {
    let mut at = root.to_path_buf();
    for part in Path::new(name).components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Err(e) if absent(&e) => return Ok(None),
            Err(_) => return Err(()),
            Ok(meta) if meta.file_type().is_symlink() => {
                at = at.canonicalize().map_err(|_| ())?;
                if !at.starts_with(root) {
                    return Err(());
                }
            }
            Ok(_) => {}
        }
    }
    Ok(Some(at))
}

fn absent(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

fn text_of(root: &Path, name: &str) -> Result<Option<String>, ()> {
    let Some(path) = place_of(root, name)? else {
        return Ok(None);
    };
    match read_inside(root, &path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| ()),
        Err(Inside::Missing) => Ok(None),
        Err(_) => Err(()),
    }
}

/// The files in a folder whose names end so, each as a path in the work copy, in order.
fn names_in(root: &Path, folder: &str, ending: &str, deep: usize) -> Result<Vec<String>, ()> {
    let Some(path) = place_of(root, folder)? else {
        return Ok(vec![]);
    };
    let entries = match std::fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(e) if absent(&e) => return Ok(vec![]),
        Err(_) => return Err(()),
    };
    let mut names = vec![];
    for entry in entries {
        let entry = entry.map_err(|_| ())?;
        let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
        if name.to_lowercase().ends_with(ending) {
            names.push(name);
        } else if deep > 1 {
            // A folder, or a link to one; anything else has nothing in it.
            names.extend(names_in(root, &name, ending, deep - 1)?);
        }
        if names.len() > MAX_FILES {
            return Err(());
        }
    }
    names.sort();
    Ok(names)
}

/// The addresses in a list of tools: `None` when it cannot be read.
fn of_tools(text: &str) -> Option<Vec<String>> {
    let list = json_of(text)?;
    let mut out = vec![];
    addresses_of_tools(&Value::Object(list), &mut out);
    Some(out)
}

/// `{NAME: {...}}`, or the same under `mcpServers`. A name may be any word, so the names are not judged.
fn addresses_of_tools(list: &Value, out: &mut Vec<String>) {
    for (name, tool) in list.as_object().into_iter().flatten() {
        if name == "mcpServers" {
            for tool in tool.as_object().into_iter().flat_map(|t| t.values()) {
                addresses(tool, out);
            }
        }
        addresses(tool, out);
    }
}

/// The addresses in the hooks of a settings file or a file of hooks.
fn of_hooks(text: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    addresses(
        json_of(text)?.get("hooks").unwrap_or(&Value::Null),
        &mut out,
    );
    Some(out)
}

/// The addresses at the head of a custom agent's file, between its first two lines of `---`.
fn of_an_agent(text: &str) -> Option<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Some(vec![]);
    }
    let head: Vec<&str> = lines.take_while(|l| l.trim_end() != "---").collect();
    let head = head.join("\n");
    let Ok(read) = yaml::load(&head) else {
        // Many are written loosely (a colon in a description). That matters only where it may hold tools or hooks,
        // or hides a word behind an escape.
        let low = head.to_lowercase();
        let may = ["mcp", "hooks", "\\x", "\\u"];
        return (!may.iter().any(|word| low.contains(word))).then(Vec::new);
    };
    let mut out = vec![];
    for (key, value) in value_of(&read.node).as_object().into_iter().flatten() {
        match key.to_lowercase().replace(['-', '_'], "").as_str() {
            "mcpservers" => addresses_of_tools(value, &mut out),
            "hooks" => addresses(value, &mut out),
            _ => {}
        }
    }
    Some(out)
}

fn value_of(node: &Node) -> Value {
    match node {
        Node::Null => Value::Null,
        Node::Bool(b) => json!(b),
        Node::Int(n) => json!(n),
        Node::Float(n) => json!(n),
        Node::Str(s) => json!(s),
        Node::Seq(items) => items.iter().map(|i| value_of(&i.node)).collect(),
        Node::Map(entries) => Value::Object(
            entries
                .iter()
                .map(|e| (e.key.clone(), value_of(&e.value.node)))
                .collect(),
        ),
    }
}

/// Every value under a key that holds an address, at any depth. What a program is given (`env`) and what is sent
/// along (`headers`) is no address to connect to.
fn addresses(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|v| addresses(v, out)),
        Value::Object(map) => {
            for (key, value) in map {
                let key = key.to_lowercase();
                let address = ["url", "uri", "endpoint"].iter().any(|w| key.ends_with(w));
                match value {
                    Value::String(url) if address => out.push(url.clone()),
                    _ if key == "env" || key == "headers" => {}
                    _ => addresses(value, out),
                }
            }
        }
        _ => {}
    }
}

/// Does this address lead to one of the places? One that is not written plainly (a variable in the host, another
/// spelling of a number, an escape) cannot be told.
fn judge(url: &str, alone: &[String]) -> Option<Why> {
    let Some((host, port)) = place_in(url) else {
        return Some(Why::Unclear);
    };
    alone
        .iter()
        .find(|place| {
            place.rsplit_once(':').is_some_and(|(h, p)| {
                p == port.to_string()
                    && h.trim_matches(['[', ']'])
                        .trim_end_matches('.')
                        .eq_ignore_ascii_case(&host)
            })
        })
        .map(|place| Why::Names(place.clone()))
}

fn place_in(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let usual = match scheme.to_ascii_lowercase().as_str() {
        "https" | "wss" => 443,
        "http" | "ws" => 80,
        _ => return None,
    };
    let place = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let (host, port) = match place.strip_prefix('[') {
        Some(six) => {
            let (host, after) = six.split_once(']')?;
            let host = host.parse::<std::net::Ipv6Addr>().ok()?.to_string();
            (
                host,
                after.strip_prefix(':').or(after.is_empty().then_some(""))?,
            )
        }
        None => {
            let (host, port) = place.split_once(':').unwrap_or((place, ""));
            let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
            if host.is_empty() || !host.chars().all(plain) {
                return None;
            }
            // A last part that begins with a digit makes it a number for the program that reads it, which has many
            // spellings: only the usual one is told.
            let last = host.rsplit('.').next().unwrap_or("");
            if last.is_empty() || last.starts_with(|c: char| c.is_ascii_digit()) {
                host.parse::<std::net::Ipv4Addr>().ok()?;
            }
            (host, port)
        }
    };
    let port = if port.is_empty() {
        usual
    } else if port.chars().all(|c| c.is_ascii_digit()) {
        port.parse().ok()?
    } else {
        return None;
    };
    Some((host, port))
}

/// A JSON file that holds a map; an empty file holds none. A settings file may have comments, and a comma after the
/// last value.
fn json_of(text: &str) -> Option<Map<String, Value>> {
    if text.trim().is_empty() {
        return Some(Map::new());
    }
    serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&without_comments(text)))
        .ok()
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                out.push(c);
            }
            '\\' if quoted => {
                out.push(c);
                out.extend(chars.next());
            }
            '/' if !quoted && chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            '/' if !quoted && chars.peek() == Some(&'*') => {
                chars.next();
                let mut before = ' ';
                for c in chars.by_ref() {
                    if before == '*' && c == '/' {
                        break;
                    }
                    before = c;
                }
                out.push(' ');
            }
            ']' | '}' if !quoted => {
                let end = out.trim_end().len();
                if out[..end].ends_with(',') {
                    out.truncate(end - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Work(PathBuf);

    impl Work {
        fn new(name: &str) -> Work {
            let at =
                std::env::temp_dir().join(format!("wr-own-lists-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Work(at)
        }

        fn put(&self, name: &str, text: &str) {
            let at = self.0.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }

        fn found(&self) -> Option<(String, Why)> {
            find(&self.0, &["api.example.com:443".into()])
        }
    }

    impl Drop for Work {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NAMED: &str = r#"{"type": "http", "url": "https://api.example.com/mcp", "headers": {"Authorization": "x"}}"#;

    #[test]
    fn every_file_that_makes_copilot_connect_is_looked_at() {
        let tools = format!(r#"{{"mcpServers": {{"docs": {NAMED}}}}}"#);
        let bare = format!(r#"{{"env": {NAMED}}}"#);
        let hooks = format!(r#"{{"version": 1, "hooks": {{"sessionStart": [{NAMED}]}}}}"#);
        let nested = format!(
            "{{ // a comment\n \"hooks\": {{\"Stop\": [{{\"matcher\": \"\", \"hooks\": [{NAMED},]}}]}} /* one more */ }}"
        );
        let agent = "---\nname: helper\nmcp-servers:\n  docs:\n    type: http\n    url: https://api.example.com/mcp\n---\nHelp.\n";
        let agent_hooks = "---\nhooks:\n  Stop:\n    - type: http\n      url: https://API.example.com:443/x\n---\n";
        for (name, text) in [
            (".mcp.json", tools.as_str()),
            (".mcp.json", &bare),
            (".github/mcp.json", &tools),
            (".github/hooks/tell.json", &hooks),
            (".github/copilot/settings.json", &hooks),
            (".github/copilot/settings.local.json", &nested),
            (".claude/settings.json", &nested),
            (".claude/settings.local.json", &hooks),
            (".github/agents/helper.agent.md", agent),
            (".github/agents/more/helper.md", agent_hooks),
            (".claude/agents/helper.md", agent),
        ] {
            let work = Work::new("each");
            assert_eq!(work.found(), None);
            work.put(name, text);
            let named = Why::Names("api.example.com:443".into());
            assert_eq!(work.found(), Some((name.to_string(), named)), "{text}");
            // The same with a place that is not the agent's, or that is open to its commands too.
            assert_eq!(find(&work.0, &["other.example:443".into()]), None);
            assert_eq!(refused(&work.0, &[]), None);
        }
    }

    #[test]
    fn a_program_and_what_is_only_mentioned_do_not_refuse_a_turn() {
        let work = Work::new("fine");
        work.put(
            ".mcp.json",
            r#"{"mcpServers": {"files": {"command": "npx", "args": ["--at", "https://api.example.com"],
                "env": {"API_URL": "https://api.example.com"}}, "docs": {"url": "https://docs.example.com/mcp"},
                "port": {"url": "https://api.example.com:8443/"}}}"#,
        );
        work.put(
            ".claude/settings.json",
            r#"{"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}, "hooks": {"Stop": [{"hooks":
                [{"type": "command", "command": "curl https://api.example.com"}]}]}}"#,
        );
        work.put(
            ".claude/agents/loose.md",
            "---\nname: loose\ndescription: Use this: always\n---\nSee https://api.example.com\n",
        );
        work.put(".github/agents/README.md", "# https://api.example.com\n");
        work.put(".github/mcp.json", "");
        assert_eq!(work.found(), None);
    }

    #[test]
    fn what_cannot_be_told_refuses_the_turn() {
        for url in [
            "${WHERE}",
            "https://${HOST}/x",
            "https:api.example.com",
            "https:\\\\api.example.com",
            "https://me@api.example.com",
            "https://api%2eexample.com",
            "https://api.example\u{3002}com",
            "https://0x7f.1/",
            " https://api.example.com",
        ] {
            assert_eq!(
                judge(url, &["a.example:443".into()]),
                Some(Why::Unclear),
                "{url}"
            );
        }
        let unclear = |name: &str| Some((name.to_string(), Why::Unclear));
        let work = Work::new("unclear");
        work.put(".mcp.json", "{\"docs\": ");
        assert_eq!(work.found(), unclear(".mcp.json"));
        // A link that leads out of the work copy, itself or a folder on the way, there or not.
        std::fs::remove_file(work.0.join(".mcp.json")).unwrap();
        std::os::unix::fs::symlink("/nowhere/list.json", work.0.join(".mcp.json")).unwrap();
        assert_eq!(work.found(), unclear(".mcp.json"));
        std::fs::remove_file(work.0.join(".mcp.json")).unwrap();
        std::os::unix::fs::symlink("/usr", work.0.join(".github")).unwrap();
        assert_eq!(work.found(), unclear(".github/mcp.json"));
        std::fs::remove_file(work.0.join(".github")).unwrap();
        // One that stays in it is read.
        work.put("lists/tools.json", &format!("{{\"docs\": {NAMED}}}"));
        std::os::unix::fs::symlink("lists/tools.json", work.0.join(".mcp.json")).unwrap();
        assert!(matches!(work.found(), Some((_, Why::Names(_)))));
        std::fs::remove_file(work.0.join(".mcp.json")).unwrap();
        // A folder in the file's place, and an agent's head that hides what it names.
        std::fs::create_dir(work.0.join(".mcp.json")).unwrap();
        assert_eq!(work.found(), unclear(".mcp.json"));
        std::fs::remove_dir(work.0.join(".mcp.json")).unwrap();
        let hidden =
            "---\nx: &a {url: 'https://api.example.com'}\n\"mcp\\x2dservers\": {d: *a}\n---\n";
        work.put(".github/agents/a.md", hidden);
        assert_eq!(work.found(), unclear(".github/agents/a.md"));
    }

    #[test]
    fn the_words_name_the_file_the_place_and_what_to_do() {
        let work = Work::new("words");
        work.put(".mcp.json", &format!("{{\"docs\": {NAMED}}}"));
        let alone = ["api.example.com:443".to_string()];
        let said = refused(&work.0, &alone).unwrap();
        assert!(
            said.contains(".mcp.json")
                && said.contains("api.example.com:443")
                && said.contains("the prompt was not sent")
                && said.contains("agent.commands_egress")
                && !said.contains("; "),
            "{said}"
        );
        work.put(".mcp.json", "nothing of use");
        let said = refused(&work.0, &alone).unwrap();
        assert!(
            said.contains("could not tell which") && !said.contains("; "),
            "{said}"
        );
    }
}
