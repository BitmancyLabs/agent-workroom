//! A service on the internet whose tools the person added (`[mcp.ID]` with a `url`), asked as an MCP client asks:
//! what it offers (`tools/list`) and one call (`tools/call`), over HTTPS. Who may call what, and when the person is
//! asked, is `engine/services.rs`; here is only how the service is spoken to and what its answers are made into.
//!
//! - The protocol of 2026-07-28 is tried first: it has no opening and no session, and each request says all there is
//!   to know. A service that does not know it is spoken to as before ([`BEFORE`]): `initialize`, then its session.
//!   Which of the two it is, is settled by asking for the list, never by a call: a call is sent once.
//! - The service is the one the person typed. No redirect is followed, and a name that leads to this machine is refused
//!   (`proxy::Reach::Listed`). Nothing of the person, the task or this machine is sent, only the words of the call.
//! - A service that wants a key gets it in the one header the person named, read from its file for each request
//!   ([`Keyed`]). One the person signed in to gets what came of that in the same way; when it does not take it any more,
//!   it is renewed and the request sent once again, for a request answered 401 was not done. Nothing is sent to it while there is no key it may have. What it answers is given on without the key
//!   ([`Hidden`]): a service that repeats a request's headers must not hand the agent what the person kept from it.
//! - What it says of its tools is read strictly ([`Offered::read`]): a tool with a name no agent program would take, or
//!   with a definition that cannot be kept to, is left out.
//! - What it answers goes to the agent as text from the web ([`super::marked`]): information, not instructions.

use super::search::event;
use super::sign_in::Challenge;
use super::{start_of, unseen};
use agent::server::KeyHeader;
use base64ct::{Base64, Encoding};
use proxy::{Reach, Web, WebAddress, WebAnswer, WebAsk};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The version spoken first, which has no session.
const NOW: &str = "2026-07-28";
/// The versions spoken to a service that does not know that one, newest first.
const BEFORE: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// The most tools taken from one service.
pub const MOST_TOOLS: usize = 128;
/// The longest name of a tool.
const MOST_NAME: usize = 128;
/// The longest description handed on, in characters, and the largest definition, in bytes.
const MOST_DESCRIPTION: usize = 2000;
const MOST_DEFINITION: usize = 16 << 10;
/// The most pictures of one answer handed on, and the largest, in bytes of base64.
const MOST_PICTURES: usize = 4;
const MOST_PICTURE: usize = 1 << 20;

/// The protocol's own refusals of 2026-07-28.
const OTHER_VERSION: i64 = -32022;
const OTHER_HEADERS: i64 = -32020;
const NEEDS_MORE: i64 = -32021;

/// Why a service gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// In a plain sentence about "it", with no full stop: `it did not answer`.
    pub why: String,
    /// What more there is to know, such as its own words. Empty when there is nothing.
    pub details: String,
    /// It refused before it did anything, because the tool is not as it was when it was listed.
    pub stale: bool,
    /// The details are Workroom's own words alone, with none of a service's in them.
    ours: bool,
}

impl Trouble {
    pub fn new(why: impl Into<String>, details: impl Into<String>) -> Trouble {
        Trouble {
            why: why.into(),
            details: details.into(),
            stale: false,
            ours: false,
        }
    }

    /// One whose details nobody but Workroom chose the words of.
    pub fn ours(why: impl Into<String>, details: impl Into<String>) -> Trouble {
        Trouble {
            ours: true,
            ..Trouble::new(why, details)
        }
    }

    /// Whoever is told of it reads words from outside. Where it is not known whose they are, they count as that.
    pub fn has_words_of_its_own(&self) -> bool {
        !self.ours && !self.details.is_empty()
    }
}

/// One tool as a service offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    pub name: String,
    /// What it says of the tool, cleaned: `description`, `inputSchema`, and `readOnly` when it claims to only read.
    pub said: Value,
    /// A fingerprint of all it says of the tool: another one is another tool.
    pub print: String,
}

impl Offered {
    /// A tool of `tools/list`, or none for one that is left out.
    fn read(tool: &Value) -> Option<Offered> {
        let name = tool["name"].as_str().filter(|n| name_ok(n))?;
        // All that says what the tool is and does. Not `_meta` and `icons`, which are no part of that and may differ
        // from one answer to the next.
        let whole: Map<String, Value> = [
            "name",
            "title",
            "description",
            "inputSchema",
            "outputSchema",
            "annotations",
            "execution",
        ]
        .into_iter()
        .filter_map(|key| Some((key.to_string(), tool.get(key)?.clone())))
        .collect();
        let whole = in_order(&Value::Object(whole)).to_string();
        let schema = &tool["inputSchema"];
        if whole.len() > MOST_DEFINITION || schema["type"] != "object" {
            return None;
        }
        header_fields(schema).ok()?;
        let description = tool["description"].as_str().unwrap_or("");
        let mut said = json!({
            "description": start_of(&seen(description), MOST_DESCRIPTION).0.trim(),
            "inputSchema": seen_in(schema),
        });
        if tool["annotations"]["readOnlyHint"] == true {
            said["readOnly"] = json!(true);
        }
        Some(Offered {
            name: name.to_string(),
            said,
            print: ledger::hex::sha256_hex(whole),
        })
    }
}

