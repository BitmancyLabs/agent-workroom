//! Which organization a request is about, and which one was open where it was sent from.
//!
//! The page names the open organization with every request ([`OPEN`]). [`about`] says, before anything is read, which
//! things a request names, by its path, its query and its body; [`Engine::is_open_in`] says whether each is there. One
//! that is in another organization is refused with the words for one that does not exist ([`check`]): the answer does
//! not tell the two apart.
//!
//! A list is answered with the open organization's part ([`super::apart`]), or with every one's where the page's "Show
//! all" asks for that by name ([`EVERY`]).
//!
//! A request that names no organization has the whole computer, as a command of its own user does (`workroom task`, a
//! script). The page always names one. Both are counted ([`Counts`]).
//!
//! A new kind of request needs a line in [`about`]; one that has none is refused by the tests, not by the server.

use super::*;
use crate::budgets::Scope;
use crate::engine::{bad_input, named_in_body, not_found, Refusal, Thing};
use std::collections::BTreeMap;

/// The header that names the organization open on the page. What cannot send a header (a picture, the live stream)
/// names it in the query, `org=ID`.
const OPEN: &str = "workroom-org";
/// In place of an organization: a list with every one's things. A single thing is in none of that name.
const EVERY: &str = "*";

/// Why a request is refused whose header and query name one each.
pub(super) const TWO: &str = "the request names two organizations";

/// What a request is about.
#[derive(Debug, PartialEq)]
pub(super) enum About {
    /// These things, each in one organization.
    Things(Vec<Thing>),
    /// The things of many organizations: a list, which has to hold those of the open one.
    List,
    /// This whole computer: its accounts, tools, budgets, settings, updates and the organizations themselves.
    Computer,
}

/// The fields of a body that name a thing, whatever the request.
fn named_in(body: &Value) -> Vec<Thing> {
    let number = |key: &str| body[key].as_i64().filter(|n| *n > 0);
    let mut things = Vec::new();
    things.extend(
        ["project_id", "project"]
            .iter()
            .filter_map(|k| number(k))
            .map(Thing::Project),
    );
    things.extend(
        ["task_id", "task", "from_chat", "item"]
            .iter()
            .filter_map(|k| number(k))
            .map(Thing::Task),
    );
    things.extend(number("room").map(Thing::Room));
    // A task whose summary goes with a message.
    let attached = body["attachments"].as_array().into_iter().flatten();
    things.extend(attached.filter_map(|a| a["task"].as_i64()).map(Thing::Task));
    let text = |key: &str| body[key].as_str().map(String::from);
    things.extend(text("org").map(Thing::Org));
    // A folder an agent is to read.
    things.extend(text("folder").filter(|f| !f.is_empty()).map(Thing::Folder));
    // Notices, by their numbers.
    let ids = body["ids"].as_array().into_iter().flatten();
    things.extend(ids.filter_map(Value::as_i64).map(Thing::Notice));
    things
}

/// What is named where a proposal is accepted: beside the body's things the project it was made for, where the body names
/// no project.
fn to_accept(id: Option<i64>, body: &Value) -> Vec<Thing> {
    let stored = id.filter(|_| body["project_id"].as_i64().is_none());
    let mut things: Vec<Thing> = id.map(Thing::Proposal).into_iter().collect();
    things.extend(stored.map(Thing::ProposalsProject));
    things.extend(named_in(body));
    things
}

