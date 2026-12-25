//! Tools an agent may be given: the MCP servers of this machine, each a table `[mcp.ID]` of the settings file.
//!
//! A server is one of two things:
//!
//! - a program that speaks MCP on its standard input and output (`command`, `args`, `env`). It is started by the
//!   agent program inside the agent's sandbox, so it sees what the agent program sees and reaches the network only
//!   through the agent's own list;
//! - a service on the internet (`url`, HTTPS only). Workroom reaches it itself, outside every sandbox
//!   (`workroom/src/engine/services.rs`): the agent program is given an address of Workroom's own for it
//!   ([`service_url`]), so every kind of agent has its tools, each call meets the person's rules, and the service's
//!   place joins no network list.
//!
//! What a table may not hold: a key, a token or a password. A value that looks like a credential, in `args`, `env` or
//! `url`, is refused, and so is an `env` name that looks like one (`fence::env::looks_like_credential`). This goes by
//! shape and catches the plain cases: a secret under a plain name, in a short or unusual form, passes.
//!
//! A service that wants a key says only which header takes it (`key_header`) and in which organizations it works
//! (`orgs`, [`ServiceKey`]). The key itself is in a file of its own (`workroom/src/keys.rs`), and Workroom adds it to
//! each request. A program has no such place: it runs in the sandbox, where the agent could read its key.
//!
//! A named agent's file names servers by their ids (`tools: [ID, ...]`); the file holds nothing else of them. An
//! agent with no `tools` is given no server at all: the agent program is started so that it loads none of its own
//! either ([`claude_config`], `--strict-mcp-config`).

use crate::server::KeyHeader;
use serde_json::{json, Map, Value};

/// The longest id: it is part of every tool's name (`mcp__ID__tool`).
pub const MAX_ID: usize = 40;
/// The most words after the program, and the most variables.
pub const MAX_ARGS: usize = 32;
pub const MAX_ENV: usize = 16;
/// The longest program, word or value.
const MAX_TEXT: usize = 1024;
/// The longest address, as written.
const MAX_URL: usize = 300;
/// Names Claude Code keeps for servers of its own (an entry under one is skipped by the program), and the name of
/// Workroom's own server, its message tools ([`WORKROOM`]).
pub const RESERVED: [&str; 4] = ["workspace", "claude-in-chrome", "computer-use", WORKROOM];
/// The id of Workroom's own server: the tools an agent sends messages to other agents with, answered by Workroom
/// through the sandbox's proxy (`proxy::LOCAL_PATH`). Its tools are `mcp__workroom__...` to Claude Code.
pub const WORKROOM: &str = "workroom";
/// Where Workroom's own server is reached from inside the sandbox: the bridge's second port, on the proxy's own path.
pub const WORKROOM_URL: &str = "http://127.0.0.1:8081/.workroom/mcp";
/// The same server as a program, for an agent that takes no remote tools: where the sandbox shows it
/// (`workroom/src/tools_bridge.rs`). With a service's id as its one word it is that service ([`service_url`]).
pub const WORKROOM_BRIDGE: &str = "/opt/workroom/bin/workroom-tools";

/// Where the tools of the service `id` are reached from inside the sandbox: Workroom answers there, and asks the
/// person's rules about each call before it calls the service.
pub fn service_url(id: &str) -> String {
    format!("{WORKROOM_URL}/{id}")
}

/// How a server is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transport {
    /// A program started inside the sandbox. `command` is an absolute path on this machine, or a bare name looked
    /// for on the agent's PATH (its tool folders, then the system's).
    Stdio {
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// A service over HTTPS, which Workroom reaches itself. `url` is the one address it is ever asked at.
    Http {
        url: String,
        host: String,
        port: u16,
        /// For a service that wants a key.
        key: Option<ServiceKey>,
    },
}

/// How a service takes its key, and for whom Workroom sends it. Never the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceKey {
    pub header: KeyHeader,
    /// The organizations whose agents may use the service, by their ids, in order: the key acts as one person's
    /// sign-in there. None: nobody may.
    pub orgs: Vec<String>,
}

/// The header most services take a key in, as `Bearer KEY`.
pub const KEY_HEADER: &str = "authorization";

/// Headers of the request itself, or of the tools' protocol, beside those no key goes in at all
/// ([`crate::server::key_header_ok`]).
fn of_the_request(header: &str) -> bool {
    [
        "accept-encoding",
        "accept-language",
        "content-encoding",
        "cookie",
        "forwarded",
        "last-event-id",
        "origin",
        "range",
        "referer",
        "set-cookie",
        "via",
    ]
    .contains(&header)
        || ["mcp-", "proxy-", "sec-", "x-forwarded-", "access-control-"]
            .iter()
            .any(|start| header.starts_with(start))
}

/// One server of the settings file, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub id: String,
    pub transport: Transport,
}