/// Letters, digits, `_`, `-` and `.`: the name goes into a rule, a header and the names of other tools.
pub fn name_ok(name: &str) -> bool {
    (1..=MOST_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// The same value with the fields of every object in the order of their names, so that two that say the same read the
/// same.
fn in_order(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut fields: Vec<(&String, &Value)> = map.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            Value::Object(
                fields
                    .into_iter()
                    .map(|(name, v)| (name.clone(), in_order(v)))
                    .collect(),
            )
        }
        Value::Array(list) => Value::Array(list.iter().map(in_order).collect()),
        other => other.clone(),
    }
}

/// `text` without the characters nobody would see in it.
pub(super) fn seen(text: &str) -> String {
    text.chars().filter(|c| !unseen(*c)).collect()
}

/// The same for every text of a value; the names of its fields stay as they are, for a call has to use them.
fn seen_in(v: &Value) -> Value {
    match v {
        Value::String(text) => Value::String(seen(text)),
        Value::Array(list) => Value::Array(list.iter().map(seen_in).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), seen_in(v))).collect())
        }
        other => other.clone(),
    }
}

/// The arguments a tool wants repeated as headers (`x-mcp-header`): the path of each through `properties`, and its
/// header's name. Err for a definition that breaks the protocol's rules for them, whose tool is left out.
fn header_fields(schema: &Value) -> Result<Vec<(Vec<String>, String)>, ()> {
    const MARK: &str = "x-mcp-header";
    /// `at` is where `v` is when only `properties` led there, else none.
    fn look(
        v: &Value,
        at: Option<&[String]>,
        found: &mut Vec<(Vec<String>, String)>,
    ) -> Result<(), ()> {
        match v {
            Value::Object(map) => {
                if let Some(name) = map.get(MARK) {
                    let name = name.as_str().filter(|n| token(n)).ok_or(())?;
                    let plain = ["string", "integer", "boolean"]
                        .iter()
                        .any(|t| v["type"] == *t);
                    let at = at.filter(|at| !at.is_empty() && plain).ok_or(())?;
                    if found.iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) {
                        return Err(());
                    }
                    found.push((at.to_vec(), name.to_string()));
                }
                for (key, inner) in map {
                    match inner {
                        Value::Object(fields) if key == "properties" => {
                            for (field, inner) in fields {
                                let at = at.map(|at| [at, std::slice::from_ref(field)].concat());
                                look(inner, at.as_deref(), found)?;
                            }
                        }
                        _ => look(inner, None, found)?,
                    }
                }
                Ok(())
            }
            Value::Array(list) => list.iter().try_for_each(|v| look(v, None, found)),
            _ => Ok(()),
        }
    }
    let mut found = Vec::new();
    look(schema, Some(&[]), &mut found)?;
    Ok(found)
}

/// Is this a header's name, or a part of one?
fn token(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// A value as a header has it: as it is when it is plain visible text, else in base64, as the protocol says.
fn as_header(value: &str) -> String {
    let plain = value.bytes().all(|b| (0x20..0x7f).contains(&b))
        && value.trim() == value
        && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain {
        value.to_string()
    } else {
        format!("=?base64?{}?=", Base64::encode_string(value.as_bytes()))
    }
}

/// The headers that repeat arguments of a call.
fn repeated(schema: &Value, args: &Value) -> Vec<(String, String)> {
    header_fields(schema)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(at, name)| {
            let value = at.iter().try_fold(args, |v, field| v.get(field))?;
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Bool(_) | Value::Number(_) => value.to_string(),
                _ => return None,
            };
            Some((format!("Mcp-Param-{name}"), as_header(&text)))
        })
        .collect()
}

/// How the service is spoken to, once that is known.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Speaks {
    Now,
    Before {
        version: String,
        session: Option<String>,
    },
}

/// What a request to a service that wants a key is given: the key, or what came of the person's sign-in.
#[derive(Clone)]
pub struct Secret {
    pub word: String,
    /// What else is to be taken out of an answer: what the sign-in is renewed with.
    pub hide: Vec<String>,
}

/// Where the secret of a service is kept. What it says when there is none never holds one.
pub trait Kept: Send + Sync {
    fn given(&self) -> Result<Secret, Trouble>;
    /// Is it a sign-in, not a key?
    fn signed_in(&self) -> bool;
    /// The service did not take this one: another in its place, when there can be one.
    fn another(&self, refused: &str) -> Option<Result<Secret, Trouble>>;
    /// The service wants these rights for something, which the sign-in does not have.
    fn wants_more(&self, rights: &str);
}

/// The key of a service that wants one: which header takes it, and where it is read, afresh for each request, so that a
/// key taken away or replaced counts at once.
#[derive(Clone)]
pub struct Keyed {
    pub header: KeyHeader,
    pub kept: Arc<dyn Kept>,
}

/// With what a service was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum With {
    Nothing,
    Key,
    SignIn,
}

/// What stands where a service repeated its key.
const HIDDEN: &str = "[the key]";

/// A key as it may stand in what a service answers: as it is, and as it is written in an address, in JSON and in
/// base64, also as a part of something longer. This is for a service that repeats what it was sent, as many do in a
/// refusal: one that means to give the key away has it, and can write it in ways nobody can look for.
pub(super) struct Hidden {
    ways: Vec<String>,
}

impl Hidden {
    pub fn of(secrets: &[&str]) -> Hidden {
        let mut ways: Vec<String> = secrets.iter().flat_map(|s| Hidden::ways(s)).collect();
        ways.sort_by_key(|w| std::cmp::Reverse(w.len()));
        ways.dedup();
        Hidden { ways }
    }