/// What a request is about. `None`: nothing here says so. `parts` are the path's, from `api` on.
pub(super) fn about(
    method: &str,
    parts: &[&str],
    query: &HashMap<String, String>,
    body: &Value,
) -> Option<About> {
    use About::{Computer, List, Things};
    let ["api", rest @ ..] = parts else {
        return None;
    };
    // The thing the path names, and those the body names beside it.
    let with = |thing: Option<Thing>| {
        let mut things = named_in(body);
        if let Some(thing) = thing {
            things.insert(0, thing);
        }
        Some(Things(things))
    };
    let numbered = |id: &str, of: fn(i64) -> Thing| with(id.parse().ok().map(of));
    let in_query = |key: &str| query.get(key).and_then(|v| v.parse::<i64>().ok());
    // Made in an organization: the one it names, else the built-in one.
    let made = || {
        with(
            body["org"]
                .is_null()
                .then(|| Thing::Org(crate::orgs::DEFAULT.into())),
        )
    };
    match (method, rest) {
        ("GET", ["tasks"]) => match in_query("project") {
            Some(project) => with(Some(Thing::Project(project))),
            None => Some(List),
        },
        ("GET", ["record"]) => match in_query("task") {
            Some(task) => with(Some(Thing::Task(task))),
            None => Some(List),
        },
        ("GET", ["board"]) => with(in_query("project").map(Thing::Project)),
        (
            "GET",
            ["state" | "find" | "rooms" | "goals" | "requests" | "schedules" | "hooks" | "notices"
            | "accounts" | "budgets" | "usage" | "track-record" | "mcp" | "settings" | "restart"
            | "doctor" | "events"],
        ) => Some(List),
        // Those it names, or all of the open organization's.
        ("POST", ["notices", _]) if body["ids"].is_null() => Some(List),
        ("POST", ["notices", _]) => with(None),

        ("POST", ["projects", "check" | "scan" | "new-folder"] | ["folders"]) => Some(Computer),
        ("POST", ["projects"] | ["projects", "clone"] | ["chats"] | ["rooms"]) => made(),
        ("POST", ["tasks"] | ["shares"] | ["hooks"]) => with(None),
        // A project moves to another organization by its setting `org`. That is the one request meant to go across: the
        // project has to be the open organization's, the other one is only where it goes.
        (_, ["projects", id, ..]) => numbered(id, Thing::Project),
        (_, ["tasks", id, ..]) => numbered(id, Thing::Task),
        (_, ["rooms", id, ..]) => numbered(id, Thing::Room),
        ("POST", ["proposals", id, "accept"]) => Some(Things(to_accept(id.parse().ok(), body))),
        ("POST", ["proposals", id, _]) => numbered(id, Thing::Proposal),
        ("POST", ["shares", id, _]) => numbered(id, Thing::Share),
        ("GET" | "POST", ["suggestions", id, _]) => numbered(id, Thing::Suggestion),
        ("POST", ["messages", id, _]) => numbered(id, Thing::Message),
        // Where it goes is in the body, a project and a task: both have to be the open organization's too.
        ("POST", ["crossings", id, _]) => numbered(id, Thing::Crossing),
        ("POST", ["permissions", id, _]) => numbered(id, Thing::Permission),
        ("POST", ["links", id, _]) => numbered(id, Thing::Link),
        ("POST", ["hooks", id, ..]) => with(Some(Thing::Hook((*id).into()))),
        ("POST", ["schedules", org, ..]) => with(Some(Thing::Org((*org).into()))),
        // The organizations themselves: the page that lists them all.
        (_, ["orgs"]) | ("POST", ["orgs", _] | ["orgs", _, "remove" | "initiative"]) => {
            Some(Computer)
        }
        // A budget of an organization, or of a part of it, is that one's; one of an account, or for each item, is the
        // computer's.
        ("POST", ["budgets"]) => match counted_by(body) {
            Some(thing) => with(Some(thing)),
            None => Some(Computer),
        },
        // One that is there, with what it is to count from now on, or the item that turns are let past it for.
        ("POST", ["budgets", id, ..]) => {
            let mut things = vec![Thing::Budget((*id).into())];
            things.extend(named_in(body));
            things.extend(counted_by(body));
            Some(Things(things))
        }
        // Its agents with their notes and skills and the undo of one, its goals, workflows and prompts.
        (_, ["orgs", org, _, ..]) => with(Some(Thing::Org((*org).into()))),

        (
            "GET",
            ["news" | "consent" | "agent-programs" | "abilities" | "workflow-examples" | "health"
            | "signin" | "program-runs"],
        )
        | ("GET", ["record", "actions" | "verify"] | ["places"])
        | (
            "POST",
            ["consent" | "settings" | "accounts" | "mcp" | "me" | "restart" | "used" | "signout"
            | "sign-ins" | "password"],
        )
        | (
            "POST",
            ["restart", "cancel"]
            | ["me", "later"]
            | ["sign-ins", _]
            | ["model-servers", "find" | "try"],
        )
        | (_, ["accounts" | "mcp" | "program-runs", _, ..]) => Some(Computer),
        _ => None,
    }
}