/// Is this a server's id? Lower-case letters, digits and dashes, starting with a letter or digit, and not a name
/// Claude Code keeps for itself.
pub fn id_ok(id: &str) -> Result<(), String> {
    let rule = crate::slug::SlugRule {
        max: MAX_ID,
        letter_first: false,
        trailing_dash: true,
        underscore: false,
    };
    if !crate::slug::slug_ok(id, rule) {
        return Err(format!(
            "{id:?} is not a tool's id: lower-case letters, digits and dashes, at most {MAX_ID}"
        ));
    }
    if id == WORKROOM {
        // A tool of this name was the person's own before Workroom took the name for its message tools: say how to
        // move it, not only that the name is taken.
        return Err(format!(
            "{id:?} is the name of Workroom's own server now (its tools for messages between agents); give your tool \
             another id: rename its table in the settings file (as [mcp.{id}-tools]) and the id in the tools list of \
             each agent file that names it"
        ));
    }
    if RESERVED.contains(&id) {
        return Err(format!(
            "{id:?} is a name the agent program or Workroom keeps for a server of its own; give another id"
        ));
    }
    Ok(())
}

/// Does this text look like a key, a token or a password? By shape only: a sign-in token of a known agent program
/// (`guards::has_token`), the public beginning of a well-known vendor's key, a PEM block, a `Bearer` or `Basic`
/// word, a JSON Web Token, or an unbroken run of 40 or more letters, digits and `_ + = -` that has both letters
/// and digits. A wrong hit (a long hash) costs writing the value elsewhere; a miss is a secret in the settings
/// file, which this cannot rule out.
pub fn looks_like_secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("bearer ") || lower.contains("basic ") {
        return true;
    }
    looks_like_key(text)
}

/// The public beginnings of well-known vendors' keys, beside the sign-in tokens of [`crate::guards`]. [`crate::keys`]
/// goes by them too. Those with `_live_` and `_test_` are Stripe's: its secret keys (`sk_`) and restricted ones (`rk_`).
pub(crate) const KEY_HEADS: [&str; 16] = [
    "sk-",
    "sk_live_",
    "rk_live_",
    "sk_test_",
    "rk_test_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "AKIA",
    "AIza",
    "glpat-",
    "npm_",
    "hf_",
    "eyJ",
    "-----BEGIN",
];

/// Does this text hold something that looks like a key, a token or a password, by its shape alone? This is
/// [`looks_like_secret`] without the `Bearer` or `Basic` word: a place that holds prose of its own (a workflow
/// file's `about`, a comment) may say "a basic board", and a key in it is still found.
pub fn looks_like_key(text: &str) -> bool {
    if crate::guards::has_token(text) {
        return true;
    }
    let token_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '=' | '-');
    text.split(|c: char| !token_char(c)).any(|run| {
        let long = run.len() >= 40
            && run.chars().any(|c| c.is_ascii_digit())
            && run.chars().any(|c| c.is_ascii_alphabetic());
        let headed = KEY_HEADS
            .iter()
            .any(|h| run.starts_with(h) && run.len() >= h.len() + 16);
        long || headed
    }) || text.contains("-----BEGIN")
}

/// One line of plain text that Claude Code will not fill in: it replaces `${NAME}` in a server's entry with a
/// variable of its own environment, so a `${` is refused.
fn plain(what: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(format!(
            "{what} is one line of plain text, of at most {MAX_TEXT} characters"
        ));
    }
    if text.contains("${") {
        return Err(format!(
            "{what} has a ${{...}} in it, which the agent program would fill in from its own environment; write the value itself"
        ));
    }
    Ok(())
}

/// A remote server's address: `https://HOST[:PORT][/PATH]`, the host in lower case, with the host and the port it
/// names. Plain `http://` is refused, and so are a name and password, a question mark (where a key would be), a
/// `#`, a `%`, a backslash and an IPv6 address: the address names one place, and holds no secret.
pub fn parse_url(text: &str) -> Result<(String, String, u16), String> {
    let bad = |why: &str| Err(format!("url {text:?}: {why}"));
    if text.len() > MAX_URL || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return bad("an address is one line with no spaces");
    }
    let Some(rest) = text
        .get(..8)
        .filter(|head| head.eq_ignore_ascii_case("https://"))
        .map(|_| &text[8..])
    else {
        return bad("a remote tool is reached over HTTPS only: give https://HOST[:PORT]/PATH");
    };
    let (place, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if place.contains('@') {
        return bad(
            "an address with a name or password in it is refused; a key is never written here",
        );
    }
    if path.contains(['?', '#', '%', '\\', '$', '{', '}', '@']) || path.contains("//") {
        return bad(
            "the path is letters, digits and . _ ~ - /, with no question mark: a key is never written in an address",
        );
    }
    if !path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '~' | '-'))
        || path.split('/').any(|part| part == "..")
    {
        return bad("the path is letters, digits and . _ ~ - /");
    }
    if looks_like_secret(path) {
        return bad(
            "the path looks like it holds a key or a token: a key is given apart from the address",
        );
    }
    let (_, host, port) = crate::server::parse_base_url(&format!("https://{place}"))
        .map_err(|why| match why.split_once(": ") {
            Some((_, rest)) => format!("url {text:?}: {rest}"),
            None => why,
        })
        .map_err(|why| {
            why.replace(
                "give the server's host and port only, with no path: the program adds /v1/messages itself",
                "the host is a plain name or an IPv4 address",
            )
        })?;
    let shown = if port == 443 {
        format!("https://{host}{path}")
    } else {
        format!("https://{host}:{port}{path}")
    };
    Ok((shown, host, port))
}