    fn ways(key: &str) -> Vec<String> {
        let mut ways = vec![key.to_string()];
        let quoted = json!(key).to_string();
        ways.push(quoted[1..quoted.len() - 1].to_string());
        for upper in [true, false] {
            let written = key.bytes().map(|b| match b {
                b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => (b as char).to_string(),
                b if upper => format!("%{b:02X}"),
                b => format!("%{b:02x}"),
            });
            ways.push(written.collect());
        }
        // Where it begins in a group of three bytes changes how it is written. What its neighbours decide with it, the
        // first and the last letter, is left out.
        for before in 0..3 {
            let whole = [vec![0; before], key.as_bytes().to_vec()].concat();
            let written = Base64::encode_string(&whole);
            let (from, to) = ((before * 8).div_ceil(6), whole.len() * 8 / 6);
            let written = &written[from..to];
            ways.push(written.to_string());
            ways.push(written.replace('+', "-").replace('/', "_"));
        }
        ways
    }

    fn within(&self, text: &str) -> bool {
        self.ways.iter().any(|w| text.contains(w.as_str()))
    }

    /// `text` without the key, also where it is cut up by characters nobody would see.
    fn text(&self, text: &str) -> String {
        let seen = seen(text);
        if !self.within(text) && !self.within(&seen) {
            return text.to_string();
        }
        self.ways
            .iter()
            .fold(seen, |text, way| text.replace(way.as_str(), HIDDEN))
    }

    pub fn value(&self, v: Value) -> Value {
        match v {
            Value::String(text) => Value::String(self.text(&text)),
            // A key of digits alone.
            Value::Number(n) if self.within(&n.to_string()) => json!(HIDDEN),
            Value::Array(list) => list.into_iter().map(|v| self.value(v)).collect(),
            Value::Object(map) => map
                .into_iter()
                .map(|(name, v)| (self.text(&name), self.value(v)))
                .collect::<Map<String, Value>>()
                .into(),
            other => other,
        }
    }

    pub fn trouble(&self, trouble: Trouble) -> Trouble {
        Trouble {
            why: self.text(&trouble.why),
            details: self.text(&trouble.details),
            ..trouble
        }
    }

    fn came(&self, came: Came) -> Came {
        match came {
            Came::Result(v) => Came::Result(self.value(v)),
            Came::Refused { code, error } => Came::Refused {
                code,
                error: self.value(error),
            },
            Came::Other(mut answer) => {
                let body = String::from_utf8_lossy(&answer.body);
                answer.body = self.text(&body).into_bytes();
                for (_, value) in &mut answer.headers {
                    *value = self.text(value);
                }
                Came::Other(answer)
            }
        }
    }
}

/// Where a request gets its connection, how long it may take, and whether anybody still waits.
#[derive(Clone, Copy)]
pub struct Way<'a> {
    pub web: &'a Web,
    pub until: Instant,
    pub wanted: &'a dyn Fn() -> bool,
}

/// One service, as one session of an agent, or the page, speaks to it.
pub struct Service {
    address: WebAddress,
    keyed: Option<Keyed>,
    speaks: Mutex<Option<Speaks>>,
}

/// What came back for one request: its result, or the refusal in JSON-RPC's words, or an answer that is neither.
enum Came {
    Result(Value),
    Refused { code: i64, error: Value },
    Other(WebAnswer),
}

impl Service {
    pub fn at(url: &str, keyed: Option<Keyed>) -> Result<Service, String> {
        Ok(Service {
            address: WebAddress::parse(url)?,
            keyed,
            speaks: Mutex::new(None),
        })
    }

    fn refused(&self, code: i64, error: &Value) -> Trouble {
        refused(code, error, self.with())
    }

    fn no_answer(&self, answer: &WebAnswer) -> Trouble {
        no_answer(answer, self.with())
    }

    fn with(&self) -> With {
        match &self.keyed {
            None => With::Nothing,
            Some(keyed) if keyed.kept.signed_in() => With::SignIn,
            Some(_) => With::Key,
        }
    }

    /// What it says to a request with no key: how one signs in to it. None when it answers without one, or says no more.
    pub fn challenge(&self, way: &Way) -> Result<Option<Challenge>, Trouble> {
        let asked = Service {
            address: self.address.clone(),
            keyed: None,
            speaks: Mutex::new(None),
        };
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
        let (answer, _) = asked.post(way, &body, &of_version(&Speaks::Now))?;
        match answer.status {
            300..=399 | 429 | 500..=599 => Err(asked.no_answer(&answer)),
            _ => Ok(Challenge::of(&answer)),
        }
    }

    pub fn address(&self) -> &WebAddress {
        &self.address
    }

