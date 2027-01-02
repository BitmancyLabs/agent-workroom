//! "Before you start": what Workroom does, in plain words, read and accepted once before any agent starts.
//!
//! The text is built from the settings Workroom runs with (the agent program, its network list, the folders it is
//! shown, the data folder, and the person's own rules), so what a person accepts is what is true on this machine. Accepting writes one entry to
//! the record with the text's version and hash and the facts it was built from. When those facts change so that an
//! agent can do more than was accepted (a place added to the network list, a tool folder, a rule that asks less) or
//! the text's version goes up, the screen asks again, naming what changed. A change that only lets agents do less (a
//! place taken off, a rule that asks more or refuses) is covered by what was accepted, and asks nothing
//! (`covers`). Withdrawing writes an entry too. Nothing is deleted.
//!
//!   workroom consent show | accept VERSION | withdraw   [--home DIR]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agent::entry::AgentEntry;
use agent::kinds::AgentKind;
use agent::rules::{Kind, Rules};
use serde_json::{json, Value};

use crate::settings::sandbox_off::{Open, Projects, When, AGENT_SANDBOX};
use crate::settings::{self, Settings};

// The parts of the module, whose items are named as the module's own.
mod text;
pub use text::*;

/// Goes up when the text changes in what it says, not for a typo.
///
/// Once it changed in what it says and the number stayed: commands and tool programs lost the network that the agent
/// program itself has (`proxy::Proxy::start_checked`), so version 12 says since then that they do not reach it, and
/// that a command may still get the agent program to. Agents can only do less than who accepted it before read, and
/// the one thing that gives some of it back, `agent.commands_egress`, is a fact that an older acceptance counts as
/// empty ([`reach_within`]): filling it in asks again. Asking everybody again would have been for nothing they lose.
///
/// It stays too with what may run with no sandbox ([`Facts::no_sandbox`]): an older acceptance knows of none, so who
/// allows some is asked again, and nobody else reads another word than before.
pub const VERSION: u64 = 12;
const SUBJECT: &str = "consent";

/// What the text says about this machine. Each is named, so a change can be shown by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// Which agent program runs (`agent.kind`).
    pub kind: AgentKind,
    pub program: String,
    /// The words the person gave to start an ACP agent (`agent.args`), when they are not Workroom's own for its kind:
    /// they can take away the program's own sandbox or its questions, so they are accepted with it.
    pub args: Option<Vec<String>>,
    pub network: Vec<String>,
    /// The places that commands and tool programs may reach too (`agent.commands_egress`), as the settings say it.
    pub commands_egress: Vec<String>,
    pub data: String,
    pub tools: Vec<String>,
    pub extra_ro: Vec<String>,
    /// The sign-in file that is shown to the agent, when there is one.
    pub sign_in: Option<String>,
    /// The settings say `agent.login_file = none`: no sign-in file is meant to be shown. Not the same as
    /// [`Facts::sign_in`] being none because no file was found, and the text says the two apart.
    pub sign_in_none: bool,
    /// The person's rules, each `name=word`, in a fixed order.
    pub rules: Vec<String>,
    /// Each project that has settings of its own, with them, in words.
    pub projects: Vec<String>,
    /// Each other agent a person may choose for a task (`agent.kinds`), with what it can reach, in words.
    pub choices: Vec<String>,
    /// Structured entries of [`Facts::choices`], kept by [`Facts::with_choices`] for `covers`; not written by
    /// `to_json` and not part of the text.
    chosen: BTreeMap<(String, String), Choice>,
    /// What new work runs as when nobody chooses (`agent.default`), when it is one of [`Facts::choices`]: that line.
    /// None when new work runs as the agent program's own account. It changes what the text says, not what an
    /// agent can reach (each account offered is in `choices` either way), so it is not weighed in `covers`: picking
    /// another account that is offered asks nothing again.
    pub new_work: Option<String>,
    /// Each tool (MCP server) of the settings file, which a named agent may be given, in words
    /// (`agent::mcp::McpServer::line`): the program it runs in the sandbox, or the place it adds to the network.
    pub mcp: Vec<String>,
    /// Who may use each of those tools, by its id. An acceptance keeps it, so that giving a tool to more agents asks
    /// again (`covers`).
    pub mcp_users: BTreeMap<String, MayUse>,
    /// What an agent of each of those projects can reach and do, as `reach` gives it, by the project's folder. Kept
    /// with an acceptance so that a later change can be weighed against it (`covers`); not part of the text.
    pub each_project: BTreeMap<String, Value>,
    /// What starts with nobody at the page (`intake.schedules`, `intake.hooks_start`), in words. Empty: nothing
    /// does, and the text says nothing of it.
    pub intake: Vec<String>,
    /// Where the web searches go that Workroom makes for an agent (`web.search`): the service and its place, in words.
    /// None when they are off. Another service is another place that gets their words, so it asks again.
    pub searches: Option<String>,
    /// What may run with no sandbox, as the settings and this computer's organizations have it; none when nothing may,
    /// and then the text says nothing of it and an acceptance does not hold it.
    pub no_sandbox: Option<Open>,
    /// What the person calls each account, by its id, for the sentences that name one ("Run Qwen 4 on this machine
    /// instead"). Not a fact of what agents can do: a new name asks nothing again, and it is not kept with an
    /// acceptance.
    pub names: BTreeMap<String, String>,
}

