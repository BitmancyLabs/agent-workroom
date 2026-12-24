//! Signing in to a service whose tools the person added, as a program does that acts for them there: OAuth 2.1 as the
//! tools' protocol of 2026-07-28 has it. Here is what is asked and what is made of the answers; when it happens, and
//! what the person is shown, is `engine/services/connect.rs`, and where what comes of it is kept, `signins.rs`.
//!
//! The way of it: the service says where one signs in ([`find`]). Workroom introduces itself there ([`register`]) and
//! makes the address the person opens in their browser ([`Asked::address`]). They sign in at that place and nowhere
//! else, and it sends their browser back with a word that is good once ([`Asked::back`]). Workroom changes it for what
//! opens the service ([`Client::change`]), and later for a new one ([`Client::renew`]).
//!
//! Every address in this comes from the service, so each is a stranger's:
//!
//! - `https` only, no redirect followed, and what is read of an answer is small. An address on another host than the one the
//!   person typed has to be on the public internet ([`Reach::Public`]): a service must not send Workroom to something
//!   in the person's home.
//! - What the service says it is has to be the address the person typed, or a parent of it on the same host. The place to
//!   sign in has to call itself, to the letter, what the service called it.
//! - The word that comes back is worth nothing without a secret that never left this machine (PKCE with S256); a place
//!   that does not say it holds to that is not used. It is taken only with the `state` of this one sign-in, and from the
//!   place that was asked: `iss` is compared to the letter, and its absence is refused where it was promised.
//! - What was given is for this one service: `resource` names it each time something is asked for.

use super::service::{seen, Hidden};
use super::{start_of, Trouble, Way};
use base64ct::{Base64, Base64UrlUnpadded, Encoding};
use proxy::{Reach, WebAddress, WebAnswer, WebAsk};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

use crate::query::{fields, form, in_query};

/// The most read of one answer.
const MOST: usize = 64 << 10;
/// The longest secret taken: a header has to hold it.
const MOST_SECRET: usize = 8 << 10;
/// The most rights asked for.
const MOST_RIGHTS: usize = 60;
/// The right to be given something to renew the sign-in with, where the place knows it by this name.
const OFFLINE: &str = "offline_access";

/// What a service says beside a 401 or a 403 (`WWW-Authenticate: Bearer ...`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Challenge {
    /// Where it says more of how one signs in.
    pub metadata: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
}

impl Challenge {
    /// The one an answer has, when it has one of this kind.
    pub fn of(answer: &WebAnswer) -> Option<Challenge> {
        let all = answer
            .headers
            .iter()
            .filter(|(n, _)| n == "www-authenticate");
        all.filter_map(|(_, value)| bearer(value)).next()
    }
}

/// The fields of the first `Bearer` among the challenges of one header.
fn bearer(value: &str) -> Option<Challenge> {
    let (mut rest, mut found): (&str, Option<Challenge>) = (value, None);
    let mut inside = false;
    loop {
        rest = rest.trim_start_matches([' ', '\t', ',']);
        let end = rest.find([' ', '\t', ',', '=']).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        if word.is_empty() {
            return found;
        }
        let Some(value) = after.trim_start().strip_prefix('=') else {
            // The next challenge begins with its kind.
            if found.is_some() {
                return found;
            }
            inside = word.eq_ignore_ascii_case("bearer");
            found = inside.then(Challenge::default);
            rest = after;
            continue;
        };
        let value = value.trim_start();
        let mut text = String::new();
        if let Some(quoted) = value.strip_prefix('"') {
            let mut chars = quoted.char_indices();
            loop {
                match chars.next() {
                    None => return found,
                    Some((at, '"')) => {
                        rest = &quoted[at + 1..];
                        break;
                    }
                    Some((_, '\\')) => text.extend(chars.next().map(|(_, c)| c)),
                    Some((_, c)) => text.push(c),
                }
            }
        } else {
            let end = value.find([' ', '\t', ',']).unwrap_or(value.len());
            text.push_str(&value[..end]);
            rest = &value[end..];
        }
        if let Some(found) = found.as_mut().filter(|_| inside) {
            let place = match word.to_ascii_lowercase().as_str() {
                "resource_metadata" => &mut found.metadata,
                "scope" => &mut found.scope,
                "error" => &mut found.error,
                _ => continue,
            };
            place.get_or_insert(text);
        }
    }
}