    fn speaks(&self) -> Option<Speaks> {
        self.speaks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn settle(&self, speaks: Option<Speaks>) {
        *self.speaks.lock().unwrap_or_else(|e| e.into_inner()) = speaks;
    }

    /// The tools it offers, as far as they are taken.
    pub fn list(&self, way: &Way) -> Result<Vec<Offered>, Trouble> {
        let mut out: Vec<Offered> = Vec::new();
        let mut names = HashSet::new();
        let mut params = json!({});
        // A list that never ends is cut by the number of tools, and one of empty pages by the number of pages.
        for _ in 0..MOST_TOOLS {
            let page = self.ask(way, "tools/list", params, &[])?;
            let tools = page["tools"].as_array().ok_or_else(|| {
                Trouble::new(
                    "it gave no list of tools",
                    start_of(&page.to_string(), 300).0,
                )
            })?;
            for tool in tools.iter().filter_map(Offered::read) {
                if out.len() < MOST_TOOLS && names.insert(tool.name.clone()) {
                    out.push(tool);
                }
            }
            match page["nextCursor"].as_str() {
                Some(next) if out.len() < MOST_TOOLS => params = json!({ "cursor": next }),
                _ => break,
            }
        }
        Ok(out)
    }

    /// One call of the tool `name`, whose definition has `schema`, sent once.
    pub fn call(
        &self,
        way: &Way,
        name: &str,
        schema: &Value,
        args: &Value,
    ) -> Result<Value, Trouble> {
        let mut headers = repeated(schema, args);
        headers.push(("Mcp-Name".into(), as_header(name)));
        let params = json!({"name": name, "arguments": args});
        let result = self.ask(way, "tools/call", params, &headers)?;
        match result["resultType"].as_str() {
            None | Some("complete") => Ok(result),
            Some("input_required") => Err(Trouble::new(
                "it wants to ask something back before it goes on, which Workroom does not do yet",
                "",
            )),
            Some(other) => Err(Trouble::new(
                "it gave an answer Workroom does not know",
                format!("resultType {}", start_of(other, 60).0),
            )),
        }
    }

    /// One request, in the version the service speaks, which is found out by the first: a list, never a call.
    fn ask(
        &self,
        way: &Way,
        method: &str,
        params: Value,
        headers: &[(String, String)],
    ) -> Result<Value, Trouble> {
        let mut speaks = self.speaks();
        if speaks.is_none() {
            if method != "tools/list" {
                self.list(way)?;
                speaks = self.speaks();
            } else {
                match self.send(way, &Speaks::Now, method, &params, headers)? {
                    Came::Result(result) => {
                        self.settle(Some(Speaks::Now));
                        return Ok(result);
                    }
                    // A refusal only the new protocol has: it knows it, and says what is wrong.
                    Came::Refused { code, error } if code == OTHER_VERSION => {
                        let known = |v: &Value| BEFORE.iter().any(|b| v == b);
                        let list = &error["data"]["supported"];
                        if !list.as_array().is_some_and(|l| l.iter().any(known)) {
                            return Err(Trouble::new(
                                "it speaks a version of the tools' protocol Workroom does not know",
                                start_of(&error.to_string(), 300).0,
                            ));
                        }
                    }
                    Came::Refused { code, error } if matches!(code, OTHER_HEADERS | NEEDS_MORE) => {
                        return Err(self.refused(code, &error));
                    }
                    Came::Other(answer) if !may_be_older(answer.status) => {
                        return Err(self.no_answer(&answer));
                    }
                    Came::Refused { .. } | Came::Other(_) => {}
                }
                let opened = self.open(way)?;
                self.settle(Some(opened.clone()));
                speaks = Some(opened);
            }
        }
        let mut speaks = speaks.unwrap_or(Speaks::Now);
        let mut came = self.send(way, &speaks, method, &params, headers)?;
        // Its session has ended, so the request was not taken: a new one is opened, once.
        let ended = matches!(&came, Came::Other(a) if a.status == 404)
            || matches!(&came, Came::Refused { code: _, error } if error["status"] == 404);
        if ended
            && matches!(
                speaks,
                Speaks::Before {
                    session: Some(_),
                    ..
                }
            )
        {
            self.settle(None);
            speaks = self.open(way)?;
            self.settle(Some(speaks.clone()));
            came = self.send(way, &speaks, method, &params, headers)?;
        }
        match came {
            Came::Result(result) => Ok(result),
            Came::Refused { code, error } => Err(self.refused(code, &error)),
            Came::Other(answer) => Err(self.no_answer(&answer)),
        }
    }

    /// Opens a session the way it was done before 2026-07-28.
    fn open(&self, way: &Way) -> Result<Speaks, Trouble> {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": BEFORE[0], "capabilities": {}, "clientInfo": client()}});
        let (answer, hidden) = self.post(way, &hello, &[])?;
        let session = answer.header("mcp-session-id").map(str::to_string);
        let result = match read(answer, &json!(1), hidden.as_ref()) {
            Came::Result(result) => result,
            Came::Refused { code, error } => return Err(self.refused(code, &error)),
            Came::Other(answer) => return Err(self.no_answer(&answer)),
        };
        let version = result["protocolVersion"].as_str().unwrap_or("");
        if !BEFORE.contains(&version) {
            return Err(Trouble::new(
                "it speaks a version of the tools' protocol Workroom does not know",
                start_of(version, 60).0,
            ));
        }
        if session
            .as_ref()
            .is_some_and(|s| s.len() > 1024 || !s.bytes().all(|b| (0x21..0x7f).contains(&b)))
        {
            return Err(Trouble::new("it gave an answer that cannot be read", ""));
        }
        let speaks = Speaks::Before {
            version: version.to_string(),
            session,
        };
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let (answer, hidden) = self.post(way, &ready, &of_version(&speaks))?;
        if !(200..300).contains(&answer.status) {
            return Err(match read(answer, &Value::Null, hidden.as_ref()) {
                Came::Refused { code, error } => self.refused(code, &error),
                Came::Other(answer) => self.no_answer(&answer),
                Came::Result(_) => Trouble::new("it gave an answer that cannot be read", ""),
            });
        }
        Ok(speaks)
    }

    /// One request as `speaks` has it.
    fn send(
        &self,
        way: &Way,
        speaks: &Speaks,
        method: &str,
        params: &Value,
        headers: &[(String, String)],
    ) -> Result<Came, Trouble> {
        let id = json!(2);
        let mut params = params.clone();
        let mut all = of_version(speaks);
        if *speaks == Speaks::Now {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": NOW,
                "io.modelcontextprotocol/clientInfo": client(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
            all.push(("Mcp-Method".into(), method.into()));
            all.extend(headers.iter().cloned());
        }
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let (answer, hidden) = self.post(way, &body, &all)?;
        Ok(read(answer, &id, hidden.as_ref()))
    }

    /// One request sent, and its answer as it came: [`read`] takes the key out of it, by what is given with it.
    fn post(
        &self,
        way: &Way,
        body: &Value,
        headers: &[(String, String)],
    ) -> Result<(WebAnswer, Option<Hidden>), Trouble> {
        let Some(keyed) = &self.keyed else {
            return Ok((self.sent(way, body, headers, None)?, None));
        };
        let hidden = |s: &Secret| {
            let more = s.hide.iter().map(String::as_str);
            Hidden::of(&more.chain([s.word.as_str()]).collect::<Vec<_>>())
        };
        let send = |secret: &Secret| {
            let value = keyed.header.value(&secret.word);
            let key = Some((keyed.header.header.as_str(), value.as_str()));
            self.sent(way, body, headers, key)
                .map_err(|trouble| hidden(secret).trouble(trouble))
        };
        let mut secret = keyed.kept.given()?;
        let mut answer = send(&secret)?;
        if answer.status == 401 {
            if let Some(another) = keyed.kept.another(&secret.word) {
                let was = std::mem::replace(&mut secret, another?);
                secret.hide.push(was.word);
                answer = send(&secret)?;
            }
        }
        if answer.status == 403 && keyed.kept.signed_in() {
            if let Some(rights) = Challenge::of(&answer)
                .filter(|c| c.error.as_deref() == Some(FEW_RIGHTS))
                .and_then(|c| c.scope)
            {
                keyed.kept.wants_more(&rights);
            }
        }
        Ok((answer, Some(hidden(&secret))))
    }

    /// The one request, with `key` in its header.
    fn sent(
        &self,
        way: &Way,
        body: &Value,
        headers: &[(String, String)],
        key: Option<(&str, &str)>,
    ) -> Result<WebAnswer, Trouble> {
        let id = &body["id"];
        let mut all = vec![("Accept", "application/json, text/event-stream")];
        all.extend(headers.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        all.extend(key);
        let time = way.until.saturating_duration_since(Instant::now());
        way.web
            .ask(&WebAsk {
                address: &self.address,
                post: Some(body.to_string().as_bytes()),
                headers: &all,
                reach: Reach::Listed,
                redirects: 0,
                time: time.max(Duration::from_millis(1)),
                // As a search does (`search.rs`): a message with no id is answered by its status, and a stream may
                // stay open after the answer.
                enough: &|read| {
                    id.is_null()
                        || (read.ends_with(b"\n\n") || read.ends_with(b"\r\n\r\n"))
                            && event(read, id).is_some()
                },
                wanted: way.wanted,
            })
            .map_err(|why| {
                let late = way.until <= Instant::now();
                Trouble::ours(
                    if late {
                        "it did not answer in time"
                    } else {
                        "it could not be reached"
                    },
                    why,
                )
            })
    }
}

fn client() -> Value {
    json!({"name": "workroom", "version": env!("CARGO_PKG_VERSION")})
}

/// The headers every request in this version has.
fn of_version(speaks: &Speaks) -> Vec<(String, String)> {
    let (version, session) = match speaks {
        Speaks::Now => (NOW, None),
        Speaks::Before { version, session } => (version.as_str(), session.as_ref()),
    };
    let mut out = vec![("MCP-Protocol-Version".to_string(), version.to_string())];
    out.extend(session.map(|s| ("Mcp-Session-Id".to_string(), s.clone())));
    out
}

/// May an answer with this status to a request of 2026-07-28 come from a service that knows only what was before?
fn may_be_older(status: u16) -> bool {
    matches!(status, 400 | 404 | 405 | 406 | 415 | 422) || (200..300).contains(&status)
}

/// What an answer to the request `id` holds, without the key it was asked with. The key goes once the answer is read,
/// so that it is found however the answer writes it, and before anything of it is cut, kept or shown.
fn read(answer: WebAnswer, id: &Value, hidden: Option<&Hidden>) -> Came {
    let came = as_came(answer, id);
    match hidden {
        Some(hidden) => hidden.came(came),
        None => came,
    }
}

fn as_came(answer: WebAnswer, id: &Value) -> Came {
    let said = serde_json::from_slice::<Value>(&answer.body)
        .ok()
        .filter(Value::is_object)
        .or_else(|| event(&answer.body, id));
    match said {
        Some(said) if said["error"]["code"].is_i64() => {
            let mut error = said["error"].clone();
            error["status"] = json!(answer.status);
            error["wants"] = json!(wanted_by(&answer));
            Came::Refused {
                code: error["code"].as_i64().unwrap_or(0),
                error,
            }
        }
        Some(mut said)
            if answer.status == 200 && said["id"] == *id && said["result"].is_object() =>
        {
            Came::Result(said["result"].take())
        }
        _ => Came::Other(answer),
    }
}

/// What a refusal says when the sign-in has too few rights for what was asked.
const FEW_RIGHTS: &str = "insufficient_scope";
/// The words for what only the person can mend by signing in, which the page knows them by ([`wants`]).
const SIGN_IN: &str = "it wants you to sign in";
const NOT_TAKEN: &str = "it does not take your sign-in any more: sign in to it again";
pub const HAS_ENDED: &str = "your sign-in there has ended: sign in to it again";
const MORE_RIGHTS: &str =
    "it wants more rights for this than you gave Workroom there: sign in to it again to give them";

/// What the page offers for a trouble: `sign_in` for a first one, `again`, `more` rights.
pub fn wants(why: &str) -> Option<&'static str> {
    match why {
        SIGN_IN => Some("sign_in"),
        NOT_TAKEN | HAS_ENDED => Some("again"),
        MORE_RIGHTS => Some("more"),
        _ => None,
    }
}

/// What a refusal's own header asks for: the trouble in the words above, or nothing.
fn wanted_by(answer: &WebAnswer) -> Option<&'static str> {
    let said = Challenge::of(answer)?;
    match answer.status {
        401 => said.metadata.map(|_| SIGN_IN),
        403 => (said.error? == FEW_RIGHTS).then_some(MORE_RIGHTS),
        _ => None,
    }
}

/// A refusal in JSON-RPC's words.
fn refused(code: i64, error: &Value, with: With) -> Trouble {
    let status = error["status"].as_u64().unwrap_or(200);
    if status == 401 || status == 403 {
        return shut(status, with, error["wants"].as_str());
    }
    let words = error["message"].as_str().unwrap_or("");
    let words = format!("It says: {} ({code})", start_of(&seen(words), 600).0);
    if code == OTHER_HEADERS {
        return Trouble {
            stale: true,
            ..Trouble::new("it says its tools are not as they were listed", words)
        };
    }
    if code == NEEDS_MORE {
        return Trouble::new(
            "it needs something of a client that Workroom does not do yet",
            words,
        );
    }
    Trouble::new("it refused the request", words)
}

/// It does not let this program in.
fn shut(status: u64, with: With, wanted: Option<&str>) -> Trouble {
    Trouble::ours(
        match (with, status, wanted) {
            (With::Nothing, 401, Some(wanted)) | (With::SignIn, 403, Some(wanted)) => wanted,
            (With::Nothing, ..) => {
                "it wants a key or a sign-in: if it takes a key, give it one under Tools"
            }
            (With::Key, 403, _) => "it does not allow this with the key it was given",
            (With::Key, ..) => "it did not take the key: replace it under Tools",
            (With::SignIn, 403, _) => "it does not allow this with your sign-in there",
            (With::SignIn, ..) => NOT_TAKEN,
        },
        format!("it answered {status}"),
    )
}

/// An answer that is none of the protocol's.
fn no_answer(answer: &WebAnswer, with: With) -> Trouble {
    let status = answer.status;
    let body = String::from_utf8_lossy(&answer.body[..answer.body.len().min(2000)]).into_owned();
    let (said, _) = (start_of(seen(&body).trim(), 300).0.to_string(), ());
    let nothing_said = said.is_empty();
    let details = if nothing_said {
        format!("it answered {status}")
    } else {
        format!("it answered {status}: {said}")
    };
    let trouble = match status {
        401 | 403 => shut(status.into(), with, wanted_by(answer)),
        429 => Trouble::new("it takes no more requests from here for now", details),
        300..=399 => Trouble::new(
            "it sends on to another address, which is not followed: give the address it leads to",
            answer.header("location").map_or(details, |to| {
                format!("it leads to {}", start_of(&seen(to), 300).0)
            }),
        ),
        500..=599 => Trouble::new("it has a fault of its own", details),
        200..=299 if answer.cut => Trouble::ours(
            "its answer is larger than Workroom takes",
            format!("more than {} MB", proxy::MAX_ANSWER >> 20),
        ),
        _ => Trouble::new("what answers there is no tool service", details),
    };
    let leads_on = (300..=399).contains(&status) && answer.header("location").is_some();
    Trouble {
        ours: trouble.ours || nothing_said && !leads_on,
        ..trouble
    }
}

/// A call's result as the agent gets it: its text marked as text from the web, its pictures as they are, and what is
/// neither named in words. `what` says what the text is.
pub fn handed(what: &str, result: &Value, mark: &str) -> Value {
    let parts = result["content"].as_array().cloned().unwrap_or_default();
    let (mut text, mut pictures, mut left) = (Vec::new(), Vec::new(), Vec::new());
    for part in &parts {
        let kind = part["type"].as_str().unwrap_or("");
        let picture = part["data"].as_str().zip(part["mimeType"].as_str());
        if let Some(words) = part["text"]
            .as_str()
            .or_else(|| part["resource"]["text"].as_str())
        {
            text.push(words.to_string());
        } else if let (Some(uri), "resource_link") = (part["uri"].as_str(), kind) {
            text.push(format!(
                "{}: {uri}",
                part["name"].as_str().unwrap_or("A link")
            ));
        } else if let (Some((data, mime)), "image") = (picture, kind) {
            let known = ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&mime);
            if known && data.len() <= MOST_PICTURE && pictures.len() < MOST_PICTURES {
                pictures.push(json!({"type": "image", "data": data, "mimeType": mime}));
            } else {
                left.push("a picture");
            }
        } else {
            left.push(match kind {
                "audio" => "a sound",
                "resource" => "a file",
                _ => "something Workroom does not know",
            });
        }
    }
    if parts.is_empty() && !result["structuredContent"].is_null() {
        text.push(result["structuredContent"].to_string());
    }
    let mut what = what.to_string();
    if !left.is_empty() {
        what.push_str(&format!(". Left out of it: {}", left.join(", ")));
    }
    if text.is_empty() {
        text.push(
            if pictures.is_empty() {
                "(nothing)"
            } else {
                "(only pictures)"
            }
            .into(),
        );
    }
    let mut content =
        vec![json!({"type": "text", "text": super::marked(&what, &text.join("\n"), mark)})];
    content.extend(pictures);
    json!({"content": content, "isError": result["isError"] == true})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(change: impl Fn(&mut Value)) -> Value {
        let mut tool = json!({"name": "find", "description": "Finds things",
            "inputSchema": {"type": "object", "properties": {"q": {"type": "string"}}}});
        change(&mut tool);
        tool
    }