/// What the text says when the schedules of workflow files are on.
pub const SCHEDULES_ON: &str = "Schedules are on (intake.schedules): a schedule written in a workflow file makes an     item at its times and runs that item's first step, agents included, with nobody at the page";
/// What the text says when agents may message each other (`messages.reach`), by its word.
pub fn messages_line(reach: &str) -> Option<&'static str> {
    match reach {
        "project" => Some(
            "Agents message each other (messages.reach = project): an agent at work may send a message to the agent \
             of any other item of its project, and a message that asks for an answer starts that agent's turn, with \
             nobody at the page; every message is in the record, and limits hold the rest for you",
        ),
        "goal" => Some(
            "Agents message each other (messages.reach = goal): an agent at work may send a message to the agent of \
             any other item of its project, and of any item of its goal in another project of its organization, and \
             a message that asks for an answer starts that agent's turn, with nobody at the page; every message is in \
             the record, and limits hold the rest for you",
        ),
        "family" => Some(
            "Agents message each other (messages.reach = family): an agent at work may send a message to the agent \
             of an item its own item made, was made by, or was made beside, and a message that asks for an answer \
             starts that agent's turn, with nobody at the page; every message is in the record, and limits hold the \
             rest for you",
        ),
        _ => None,
    }
}

/// The line "Before you start" says for `sessions.reach`: none when it is `off`.
pub fn sessions_line(reach: &str) -> Option<&'static str> {
    match reach {
        "goal" => Some(
            "Agents read other sessions (sessions.reach = goal): an agent at work may read the conversation and record \
             of any other item of its project, and of any item of its goal in another project of its organization, \
             finished ones included; it only reads, each read is in the record, and what it reads is given to it as \
             another task's words, not yours",
        ),
        "project" => Some(
            "Agents read other sessions (sessions.reach = project): an agent at work may read the conversation and \
             record of any other item of its project, finished ones included; it only reads, each read is in the \
             record, and what it reads is given to it as another task's words, not yours",
        ),
        "family" => Some(
            "Agents read other sessions (sessions.reach = family): an agent at work may read the conversation and \
             record of an item its own item made, was made by, or was made beside; it only reads, each read is in \
             the record, and what it reads is given to it as another task's words, not yours",
        ),
        _ => None,
    }
}

/// The facts that are no part of what one agent reaches ([`Facts::reach`]): each is weighed on its own in `covers`.
const WEIGHED_APART: [&str; 10] = [
    "data",
    "projects",
    "each_project",
    "choices",
    "new_work",
    "intake",
    "searches",
    "mcp",
    "mcp_users",
    "no_sandbox",
];

/// Who may use a tool (MCP server) the person added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MayUse {
    /// What the person calls the tool; empty when it has only its id.
    pub name: String,
    /// Every agent, in every task (`agents = "every"` of its table).
    pub every: bool,
    /// The named agents whose files name it: each one's organization and id, as `ORG/ID`, with its name.
    pub agents: Vec<(String, String)>,
    /// For a service with a key of the person's: the organizations it works for, each by its name. None for any other
    /// tool. The ids are in the tool's own line, which is what an acceptance is weighed by.
    pub key_for: Option<Vec<String>>,
}

/// An organization by its name, as the text says it; by its id where its file cannot be read.
fn org_said(id: &str) -> String {
    crate::orgs::root()
        .and_then(|root| crate::orgs::read(&root, id).ok()?)
        .map_or_else(|| id.to_string(), |org| org.name)
}