/// What came of asking where a request belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// All it names is in the open organization, or it is about the computer, or a list for the open one.
    Fits,
    /// It names no open organization.
    Unnamed,
    /// It names something that is not in the organization it names, or one that is not there.
    Elsewhere,
}

/// How many requests came, by what they ask (`GET tasks`), who sent them, and how they fit.
#[derive(Default)]
pub(super) struct Counts(Mutex<BTreeMap<(String, String, Fit), u64>>);

/// The most kinds of request counted apart: who sends one says its own name, so the names have no end.
const MOST_KINDS: usize = 400;

impl Counts {
    fn add(&self, ask: String, from: String, fit: Fit) {
        let mut counts = lock(&self.0);
        let key = (ask, from, fit);
        if counts.len() < MOST_KINDS || counts.contains_key(&key) {
            *counts.entry(key).or_default() += 1;
        }
    }

    /// `GET /api/places`: since this start, the requests that do not fit, and how many do.
    pub(super) fn view(&self) -> Value {
        let counts = lock(&self.0);
        let fits: u64 = counts
            .iter()
            .filter(|((_, _, fit), _)| *fit == Fit::Fits)
            .map(|(_, n)| n)
            .sum();
        let rest: Vec<Value> = counts
            .iter()
            .filter(|((_, _, fit), _)| *fit != Fit::Fits)
            .map(|((ask, from, fit), n)| {
                let why = match fit {
                    Fit::Unnamed => "names no organization",
                    _ => "in another organization",
                };
                json!({"ask": ask, "from": from, "why": why, "times": n})
            })
            .collect();
        json!({"fit": fits, "not": rest})
    }
}

/// What a budget in a request's body counts: an organization, for one of its workspaces and workflows too, or a project.
/// Read as the engine reads it to save it, so that no other spelling goes past; what it cannot read it does not save.
fn counted_by(body: &Value) -> Option<Thing> {
    match Scope::parse(body["scope"].as_str()?.trim()).ok()? {
        Scope::Org(org) | Scope::Workflow { org, .. } | Scope::Workspace { org, .. } => {
            Some(Thing::Org(org))
        }
        Scope::Project(folder) => Some(Thing::ProjectIn(folder)),
        Scope::Account(_) | Scope::Item => None,
    }
}

/// Who sent a request: Workroom's page, or the program that says its name.
fn sender(req: &Request) -> String {
    if req.headers.contains_key("sec-fetch-site") {
        return "page".into();
    }
    let agent = req.headers.get("user-agent").map_or("", String::as_str);
    let name: String = agent
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
        .take(20)
        .collect();
    if name.is_empty() {
        "a program with no name".into()
    } else {
        name.to_lowercase()
    }
}

/// The organization a request says is open. `Err`: its header and its query say two.
pub(super) fn open_at(req: &Request) -> Result<Option<&String>, ()> {
    match (req.headers.get(OPEN), req.query.get("org")) {
        (Some(header), Some(query)) if header != query => Err(()),
        (header, query) => Ok(header.or(query)),
    }
}