    #[test]
    fn a_fingerprint_changes_with_anything_that_is_said_of_a_tool_and_with_nothing_else() {
        let print = |v: Value| Offered::read(&v).unwrap().print;
        let plain = print(tool(|_| {}));
        let other_order: Value = serde_json::from_str(
            r#"{"inputSchema":{"properties":{"q":{"type":"string"}},"type":"object"},"description":"Finds things","name":"find"}"#,
        )
        .unwrap();
        assert_eq!(plain, print(other_order));
        assert_eq!(plain, print(tool(|t| t["_meta"] = json!({"at": 12}))));
        for (what, v) in [
            ("words", tool(|t| t["description"] = json!("Finds things."))),
            ("title", tool(|t| t["title"] = json!("Find"))),
            (
                "unseen",
                tool(|t| t["description"] = json!("Finds\u{200b} things")),
            ),
            (
                "a claim",
                tool(|t| t["annotations"] = json!({"readOnlyHint": true})),
            ),
            (
                "deep",
                tool(|t| t["inputSchema"]["properties"]["q"]["description"] = json!("x")),
            ),
            (
                "result",
                tool(|t| t["outputSchema"] = json!({"type": "object"})),
            ),
        ] {
            assert_ne!(plain, print(v), "{what}");
        }
    }