/// What the text says when an item a webhook made runs by itself.
pub const HOOKS_RUN: &str = "Items made by webhooks run by themselves (intake.hooks_start): a request signed with a     hook's key makes an item and runs its first step, agents included, and the item holds text that was written     outside this machine";

impl Facts {
    /// The facts of the settings' agents, as both `start` and `workroom setup` find them.
    pub fn of_agents(agents: &crate::settings::Agents, data: &Path) -> Facts {
        Facts::of(&agents.every, data)
            .with_sign_in_none(agents.sign_in_none)
            .with_projects(&agents.projects, &agents.own)
            .with_choices(&agents.choices)
            .with_new_work(agents)
            .with_intake(agents.schedules_on, agents.hooks_run)
            .with_messages(agents.messages_reach)
            .with_sessions(agents.sessions_reach)
            .with_searches(agents.searches.as_ref())
            .with_mcp(&agents.mcp)
            .with_mcp_users(agents)
            .with_no_sandbox(agents)
            .with_names(&agents.accounts)
    }

    pub fn of(agent: &AgentEntry, data: &Path) -> Facts {
        Facts {
            kind: agent.kind,
            // As named, not by its real path: claude's own install keeps each version in its own file, and an
            // update must not ask again.
            program: agent.program_named.to_string_lossy().into_owned(),
            args: args_given(agent),
            network: agent
                .egress
                .iter()
                .map(|(h, p)| format!("{h}:{p}"))
                .collect(),
            commands_egress: agent
                .commands_egress
                .iter()
                .map(|(h, p)| format!("{h}:{p}"))
                .collect(),
            data: data.to_string_lossy().into_owned(),
            tools: agent
                .tools
                .iter()
                .map(|t| t.to_string_lossy().into_owned())
                .collect(),
            extra_ro: agent
                .extra_ro
                .iter()
                .map(|(s, d)| format!("{s} as {d}"))
                .collect(),
            // Bound into the sandbox only when it is there, as the engine does.
            sign_in: agent
                .login_file
                .as_ref()
                .filter(|f| f.exists())
                .map(|f| f.to_string_lossy().into_owned()),
            sign_in_none: false,
            rules: rules_facts(&agent.rules),
            projects: vec![],
            choices: vec![],
            chosen: BTreeMap::new(),
            new_work: None,
            mcp: vec![],
            mcp_users: BTreeMap::new(),
            each_project: BTreeMap::new(),
            intake: vec![],
            searches: None,
            no_sandbox: None,
            names: BTreeMap::new(),
        }
    }

    /// With what the person calls each account that has a name of its own.
    pub fn with_names(mut self, accounts: &[agent::accounts::Account]) -> Facts {
        self.names = accounts
            .iter()
            .filter(|a| !a.label.trim().is_empty())
            .map(|a| (a.id.clone(), a.label.trim().to_string()))
            .collect();
        self
    }

    /// With what new work runs as (`agent.default`) where it is not the agent program's own account: the line of
    /// [`Facts::choices`] that says it.
    pub fn with_new_work(mut self, agents: &crate::settings::Agents) -> Facts {
        let word = agents.default_word("");
        self.new_work = agents
            .choices
            .get(&(String::new(), word))
            .map(|agent| choice_line("", agent));
        self
    }