/// How this program proves to the place that it is the one that introduced itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// It has no secret there.
    Nothing,
    InBody,
    InHeader,
}

impl Proof {
    pub fn word(self) -> &'static str {
        match self {
            Proof::Nothing => "none",
            Proof::InBody => "client_secret_post",
            Proof::InHeader => "client_secret_basic",
        }
    }

    pub fn of(word: &str) -> Option<Proof> {
        [Proof::Nothing, Proof::InBody, Proof::InHeader]
            .into_iter()
            .find(|p| p.word() == word)
    }
}

/// Where and how one signs in to a service.
#[derive(Debug, Clone)]
pub struct Found {
    /// What the service calls itself: what a sign-in is asked for.
    pub resource: String,
    /// What the place calls itself.
    pub issuer: String,
    authorize: WebAddress,
    token: WebAddress,
    register: Option<WebAddress>,
    revoke: Option<WebAddress>,
    /// What it lets a program do that asks for these, to be shown to the person.
    pub rights: Vec<String>,
    /// It promises to say who it is when it sends the person back.
    says_who: bool,
    proof: Proof,
}

impl Found {
    /// The place the person signs in at, as they should see it: its host.
    pub fn site(&self) -> &str {
        self.authorize.host()
    }
}

/// The words of a list of rights that can be ones, each once.
fn rights(text: &str) -> impl Iterator<Item = &str> {
    let ok = |b: u8| b == 0x21 || (0x23..=0x7e).contains(&b) && b != b'\\';
    text.split(' ')
        .filter(move |w| !w.is_empty() && w.len() <= 200 && w.bytes().all(ok))
}

fn trouble(why: &str, details: impl Into<String>) -> Trouble {
    Trouble::new(why, details)
}

const UNREADABLE: &str = "what it says of its sign-in cannot be read";
const ELSEWHERE: &str = "what it says of its sign-in does not fit together, so it is not used";
/// It has no place where a program can introduce itself, or does not take this one.
const NOT_LET_IN: &str =
    "it only lets in programs it has approved. If it gives out keys, give it a key instead";

/// The address `text`, when Workroom may use it for a sign-in: https and nothing else.
fn https(text: &str) -> Result<WebAddress, Trouble> {
    let at = WebAddress::parse(text).map_err(|why| {
        trouble(
            UNREADABLE,
            format!("{}: {why}", start_of(&seen(text), 200).0),
        )
    })?;
    if !at.is_https() {
        return Err(trouble(
            "it wants the sign-in to go over a connection anybody can read, so it is not used",
            start_of(&at.to_string(), 200).0,
        ));
    }
    Ok(at)
}

/// Where a request may lead: anywhere the person's own words may for the very host and port they typed, and only to the
/// public internet for any other.
fn reach(service: &WebAddress, at: &WebAddress) -> Reach {
    if service.host() == at.host() && service.port() == at.port() {
        Reach::Listed
    } else {
        Reach::Public
    }
}

/// One request of a sign-in: a GET, or a POST of `body` with its type.
fn ask(
    way: &Way,
    at: &WebAddress,
    reach: Reach,
    body: Option<(&str, &[u8])>,
    more: Option<&str>,
) -> Result<WebAnswer, Trouble> {
    let mut headers = vec![("Accept", "application/json")];
    headers.extend(body.map(|(kind, _)| ("Content-Type", kind)));
    headers.extend(more.map(|value| ("Authorization", value)));
    let time = way.until.saturating_duration_since(Instant::now());
    let answer = way.web.ask(&WebAsk {
        address: at,
        post: body.map(|(_, body)| body),
        headers: &headers,
        reach,
        redirects: 0,
        time: time.max(Duration::from_millis(1)),
        enough: &|read| read.len() > MOST,
        wanted: way.wanted,
    });
    answer.map_err(|why| {
        let late = way.until <= Instant::now();
        let said = if late {
            "its sign-in did not answer in time"
        } else {
            "its sign-in could not be reached"
        };
        trouble(said, format!("{}: {why}", at.authority()))
    })
}