/// The refusal of a thing that is not in the open organization: as one that is not there at all.
fn not_here(thing: &Thing, parts: &[&str]) -> Refusal {
    let (kind, id) = match thing {
        Thing::Task(id) => ("task", id),
        Thing::Project(id) => ("project", id),
        Thing::Room(id) => ("room", id),
        Thing::Proposal(id) => ("proposal", id),
        Thing::Share(id) => ("share", id),
        Thing::Suggestion(id) => ("suggestion", id),
        Thing::Message(id) => ("message", id),
        Thing::Crossing(id) => ("crossing", id),
        Thing::Permission(id) => ("permission", id),
        Thing::Link(id) => ("link", id),
        Thing::Notice(id) => ("notice", id),
        Thing::Org(id) => return by_name("organization", id, parts),
        Thing::Hook(id) => return by_name("hook", id, parts),
        Thing::Budget(id) => return by_name("budget", id, parts),
        Thing::ProposalsProject(_) => {
            return bad_input(
                "the project it names is not there: choose the project the task belongs in",
            )
        }
        Thing::ProjectIn(folder) => return bad_input(crate::budgets::not_a_project(folder)),
        Thing::Folder(_) => {
            return bad_input("that folder is not one this organization's agents can be given")
        }
    };
    // One the path names is a missing address, one beside it a wrong request.
    let refusal = not_found(kind, id);
    if parts.get(2).is_some_and(|p| *p == id.to_string()) && parts[1].starts_with(kind) {
        refusal
    } else {
        named_in_body(refusal)
    }
}

fn by_name(kind: &str, id: &str, parts: &[&str]) -> Refusal {
    let refusal = not_found(kind, id);
    if parts.get(2) == Some(&id) {
        refusal
    } else {
        named_in_body(refusal)
    }
}

/// The organization that the answers to a request are cut to. `None`: every one's things, as it names none or asks for
/// all of them. One that was removed is the built-in one, which has what it left.
pub(super) fn part(engine: &Engine, open: Option<&String>) -> Option<String> {
    let open = open.filter(|open| *open != EVERY)?;
    let there = engine.is_org(open);
    Some(if there { open } else { crate::orgs::DEFAULT }.to_string())
}

/// Refuse a request about a thing of another organization than the one it names, and count where each belongs. The
/// organization its answer is cut to ([`part`]).
pub(super) fn check(
    engine: &Engine,
    req: &Request,
    parts: &[&str],
    body: &Value,
) -> R<Option<String>> {
    let open = open_at(req);
    let cut_to = part(engine, open.unwrap_or_default());
    let Some(about) = about(&req.method, parts, &req.query, body) else {
        return Ok(cut_to);
    };
    let (fit, answer) = match (open, &about) {
        (Err(()), _) => (Fit::Elsewhere, Err(bad_input(TWO))),
        (_, About::Computer) => (Fit::Fits, Ok(())),
        (Ok(None), _) => (Fit::Unnamed, Ok(())),
        // A page left open on an organization that was removed asks for its lists before it knows.
        (Ok(Some(open)), About::List) if open != EVERY && !engine.is_org(open) => {
            (Fit::Elsewhere, Ok(()))
        }
        (Ok(Some(_)), About::List) => (Fit::Fits, Ok(())),
        (Ok(Some(open)), About::Things(things)) => {
            match things.iter().find(|t| !engine.is_open_in(t, open)) {
                None => (Fit::Fits, Ok(())),
                Some(thing) => (Fit::Elsewhere, Err(not_here(thing, parts))),
            }
        }
    };
    let ask = format!("{} {}", req.method, parts.get(1).unwrap_or(&""));
    if fit != Fit::Fits {
        if let Some(file) = test_hook!("WORKROOM_TEST_PLACES") {
            let line = format!("{fit:?} {} {} {}\n", sender(req), req.method, req.path);
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file)
                .and_then(|mut f| f.write_all(line.as_bytes()));
        }
    }
    counts().add(ask, sender(req), fit);
    answer.map(|()| cut_to)
}

/// The counts of this start.
pub(super) fn counts() -> &'static Counts {
    static COUNTS: OnceLock<Counts> = OnceLock::new();
    COUNTS.get_or_init(Counts::default)
}