    /// With what starts by itself, as the settings say.
    pub fn with_intake(mut self, schedules_on: bool, hooks_run: bool) -> Facts {
        self.intake = [(schedules_on, SCHEDULES_ON), (hooks_run, HOOKS_RUN)]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, line)| line.to_string())
            .collect();
        self
    }

    /// With what the settings say of the sign-in: `agent.login_file = none` is a person's word, not a file that
    /// went missing (`settings::Agents::sign_in_none`).
    pub fn with_sign_in_none(mut self, none: bool) -> Facts {
        self.sign_in_none = none;
        self
    }

    /// With agents that message each other, as `messages.reach` says: one more line of what starts by itself.
    pub fn with_messages(mut self, reach: &str) -> Facts {
        self.intake.extend(messages_line(reach).map(str::to_string));
        self
    }

    /// With what `sessions.reach` lets an agent read of other items.
    pub fn with_sessions(mut self, reach: &str) -> Facts {
        self.intake.extend(sessions_line(reach).map(str::to_string));
        self
    }

    /// With where an agent's web searches go, as `web.search` says.
    pub fn with_searches(mut self, service: Option<&crate::web::Service>) -> Facts {
        self.searches = service.map(crate::web::Service::said);
        self
    }

    /// With the tools (MCP servers) of the settings file: one line each.
    pub fn with_mcp(mut self, tools: &[agent::mcp::McpServer]) -> Facts {
        self.mcp = tools.iter().map(agent::mcp::McpServer::line).collect();
        self
    }

    /// With who may use each tool: every agent as the settings say, and the named agents whose files name it. The
    /// files are read only when there is a tool.
    pub fn with_mcp_users(mut self, agents: &crate::settings::Agents) -> Facts {
        if agents.mcp.is_empty() {
            return self;
        }
        let users = crate::orgs::root().map_or_else(Vec::new, |r| crate::orgs::tool_users(&r));
        self.mcp_users = agents
            .mcp
            .iter()
            .map(|tool| {
                let named = users.iter().filter(|u| u.tools.contains(&tool.id));
                let may = MayUse {
                    name: agents.mcp_names.get(&tool.id).cloned().unwrap_or_default(),
                    every: agents.mcp_every.contains(&tool.id),
                    agents: named
                        .map(|u| (format!("{}/{}", u.org, u.agent), u.name.clone()))
                        .collect(),
                    key_for: tool
                        .key()
                        .map(|k| k.orgs.iter().map(|o| org_said(o)).collect()),
                };
                (tool.id.clone(), may)
            })
            .collect();
        self
    }

    /// With what may run with no sandbox. The organizations' files are read only when the settings allow some.
    pub fn with_no_sandbox(mut self, agents: &crate::settings::Agents) -> Facts {
        self.no_sandbox = crate::orgs::sandbox_off_here(agents.sandbox_off.clone()).open();
        self
    }

    /// With the other agents a person may choose for a task: one line each, by kind and project.
    pub fn with_choices(mut self, choices: &crate::settings::TaskAgents) -> Facts {
        self.chosen = choices
            .iter()
            .map(|((dir, id), a)| {
                let c = Choice {
                    entry_id: a.id.clone(),
                    kind: a.kind,
                    program: a.program_named.clone(),
                    args: args_given(a),
                    sign_in: a.login_file.clone().filter(|f| f.exists()),
                    server: a.server.clone(),
                    egress: a.egress.clone(),
                    hermes: a.hermes.as_ref().map(|h| h.folders.clone()),
                    pi: a
                        .pi
                        .as_ref()
                        .map(|p| (p.adapter.clone(), p.runtime.clone(), p.folders.clone())),
                    line: choice_line(dir, a),
                };
                ((dir.clone(), id.clone()), c)
            })
            .collect();
        self.choices = self.chosen.values().map(|c| c.line.clone()).collect();
        self
    }

    /// What an agent can reach and do: these facts but the data folder, the projects and the other agents a task may
    /// choose (weighed on their own in `covers`).
    fn reach(&self) -> Value {
        let mut v = self.to_json();
        if let Some(o) = v.as_object_mut() {
            for key in WEIGHED_APART {
                o.remove(key);
            }
        }
        v
    }

    /// With the projects that have settings of their own: `own` holds the keys each one sets, and `agents` the agent
    /// it runs with.
    pub fn with_projects(
        mut self,
        agents: &BTreeMap<String, AgentEntry>,
        own: &BTreeMap<String, Vec<(&'static str, String)>>,
    ) -> Facts {
        // A project's own word on the sandbox is no line here: `with_no_sandbox` says which projects have none.
        let own: BTreeMap<&String, Vec<&str>> = own
            .iter()
            .map(|(dir, keys)| {
                let keys = keys.iter().map(|(k, _)| *k);
                (dir, keys.filter(|k| *k != AGENT_SANDBOX).collect())
            })
            .filter(|(_, keys): &(_, Vec<&str>)| !keys.is_empty())
            .collect();
        self.projects = own
            .iter()
            .filter_map(|(dir, keys)| {
                let agent = agents.get(*dir)?;
                Some(project_line(dir, keys, agent))
            })
            .collect();
        let data = PathBuf::from(&self.data);
        self.each_project = own
            .keys()
            .filter_map(|dir| {
                let reach = Facts::of(agents.get(*dir)?, &data).reach();
                Some(((*dir).clone(), reach))
            })
            .collect();
        self
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "kind": self.kind.word(), "program": self.program, "args": self.args, "network": self.network,
            "commands_egress": self.commands_egress,
            "data": self.data,
            "tools": self.tools, "extra_ro": self.extra_ro, "sign_in": self.sign_in,
            "sign_in_none": self.sign_in_none, "rules": self.rules,
            "projects": self.projects, "choices": self.choices, "new_work": self.new_work,
            "each_project": self.each_project,
            "intake": self.intake,
            "searches": self.searches,
            "mcp": self.mcp,
        });
        if !self.mcp_users.is_empty() {
            v["mcp_users"] = self
                .mcp_users
                .iter()
                .map(|(id, may)| {
                    let agents: Vec<&str> = may.agents.iter().map(|(a, _)| a.as_str()).collect();
                    (id.clone(), json!({"every": may.every, "agents": agents}))
                })
                .collect::<serde_json::Map<String, Value>>()
                .into();
        }
        if let Some(open) = &self.no_sandbox {
            v["no_sandbox"] = open_json(open);
        }
        v
    }
}