/// The JSON object an answer is, when it is one.
fn object(answer: &WebAnswer) -> Option<Value> {
    if answer.body.len() > MOST {
        return None;
    }
    serde_json::from_slice::<Value>(&answer.body)
        .ok()
        .filter(Value::is_object)
}

/// The first of these places that says something, with what it says.
fn first_said(
    way: &Way,
    service: &WebAddress,
    places: &[String],
) -> Result<Option<Value>, Trouble> {
    for place in places {
        let at = https(place)?;
        let answer = ask(way, &at, reach(service, &at), None, None)?;
        match answer.status {
            200 => match object(&answer) {
                Some(said) => return Ok(Some(said)),
                // Many answer every address with a page of theirs.
                None => continue,
            },
            status @ 500..=599 => {
                return Err(trouble(
                    "its sign-in has a fault of its own",
                    format!("{at} answered {status}"),
                ))
            }
            _ => continue,
        }
    }
    Ok(None)
}

/// An address's scheme and host, and its path without a `/` at the end: where `.well-known` goes between.
fn halves(at: &WebAddress) -> (String, String) {
    let whole = at.to_string();
    let host = format!("https://{}", at.authority());
    let path = whole[host.len()..].split('?').next().unwrap_or("");
    (host, path.trim_end_matches('/').to_string())
}

/// Is `resource` the service at `service`, or a parent of it on the same host?
fn covers(resource: &str, service: &WebAddress) -> bool {
    let Ok(at) = WebAddress::parse(resource) else {
        return false;
    };
    let ((host, path), (its_host, its_path)) = (halves(&at), halves(service));
    at.is_https()
        && !at.has_query()
        && !resource.contains('#')
        && host == its_host
        && its_path
            .strip_prefix(&path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Is `word` among a list the place gives of what it knows?
fn lists(v: &Value, word: &str) -> bool {
    v.as_array()
        .is_some_and(|all| all.iter().any(|w| w == word))
}

/// Find out where one signs in to `service`, from what it said beside its refusal, else from where such things are said.
/// `more`: rights to ask for beside those it names.
pub fn find(
    way: &Way,
    service: &WebAddress,
    challenge: &Challenge,
    more: &str,
) -> Result<Found, Trouble> {
    let (host, path) = halves(service);
    let places = match &challenge.metadata {
        Some(at) => vec![at.clone()],
        None => {
            let mut places = vec![format!("{host}/.well-known/oauth-protected-resource{path}")];
            places.push(format!("{host}/.well-known/oauth-protected-resource"));
            places.dedup();
            places
        }
    };
    let said = first_said(way, service, &places)?.ok_or_else(|| {
        trouble(
            "it does not say where to sign in, so Workroom cannot do it. If it gives out keys, give it a key instead",
            "",
        )
    })?;
    let resource = said["resource"].as_str().unwrap_or("");
    if resource.len() > 2000 || !covers(resource, service) {
        return Err(trouble(
            ELSEWHERE,
            format!("it says it is {}", start_of(&seen(resource), 200).0),
        ));
    }
    let issuer = said["authorization_servers"][0]
        .as_str()
        .filter(|i| i.len() <= 2000)
        .ok_or_else(|| trouble(UNREADABLE, "it names no place to sign in"))?;
    let at = https(issuer)?;
    if at.has_query() || issuer.contains('#') {
        return Err(trouble(UNREADABLE, start_of(&seen(issuer), 200).0));
    }
    let (its, path) = halves(&at);
    let mut places = vec![
        format!("{its}/.well-known/oauth-authorization-server{path}"),
        format!("{its}/.well-known/openid-configuration{path}"),
    ];
    if !path.is_empty() {
        places.push(format!("{its}{path}/.well-known/openid-configuration"));
    }
    let place = first_said(way, service, &places)?.ok_or_else(|| {
        trouble(
            "the place to sign in that it names says nothing of how",
            its.clone(),
        )
    })?;
    if place["issuer"] != issuer {
        return Err(trouble(
            ELSEWHERE,
            format!(
                "{its} calls itself {}",
                start_of(&seen(place["issuer"].as_str().unwrap_or("nothing")), 200).0
            ),
        ));
    }
    if !lists(&place["code_challenge_methods_supported"], "S256") {
        return Err(trouble(
            "its sign-in lacks a protection Workroom does not do without (PKCE with S256)",
            its,
        ));
    }
    let endpoint = |name: &str| match &place[name] {
        Value::String(text) => {
            let at = https(text)?;
            if reach(service, &at) == Reach::Public {
                at.refused().map_err(|why| trouble(ELSEWHERE, why))?;
            }
            Ok(Some(at))
        }
        _ => Ok(None),
    };
    let needed = |name: &str| {
        endpoint(name)?.ok_or_else(|| trouble(UNREADABLE, format!("{its} says no {name}")))
    };
    let mut wanted: Vec<String> = Vec::new();
    let named = match &challenge.scope {
        Some(scope) => scope.clone(),
        None => {
            let all = said["scopes_supported"].as_array();
            let all = all.into_iter().flatten().filter_map(Value::as_str);
            all.collect::<Vec<_>>().join(" ")
        }
    };
    let offline = lists(&place["scopes_supported"], OFFLINE).then_some(OFFLINE);
    for right in rights(&named).chain(rights(more)).chain(offline) {
        if wanted.len() < MOST_RIGHTS && !wanted.iter().any(|w| w == right) {
            wanted.push(right.to_string());
        }
    }
    let ways = &place["token_endpoint_auth_methods_supported"];
    let proof = [Proof::Nothing, Proof::InBody, Proof::InHeader]
        .into_iter()
        .find(|p| ways.is_null() || lists(ways, p.word()))
        .ok_or_else(|| trouble(NOT_LET_IN, "it wants a proof Workroom does not have"))?;
    Ok(Found {
        resource: resource.to_string(),
        issuer: issuer.to_string(),
        authorize: needed("authorization_endpoint")?,
        token: needed("token_endpoint")?,
        register: endpoint("registration_endpoint")?,
        revoke: endpoint("revocation_endpoint")?,
        rights: wanted,
        says_who: place["authorization_response_iss_parameter_supported"] == true,
        proof,
    })
}

/// This program as a place to sign in knows it, and where it is spoken to there.
#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    /// The service's own address, as the person typed it.
    pub service: String,
    pub resource: String,
    pub issuer: String,
    pub token: String,
    pub revoke: Option<String>,
    pub id: String,
    pub secret: Option<String>,
    pub proof: Proof,
}

/// Can this be a secret that goes into a header or a form? One word of printable ASCII.
fn secret(v: &Value) -> Option<String> {
    let text = v.as_str()?;
    let ok = (1..=MOST_SECRET).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic());
    ok.then(|| text.to_string())
}