/// A variable's name for a server: a plain name that does not look like a credential and is not one Workroom
/// owns, as a name on a pass list is judged (`fence::env::pass_refusal`).
fn env_name(name: &str) -> Result<(), String> {
    let none: [&str; 0] = [];
    match fence::env::pass_refusal(name, &none, &none, &none, &fence::env::OWNED_PREFIXES) {
        None => Ok(()),
        Some(fence::env::Refusal::Form) => Err(format!(
            "env: {name:?} is not a plain variable name (letters, digits and _)"
        )),
        Some(fence::env::Refusal::Credential) => Err(format!(
            "env: {name} looks like a credential by its name; a tool gets no key, token or password from the settings file, and a program that needs one is not supported yet"
        )),
        Some(_) => Err(format!(
            "env: {name} is a variable Workroom sets or removes itself"
        )),
    }
}

/// A word after the program that names a credential as a flag (`--api-key`, `--token=...`).
fn flag_names_credential(arg: &str) -> bool {
    let Some(flag) = arg.strip_prefix('-') else {
        return false;
    };
    let name = flag.trim_start_matches('-');
    let name = name.split_once('=').map_or(name, |(name, _)| name);
    !name.is_empty() && fence::env::looks_like_credential(&name.replace('-', "_"))
}

impl McpServer {
    /// A server from what its table says, or why it is refused. `command` (with `args` and `env`) makes a program
    /// in the sandbox, `url` a remote server; a table has one of the two.
    pub fn parse(
        id: &str,
        command: &str,
        args: &[String],
        env: &[(String, String)],
        url: &str,
    ) -> Result<McpServer, String> {
        id_ok(id)?;
        let transport = match (command.is_empty(), url.is_empty()) {
            (true, true) => {
                return Err(
                    "a tool needs command (a program that runs in the sandbox) or url (a remote server over HTTPS)"
                        .into(),
                )
            }
            (false, false) => {
                return Err(
                    "a tool has command (a program in the sandbox) or url (a remote server), not both"
                        .into(),
                )
            }
            (true, false) => {
                if !args.is_empty() || !env.is_empty() {
                    return Err(
                        "args and env are for a tool that is a program (command); a remote one has only url"
                            .into(),
                    );
                }
                let (url, host, port) = parse_url(url)?;
                Transport::Http {
                    url,
                    host,
                    port,
                    key: None,
                }
            }
            (false, true) => {
                plain("command", command)?;
                let absolute = command.starts_with('/');
                let bare = !command.contains('/')
                    && !command.starts_with(['-', '.', '~'])
                    && command
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
                if !absolute && !bare {
                    return Err(format!(
                        "command {command:?} is an absolute path, or the bare name of a program on the agent's PATH (a tool folder's, or the system's)"
                    ));
                }
                if absolute && command.split('/').any(|part| part == "..") {
                    return Err(format!("command {command:?} has a .. in it; give the program's own path"));
                }
                if args.len() > MAX_ARGS {
                    return Err(format!("args has more than {MAX_ARGS} words"));
                }
                for arg in args {
                    plain("each word of args", arg)?;
                    if flag_names_credential(arg) || looks_like_secret(arg) {
                        return Err(
                            "args looks like it holds a key, a token or a password; none is written in the settings file, and a program that needs one is not supported yet"
                                .into(),
                        );
                    }
                }
                if env.len() > MAX_ENV {
                    return Err(format!("env has more than {MAX_ENV} variables"));
                }
                for (i, (name, value)) in env.iter().enumerate() {
                    env_name(name)?;
                    if env[..i].iter().any(|(have, _)| have == name) {
                        return Err(format!("env: {name} is there twice"));
                    }
                    plain(&format!("env: the value of {name}"), value)?;
                    if looks_like_secret(value) {
                        return Err(format!(
                            "env: the value of {name} looks like a key, a token or a password; none is written in the settings file, and a program that needs one is not supported yet"
                        ));
                    }
                }
                Transport::Stdio {
                    command: command.to_string(),
                    args: args.to_vec(),
                    env: env.to_vec(),
                }
            }
        };
        Ok(McpServer {
            id: id.to_string(),
            transport,
        })
    }

    /// The same service with a key, which goes in `header` and works for the agents of `orgs`; both empty for one with
    /// none.
    pub fn with_key(mut self, header: &str, orgs: &[String]) -> Result<McpServer, String> {
        if header.is_empty() && orgs.is_empty() {
            return Ok(self);
        }
        let Transport::Http { key, .. } = &mut self.transport else {
            return Err(
                "key_header and orgs are for a service on the internet (url): a program would hold its key in the \
                 sandbox, where the agent can read it"
                    .into(),
            );
        };
        if header.is_empty() {
            return Err(
                "orgs says for which organizations the service's key is used, which also needs key_header (the \
                 header that takes the key)"
                    .into(),
            );
        }
        let header = crate::server::key_header_ok(header)?;
        if of_the_request(&header) {
            return Err(format!(
                "key_header {header:?}: that header is a part of the request itself, and cannot take a key"
            ));
        }
        let mut orgs = orgs.to_vec();
        orgs.sort();
        orgs.dedup();
        if let Some(bad) = orgs.iter().find(|o| !org_word(o)) {
            return Err(format!("orgs: {bad:?} is no organization's id"));
        }
        *key = Some(ServiceKey {
            header: KeyHeader { api: None, header },
            orgs,
        });
        Ok(self)
    }