/// What may run with no sandbox, as an acceptance keeps it: when, and the projects, or the ones that are left out where
/// it is every project.
fn open_json(open: &Open) -> Value {
    let (key, dirs) = match &open.projects {
        Projects::Only(dirs) => ("projects", dirs),
        Projects::AllBut(dirs) => ("every_project_but", dirs),
    };
    json!({"when": open.when.word(), key: dirs})
}

/// What an acceptance says of it, read back; none for anything that is not as [`open_json`] writes it.
fn open_of(then: &Value) -> Option<Open> {
    let dirs = |key: &str| -> Option<Vec<String>> {
        then.get(key)?
            .as_array()?
            .iter()
            .map(|dir| dir.as_str().map(str::to_string))
            .collect()
    };
    let projects = match (dirs("projects"), dirs("every_project_but")) {
        (Some(only), None) => Projects::Only(only),
        (None, Some(kept)) => Projects::AllBut(kept),
        _ => return None,
    };
    let when = When::of(then["when"].as_str());
    Some(Open { when, projects })
}

/// Nothing may run with no sandbox now that could not `then` (`no_sandbox` of an acceptance). One from before there was
/// such a choice, or from while nothing could, covers none.
fn no_sandbox_within(then: Option<&Value>, now: &Facts) -> bool {
    now.no_sandbox
        .as_ref()
        .is_none_or(|now| then.and_then(open_of).is_some_and(|then| now.within(&then)))
}

/// How much a rule's word lets through, from a refusal to a "go ahead".
fn reach_of(word: &str) -> Option<u8> {
    match word {
        "deny" => Some(0),
        "ask" => Some(1),
        "allow" => Some(2),
        _ => None,
    }
}

/// Every item of `now` is in `then`.
fn within(then: &Value, now: &Value) -> bool {
    match (then.as_array(), now.as_array()) {
        (Some(t), Some(n)) => n.iter().all(|x| t.contains(x)),
        _ => false,
    }
}

/// Every line of `now` is in `then`, or is the narrower reach of a line `then` has: messages or reading of the same
/// project only, where the whole goal was accepted (`goal` is `project` and more).
fn intake_within(then: &Value, now: &Value) -> bool {
    let narrower = [
        (messages_line("project"), messages_line("goal")),
        (sessions_line("project"), sessions_line("goal")),
    ];
    match (then.as_array(), now.as_array()) {
        (Some(t), Some(n)) => n.iter().all(|x| {
            t.contains(x)
                || narrower.iter().any(|(less, more)| {
                    x.as_str() == *less
                        && more.is_some_and(|m| t.iter().any(|y| y.as_str() == Some(m)))
                })
        }),
        _ => false,
    }
}

/// Each tool the person added may be used now by no agent that could not use it `then` (`mcp_users` of an acceptance).
/// An acceptance from before this was kept was of a text that said "a named agent whose file lists them": it covers
/// the named agents, and never every agent.
fn tool_users_within(then: Option<&Value>, now: &Facts) -> bool {
    now.mcp_users.iter().all(|(id, may)| {
        let Some(then) = then else {
            return !may.every;
        };
        let was = &then[id.as_str()];
        was["every"] == true
            || (!may.every
                && may
                    .agents
                    .iter()
                    .all(|(agent, _)| within(&was["agents"], &json!([agent]))))
    })
}

/// Each rule of `now` lets through no more than the same rule of `then`.
fn rules_within(then: &Value, now: &Value) -> bool {
    let (Some(t), Some(n)) = (then.as_array(), now.as_array()) else {
        return false;
    };
    let word = |list: &[Value], name: &str| {
        list.iter()
            .filter_map(Value::as_str)
            .find_map(|r| r.strip_prefix(name)?.strip_prefix('=').and_then(reach_of))
    };
    n.iter().filter_map(Value::as_str).all(|r| {
        let name = r.split('=').next().unwrap_or("");
        matches!((word(t, name), word(n, name)), (Some(was), Some(is)) if is <= was)
    })
}