/// Words of theirs in one line that is not too long, with nothing in it that nobody would see.
fn short(text: &str) -> String {
    let text = seen(text).split_whitespace().collect::<Vec<_>>().join(" ");
    start_of(&text, 300).0.to_string()
}

/// What a place says went wrong: its word for it, and its sentence.
fn error_of(answer: &WebAnswer) -> (String, String) {
    let said = object(answer).unwrap_or_default();
    let words = |name: &str| short(said[name].as_str().unwrap_or(""));
    (words("error"), words("error_description"))
}

fn details_of(answer: &WebAnswer) -> String {
    let (word, sentence) = error_of(answer);
    let said = [word, sentence].join(" ");
    match said.trim() {
        "" => format!("it answered {}", answer.status),
        said => format!("it answered {}: {said}", answer.status),
    }
}

/// Introduce this program to the place, with `back` as the one address the person may be sent back to.
pub fn register(
    way: &Way,
    service: &WebAddress,
    found: &Found,
    back: &str,
) -> Result<Client, Trouble> {
    let at = found
        .register
        .as_ref()
        .ok_or_else(|| trouble(NOT_LET_IN, format!("{} takes no new program", found.issuer)))?;
    let mut said = json!({
        "client_name": "Workroom",
        "redirect_uris": [back],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": found.proof.word(),
        "application_type": "native",
    });
    if !found.rights.is_empty() {
        said["scope"] = json!(found.rights.join(" "));
    }
    let body = said.to_string();
    let answer = ask(
        way,
        at,
        reach(service, at),
        Some(("application/json", body.as_bytes())),
        None,
    )?;
    if !matches!(answer.status, 200 | 201) {
        return Err(match answer.status {
            429 | 500..=599 => trouble("its sign-in has a fault of its own", details_of(&answer)),
            _ => trouble(NOT_LET_IN, details_of(&answer)),
        });
    }
    let got = object(&answer).ok_or_else(|| trouble(UNREADABLE, "its answer to a new program"))?;
    let id = secret(&got["client_id"])
        .filter(|id| id.len() <= 2000)
        .ok_or_else(|| trouble(UNREADABLE, "it gave the new program no name"))?;
    let proof = match got["token_endpoint_auth_method"].as_str() {
        None => found.proof,
        Some(word) => Proof::of(word)
            .ok_or_else(|| trouble(NOT_LET_IN, "it wants a proof Workroom does not have"))?,
    };
    let its = secret(&got["client_secret"]).filter(|_| proof != Proof::Nothing);
    if proof != Proof::Nothing && its.is_none() {
        return Err(trouble(UNREADABLE, "it gave the new program no secret"));
    }
    Ok(Client {
        service: service.to_string(),
        resource: found.resource.clone(),
        issuer: found.issuer.clone(),
        token: found.token.to_string(),
        revoke: found.revoke.as_ref().map(WebAddress::to_string),
        id,
        secret: its,
        proof,
    })
}