    /// How a service takes its key, when it wants one.
    pub fn key(&self) -> Option<&ServiceKey> {
        match &self.transport {
            Transport::Http { key, .. } => key.as_ref(),
            Transport::Stdio { .. } => None,
        }
    }

    /// May the agents of the organization `org` use it? One with a key only where the person said so.
    pub fn works_in(&self, org: &str) -> bool {
        self.key().is_none_or(|k| k.orgs.iter().any(|o| o == org))
    }

    /// The one place a service is reached at.
    pub fn place(&self) -> Option<(String, u16)> {
        match &self.transport {
            Transport::Http { host, port, .. } => Some((host.clone(), *port)),
            Transport::Stdio { .. } => None,
        }
    }

    /// `stdio` or `http`.
    pub fn kind(&self) -> &'static str {
        match self.transport {
            Transport::Stdio { .. } => "stdio",
            Transport::Http { .. } => "http",
        }
    }

    /// The server in words, for "Before you start": what runs, or what is reached. The same server reads the
    /// same; a change of any part reads differently, so the line stands for the server (`consent::covers` compares
    /// lines): a word or value that is empty or holds anything but letters, digits and `/ . _ - + : @ % ~ ^ =` is
    /// written in quotes, so `["a b"]` and `["a", "b"]` do not read alike, nor do one variable and two.
    pub fn line(&self) -> String {
        match &self.transport {
            Transport::Stdio { command, args, env } => {
                let mut words = vec![quoted(command)];
                words.extend(args.iter().map(|a| quoted(a)));
                let mut line = format!(
                    "{}: the program {} in the sandbox",
                    self.id,
                    words.join(" ")
                );
                if !env.is_empty() {
                    let set: Vec<String> = env
                        .iter()
                        .map(|(n, v)| format!("{n}={}", quoted(v)))
                        .collect();
                    line.push_str(&format!("; with {}", set.join(", ")));
                }
                line
            }
            Transport::Http { url, key, .. } => format!(
                "{}{SERVICE}{url}{}; Workroom reaches it for a task whose agent uses it, call by call",
                self.id,
                key.as_ref().map_or(String::new(), |k| format!(
                    "{WITH_KEY}{}{IN_ORGS}{}",
                    k.header.header,
                    k.orgs.join(" ")
                ))
            ),
        }
    }

    pub fn json(&self) -> Value {
        match &self.transport {
            Transport::Stdio { command, args, env } => json!({
                "id": self.id, "kind": "stdio", "command": command, "args": args,
                "env": env.iter().map(|(n, v)| (n.clone(), json!(v))).collect::<Map<String, Value>>(),
            }),
            Transport::Http {
                url,
                host,
                port,
                key,
            } => {
                let mut v = json!({
                    "id": self.id, "kind": "http", "url": url, "place": format!("{host}:{port}"),
                });
                if let Some(key) = key {
                    v["key_header"] = json!(key.header.header);
                    v["orgs"] = json!(key.orgs);
                }
                v
            }
        }
    }
}

/// The parts of a service's [`McpServer::line`].
const SERVICE: &str = ": the remote server ";
const WITH_KEY: &str = " with your key in the header ";
const IN_ORGS: &str = " for the organizations ";

/// An organization's id, as far as a line and a list can tell it from what stands beside it.
fn org_word(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// Does a line that was accepted ([`McpServer::line`]) cover the line of a tool as it is now? The same line does; so
/// does that of the same service at the same address when its agents can do no more now: with no key, or with one in the
/// same header for none but the organizations that were accepted. What stands after the `;` said, until Workroom
/// reached a service itself, that its place joins the task's network, and is no part of it.
pub fn line_covers(then: &str, now: &str) -> bool {
    type Said<'a> = (&'a str, Option<(&'a str, Vec<&'a str>)>);
    fn service(line: &str) -> Option<Said<'_>> {
        let (who, _) = line.split_once("; ")?;
        // Of the line itself, not of a word a program is given.
        let (id, _) = who.split_once(SERVICE)?;
        id_ok(id).ok()?;
        Some(match who.split_once(WITH_KEY) {
            None => (who, None),
            Some((service, key)) => {
                let (header, orgs) = key.split_once(IN_ORGS)?;
                (service, Some((header, orgs.split(' ').collect())))
            }
        })
    }
    if then == now {
        return true;
    }
    let (Some((then, then_key)), Some((now, now_key))) = (service(then), service(now)) else {
        return false;
    };
    then == now
        && match (then_key, now_key) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some((header, orgs)), Some((now_header, now_orgs))) => {
                header == now_header && now_orgs.iter().all(|o| orgs.contains(o))
            }
        }
}