/// What an agent can reach and do now (`Facts::reach`) is no more than it could then: the same program, no place,
/// folder or sign-in it was not shown then, and no rule that asks less.
fn reach_within(then: &Value, now: &Value) -> bool {
    let same = |k: &str| then.get(k).is_some() && then[k] == now[k];
    same("kind")
        && same("program")
        // Words of the person's own to start it are the ones accepted; Workroom's own (null) need nothing. An
        // acceptance from before they were kept had Workroom's own.
        && (now["args"].is_null() || then.get("args") == Some(&now["args"]))
        && (now["sign_in"].is_null() || same("sign_in"))
        && ["network", "tools", "extra_ro"]
            .iter()
            .all(|k| within(&then[*k], &now[*k]))
        // An acceptance from before there was such a list opened no place to commands.
        && within(
            then.get("commands_egress").unwrap_or(&json!([])),
            &now["commands_egress"],
        )
        && rules_within(&then["rules"], &now["rules"])
}

/// What [`choice_line`] says of one `agent.kinds` entry, kept for field-by-field comparison in `covers`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    entry_id: String,
    kind: AgentKind,
    program: PathBuf,
    args: Option<Vec<String>>,
    sign_in: Option<PathBuf>,
    server: Option<agent::server::ModelServer>,
    egress: Vec<(String, u16)>,
    hermes: Option<Vec<PathBuf>>,
    pi: Option<(PathBuf, PathBuf, Vec<PathBuf>)>,
    line: String,
}

impl Choice {
    /// Everything `choice_line` says matches `every`, except that `self`'s network list may hold fewer places.
    fn same_except_fewer_places(&self, every: &Choice) -> bool {
        self.entry_id == every.entry_id
            && self.kind == every.kind
            && self.program == every.program
            && self.args == every.args
            && self.sign_in == every.sign_in
            && self.server == every.server
            && self.hermes == every.hermes
            && self.pi == every.pi
            && self.egress.iter().all(|p| every.egress.contains(p))
    }
}

/// Each `agent.kinds` entry now is in `then` word for word, or in a project without own settings in `then`
/// matching the accepted no-place entry of the same id in everything but a network list with fewer places.
fn choices_within(then: &Value, now: &Facts) -> bool {
    let chosen_then: Vec<&str> = then
        .get("choices")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let was = then.get("each_project").and_then(Value::as_object);
    let project_covered = |dir: &str, id: &String, c: &Choice| {
        if dir.is_empty() || was.is_none_or(|w| w.contains_key(dir)) {
            return false;
        }
        now.chosen
            .get(&(String::new(), id.clone()))
            .is_some_and(|e| {
                chosen_then.contains(&e.line.as_str()) && c.same_except_fewer_places(e)
            })
    };
    now.choices.iter().all(|line| {
        let matches: Vec<_> = now.chosen.iter().filter(|(_, c)| c.line == *line).collect();
        if matches.is_empty() {
            return chosen_then.contains(&line.as_str());
        }
        let exact = chosen_then.iter().filter(|t| **t == line.as_str()).count();
        exact >= matches.len()
            || matches
                .into_iter()
                .all(|((dir, id), c)| project_covered(dir, id, c))
    })
}