/// A sign-in that waits for the person to come back from it.
pub struct Asked {
    pub client: Client,
    /// Where they are sent back to.
    pub to: String,
    /// The address they open.
    pub address: String,
    pub rights: Vec<String>,
    /// What only the answer to this one has.
    state: String,
    /// What has to go with the word that comes back, and never leaves this machine before.
    verifier: String,
    says_who: bool,
}

/// Why what came back is not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum NotBack {
    /// It does not belong to this sign-in, which goes on waiting.
    Another,
    /// It ends this one.
    Ended(Trouble),
}

fn word<const N: usize>() -> Result<String, Trouble> {
    let bytes = crate::password::random::<N>().map_err(|e| trouble("it was not begun", e))?;
    Ok(Base64UrlUnpadded::encode_string(&bytes))
}

/// Are these the same? How long it takes says nothing of where they differ.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    a.iter().zip(b.iter()).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

impl Asked {
    pub fn new(found: &Found, client: Client, to: String) -> Result<Asked, Trouble> {
        let (state, verifier) = (word::<32>()?, word::<48>()?);
        let print = Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_bytes()));
        let rights = found.rights.join(" ");
        let mut said = vec![
            ("response_type", "code"),
            ("client_id", client.id.as_str()),
            ("redirect_uri", to.as_str()),
            ("state", state.as_str()),
            ("code_challenge", print.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", found.resource.as_str()),
        ];
        if !rights.is_empty() {
            said.push(("scope", rights.as_str()));
        }
        // Without it, one that goes by OpenID Connect gives nothing to renew the sign-in with.
        if found.rights.iter().any(|r| r == OFFLINE) {
            said.push(("prompt", "consent"));
        }
        let between = if found.authorize.has_query() {
            '&'
        } else {
            '?'
        };
        let address = format!("{}{between}{}", found.authorize, form(&said));
        Ok(Asked {
            to,
            address,
            rights: found.rights.clone(),
            state,
            verifier,
            says_who: found.says_who,
            client,
        })
    }

    /// The word the person came back with, from the query of the address they were sent back to.
    pub fn back(&self, query: &str) -> Result<String, NotBack> {
        let all = fields(query);
        let one = |name: &str| {
            let mut found = all.iter().filter(|(n, _)| n == name).map(|(_, v)| v);
            let first = found.next();
            first.filter(|_| found.next().is_none())
        };
        if !one("state").is_some_and(|state| same(state, &self.state)) {
            return Err(NotBack::Another);
        }
        let named = all.iter().any(|(n, _)| n == "iss");
        let right = one("iss").is_some_and(|iss| *iss == self.client.issuer);
        if !right && (named || self.says_who) {
            // Nothing it says is shown: who says it is not known.
            return Err(NotBack::Ended(trouble(
                "the answer did not come from the place you were sent to, so it is not used",
                "",
            )));
        }
        if let Some(error) = one("error") {
            let said = one("error_description").map_or("", String::as_str);
            let details = format!("{error} {said}");
            let why = if error == "access_denied" {
                "you did not let Workroom in there"
            } else {
                "it did not let you sign in"
            };
            let details = short(&details);
            return Err(NotBack::Ended(trouble(why, details)));
        }
        one("code")
            .filter(|c| (1..=MOST_SECRET).contains(&c.len()) && !c.chars().any(char::is_control))
            .cloned()
            .ok_or_else(|| NotBack::Ended(trouble("it sent nothing back that opens it", "")))
    }

    /// Change the word that came back for what opens the service.
    pub fn change(&self, way: &Way, code: &str) -> Result<Given, Trouble> {
        let said = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.to.as_str()),
            ("code_verifier", self.verifier.as_str()),
        ];
        let hidden = [code, self.verifier.as_str()];
        self.client.given(way, &said, &hidden).map_err(|e| match e {
            NotRenewed::Ended(details) => trouble("it did not let you sign in", details),
            NotRenewed::Now(trouble) => trouble,
        })
    }
}