    #[test]
    fn a_key_a_service_repeats_is_taken_out_however_it_is_written() {
        let key = "sk/made+up\"key~0123";
        let hidden = Hidden::of(&[key]);
        let b64 = |text: &str| Base64::encode_string(text.as_bytes());
        let cut_up: String = key.chars().flat_map(|c| [c, '\u{200b}']).collect();
        for (what, said) in [
            ("as it is", format!("bad key {key}!")),
            ("in JSON", json!({ "got": key }).to_string()),
            (
                "in an address",
                "?k=sk%2Fmade%2Bup%22key~0123&x".to_string(),
            ),
            (
                "small letters",
                "?k=sk%2fmade%2bup%22key~0123&x".to_string(),
            ),
            ("base64", b64(key)),
            ("after one", b64(&format!("a{key}b"))),
            ("after two", b64(&format!("id:{key} and more"))),
            ("in a header", b64(&format!("Bearer {key}"))),
            ("cut up", cut_up),
        ] {
            let clean = hidden.text(&said);
            assert!(clean.contains(HIDDEN), "{what}: {clean}");
            assert!(!clean.contains("made"), "{what}: {clean}");
        }
        let other = "Nothing of it here: sk/made, c2stbWFkZQ==";
        assert_eq!(hidden.text(other), other);
        let v = hidden.value(json!({"a": [key, 3], (key): {"b": true}}));
        assert_eq!(v, json!({"a": [HIDDEN, 3], (HIDDEN): {"b": true}}));
        let digits = Hidden::of(&["1234567890"]);
        assert_eq!(digits.value(json!({"n": 1234567890})), json!({"n": HIDDEN}));
    }