/// Does an acceptance of the facts `then` (as `to_json` wrote them) cover the facts `now`? It does when no agent, of
/// any project, can do more now than it could then: a change that only takes away needs no new acceptance.
pub fn covers(then: &Value, now: &Facts) -> bool {
    let now_json = now.to_json();
    if then.get("data") != Some(&now_json["data"]) || !reach_within(then, &now.reach()) {
        return false;
    }
    if !no_sandbox_within(then.get("no_sandbox"), now) {
        return false;
    }
    // Each agent a task may choose now was accepted as it is, or matches the accepted no-place entry in a project's
    // first own setting with no wider network. One taken away needs nothing.
    if !choices_within(then, now) {
        return false;
    }
    // Nothing starts by itself now that did not when accepted. An acceptance from before there was intake had none.
    let started_then = then.get("intake").cloned().unwrap_or_else(|| json!([]));
    if !intake_within(&started_then, &now_json["intake"]) {
        return false;
    }
    // Searches go nowhere now, or to the very place that was accepted.
    if now.searches.is_some() && then.get("searches") != Some(&now_json["searches"]) {
        return false;
    }
    // Each tool (MCP server) an agent may be given now was there, as it is, when accepted: a new one, or one whose
    // program, words or address changed, asks again. One taken away needs nothing. An acceptance from before there
    // were tools was of none.
    let tools_then: Vec<&str> = then
        .get("mcp")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !now.mcp.iter().all(|line| {
        tools_then
            .iter()
            .any(|then| agent::mcp::line_covers(then, line))
    }) || !tool_users_within(then.get("mcp_users"), now)
    {
        return false;
    }
    if then.get("projects").unwrap_or(&json!([])) == &now_json["projects"] {
        return true;
    }
    // An acceptance from before each project's reach was kept says nothing a change can be weighed against.
    let Some(was) = then.get("each_project").and_then(Value::as_object) else {
        return false;
    };
    let every_then = {
        let mut v = then.clone();
        if let Some(o) = v.as_object_mut() {
            for key in WEIGHED_APART {
                o.remove(key);
            }
        }
        v
    };
    let every_now = now.reach();
    let dirs: std::collections::BTreeSet<&String> =
        was.keys().chain(now.each_project.keys()).collect();
    dirs.into_iter().all(|dir| {
        reach_within(
            was.get(dir).unwrap_or(&every_then),
            now.each_project.get(dir).unwrap_or(&every_now),
        )
    })
}

/// The last word in the record about consent.
#[derive(Debug, Clone)]
pub struct Last {
    pub action: String,
    pub ts: i64,
    pub hash: String,
    pub version: u64,
    pub facts: Value,
}

/// Read the record for the last acceptance or withdrawal, a line at a time. Lines that cannot be about consent are
/// not parsed. A record with bytes that are not text is an error, so no agent starts on it: the damaged line could
/// be the withdrawal.
pub fn last_word(record_file: &Path) -> Result<Option<Last>, String> {
    let _lock = ledger::record::read_lock(record_file);
    let last = ledger::record::last_matching(record_file, 1, &mut |line| {
        Some(line)
            .filter(|l| l.contains("\"consent."))
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|e| {
                e["subject"] == SUBJECT
                    && (e["action"] == "consent.accept" || e["action"] == "consent.withdraw")
            })
    })
    .map_err(|e| format!("the record cannot be read: {e}"))?;
    Ok(last.1.into_iter().next().map(|e| Last {
        action: e["action"].as_str().unwrap_or("").to_string(),
        ts: e["ts"].as_i64().unwrap_or(0),
        hash: e["detail"]["hash"].as_str().unwrap_or("").to_string(),
        version: e["detail"]["version"].as_u64().unwrap_or(0),
        facts: e["detail"]["facts"].clone(),
    }))
}

/// Where this person stands: accepted the text as it is now, or not, and if they had accepted an earlier one, what
/// changed since.
pub fn status(record_file: &Path, f: &Facts) -> Result<Value, String> {
    Ok(status_of(last_word(record_file)?.as_ref(), f))
}

/// `status`, from the last word already read.
pub fn status_of(last: Option<&Last>, f: &Facts) -> Value {
    let now = hash(f);
    let accepted = accepts(last, f);
    let mut changed = Vec::new();
    if let Some(l) = last.filter(|l| l.action == "consent.accept" && !accepted) {
        if l.version != VERSION {
            changed.push("the text itself".to_string());
        }
        let current = f.to_json();
        for (key, name) in FACT_NAMES {
            // An acceptance from before projects had settings of their own was of none, and so for the others.
            let none_then = ["projects", "choices", "mcp", "intake", "commands_egress"];
            let then = match l.facts.get(key) {
                None if none_then.contains(&key) => Some(json!([])),
                then => then.cloned(),
            };
            let differs = if key == "choices" {
                !choices_within(&l.facts, f)
            } else {
                then.is_some_and(|then| then != current[key])
            };
            if differs {
                changed.push(name.to_string());
            }
        }
        if !tool_users_within(l.facts.get("mcp_users"), f) {
            changed.push("who may use a tool you added".to_string());
        }
        if !no_sandbox_within(l.facts.get("no_sandbox"), f) {
            changed.push("what runs with no sandbox".to_string());
        }
        if changed.is_empty() {
            changed.push("the text itself".to_string());
        }
    }
    json!({
        "accepted": accepted,
        "version": VERSION,
        "hash": now,
        "text": text(f),
        "changed": changed,
        "withdrawn": last.is_some_and(|l| l.action == "consent.withdraw"),
        "accepted_at": last.filter(|_| accepted).map(|l| l.ts),
        // Accepted as it read then, which let agents do more than this text does now.
        "covered": accepted && last.is_some_and(|l| l.hash != now),
    })
}