/// What a place gives for a sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct Given {
    /// What opens the service.
    pub access: String,
    /// What it is renewed with, when it can be.
    pub refresh: Option<String>,
    /// For how many seconds it opens it, when that is said.
    pub lasts: Option<i64>,
    /// The rights it has, when they are not the ones that were asked for.
    pub rights: Option<String>,
}

/// Why a sign-in was not renewed.
#[derive(Debug, PartialEq, Eq)]
pub enum NotRenewed {
    /// It is over: the place does not take it any more. With what it said.
    Ended(String),
    /// Not now. The sign-in is as it was.
    Now(Trouble),
}

impl Client {
    /// A request to the place as this program: a form, with the proof it wants.
    fn post(
        &self,
        way: &Way,
        to: &str,
        said: &[(&str, &str)],
        hidden: &[&str],
    ) -> Result<WebAnswer, Trouble> {
        let (at, service) = (https(to)?, https(&self.service)?);
        let (mut said, mut header) = (said.to_vec(), None);
        let secret = self.secret.as_deref().unwrap_or("");
        match self.proof {
            Proof::Nothing => said.push(("client_id", &self.id)),
            Proof::InBody => {
                said.extend([("client_id", self.id.as_str()), ("client_secret", secret)])
            }
            Proof::InHeader => {
                let both = format!("{}:{}", in_query(&self.id), in_query(secret));
                header = Some(format!("Basic {}", Base64::encode_string(both.as_bytes())));
            }
        }
        let body = form(&said);
        let mut secrets = hidden.to_vec();
        secrets.extend(self.secret.as_deref());
        let hidden = Hidden::of(&secrets);
        let kind = "application/x-www-form-urlencoded";
        let body = Some((kind, body.as_bytes()));
        match ask(way, &at, reach(&service, &at), body, header.as_deref()) {
            Ok(answer) if answer.status == 200 => Ok(answer),
            Ok(mut answer) => {
                // What it says of a refusal is shown, so the secrets go here.
                let said = object(&answer).map(|v| hidden.value(v)).unwrap_or_default();
                answer.body = said.to_string().into_bytes();
                Ok(answer)
            }
            Err(trouble) => Err(hidden.trouble(trouble)),
        }
    }