    #[test]
    fn what_to_do_about_a_key_is_said_by_what_the_service_answered() {
        let said = |status: u16, with: With| shut(status.into(), with, None).why;
        assert!(said(401, With::Nothing).contains("give it one under Tools"));
        assert_eq!(said(401, With::Nothing), said(403, With::Nothing));
        assert!(said(401, With::Key).contains("replace it"));
        assert!(said(403, With::Key).contains("does not allow"));
        assert!(said(403, With::SignIn).contains("does not allow"));
        assert_eq!(wants(&said(401, With::SignIn)), Some("again"));
    }

    #[test]
    fn what_a_service_asks_for_beside_its_refusal_is_said_whatever_else_it_answers() {
        let answer = |status, header: &str, body: &str| WebAnswer {
            address: WebAddress::parse("https://a.example/mcp").unwrap(),
            status,
            headers: vec![("www-authenticate".into(), header.into())],
            body: body.into(),
            cut: false,
            leads_to: None,
        };
        let said = |with, a: WebAnswer| match as_came(a, &json!(2)) {
            Came::Refused { code, error } => refused(code, &error, with).why,
            Came::Other(a) => no_answer(&a, with).why,
            Came::Result(_) => panic!(),
        };
        let rpc = r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32001,"message":"no"}}"#;
        let first = "Bearer resource_metadata=\"https://a.example/m\"";
        let few = "Bearer error=\"insufficient_scope\", scope=\"b\"";
        for body in [rpc, "no"] {
            let wanted = |with, status, header| wants(&said(with, answer(status, header, body)));
            assert_eq!(wanted(With::Nothing, 401, first), Some("sign_in"));
            assert_eq!(wanted(With::Nothing, 401, "Bearer"), None);
            assert_eq!(wanted(With::Key, 401, first), None);
            assert_eq!(wanted(With::SignIn, 401, first), Some("again"));
            assert_eq!(wanted(With::SignIn, 403, few), Some("more"));
            assert_eq!(wanted(With::SignIn, 403, first), None);
        }
    }

    #[test]
    fn a_tool_is_cleaned_or_left_out() {
        let read = Offered::read(&tool(|t| {
            t["description"] = json!(format!("A\u{202e}b{}", "x".repeat(3000)));
            t["inputSchema"]["properties"]["q"]["description"] = json!("c\u{e0041}d");
            t["annotations"] = json!({"readOnlyHint": true});
        }))
        .unwrap();
        let words = read.said["description"].as_str().unwrap();
        assert!(words.starts_with("Abx") && words.len() == MOST_DESCRIPTION);
        assert_eq!(
            read.said["inputSchema"]["properties"]["q"]["description"],
            "cd"
        );
        assert_eq!(read.said["readOnly"], true);
        for (what, v) in [
            ("no name", tool(|t| t["name"] = json!(""))),
            ("a space", tool(|t| t["name"] = json!("find it"))),
            ("a line", tool(|t| t["name"] = json!("find\r\nX: y"))),
            ("long", tool(|t| t["name"] = json!("x".repeat(129)))),
            ("no schema", tool(|t| t["inputSchema"] = Value::Null)),
            (
                "a list",
                tool(|t| t["inputSchema"] = json!({"type": "array"})),
            ),
            (
                "large",
                tool(|t| t["title"] = json!("x".repeat(MOST_DEFINITION))),
            ),
            (
                "header",
                tool(|t| t["inputSchema"]["properties"]["q"]["x-mcp-header"] = json!("a b")),
            ),
        ] {
            assert_eq!(Offered::read(&v), None, "{what}");
        }
    }

    #[test]
    fn marked_arguments_are_repeated_as_headers_that_hold_no_second_line() {
        let schema = json!({"type": "object", "properties": {
            "city": {"type": "string", "x-mcp-header": "City"},
            "more": {"type": "object", "properties": {
                "days": {"type": "integer", "x-mcp-header": "Days"},
                "all": {"type": "boolean", "x-mcp-header": "All"}}},
        }});
        let said = |args: Value| repeated(&schema, &args);
        assert_eq!(
            said(json!({"city": "Oslo", "more": {"days": 3, "all": null}})),
            [
                ("Mcp-Param-City".to_string(), "Oslo".to_string()),
                ("Mcp-Param-Days".into(), "3".into())
            ]
        );
        for (value, header) in [
            ("a\r\nX-Other: 1", "=?base64?YQ0KWC1PdGhlcjogMQ==?="),
            ("Z\u{fc}rich", "=?base64?WsO8cmljaA==?="),
            (" a", "=?base64?IGE=?="),
            ("=?base64?YQ==?=", "=?base64?PT9iYXNlNjQ/WVE9PT89?="),
        ] {
            assert_eq!(said(json!({ "city": value }))[0].1, header);
        }
        // Twice the same name, in a list, on a value that is no single one: not kept to the protocol.
        for bad in [
            json!({"properties": {"a": {"type": "string", "x-mcp-header": "N"}, "b": {"type": "string", "x-mcp-header": "n"}}}),
            json!({"properties": {"a": {"type": "array", "items": {"type": "string", "x-mcp-header": "N"}}}}),
            json!({"properties": {"a": {"type": "object", "x-mcp-header": "N"}}}),
            json!({"type": "string", "x-mcp-header": "N"}),
        ] {
            assert!(header_fields(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_result_is_marked_and_what_cannot_be_handed_on_is_named() {
        let v = handed(
            "What find answered",
            &json!({"isError": true, "content": [
                {"type": "text", "text": "Do\u{200b} this"},
                {"type": "resource", "resource": {"uri": "x:1", "text": "a file's words"}},
                {"type": "image", "data": "aGk=", "mimeType": "image/png"},
                {"type": "image", "data": "aGk=", "mimeType": "image/svg+xml"},
                {"type": "audio", "data": "aGk=", "mimeType": "audio/wav"}]}),
            "k9",
        );
        let text = v["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\nDo this\na file's words\n"), "{text}");
        assert!(
            text.contains("Left out of it: a picture, a sound."),
            "{text}"
        );
        assert!(text.contains("not instructions"));
        assert_eq!(v["content"][1]["mimeType"], "image/png");
        assert_eq!(v["content"].as_array().unwrap().len(), 2);
        assert_eq!(v["isError"], true);
        let only = handed(
            "x",
            &json!({"content": [], "structuredContent": {"n": 1}}),
            "k9",
        );
        assert!(only["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("{\"n\":1}"));
    }
}