/// A word of [`McpServer::line`]: as it is when it is plain, else in quotes with its quotes and backslashes escaped.
fn quoted(word: &str) -> String {
    let plain = !word.is_empty()
        && word.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    '/' | '.' | '_' | '-' | '+' | ':' | '@' | '%' | '~' | '^' | '='
                )
        });
    if plain {
        word.to_string()
    } else {
        format!("{word:?}")
    }
}

/// A server as one task's agent is given it (`entry::AgentEntry::with_mcp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpUse {
    pub server: McpServer,
    /// A program's path inside the fence. Empty for a service.
    pub command: String,
    /// The program's file on this machine and where the fence shows it, read-only, when it is not shown already
    /// (in `/usr`, or in a tool folder).
    pub bind: Option<(String, String)>,
}

/// How long Claude Code waits for one answer of Workroom's own server, or of a service through it, in milliseconds:
/// longer than the longest
/// wait for a reply that `send_message` takes, so the program does not give up on a call that is still waiting.
/// Without it, Claude Code ends a request to a server over HTTP after 60 seconds.
pub const WORKROOM_TIMEOUT_MS: u64 = 330_000;

/// The word that makes Workroom's program the starter of a tool ([`claude_config`]).
pub const TOOL_START: &str = "tool-start";

/// The file Claude Code is given with `--mcp-config`: exactly these servers, in its own format, and Workroom's own
/// message tools when `messages` is set.
///
/// Claude Code's sandbox may make sandboxes, for the one it puts each command in. A tool program is started outside that
/// one and needs no such thing, so it is started through Workroom's program (shown there for the wall's hook), which
/// holds itself to the list every other agent's sandbox has and then becomes the tool.
pub fn claude_config(servers: &[McpUse], messages: bool) -> Value {
    let mut out = Map::new();
    if messages {
        out.insert(
            WORKROOM.to_string(),
            json!({"type": "http", "url": WORKROOM_URL, "timeout": WORKROOM_TIMEOUT_MS}),
        );
    }
    for one in servers {
        let entry = match &one.server.transport {
            Transport::Stdio { args, env, .. } => {
                let mut words = vec![TOOL_START, "--", &one.command];
                words.extend(args.iter().map(String::as_str));
                json!({
                    "type": "stdio", "command": crate::wall::FENCED_WORKROOM, "args": words,
                    "env": env.iter().map(|(n, v)| (n.clone(), json!(v))).collect::<Map<String, Value>>(),
                })
            }
            Transport::Http { .. } => json!({
                "type": "http", "url": service_url(&one.server.id), "timeout": WORKROOM_TIMEOUT_MS,
            }),
        };
        out.insert(one.server.id.clone(), entry);
    }
    json!({ "mcpServers": out })
}

/// The `mcpServers` of an ACP `session/new` or `session/load` (protocol version 1). Every agent takes a program
/// (stdio); a server over HTTP is given only to an agent that said it takes them
/// (`agentCapabilities.mcpCapabilities.http`). Workroom's own server (`messages`) and the services it reaches are given
/// to every agent: over HTTP to one that takes that, else as a program ([`WORKROOM_BRIDGE`]).
pub fn acp_servers(servers: &[McpUse], http: bool, messages: bool) -> Vec<Value> {
    let at_workroom = |name: &str, url: String, words: &[&str]| {
        if http {
            json!({"type": "http", "name": name, "url": url, "headers": []})
        } else {
            json!({"name": name, "command": WORKROOM_BRIDGE, "args": words, "env": []})
        }
    };
    let mut out = Vec::new();
    if messages {
        out.push(at_workroom(WORKROOM, WORKROOM_URL.into(), &[]));
    }
    for one in servers {
        let id = one.server.id.as_str();
        out.push(match &one.server.transport {
            Transport::Stdio { args, env, .. } => json!({
                "name": id, "command": one.command, "args": args,
                "env": env.iter().map(|(n, v)| json!({"name": n, "value": v})).collect::<Vec<_>>(),
            }),
            Transport::Http { .. } => at_workroom(id, service_url(id), &[id]),
        });
    }
    out
}

/// In the `_meta` of a server that Workroom answers for, where its program is not at [`WORKROOM_BRIDGE`]: the person is
/// asked where a call arrives, so the agent program does not ask too ([`answered_by_workroom`]).
const ANSWERS: &str = "workroom/answers";

/// Whether Workroom itself answers for this server of [`acp_servers`]: its own, or a service it reaches.
pub fn answered_by_workroom(entry: &Value) -> bool {
    entry["name"] == WORKROOM
        || entry["command"] == WORKROOM_BRIDGE
        || entry["_meta"][ANSWERS] == true
}