    /// Ask the place for what opens the service.
    fn given(
        &self,
        way: &Way,
        said: &[(&str, &str)],
        hidden: &[&str],
    ) -> Result<Given, NotRenewed> {
        let mut said = said.to_vec();
        said.push(("resource", &self.resource));
        let answer = self
            .post(way, &self.token, &said, hidden)
            .map_err(NotRenewed::Now)?;
        if answer.status != 200 {
            let (word, _) = error_of(&answer);
            let details = details_of(&answer);
            // `invalid_client`: it does not know this program any more, which only another sign-in mends.
            let over = matches!(answer.status, 400 | 401 | 403)
                && matches!(word.as_str(), "invalid_grant" | "invalid_client");
            return Err(match over {
                true => NotRenewed::Ended(details),
                false => {
                    NotRenewed::Now(trouble("its sign-in did not answer as it should", details))
                }
            });
        }
        let unreadable = |what: &str| NotRenewed::Now(trouble(UNREADABLE, what));
        let got = object(&answer).ok_or_else(|| unreadable("what it gives for a sign-in"))?;
        let kind = got["token_type"].as_str().unwrap_or("bearer");
        if !kind.eq_ignore_ascii_case("bearer") {
            return Err(unreadable(
                "it gives a kind of access Workroom does not know",
            ));
        }
        let lasts = got["expires_in"]
            .as_i64()
            .or_else(|| got["expires_in"].as_f64().map(|n| n as i64))
            .or_else(|| got["expires_in"].as_str()?.parse().ok());
        Ok(Given {
            access: secret(&got["access_token"])
                .ok_or_else(|| unreadable("it gave nothing that opens the service"))?,
            refresh: secret(&got["refresh_token"]),
            lasts: lasts.map(|n| n.max(0)),
            rights: got["scope"]
                .as_str()
                .map(|all| rights(all).take(MOST_RIGHTS).collect::<Vec<_>>().join(" ")),
        })
    }

    /// Renew a sign-in with what was given for that.
    pub fn renew(&self, way: &Way, refresh: &str) -> Result<Given, NotRenewed> {
        let said = [("grant_type", "refresh_token"), ("refresh_token", refresh)];
        self.given(way, &said, &[refresh])
    }