pub fn is_accepted(record_file: &Path, f: &Facts) -> Result<bool, String> {
    Ok(accepts(last_word(record_file)?.as_ref(), f))
}

/// Does this last word accept the text as it reads with these facts?
/// It does when it accepted this text, or a text of this version whose facts let agents do at least as much.
pub fn accepts(last: Option<&Last>, f: &Facts) -> bool {
    last.is_some_and(|l| {
        l.action == "consent.accept"
            && (l.hash == hash(f) || (l.version == VERSION && covers(&l.facts, f)))
    })
}

/// The detail of an acceptance entry.
pub fn accept_detail(f: &Facts, via: &str) -> Value {
    json!({"version": VERSION, "hash": hash(f), "via": via, "facts": f.to_json()})
}

pub const REFUSAL: &str =
    "Read \"Before you start\" first: it says what an agent can reach on this machine. It is on \
                           this page, or run `workroom setup` in a terminal.";

/// Append one entry, as the program does when it runs: under the record's lock, with its anchor copy.
fn append(home: &Path, action: &str, detail: Value) -> Result<(), String> {
    crate::record_entry::append_as_person(home, action, SUBJECT, detail)
}

/// The facts for this machine, from the settings, as `start` would find them.
pub fn facts_here(home: Option<String>) -> Result<(PathBuf, Facts), String> {
    let settings = Settings::load()?;
    let home = settings::data_folder(home, &settings)?;
    // The person's home folder as the server reads it: an empty HOME is none, in both.
    let agents = settings::Agents::of(&settings, crate::paths::user_home().as_deref(), &home)?;
    let facts = Facts::of_agents(&agents, &home);
    Ok((home, facts))
}

/// Accept from a terminal or a script: only the version that is current, so nobody accepts a text they were not
/// shown.
pub fn accept_here(home: &Path, f: &Facts, version: &str, via: &str) -> Result<(), String> {
    if version.trim() != VERSION.to_string() {
        return Err(format!(
            "the text of \"Before you start\" is version {VERSION}, not {version}: read it with `workroom consent show`"
        ));
    }
    append(home, "consent.accept", accept_detail(f, via))
}

/// `workroom consent`.
pub fn main(args: &[String]) -> ExitCode {
    let mut words = Vec::new();
    let mut home = None;
    let mut it = crate::cmdline::Words::new(args);
    while let Some(w) = it.next() {
        match w {
            // Without its folder, the default one.
            "--home" => home = it.value(w).ok(),
            other => words.push(other.to_string()),
        }
    }
    let usage = || {
        crate::cmdline::usage(
            "usage: workroom consent show | accept VERSION | withdraw   [--home DIR]",
        )
    };
    let (home, facts) = match facts_here(home) {
        Ok(x) => x,
        Err(why) => return crate::cmdline::failed("consent", why),
    };
    let file = crate::paths::record_file(&home);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["show"] => status(&file, &facts).map(|s| {
            print!("{}", render(&facts));
            println!();
            if s["accepted"] == true {
                println!("Accepted in the record.");
            } else if s["withdrawn"] == true {
                println!("Not accepted: it was withdrawn. Agents do not start until it is accepted again.");
            } else if let Some(c) = s["changed"].as_array().filter(|c| !c.is_empty()) {
                let names: Vec<&str> = c.iter().filter_map(Value::as_str).collect();
                println!("Accepted before, but this changed since: {}. Agents do not start until it is accepted again.", names.join(", "));
            } else {
                println!("Not accepted yet. Agents do not start until it is.");
            }
            println!("To accept: workroom consent accept {VERSION}");
        }),
        ["accept", version] => accept_here(&home, &facts, version, "terminal").map(|_| {
            println!("Accepted \"Before you start\", version {VERSION}. It is in the record.");
        }),
        ["withdraw"] => append(&home, "consent.withdraw", json!({"version": VERSION, "via": "terminal"})).map(|_| {
            println!("Withdrawn. No agent starts until \"Before you start\" is accepted again. Nothing was deleted.");
        }),
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => crate::cmdline::failed("consent", why),
    }
}

#[cfg(test)]
mod tests;