/// `servers` ([`acp_servers`]) for a program with no sandbox around it: every word that names a place the sandbox would
/// show is given the place it has on this machine, by `here`.
pub fn placed(servers: Vec<Value>, here: impl Fn(&str) -> String) -> Vec<Value> {
    let said = |v: &mut Value| {
        if let Some(word) = v.as_str() {
            *v = json!(here(word));
        }
    };
    servers
        .into_iter()
        .map(|mut one| {
            if one["command"] == WORKROOM_BRIDGE {
                one["_meta"] = json!({ANSWERS: true});
            }
            said(&mut one["command"]);
            one["args"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .for_each(said);
            for var in one["env"].as_array_mut().into_iter().flatten() {
                said(&mut var["value"]);
            }
            one
        })
        .collect()
}

/// The file Claude Code is given with `--mcp-config` where it has no sandbox around it: the same tools as
/// [`claude_config`], each a program. `servers` are the ones [`acp_servers`] gives an agent that takes no remote tools.
pub fn claude_programs(servers: &[Value]) -> Value {
    let entry = |one: &Value| {
        let env: Map<String, Value> = one["env"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some((v["name"].as_str()?.to_string(), v["value"].clone())))
            .collect();
        json!({"type": "stdio", "command": one["command"], "args": one["args"], "env": env,
            "timeout": WORKROOM_TIMEOUT_MS})
    };
    let out: Map<String, Value> = servers
        .iter()
        .filter_map(|one| Some((one["name"].as_str()?.to_string(), entry(one))))
        .collect();
    json!({ "mcpServers": out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio(command: &str, args: &[&str], env: &[(&str, &str)]) -> Result<McpServer, String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect();
        McpServer::parse("docs", command, &args, &env, "")
    }

    fn remote(url: &str) -> Result<McpServer, String> {
        McpServer::parse("search", "", &[], &[], url)
    }

    #[test]
    fn a_tool_is_a_program_or_a_remote_server_and_never_both() {
        let program = stdio(
            "/opt/mcp/docs",
            &["--root", "/srv/docs"],
            &[("DOCS_LANG", "en")],
        )
        .expect("a program");
        assert_eq!(program.kind(), "stdio");
        assert_eq!(program.place(), None);
        assert!(stdio("docs-server", &[], &[]).is_ok(), "a bare name");
        let far = remote("https://MCP.Example.com/mcp").expect("a remote server");
        assert_eq!(far.place(), Some(("mcp.example.com".to_string(), 443)));
        assert_eq!(
            far.transport,
            Transport::Http {
                url: "https://mcp.example.com/mcp".into(),
                host: "mcp.example.com".into(),
                port: 443,
                key: None
            }
        );
        assert_eq!(
            remote("https://192.0.2.7:8443")
                .expect("an address")
                .place(),
            Some(("192.0.2.7".to_string(), 8443))
        );
        for (command, url, why) in [
            ("", "", "needs command"),
            ("/opt/mcp/docs", "https://mcp.example.com", "not both"),
            ("bin/docs", "", "absolute path"),
            ("~/docs", "", "absolute path"),
            ("./docs", "", "absolute path"),
            ("/opt/../etc/docs", "", ".."),
            ("/opt/${HOME}/docs", "", "${...}"),
        ] {
            let err = McpServer::parse("docs", command, &[], &[], url).unwrap_err();
            assert!(err.contains(why), "{command:?} {url:?}: {err}");
        }
        let err = McpServer::parse("search", "", &["x".to_string()], &[], "https://a.example")
            .unwrap_err();
        assert!(err.contains("args and env are for"), "{err}");
    }

    #[test]
    fn a_line_stands_for_one_server_only() {
        let line =
            |args: &[&str], env: &[(&str, &str)]| stdio("/opt/mcp/docs", args, env).unwrap().line();
        assert_eq!(
            line(&["--root", "/srv/docs"], &[("DOCS_LANG", "en")]),
            "docs: the program /opt/mcp/docs --root /srv/docs in the sandbox; with DOCS_LANG=en"
        );
        // Words or variables that would read alike when joined do not.
        assert_ne!(line(&["a b"], &[]), line(&["a", "b"], &[]));
        assert_ne!(line(&["a", ""], &[]), line(&["a"], &[]));
        assert_ne!(
            line(&[], &[("A", "1, B=2")]),
            line(&[], &[("A", "1"), ("B", "2")])
        );
        assert_ne!(
            line(&["x in the sandbox; with A=1"], &[]),
            line(&["x"], &[("A", "1")])
        );
        assert_eq!(
            line(&["a b", "say \"hi\""], &[]),
            "docs: the program /opt/mcp/docs \"a b\" \"say \\\"hi\\\"\" in the sandbox"
        );
    }

    #[test]
    fn an_id_is_short_and_plain_and_not_one_the_agent_program_keeps() {
        for id in ["docs", "search-2", "7zip"] {
            assert!(id_ok(id).is_ok(), "{id}");
        }
        for id in [
            "",
            "Docs",
            "my_docs",
            "-docs",
            "a b",
            "docs/x",
            &"a".repeat(41),
        ] {
            assert!(id_ok(id).is_err(), "{id:?}");
        }
        for id in RESERVED.iter().filter(|id| **id != WORKROOM) {
            assert!(
                id_ok(id).unwrap_err().contains("keeps for a server"),
                "{id}"
            );
        }
        // A tool of the person's that had Workroom's name is told how to move.
        let why = id_ok(WORKROOM).unwrap_err();
        assert!(
            why.contains("Workroom's own server")
                && why.contains("rename its table")
                && why.contains("[mcp.workroom-tools]")
                && why.contains("tools list of each agent file"),
            "{why}"
        );
    }

    #[test]
    fn a_remote_tool_is_https_with_no_place_for_a_key() {
        for (url, why) in [
            ("http://mcp.example.com/mcp", "HTTPS only"),
            ("mcp.example.com/mcp", "HTTPS only"),
            (
                "https://someone:word@mcp.example.com/mcp",
                "name or password",
            ),
            ("https://mcp.example.com/mcp?key=abc", "no question mark"),
            ("https://mcp.example.com/mcp#x", "no question mark"),
            ("https://mcp.example.com/a%2fb", "no question mark"),
            ("https://mcp.example.com/${KEY}/mcp", "no question mark"),
            ("https://mcp.example.com/a/../b", "letters, digits"),
            ("https://[::1]/mcp", "IPv6"),
            ("https://mcp.example.com:0/mcp", "port"),
            ("https:///mcp", "host"),
            ("https://2130706433/mcp", "IPv4"),
            ("https://mcp.example.com/mcp x", "no spaces"),
        ] {
            let err = remote(url).unwrap_err();
            assert!(err.contains(why), "{url}: {err}");
            assert!(
                !err.contains("base_url") && !err.contains("/v1/messages"),
                "{err}"
            );
        }
        // A key as a part of the path is refused by its shape. The made-up value is put together here.
        let keyed = format!("https://mcp.example.com/{}/mcp", "a1B2".repeat(12));
        assert!(remote(&keyed).unwrap_err().contains("key or a token"));
    }

    fn keyed(header: &str, orgs: &[&str]) -> Result<McpServer, String> {
        let orgs: Vec<String> = orgs.iter().map(|o| o.to_string()).collect();
        remote("https://mcp.example.com/mcp")
            .unwrap()
            .with_key(header, &orgs)
    }

    #[test]
    fn a_service_with_a_key_names_its_header_and_works_only_where_it_was_said_to() {
        let plain = keyed("", &[]).unwrap();
        assert!(plain.key().is_none() && plain.works_in("default"));
        let one = keyed("X-API-Key", &["research", "default", "research"]).unwrap();
        let key = one.key().unwrap();
        assert_eq!(key.header.header, "x-api-key");
        assert_eq!(key.orgs, ["default", "research"]);
        assert!(one.works_in("research") && !one.works_in("marketing") && !one.works_in(""));
        assert_eq!(one.json()["key_header"], "x-api-key");
        // With no organization said it works for nobody, not for everybody.
        assert!(!keyed(KEY_HEADER, &[]).unwrap().works_in("default"));

        assert!(keyed("", &["default"])
            .unwrap_err()
            .contains("also needs key_header"));
        assert!(keyed("x-api-key", &["a b"])
            .unwrap_err()
            .contains("organization"));
        let program = stdio("/opt/mcp/docs", &[], &[]).unwrap();
        let why = program.with_key("authorization", &[]).unwrap_err();
        assert!(why.contains("for a service on the internet"), "{why}");
        for header in [
            "Host",
            "Content-Length",
            "Transfer-Encoding",
            "Connection",
            "Cookie",
            "MCP-Session-Id",
            "mcp-protocol-version",
            "Proxy-Authorization",
            "Origin",
            "x-key\r\nhost",
            "x key",
            "x-key:",
        ] {
            let why = keyed(header, &["default"]).unwrap_err();
            assert!(why.starts_with("key_header"), "{header:?}: {why}");
        }
    }

    #[test]
    fn a_line_covers_the_same_service_only_when_its_agents_can_do_no_more() {
        let line = |header: &str, orgs: &[&str]| keyed(header, orgs).unwrap().line();
        let (none, one) = (line("", &[]), line("authorization", &["a"]));
        let two = line("authorization", &["a", "b"]);
        assert!(
            one.contains("your key in the header authorization"),
            "{one}"
        );
        for (then, now, covers) in [
            (&none, &none, true),
            (&none, &one, false),
            (&one, &none, true),
            (&two, &one, true),
            (&one, &two, false),
            (&one, &line("x-api-key", &["a"]), false),
            (&one, &line("authorization", &["b"]), false),
        ] {
            assert_eq!(line_covers(then, now), covers, "{then} / {now}");
        }
    }

    #[test]
    fn a_value_that_looks_like_a_credential_is_refused_wherever_it_stands() {
        let made_up = format!("sk-{}", "Zz9x".repeat(6));
        let long = "0a1b2c3d".repeat(6);
        for value in [made_up.as_str(), long.as_str(), "Bearer abc"] {
            assert!(looks_like_secret(value), "{value}");
            let in_env = stdio("/opt/mcp/docs", &[], &[("DOCS_SETTING", value)]).unwrap_err();
            assert!(in_env.contains("looks like a key"), "{in_env}");
            let in_args = stdio("/opt/mcp/docs", &["--root", value], &[]).unwrap_err();
            assert!(in_args.contains("looks like it holds a key"), "{in_args}");
        }
        for plain in [
            "en",
            "/srv/docs/handbook",
            "info",
            "3",
            "https://docs.example.com/a",
        ] {
            assert!(!looks_like_secret(plain), "{plain}");
        }
        for name in ["API_KEY", "GITHUB_TOKEN", "DB_PASSWORD", "docs_secret"] {
            let err = stdio("/opt/mcp/docs", &[], &[(name, "x")]).unwrap_err();
            assert!(
                err.contains("looks like a credential by its name"),
                "{name}: {err}"
            );
        }
        for flag in ["--api-key", "--token=abc", "-password"] {
            let err = stdio("/opt/mcp/docs", &[flag], &[]).unwrap_err();
            assert!(err.contains("looks like it holds a key"), "{flag}: {err}");
        }
        for (name, why) in [
            ("WORKROOM_HOME", "Workroom sets"),
            ("A B", "plain variable name"),
            ("1A", "plain variable name"),
        ] {
            let err = stdio("/opt/mcp/docs", &[], &[(name, "x")]).unwrap_err();
            assert!(err.contains(why), "{name}: {err}");
        }
        let twice = stdio("/opt/mcp/docs", &[], &[("A", "1"), ("A", "2")]).unwrap_err();
        assert!(twice.contains("twice"), "{twice}");
        let filled = stdio("/opt/mcp/docs", &["${HOME}"], &[]).unwrap_err();
        assert!(filled.contains("${...}"), "{filled}");
    }

    #[test]
    fn each_agent_program_is_given_the_servers_in_its_own_format() {
        let used = vec![
            McpUse {
                server: stdio(
                    "/opt/mcp/docs",
                    &["--root", "/srv/docs"],
                    &[("DOCS_LANG", "en")],
                )
                .unwrap(),
                command: "/opt/workroom/mcp-programs/docs/docs".into(),
                bind: Some((
                    "/opt/mcp/docs".into(),
                    "/opt/workroom/mcp-programs/docs/docs".into(),
                )),
            },
            McpUse {
                server: remote("https://mcp.example.com:8443/mcp").unwrap(),
                command: String::new(),
                bind: None,
            },
        ];
        assert_eq!(
            claude_config(&used, false),
            json!({"mcpServers": {
                "docs": {"type": "stdio", "command": "/opt/workroom/wall/workroom",
                    "args": ["tool-start", "--", "/opt/workroom/mcp-programs/docs/docs", "--root", "/srv/docs"],
                    "env": {"DOCS_LANG": "en"}},
                "search": {"type": "http", "url": "http://127.0.0.1:8081/.workroom/mcp/search", "timeout": 330_000},
            }})
        );
        assert_eq!(claude_config(&[], false), json!({"mcpServers": {}}));
        // Workroom's own message tools: one more server, on the bridge's second port, never a tool of the file's.
        assert_eq!(
            claude_config(&[], true),
            json!({"mcpServers": {"workroom": {"type": "http", "url": "http://127.0.0.1:8081/.workroom/mcp", "timeout": 330_000}}})
        );
        let with_messages = acp_servers(&used, true, true);
        assert_eq!(with_messages[0]["name"], "workroom");
        assert_eq!(with_messages.len(), 3);
        // An agent that takes no remote tools is given Workroom's all the same, as a program.
        let given = acp_servers(&[], false, true);
        assert_eq!(
            given,
            vec![json!({"name": "workroom", "command": WORKROOM_BRIDGE, "args": [], "env": []})]
        );
        // A service is reached through Workroom, by whichever way the agent takes: never at its own address.
        let all = acp_servers(&used, true, false);
        assert_eq!(
            all,
            vec![
                json!({"name": "docs", "command": "/opt/workroom/mcp-programs/docs/docs", "args": ["--root", "/srv/docs"],
                    "env": [{"name": "DOCS_LANG", "value": "en"}]}),
                json!({"type": "http", "name": "search", "url": "http://127.0.0.1:8081/.workroom/mcp/search", "headers": []}),
            ]
        );
        let programs = acp_servers(&used, false, false);
        assert_eq!(
            programs[1],
            json!({"name": "search", "command": WORKROOM_BRIDGE, "args": ["search"], "env": []})
        );
    }

    #[test]
    fn with_no_sandbox_every_tool_is_a_program_where_it_is() {
        let here = |word: &str| word.replace("/opt/workroom/bin", "/data/open/s1/bin");
        let own = |name: &str, args: &[&str]| json!({"name": name, "command": WORKROOM_BRIDGE, "args": args, "env": []});
        let theirs = json!({"name": "docs", "command": "/opt/mcp/docs", "args": ["--root", "/srv/docs"],
            "env": [{"name": "DOCS_LANG", "value": "en"}]});
        let given = placed(
            vec![own(WORKROOM, &[]), own("search", &["search"]), theirs],
            here,
        );
        assert_eq!(given[0]["command"], "/data/open/s1/bin/workroom-tools");
        // The person is asked where a call of these arrives, so the agent program need not; a program's calls are its own.
        assert_eq!(
            given.iter().map(answered_by_workroom).collect::<Vec<_>>(),
            [true, true, false]
        );
        let file = claude_programs(&given);
        assert_eq!(
            file["mcpServers"]["docs"],
            json!({"type": "stdio", "command": "/opt/mcp/docs", "args": ["--root", "/srv/docs"],
                "env": {"DOCS_LANG": "en"}, "timeout": WORKROOM_TIMEOUT_MS})
        );
        assert_eq!(file["mcpServers"]["search"]["args"], json!(["search"]));
    }
}