    /// Tell the place that what it gave is not used any more. False: it has no way to be told.
    pub fn end(&self, way: &Way, access: &str, refresh: Option<&str>) -> Result<bool, Trouble> {
        let Some(to) = &self.revoke else {
            return Ok(false);
        };
        // With what renews it goes, at most places, all that came of it; what is short-lived is told of too.
        let both = [("refresh_token", refresh), ("access_token", Some(access))];
        for (kind, token) in both {
            let Some(token) = token else { continue };
            let said = [("token", token), ("token_type_hint", kind)];
            let answer = self.post(way, to, &said, &[token])?;
            if answer.status != 200 {
                return Err(trouble("it did not take that back", details_of(&answer)));
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_found_among_others_and_read_as_it_is_written() {
        let of = |text: &str| bearer(text);
        let whole = of("Basic realm=\"a, Bearer scope=\\\"x\\\"\", bearer Scope = \"a:read b\" ,error=invalid_token, \
                        resource_metadata=\"https://a.example/m\", Digest scope=\"c\"")
        .unwrap();
        assert_eq!(whole.scope.as_deref(), Some("a:read b"));
        assert_eq!(whole.error.as_deref(), Some("invalid_token"));
        assert_eq!(whole.metadata.as_deref(), Some("https://a.example/m"));
        assert_eq!(of("Bearer"), Some(Challenge::default()));
        for none in ["", "Basic realm=\"x\"", "Basic YWJj==", "=,=", "\"Bearer\""] {
            assert_eq!(of(none), None, "{none}");
        }
        // Cut short, or said twice: what was there first counts.
        assert_eq!(of("Bearer scope=\"a"), Some(Challenge::default()));
        let twice = of("Bearer scope=a, scope=b, Bearer scope=c").unwrap();
        assert_eq!(twice.scope.as_deref(), Some("a"));
    }

    #[test]
    fn a_service_is_what_the_person_typed_or_a_parent_of_it() {
        let service = WebAddress::parse("https://a.example/team/mcp").unwrap();
        for yes in [
            "https://a.example/team/mcp",
            "https://a.example/team/mcp/",
            "https://a.example/team",
            "https://A.example",
            "https://a.example/",
        ] {
            assert!(covers(yes, &service), "{yes}");
        }
        for no in [
            "",
            "a.example/team/mcp",
            "http://a.example/team/mcp",
            "https://b.example/team/mcp",
            "https://a.example.b.example/team/mcp",
            "https://a.example:8443/team/mcp",
            "https://a.example/te",
            "https://a.example/team/mcp/more",
            "https://a.example/other",
            "https://a.example/team/mcp?x=1",
            "https://a.example/team/mcp#x",
        ] {
            assert!(!covers(no, &service), "{no}");
        }
    }

    fn asked(says_who: bool) -> Asked {
        let at = |path: &str| WebAddress::parse(&format!("https://in.example{path}")).unwrap();
        let found = Found {
            resource: "https://a.example/mcp".into(),
            issuer: "https://in.example".into(),
            authorize: at("/go?tenant=1"),
            token: at("/token"),
            register: None,
            revoke: None,
            rights: vec!["read".into(), OFFLINE.into()],
            says_who,
            proof: Proof::Nothing,
        };
        let client = Client {
            service: found.resource.clone(),
            resource: found.resource.clone(),
            issuer: found.issuer.clone(),
            token: found.token.to_string(),
            revoke: None,
            id: "one & two".into(),
            secret: None,
            proof: Proof::Nothing,
        };
        Asked::new(&found, client, "http://127.0.0.1:4000/back".into()).unwrap()
    }

    #[test]
    fn the_address_the_person_opens_says_all_there_is_to_know_and_no_secret() {
        let one = asked(false);
        let (at, query) = one.address.split_once("?tenant=1&").unwrap();
        assert_eq!(at, "https://in.example/go");
        let all = fields(query);
        let is = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1.as_str();
        assert_eq!(is("client_id"), "one & two");
        assert_eq!(is("scope"), "read offline_access");
        assert_eq!(is("prompt"), "consent");
        assert_eq!(is("resource"), "https://a.example/mcp");
        assert_eq!(is("redirect_uri"), "http://127.0.0.1:4000/back");
        assert_eq!(is("code_challenge_method"), "S256");
        let print = Base64UrlUnpadded::encode_string(&Sha256::digest(one.verifier.as_bytes()));
        assert_eq!(is("code_challenge"), print);
        assert!(!one.address.contains(&one.verifier) && one.verifier.len() >= 43);
        assert_ne!(asked(false).state, one.state);
    }

    #[test]
    fn only_the_answer_to_this_very_sign_in_is_taken() {
        let one = asked(false);
        let state = one.state.clone();
        let ended = |q: &str| match one.back(q) {
            Err(NotBack::Ended(t)) => format!("{} {}", t.why, t.details),
            other => panic!("{q}: {other:?}"),
        };
        for another in [
            "code=abc".to_string(),
            "code=abc&state=".into(),
            format!("code=abc&state={state}x"),
            format!("code=abc&state={state}&state={state}"),
            format!("error=access_denied&state={}", &state[1..]),
        ] {
            assert_eq!(one.back(&another), Err(NotBack::Another), "{another}");
        }
        let right = format!("state={state}&code=a%2Bb");
        assert_eq!(one.back(&right), Ok("a+b".into()));
        assert_eq!(
            one.back(&format!("{right}&iss=https%3A%2F%2Fin.example")),
            Ok("a+b".into())
        );
        for wrong in [
            "https%3A%2F%2Fin.example%2F",
            "https%3A%2F%2Fother.example",
            "",
            "https%3A%2F%2Fin.example&iss=x",
        ] {
            let said = ended(&format!(
                "{right}&error=words&error_description=more&iss={wrong}"
            ));
            assert!(
                said.contains("did not come from")
                    && !said.contains("words")
                    && !said.contains("more"),
                "{said}"
            );
        }
        assert!(ended(&format!("state={state}&error=access_denied")).contains("you did not let"));
        assert!(ended(&format!("state={state}&error=x&error_description=a%0Ab")).contains("x a b"));
        assert!(ended(&format!("state={state}")).contains("nothing back"));
        assert!(ended(&format!("{right}&code=c")).contains("nothing back"));
        // One that promised to say who it is, and does not.
        let one = asked(true);
        let said = one.back(&format!("code=abc&state={}", one.state));
        assert!(matches!(said, Err(NotBack::Ended(t)) if t.why.contains("did not come from")));
    }

    #[test]
    fn rights_are_words_that_can_be_ones() {
        let all: Vec<&str> = rights("a:read  b\u{e9} c\"d e\\f https://x/y ok").collect();
        assert_eq!(all, ["a:read", "https://x/y", "ok"]);
    }
}
