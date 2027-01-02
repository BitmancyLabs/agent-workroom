//! The text itself: the lines built from the facts, as the page shows it (`text`) and as a terminal does (`render`).

use super::*;

pub(super) fn rules_facts(r: &Rules) -> Vec<String> {
    let mut out: Vec<String> = Kind::ALL
        .iter()
        .map(|k| {
            format!(
                "{}={}",
                k.setting().0.trim_start_matches("rules."),
                r.get(*k).word()
            )
        })
        .collect();
    out.push(format!(
        "read_commands={}",
        if r.read_commands { "allow" } else { "ask" }
    ));
    out
}

/// What a project sets of its own, in words: only the settings it has, each as the agent runs with it.
pub(super) fn project_line(dir: &str, keys: &[&str], agent: &AgentEntry) -> String {
    let joined = |items: Vec<String>| items.join(", ");
    let mut parts = Vec::new();
    for key in keys {
        let part = match *key {
            "agent.kind" => format!("runs {}", agent.kind.name()),
            "agent.program" => format!("program {}", agent.program_named.to_string_lossy()),
            "agent.args" => match args_given(agent) {
                Some(words) => format!("started as `{}`", words.join(" ")),
                None => format!("started as {}'s own words", agent.kind.name()),
            },
            "agent.egress" if agent.egress.is_empty() => "no network at all".to_string(),
            "agent.egress" => format!(
                "connects only to {}",
                joined(
                    agent
                        .egress
                        .iter()
                        .map(|(h, p)| format!("{h}:{p}"))
                        .collect()
                )
            ),
            "agent.commands_egress" if agent.commands_egress.is_empty() => {
                "commands and tool programs connect nowhere".to_string()
            }
            "agent.commands_egress" => format!(
                "commands and tool programs may connect to {} too",
                joined(
                    agent
                        .commands_egress
                        .iter()
                        .map(|(h, p)| format!("{h}:{p}"))
                        .collect()
                )
            ),
            "agent.tools" if agent.tools.is_empty() => "no tool folders".to_string(),
            "agent.tools" => format!(
                "tool folders, read-only: {}",
                joined(
                    agent
                        .tools
                        .iter()
                        .map(|t| t.to_string_lossy().into_owned())
                        .collect()
                )
            ),
            "agent.extra_ro" if agent.extra_ro.is_empty() => "no other folders".to_string(),
            "agent.extra_ro" => format!(
                "other folders, read-only: {}",
                joined(
                    agent
                        .extra_ro
                        .iter()
                        .map(|(s, d)| format!("{s} as {d}"))
                        .collect()
                )
            ),
            "rules.read_commands" => format!(
                "commands that only read: {}",
                if agent.rules.read_commands {
                    "allow"
                } else {
                    "ask"
                }
            ),
            other => match Kind::ALL.iter().find(|k| k.setting().0 == other) {
                Some(k) => format!("{}: {}", k.words(), agent.rules.get(*k).word()),
                None => continue,
            },
        };
        parts.push(part);
    }
    format!("{dir}: {}", parts.join("; "))
}

/// The words that start an ACP agent when the person gave them (`agent.args`) and they are not Workroom's own for
/// its kind; None for Workroom's own, for Hermes Agent, which Workroom starts by Hermes' own start-up, and for Pi,
/// which Workroom starts through its adapter.
pub(super) fn args_given(agent: &AgentEntry) -> Option<Vec<String>> {
    (agent.hermes.is_none()
        && agent.pi.is_none()
        && agent
            .args
            .iter()
            .map(String::as_str)
            .ne(agent.kind.acp_args().iter().copied()))
    .then(|| agent.args.clone())
}

/// What another agent offered for a task is and reaches, in words: its kind, where it is offered, its program, its
/// sign-in and its network list.
pub(super) fn choice_line(dir: &str, agent: &AgentEntry) -> String {
    let place = if dir.is_empty() {
        String::new()
    } else {
        format!(" in {dir}")
    };
    let sign_in = agent
        .login_file
        .as_ref()
        .filter(|f| f.exists())
        .map_or("no sign-in file".to_string(), |f| {
            format!("sign-in {}", f.to_string_lossy())
        });
    let network = if let Some(key) = agent.server.as_ref().and_then(|s| s.key.as_ref()) {
        let server = agent
            .server
            .as_ref()
            .map(|s| s.base_url())
            .unwrap_or_default();
        format!(
            "connects only to {server}, where Workroom's proxy adds your API key (header {}) outside the sandbox: \
             the agent never holds the key, and can spend what the key allows at that one place",
            key.header
        )
    } else if let Some(server) = &agent.server {
        format!(
            "connects only to your own model server {} (model {}){}",
            server.base_url(),
            server.model,
            match server.password_in_plain() {
                true => KEY_IN_PLAIN,
                false => "",
            }
        )
    } else if agent.egress.is_empty() {
        "no network at all".to_string()
    } else {
        let places: Vec<String> = agent
            .egress
            .iter()
            .map(|(h, p)| format!("{h}:{p}"))
            .collect();
        format!("connects only to {}", places.join(", "))
    };
    // An account is named with its program: two logins of one program are two lines.
    let account = if agent.id == agent.kind.word() {
        String::new()
    } else {
        format!(", account {}", agent.id)
    };
    // Hermes Agent's install is shown read-only by its folders (its code, its Python environment and the Python that
    // was made from), which `hermes update` can change: they are part of what is accepted.
    let shown = agent.hermes.as_ref().map_or(String::new(), |h| {
        let folders: Vec<String> = h
            .folders
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        format!("; its install shown read-only: {}", folders.join(", "))
    });
    // Pi's install likewise: its launcher's package, the adapter's and the runtime, which an update can change.
    let shown = match &agent.pi {
        Some(p) => {
            let mut parts: Vec<String> = p
                .folders
                .iter()
                .map(|f| f.to_string_lossy().into_owned())
                .collect();
            parts.push(p.runtime.to_string_lossy().into_owned());
            format!(
                "{shown}; started through the pi-acp adapter {}; its install shown read-only: {}",
                p.adapter.to_string_lossy(),
                parts.join(", ")
            )
        }
        None => shown,
    };
    let words =
        args_given(agent).map_or(String::new(), |a| format!(" started as `{}`", a.join(" ")));
    format!(
        "{}{account}{place}: {}{words}; {sign_in}; {network}{shown}",
        agent.kind.name(),
        agent.program_named.to_string_lossy()
    )
}

/// The agent program's name in a sentence. One the person added themselves (`acp`) has no name that Workroom knows:
/// [`AgentKind::name`] says what it is, "an ACP agent", which does not read as a name.
fn program_name(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Acp => "the agent program",
        _ => kind.name(),
    }
}

/// Who a line of [`Facts::choices`] is, as the text says it: an account of a program the person added is said by the
/// account. The line itself stays as it is: it is a fact, weighed against the one that was accepted.
fn who_said(who: &str) -> String {
    match who.split_once(", account ") {
        Some((program, id)) if program == AgentKind::Acp.name() => {
            format!("{} of account {id}", program_name(AgentKind::Acp))
        }
        _ => who.to_string(),
    }
}

/// The name an account's line (`choice_line`) gives it, without the project it is offered in. "Claude Code, account
/// qwen-local" is said as the person named the account: "Qwen on this machine (Claude Code)". The id stays in the
/// details, which are the facts as accepted.
fn choice_name(line: &str, names: &BTreeMap<String, String>) -> String {
    let who = line.split_once(": ").map_or(line, |(who, _)| who);
    let name = who.split_once(" in /").map_or(who, |(name, _)| name);
    match name.split_once(", account ") {
        // Labels need not be unique: where two accounts share one, each is told apart by its id.
        Some((program, id)) => names.get(id).map_or(who_said(name), |label| {
            let program = if program == AgentKind::Acp.name() {
                "a program you added"
            } else {
                program
            };
            if names.values().filter(|l| *l == label).count() > 1 {
                format!("{label} ({program}, account {id})")
            } else {
                format!("{label} ({program})")
            }
        }),
        None => name.to_string(),
    }
}

/// Who a line of [`Facts::choices`] is, as one account apart from every other: its id, or the program's name for a
/// kind's own login. Two lines are the same account when these are the same, whatever their labels.
fn choice_id(line: &str) -> &str {
    let who = line.split_once(": ").map_or(line, |(who, _)| who);
    let name = who.split_once(" in /").map_or(who, |(name, _)| name);
    name.split_once(", account ").map_or(name, |(_, id)| id)
}

/// The server an account's line names, for one on a model server of the person's own or with a key: the one place
/// its agents reach (`AgentEntry::reaches`).
fn server_in(line: &str) -> Option<&str> {
    let rest = line.split_once("connects only to ")?.1;
    let rest = rest.strip_prefix("your own model server ").unwrap_or(rest);
    rest.split([' ', ',', ';']).next().filter(|s| !s.is_empty())
}

/// The places an account's line (`choice_line`) says its agents reach, as host:port: its server, for one on a model
/// server of the person's own or with a key, else its network list; none for one with no network at all.
fn places_in(line: &str) -> Vec<String> {
    if matches!(
        Way::of(line),
        Way::OwnServer | Way::KeyInPlain | Way::ApiKey
    ) {
        return server_in(line)
            .map(|s| {
                let hp = s.split_once("://").map_or(s, |(_, rest)| rest);
                vec![hp.trim_end_matches('/').to_string()]
            })
            .unwrap_or_default();
    }
    line.split_once("connects only to ")
        .map(|(_, rest)| rest.split(';').next().unwrap_or(""))
        .map(|list| {
            list.split(", ")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Where the sandbox of the program's own account connects: its network list, and the places opened to commands.
fn own_places(f: &Facts) -> Vec<String> {
    let mut out = f.network.clone();
    for p in &f.commands_egress {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// What the text's picture draws: the account new work runs as, with the places it reaches, and each other account a
/// task can run, with its own. The program's own account is named by the program and reaches the network list.
fn picture(f: &Facts, new_work: Option<&(String, &str)>) -> Value {
    let own = json!({"name": program_name(f.kind), "places": own_places(f)});
    // A machine with no agent program: the program's own account has none, so no task can run as it.
    let own_runs = !f.program.is_empty();
    let (first, mut others) = match new_work {
        Some((who, line)) => (
            json!({"name": who, "places": places_in(line)}),
            if own_runs { vec![own] } else { vec![] },
        ),
        None => (own, vec![]),
    };
    let mut named = vec![first["name"].clone()];
    for line in &f.choices {
        let name = json!(choice_name(line, &f.names));
        if !named.contains(&name) {
            named.push(name.clone());
            others.push(json!({"name": name, "places": places_in(line)}));
        }
    }
    json!({"new_work": first, "others": others})
}

/// What the text says of the account new work runs as (`agent.default`), when it is not the program's own: what a task
/// that names no other runs as, the way it gets to its model, and, for a server, the one place it reaches.
fn new_work_line(who: &str, line: &str) -> String {
    let start = format!(
        "Run {who} for new work, which is any task, quick chat or item that names no other agent"
    );
    match (Way::of(line), server_in(line)) {
        (Way::OwnServer, Some(server)) => format!(
            "{start}: on a model server of your own, with no sign-in and no key, connecting to {server} and \
             nowhere else. What they read and write goes to that server, and nothing is billed to a plan of yours"
        ),
        (Way::KeyInPlain, Some(server)) => format!(
            "{start}: on a model server of your own, connecting to {server} and nowhere else. The key you stored for \
             it goes there unencrypted, as you allowed, and so does what they read and write: others on that \
             network could read both. They never hold the key, and nothing is billed to a plan of yours"
        ),
        (Way::ApiKey, Some(server)) => format!(
            "{start}: with an API key you stored, connecting to {server} and nowhere else; their work is billed \
             to that key's account. They never hold the key"
        ),
        (Way::NoSignIn, _) => format!(
            "{start}: no sign-in file was found for it, so none is shown to it; it reaches that program's own \
             places, as the details list them"
        ),
        _ => format!(
            "{start}: with your sign-in, reaching that program's own places, as the details list them"
        ),
    }
}

/// What an account's line says of a server that gets its key with nothing encrypted.
const KEY_IN_PLAIN: &str =
    ", which gets its key unencrypted: others on that network could read the key";

/// How an account offered for a task gets to its model, read from its line (`choice_line`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// A sign-in file of the person's is shown to it.
    SignIn,
    /// Its program signs in by a file, and none was found.
    NoSignIn,
    /// A model server of the person's own: no sign-in and no key.
    OwnServer,
    /// The same with a key, which goes there unencrypted, as the person allowed ([`KEY_IN_PLAIN`]).
    KeyInPlain,
    /// A key the person stored, which the proxy adds outside the sandbox.
    ApiKey,
}

impl Way {
    fn of(line: &str) -> Way {
        if line.contains("where Workroom's proxy adds your API key") {
            Way::ApiKey
        } else if line.contains(KEY_IN_PLAIN) {
            Way::KeyInPlain
        } else if line.contains("connects only to your own model server ") {
            Way::OwnServer
        } else if line.contains("; no sign-in file; ") {
            Way::NoSignIn
        } else {
            Way::SignIn
        }
    }
}

/// The names of the facts, as the page shows a change.
pub(super) const FACT_NAMES: [(&str, &str); 14] = [
    ("kind", "which agent program runs"),
    ("program", "the agent program"),
    ("network", "where an agent can connect"),
    (
        "commands_egress",
        "where commands and tool programs can connect",
    ),
    ("data", "the data folder"),
    ("tools", "the tool folders an agent is shown"),
    ("extra_ro", "other folders an agent is shown"),
    ("sign_in", "the agent's sign-in"),
    ("rules", "your rules"),
    ("projects", "the settings of a project"),
    ("choices", "the other agents a task can run"),
    ("mcp", "the tools (MCP servers) an agent can be given"),
    (
        "intake",
        "what starts work with nobody at the page (schedules, webhooks, messages between agents)",
    ),
    ("searches", "where web searches go"),
];

/// The line under the title, in the terminal and on the page.
pub const INTRO: &str =
    "Workroom runs AI agents for you. Each works shut in a sandbox, a closed-off space on this computer, on a copy \
                         of your project. Here is what that means on this machine. Workroom asks you again only if \
                         agents could do more than you accepted, or if this text changes.";

/// The same line where something may run with no sandbox: what follows it is of the others.
pub const INTRO_NO_SANDBOX: &str =
    "Workroom runs AI agents for you. You turned the sandbox off for some of them, so read about those first. Every \
                         other agent works shut in a sandbox, a closed-off space on this computer, on a copy of your \
                         project. Here is what that means on this machine. Workroom asks you again only if agents \
                         could do more than you accepted, or if this text changes.";

fn intro(f: &Facts) -> &'static str {
    match f.no_sandbox {
        Some(_) => INTRO_NO_SANDBOX,
        None => INTRO,
    }
}

/// What it is to run with no sandbox: which work does, and what is given up with it. It says only what is so: nothing of
/// Workroom's is a wall for a program that runs as the person.
fn no_sandbox_lines(open: &Open) -> Vec<String> {
    let names = |dirs: &[String]| {
        let dirs: Vec<String> = dirs.iter().map(|dir| folder_name(dir)).collect();
        and_list(&dirs)
    };
    let of = |dirs: &[String]| {
        if dirs.len() == 1 {
            "project"
        } else {
            "projects"
        }
    };
    let places = match &open.projects {
        Projects::Only(some) => format!("in the {} {}", of(some), names(some)),
        Projects::AllBut(kept) if kept.is_empty() => {
            "in every project, those you add later too".to_string()
        }
        Projects::AllBut(kept) => format!(
            "in every project but {}, those you add later too",
            names(kept)
        ),
    };
    let begun = match open.when {
        When::Always => {
            "That is so for all work there, also what a schedule, a webhook or another agent starts with nobody at the \
             page."
        }
        _ => {
            "That is so for work you start yourself. What a schedule, a webhook or another agent starts there still \
             runs in the sandbox."
        }
    };
    vec![
        format!(
            "You turned the sandbox off {places}. The agents there, and the checks and commands of their tasks, run as \
             you, like any program you start yourself. {begun}"
        ),
        "They can read, change and delete whatever you can on this computer: your home folder, your sign-ins and keys, \
         those you stored in Workroom too, your other projects, and the files of every organization in Workroom."
            .to_string(),
        "They can connect anywhere and send there what they read. The network list does not hold them back."
            .to_string(),
        "Your approvals and rules are no wall for them. An agent program still asks, but nothing keeps it to the \
         answer: a program that runs as you can use the Workroom page, so it could answer for you, change \
         Workroom's own settings, turn the sandbox off for your other projects too, start other work, or change \
         Workroom's record of what was done."
            .to_string(),
        "An organization that requires the sandbox keeps it on for the whole computer. That decides what may start \
         without one. It does not hold an agent that already runs so, which could change that organization's rules."
            .to_string(),
        "What follows is about agents in the sandbox, not about these.".to_string(),
    ]
}

/// What one of the person's rules says, as the screen shows it: what an agent wants to do, the answer, and the
/// answer's tone (`ok`, `ask` or `no`).
fn rule_row(label: &str, value: &str, tone: &str) -> Value {
    json!({"label": label, "value": value, "tone": tone})
}

/// The person's rules, one row each, and a note under them.
fn rules_rows(rules: &[String]) -> (Vec<Value>, Vec<String>) {
    let word = |name: &str| {
        rules
            .iter()
            .find_map(|r| r.strip_prefix(&format!("{name}=")))
            .unwrap_or("")
            .to_string()
    };
    let mut rows: Vec<Value> = Kind::ALL
        .iter()
        .map(|k| {
            let label = match k {
                Kind::Edits => "Change files",
                Kind::Commands => "Run commands",
                Kind::OtherTools => "Use other tools, such as fetching a web page",
            };
            match word(k.setting().0.trim_start_matches("rules.")).as_str() {
                "allow" => rule_row(label, "Goes ahead", "ok"),
                "deny" => rule_row(label, "Refused", "no"),
                _ => rule_row(label, "Asks you first", "ask"),
            }
        })
        .collect();
    // Commands that only read follow the rule on commands unless that lets them through or refuses them all.
    if word("commands") == "ask" || word("commands").is_empty() {
        rows.insert(
            2,
            if word("read_commands") == "ask" {
                rule_row(
                    "Run commands that only read files, such as ls, cat or grep",
                    "Asks you first",
                    "ask",
                )
            } else {
                rule_row(
                    "Run commands that only read files, such as ls, cat or grep",
                    "Goes ahead",
                    "ok",
                )
            },
        );
    }
    rows.push(rule_row(
        "Put a task's work into your project",
        "Only when you press Finish or Keep the work",
        "ask",
    ));
    let mut notes = Vec::new();
    if word("edits") == "ask" {
        notes.push("When you make a task, you can let it change files without asking.".to_string());
    }
    notes.push("You can change these in Settings at any time. Agents can't.".to_string());
    (rows, notes)
}

/// A place on the network list as a person reads it: the port only when it is not the usual one.
fn place(hp: &str) -> String {
    hp.strip_suffix(":443").unwrap_or(hp).to_string()
}

/// "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn or_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The last part of a folder's path, to name a project in a sentence.
fn folder_name(dir: &str) -> String {
    Path::new(dir)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string())
}

/// The facts, with the answers that more than one step of the text asks for.
struct Setup<'a> {
    facts: &'a Facts,
    /// The agent program is Claude Code.
    claude: bool,
    /// What new work runs as (`agent.default`) when that is another account than the program's own: its name, and
    /// its line of [`Facts::choices`].
    new_work: Option<(String, &'a str)>,
    /// The text says what the program's own account can do. It does not where that account runs nothing: on a machine
    /// with no agent program, once new work runs as another account.
    own_account_said: bool,
}

impl<'a> Setup<'a> {
    fn of(facts: &'a Facts) -> Setup<'a> {
        let new_work = facts
            .new_work
            .as_deref()
            .map(|line| (choice_name(line, &facts.names), line));
        Setup {
            facts,
            claude: facts.kind == AgentKind::Claude,
            own_account_said: !facts.program.is_empty() || new_work.is_none(),
            new_work,
        }
    }

    /// What follows a sentence about the program's own account when new work runs as another one: a task gets it
    /// only when the person chooses that account for it. Nothing when new work runs as the program's own.
    fn when_own_account_chosen(&self) -> String {
        if self.new_work.is_some() {
            format!(
                " when a task runs as {}'s default account, which you choose for it",
                program_name(self.facts.kind)
            )
        } else {
            String::new()
        }
    }

    /// Is this line of [`Facts::choices`] the account new work runs as? The same account, by its id, not one with
    /// the same label.
    fn is_new_work(&self, line: &str) -> bool {
        self.new_work
            .as_ref()
            .is_some_and(|(_, new_work)| choice_id(new_work) == choice_id(line))
    }

    /// Every agent program a task can run: the program's own account, each account offered, and the program of each
    /// project with settings of its own (`agent.kind` can be another there).
    fn programs(&self) -> Vec<OnOffer> {
        let f = self.facts;
        let mut out = Vec::new();
        // A program that is not on this computer runs nothing. With nothing else on offer the text still speaks of it.
        if !f.program.is_empty() || f.choices.is_empty() {
            out.push(OnOffer {
                claude: self.claude,
                name: program_name(f.kind).to_string(),
                reaches: !f.network.is_empty(),
                own_server: false,
            });
        }
        out.extend(f.choices.iter().map(|line| {
            let who = line.split_once(": ").map_or(line.as_str(), |(who, _)| who);
            let program = who.split_once(" in /").map_or(who, |(name, _)| name);
            let program = program.split_once(", account ").map_or(program, |(p, _)| p);
            OnOffer {
                claude: program == AgentKind::Claude.name(),
                // Each program the person added is one of its own, told apart by its account.
                name: if program == AgentKind::Acp.name() {
                    choice_name(line, &f.names)
                } else {
                    program.to_string()
                },
                reaches: !places_in(line).is_empty(),
                own_server: matches!(
                    Way::of(line),
                    Way::OwnServer | Way::KeyInPlain | Way::ApiKey
                ),
            }
        }));
        for (dir, runs) in &f.each_project {
            let kind = AgentKind::parse(runs["kind"].as_str()).unwrap_or(f.kind);
            let program = runs["program"].as_str().unwrap_or("");
            if program.is_empty() {
                continue;
            }
            out.push(OnOffer {
                claude: kind == AgentKind::Claude,
                name: if kind == AgentKind::Acp && (f.kind != kind || f.program != program) {
                    format!("{} of the project {}", program_name(kind), folder_name(dir))
                } else {
                    program_name(kind).to_string()
                },
                reaches: runs["network"].as_array().is_some_and(|n| !n.is_empty()),
                own_server: false,
            });
        }
        out
    }
}

/// An agent program that a task can run.
struct OnOffer {
    /// It is Claude Code, whichever account it runs as.
    claude: bool,
    name: String,
    /// It has a place on the network.
    reaches: bool,
    /// It runs on a model server of the person's own, or with a key at its one place: the sandbox reaches that place
    /// alone, whichever program of it asks (`AgentEntry::open_places`).
    own_server: bool,
}

/// What agents can and can't do. Each step below says one thing, in either list or in both, and the lists read in
/// the order the steps are called in.
#[derive(Default)]
struct Abilities {
    can: Vec<String>,
    cannot: Vec<String>,
}

fn abilities(s: &Setup) -> Abilities {
    let mut say = Abilities::default();
    say_the_copy(&mut say);
    say_new_work(s, &mut say);
    say_history(&mut say);
    say_own_sign_in(s, &mut say);
    say_own_network(s, &mut say);
    say_other_accounts(s, &mut say);
    say_commands(s, &mut say);
    say_added_folders(s, &mut say);
    say_tools(s, &mut say);
    say_web(s, &mut say);
    say_never(&mut say);
    say
}

/// Always: what an agent works on, and what it is not shown.
fn say_the_copy(say: &mut Abilities) {
    say.can
        .push("Work on a copy of a project you add, never on the original".into());
    say.cannot
        .push("See your home folder, your keys or your other projects".into());
}

/// Only when new work runs as another account than the program's own: which, and the place it reaches.
fn say_new_work(s: &Setup, say: &mut Abilities) {
    if let Some((who, line)) = &s.new_work {
        let opened: Vec<String> = s.facts.commands_egress.iter().map(|p| place(p)).collect();
        let signs_in = matches!(Way::of(line), Way::SignIn | Way::NoSignIn);
        say.can.push(if signs_in && !opened.is_empty() {
            format!("{}, and {}", new_work_line(who, line), and_list(&opened))
        } else {
            new_work_line(who, line)
        });
    }
}

/// Always.
fn say_history(say: &mut Abilities) {
    say.can
        .push("Look back through that project's saved history without changing it".into());
}

/// The sign-in of the program's own account, and what its work is billed to: by whether a sign-in file is shown,
/// then by the program.
fn say_own_sign_in(s: &Setup, say: &mut Abilities) {
    if !s.own_account_said {
        return;
    }
    let kind = s.facts.kind;
    let when_chosen = s.when_own_account_chosen();
    match (&s.facts.sign_in, s.claude) {
        (Some(_), true) => say.can.push(format!(
            "Use your Claude sign-in{when_chosen}: their work counts against your Claude plan or API account"
        )),
        (Some(_), false) => say.can.push(format!(
            "Run {} with your sign-in{when_chosen}: their work counts against {}",
            program_name(kind),
            kind.account()
        )),
        (None, _) => say.cannot.push(format!(
            "Use a sign-in of yours on {}'s default account: none is shown to them, so a task that runs as that \
             account is not signed in",
            program_name(kind)
        )),
    }
}

/// Where the program's own account connects. With no network, the sentence depends on whether a task can run another
/// account: what that one reaches is said with it (`say_other_accounts`).
fn say_own_network(s: &Setup, say: &mut Abilities) {
    let f = s.facts;
    if !s.own_account_said {
        return;
    }
    let reached = own_places(f);
    if !reached.is_empty() {
        let places: Vec<String> = reached.iter().map(|p| place(p)).collect();
        say.can.push(format!(
            "Connect to {}, and nowhere else{}",
            and_list(&places),
            s.when_own_account_chosen()
        ));
    } else if f.choices.is_empty() {
        say.cannot.push(
            "Use the network: they have no network at all, so they can't reach their model either"
                .into(),
        );
    } else {
        say.cannot.push(format!(
            "Use the network on {}'s default account: it has none. Each other account a task can run reaches only \
             what is listed for it",
            program_name(f.kind)
        ));
    }
}

/// What a command reaches, by the program that runs it and not by its account. Claude Code's own command sandbox,
/// which the wall switches on in every sandbox Claude Code is started in (on a model server of the person's own too),
/// takes the network from its commands (`agent::wall::settings`), also at the places opened to commands. No other
/// program has one that Workroom switches on: the session's proxy lets the program itself out and nothing it starts
/// (`proxy::Proxy::start_checked`), except to the places the person opened (`agent.commands_egress`), and on a model
/// server of their own, whose one place is open to all (`AgentEntry::open_places`).
fn say_commands(s: &Setup, say: &mut Abilities) {
    const CANNOT: &str = "Reach the network from a command they run";
    const CAN: &str = "Reach the same places from a command they run";
    let programs = s.programs();
    let names = |of: &dyn Fn(&OnOffer) -> bool| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in programs.iter().filter(|p| of(p)) {
            if !out.contains(&p.name) {
                out.push(p.name.clone());
            }
        }
        out
    };
    // Whose tasks a sentence is about; said only when it is not about all of them.
    let when = |names: &[String], all: bool| {
        if all {
            String::new()
        } else {
            format!(", when {} runs the task", or_list(names))
        }
    };
    let opened: Vec<String> = s.facts.commands_egress.iter().map(|p| place(p)).collect();
    let claude = names(&|p| p.claude);
    let others = programs.iter().any(|p| !p.claude);
    // A program with no place on the network has none its commands could reach, but those that are opened.
    let signed = names(&|p| !p.claude && !p.own_server && (p.reaches || !opened.is_empty()));
    let on_own: Vec<String> = names(&|p| !p.claude && p.own_server && p.reaches)
        .into_iter()
        .map(|name| {
            if signed.contains(&name) {
                format!("{name} on a model server of your own")
            } else {
                name
            }
        })
        .collect();
    if !others {
        if s.own_account_said && !own_places(s.facts).is_empty() {
            say.cannot.push(CANNOT.into());
        }
    } else if opened.is_empty() {
        let closed = [claude.clone(), signed.clone()].concat();
        if !closed.is_empty() {
            say.cannot
                .push(format!("{CANNOT}{}", when(&closed, on_own.is_empty())));
        }
    } else {
        if !claude.is_empty() {
            say.cannot.push(format!("{CANNOT}{}", when(&claude, false)));
        }
        if !signed.is_empty() {
            let all = claude.is_empty() && on_own.is_empty();
            say.cannot.push(format!(
                "Reach any other place from a command they run{}",
                when(&signed, all)
            ));
        }
    }
    if !on_own.is_empty() {
        let all = claude.is_empty() && signed.is_empty();
        say.can.push(format!("{CAN}{}", when(&on_own, all)));
    }
    if opened.is_empty() {
        return;
    }
    let places = and_list(&opened);
    if !signed.is_empty() {
        let all = claude.is_empty() && on_own.is_empty();
        say.can.push(format!(
            "Reach {places} from a command or a tool program they run{}",
            when(&signed, all)
        ));
    }
    if programs.iter().any(|p| p.claude && !p.own_server) {
        say.can.push(format!(
            "Reach {places} from a tool program they run{}",
            when(&claude, !others)
        ));
    }
}

/// The other accounts a task can run: one sentence for each way to a model that has some, naming the accounts of
/// that way. The account new work runs as is left out: `say_new_work` said it.
fn say_other_accounts(s: &Setup, say: &mut Abilities) {
    let f = s.facts;
    for way in [
        Way::SignIn,
        Way::NoSignIn,
        Way::OwnServer,
        Way::KeyInPlain,
        Way::ApiKey,
    ] {
        let mut names: Vec<String> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for line in f.choices.iter().filter(|line| Way::of(line) == way) {
            // Each account once, by its id: one offered in several projects has a line for each.
            let id = choice_id(line);
            if !seen.contains(&id) && !s.is_new_work(line) {
                seen.push(id);
                names.push(choice_name(line, &f.names));
            }
        }
        if names.is_empty() {
            continue;
        }
        let who = or_list(&names);
        let opened: Vec<String> = f.commands_egress.iter().map(|p| place(p)).collect();
        let opened = if opened.is_empty() {
            String::new()
        } else {
            format!(", and {}", and_list(&opened))
        };
        say.can.push(match way {
            Way::SignIn => format!(
                "Run {who} instead, in a task you choose it for: with your sign-in, reaching that program's own \
                 places, as the details list them{opened}"
            ),
            Way::NoSignIn => format!(
                "Run {who} instead, in a task you choose it for: no sign-in file was found for it, so none is \
                 shown to it; it reaches that program's own places, as the details list them{opened}"
            ),
            Way::OwnServer => format!(
                "Run {who} instead, in a task you choose it for, on a model server of your own: with no sign-in \
                 and no key, connecting only to that server, as the details name it. What they read and write \
                 goes to that server, and nothing is billed to a plan of yours"
            ),
            Way::KeyInPlain => format!(
                "Run {who} instead, in a task you choose it for, on a model server of your own, connecting only to \
                 that server, as the details name it. The key you stored for it goes there unencrypted, as you \
                 allowed, and so does what they read and write: others on that network could read both. They never \
                 hold the key, and nothing is billed to a plan of yours"
            ),
            Way::ApiKey => format!(
                "Run {who} instead, in a task you choose it for, with an API key you stored: their work is \
                 billed to that key's account. They never hold the key, and connect only to the key's place, as \
                 the details name it"
            ),
        });
    }
}

/// Only when the settings name tool folders or other folders.
fn say_added_folders(s: &Setup, say: &mut Abilities) {
    if !s.facts.tools.is_empty() || !s.facts.extra_ro.is_empty() {
        say.can
            .push("Read the tool and other folders you added, without changing them".into());
    }
}

/// Only when the settings name tools (MCP servers).
fn say_tools(s: &Setup, say: &mut Abilities) {
    const FIRST: &str = "Each call of a tool comes to your rules for other tools first";
    const FOR_YOU: &str =
        "The service takes your key or sign-in for you yourself, so what they do there is done in your name. \
                           They are never shown the key or the sign-in";
    let every: Vec<String> = s
        .facts
        .mcp_users
        .iter()
        .filter(|(_, may)| may.every && may.key_for.is_none())
        .map(|(id, may)| called(id, may))
        .collect();
    if !every.is_empty() {
        say.can.push(format!(
            "Use {}, which you added for every agent, in any task and any quick chat, but not in a step that only \
             reads the work. {FIRST}",
            and_list(&every)
        ));
    }
    for (id, may) in &s.facts.mcp_users {
        // One with a key is said by itself, with where it works; with no organization it is nobody's.
        if let Some(orgs) = &may.key_for {
            let whose = match (may.every, may.agents.is_empty()) {
                _ if orgs.is_empty() => continue,
                (true, _) => {
                    ", which you added for every agent and gave a key or signed in to, in any task and any quick chat, \
                     but not in a step that only reads the work"
                        .to_string()
                }
                (false, false) => format!(
                    ", which you added and gave a key or signed in to, in the tasks of {}",
                    and_list(&agents_of(may))
                ),
                (false, true) => continue,
            };
            say.can.push(format!(
                "Use {}{whose}, and only in {}. {FOR_YOU}. {FIRST}",
                called(id, may),
                in_orgs(orgs)
            ));
            continue;
        }
        if !may.every && !may.agents.is_empty() {
            say.can.push(format!(
                "Use {}, which you added, in the tasks of {}. {FIRST}",
                called(id, may),
                and_list(&agents_of(may))
            ));
        }
    }
}

/// The organizations a key is for, by their names.
fn in_orgs(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("{name:?}")).collect();
    let word = if names.len() == 1 { "" } else { "s" };
    format!("the organization{word} {}", and_list(&quoted))
}

/// A tool by the name the person gave it, with its id; by its id alone when it has no name.
fn called(id: &str, may: &MayUse) -> String {
    if may.name.is_empty() || may.name == id {
        format!("the tool {id}")
    } else {
        format!("the tool {:?} ({id})", may.name)
    }
}

/// The named agents that may use a tool, by their names; one of another organization than the built-in one with it.
fn agents_of(may: &MayUse) -> Vec<String> {
    may.agents
        .iter()
        .map(|(place, name)| match place.split_once('/') {
            Some((org, _)) if org != crate::orgs::DEFAULT => format!("{name} (of {org})"),
            _ => name.clone(),
        })
        .collect()
}

/// What Workroom does on the web for an agent: searches only when the settings turn them on, pages always.
fn say_web(s: &Setup, say: &mut Abilities) {
    // Said whichever agent runs: an account whose own search works is not given Workroom's, another one is.
    if let Some(service) = &s.facts.searches {
        let (where_to, plan) = match &s.facts.searches_account {
            Some(id) => {
                let name = s
                    .facts
                    .names
                    .get(id)
                    .map(String::as_str)
                    .or_else(|| {
                        AgentKind::ALL
                            .iter()
                            .find(|k| k.word() == id)
                            .map(|k| k.name())
                    })
                    .unwrap_or(id);
                (
                    crate::settings::web_search::Service::Account(id.clone()).said_named(name),
                    " Each search takes a little of its plan, and Workroom never uses paid extra use for it.",
                )
            }
            None => (service.clone(), ""),
        };
        say.can.push(format!(
            "Ask Workroom to search the web, where they have no working web search of their own: the words of each \
             search leave this computer and go to {where_to}.{plan} Each search comes to your rules for other tools first"
        ));
    }
    say.can.push(
        "Ask Workroom to read any public web page: Workroom fetches it and gives them its text. This computer \
         and your own network cannot be read that way. Each page comes to your rules for other tools first"
            .into(),
    );
}

/// Always: what stays with the person.
fn say_never(say: &mut Abilities) {
    say.cannot.extend(
        [
            "Change your project's own files: that happens only when you finish a task or keep its work",
            "Push your work anywhere",
            "Change your rules, or answer a question for you",
        ]
        .map(String::from),
    );
}

/// The sentence that names the projects with settings of their own; null when there is none.
fn projects_sentence(f: &Facts) -> Value {
    if f.projects.is_empty() {
        return Value::Null;
    }
    let names: Vec<String> = f
        .projects
        .iter()
        .map(|line| folder_name(line.split_once(": ").map_or(line.as_str(), |(dir, _)| dir)))
        .collect();
    let (has, its) = if names.len() == 1 {
        ("has", "its")
    } else {
        ("have", "their")
    };
    json!(format!(
        "{} {has} settings of {its} own, in place of the ones above. The details list them.",
        and_list(&names)
    ))
}

/// What becomes of the sign-in file, or why none is shown.
fn sign_in_note(s: &Setup) -> String {
    let f = s.facts;
    match (&f.sign_in, s.claude) {
        (Some(_), true) => "Agents can read your Claude sign-in file, which the agent program needs. Their tools are kept \
                            away from it, but nobody has yet tested that by trying to get past it."
            .to_string(),
        (Some(_), false) => format!(
            "The agent program reads your {}sign-in file when it starts. Workroom takes the file out of the \
             sandbox before the agent gets your prompt, so its tools and commands should not find it, but nobody \
             has yet tested that with the real program. Where your sign-in and Workroom's data folder are on two \
             different disks, the file stays for the whole turn, and the Sandbox tab says so.",
            match f.kind {
                AgentKind::Acp => String::new(),
                kind => format!("{} ", kind.name()),
            }
        ),
        // None is shown, for the first of these reasons that holds. The settings say none: that is what the person
        // asked for, not a sign-in that is missing.
        (None, _) if f.sign_in_none => {
            let file = match f.kind {
                AgentKind::Claude => "Claude sign-in file".to_string(),
                AgentKind::Acp => "sign-in file of the agent program".to_string(),
                kind => format!("{} sign-in file", kind.name()),
            };
            format!(
                "No {file} is shown to agents, because your settings say none \
                 (agent.login_file): none is meant to be shown, and nothing is missing."
            )
        }
        (None, _) if f.program.is_empty() => {
            "No agent program is on this machine, so no sign-in of one is shown to agents.".to_string()
        }
        (None, true) => {
            "No Claude sign-in file is shown to agents, because none was found.".to_string()
        }
        (None, false) => {
            "No sign-in file of the agent program was found, so none is shown to agents.".to_string()
        }
    }
}

/// What is good to know, in the order it is read.
fn good_to_know(s: &Setup) -> Vec<String> {
    let f = s.facts;
    let mut good = vec![
        "The sandbox is a strong fence inside this computer, not a separate virtual computer: it shares this \
         machine's kernel, the core of its system."
            .to_string(),
    ];
    good.push(sign_in_note(s));
    if f.mcp.iter().any(|line| line.contains(": the program ")) {
        good.push(
            "A tool that is a program runs inside the agent's sandbox. It sees what the agent program sees there, \
             the sign-in file included while that is shown, and does what the agent asks of it. Add only a \
             program you would run yourself."
                .to_string(),
        );
    }
    if f.mcp
        .iter()
        .any(|line| line.contains(": the remote server "))
    {
        let with_key = f.mcp_users.values().any(|may| may.key_for.is_some());
        let key = if with_key {
            "It adds a key only for a tool you gave one or signed in to, sends it to that tool's address alone, and"
        } else {
            "Workroom adds no key for it, and"
        };
        good.push(format!(
            "A tool on the internet is sent whatever the agent passes to it. Workroom sends it, outside the sandbox, \
             when your rules or you allow the call; the sandbox itself does not reach the tool's address. {key} \
             cannot check what the service does with what it is sent."
        ));
    }
    // The same on every computer: what the check of who connects does not hold (`proxy`, `opener.rs`).
    good.push(
        "A command an agent runs may still be able to use the agent program itself to reach the places that program \
         reaches: Workroom looks at which program connects, not at who had it connect."
            .to_string(),
    );
    good.push(
        "What an agent reads and writes goes to its model's provider, as in any session of the agent program. \
         What an agent has Workroom look up on the web leaves this computer too, and an agent chooses those words and \
         addresses: read them before you allow one. Of its own accord Workroom sends nothing: no account, no telemetry."
            .to_string(),
    );
    good.push(
        "Any program running as you on this machine can use the Workroom page. Other devices need the page \
         password."
            .to_string(),
    );
    good
}

/// One line of the details: what it is, its values, and whether they are written as code (paths, places).
fn detail(label: &str, items: Vec<String>, code: bool) -> Value {
    json!({"label": label, "items": items, "code": code})
}

/// The details, in the order they are read: the lines every machine has, then one for each thing the settings add.
fn details(s: &Setup) -> Vec<Value> {
    let f = s.facts;
    let mut rows = vec![
        program_detail(s),
        sign_in_detail(f),
        network_detail(f),
        detail("Data folder", vec![f.data.clone()], true),
        detail(
            "In each project you add",
            vec![
                "A branch and a worktree for each task. Finishing a task merges its branch.".into(),
                "Its history, branches and tags are shown to agents read-only: git status, diff and log work, and \
                 nothing there can be changed."
                    .into(),
            ],
            false,
        ),
        system_folders_detail(s),
    ];
    if !f.commands_egress.is_empty() {
        rows.push(detail(
            "Network, open to commands and tool programs too (agent.commands_egress)",
            f.commands_egress.clone(),
            true,
        ));
    }
    if !f.tools.is_empty() {
        rows.push(detail("Tool folders, read-only", f.tools.clone(), true));
    }
    if !f.extra_ro.is_empty() {
        rows.push(detail("Other folders, read-only", f.extra_ro.clone(), true));
    }
    rows.extend(f.choices.iter().map(|line| account_detail(f, line)));
    rows.extend(f.mcp.iter().map(|line| tool_detail(f, line)));
    rows.extend(f.projects.iter().map(|line| project_detail(line)));
    if let Some(open) = &f.no_sandbox {
        let (label, dirs) = match &open.projects {
            Projects::Only(dirs) => ("No sandbox in these projects (agent.sandbox)", dirs.clone()),
            Projects::AllBut(dirs) if dirs.is_empty() => {
                ("No sandbox (agent.sandbox)", vec!["every project".into()])
            }
            Projects::AllBut(dirs) => (
                "No sandbox in any project (agent.sandbox) but these",
                dirs.clone(),
            ),
        };
        rows.push(detail(label, dirs, true));
        rows.push(detail(
            "When it may be off (sandbox.off)",
            vec![open.when.word().into()],
            true,
        ));
    }
    if !f.intake.is_empty() {
        rows.push(detail("Starts by itself", f.intake.clone(), true));
    }
    rows
}

/// The agent program, with the words that start it when the person gave them.
fn program_detail(s: &Setup) -> Value {
    let f = s.facts;
    let signed = if f.sign_in.is_some() {
        "signed in as you"
    } else {
        "with no sign-in shown to it"
    };
    let label = if s.claude {
        format!("Agent program, unmodified, {signed}")
    } else if f.kind == AgentKind::Acp {
        format!("Agent program (over the Agent Client Protocol), unmodified, {signed}")
    } else {
        format!(
            "Agent program ({}, over the Agent Client Protocol), unmodified, {signed}",
            f.kind.name()
        )
    };
    if f.program.is_empty() {
        return detail(&label, vec!["none on this computer".into()], false);
    }
    let program = match &f.args {
        Some(words) => format!(
            "{} {} (words of your own, agent.args)",
            f.program,
            words.join(" ")
        ),
        None => f.program.clone(),
    };
    detail(&label, vec![program], true)
}

/// The sign-in file; without one, whether the settings say none or none was found.
fn sign_in_detail(f: &Facts) -> Value {
    match &f.sign_in {
        Some(file) => detail(
            "Sign-in file shown to agents, read-only",
            vec![file.clone()],
            true,
        ),
        None if f.sign_in_none => detail(
            "Sign-in file shown to agents",
            vec!["none: your settings say none (agent.login_file)".into()],
            false,
        ),
        None => detail(
            "Sign-in file shown to agents",
            vec!["none found".into()],
            false,
        ),
    }
}

fn network_detail(f: &Facts) -> Value {
    if f.network.is_empty() {
        detail("Network", vec!["none".into()], false)
    } else {
        detail("Network", f.network.clone(), true)
    }
}

/// The folders of the system. For another program than Claude Code the trusted certificates too, where they are:
/// without them the agent can't renew its sign-in.
fn system_folders_detail(s: &Setup) -> Value {
    if s.claude {
        return detail("Also shown to agents, read-only", vec!["/usr".into()], true);
    }
    let mut shown = vec!["/usr".to_string()];
    shown.extend(agent::entry::SYSTEM_CERTS.iter().map(|p| p.to_string()));
    detail(
        "Also shown to agents, read-only (the certificates where there are some)",
        shown,
        true,
    )
}

/// One account a task can run. "New work runs as" is said of the very line, not of each line of that account: the
/// same account offered in a project is still said as offered (unlike `Setup::is_new_work`, which goes by the id).
fn account_detail(f: &Facts, line: &str) -> Value {
    let (who, rest) = line.split_once(": ").unwrap_or((line, ""));
    let who = who_said(who);
    let label = if f.new_work.as_deref() == Some(line) {
        format!("New work runs as: {who}")
    } else {
        format!("Also offered for a task: {who}")
    };
    detail(&label, parts_of(rest), true)
}

/// One tool (MCP server).
fn tool_detail(f: &Facts, line: &str) -> Value {
    let (id, rest) = line.split_once(": ").unwrap_or((line, ""));
    let (name, who) = match f.mcp_users.get(id) {
        Some(may) => (
            if may.name.is_empty() || may.name == id {
                String::new()
            } else {
                format!(" ({:?})", may.name)
            },
            if may.every {
                "for every agent".to_string()
            } else if may.agents.is_empty() {
                "for no agent yet".to_string()
            } else {
                format!("for {}", and_list(&agents_of(may)))
            } + &match &may.key_for {
                Some(orgs) if orgs.is_empty() => ", in no organization".to_string(),
                Some(orgs) => format!(", only in {}", in_orgs(orgs)),
                None => String::new(),
            },
        ),
        None => (String::new(), "for no agent yet".to_string()),
    };
    let label = format!("Tool (MCP server) {id}{name}, {who}");
    detail(&label, parts_of(rest), true)
}

/// One project with settings of its own: its folder, then what it sets.
fn project_detail(line: &str) -> Value {
    let (dir, rest) = line.split_once(": ").unwrap_or((line, ""));
    let mut items = vec![dir.to_string()];
    // A program the person added has no name of its own to say (`program_name`). The fact stays as it is.
    let unnamed = AgentKind::Acp.name();
    items.extend(parts_of(rest).into_iter().map(|part| {
        if part == format!("runs {unnamed}") {
            "runs a program you added".to_string()
        } else if part == format!("started as {unnamed}'s own words") {
            format!("started as {}'s own words", program_name(AgentKind::Acp))
        } else {
            part
        }
    }));
    detail(&format!("Project {}", folder_name(dir)), items, true)
}

/// What a line of the facts says after its name, in its parts.
fn parts_of(rest: &str) -> Vec<String> {
    rest.split("; ").map(str::to_string).collect()
}

/// The text: a short summary that a person reads (what agents can and can't do, their rules, what is good to know),
/// and the details it rests on (paths, the network list with ports, each project's own settings), which the page
/// keeps folded. All of it is hashed, so a change in the details asks again too: people accept these exact words,
/// in this order.
pub fn text(f: &Facts) -> Value {
    let s = Setup::of(f);
    let Abilities { can, cannot } = abilities(&s);
    let (rules, rules_note) = rules_rows(&f.rules);
    let mut text = json!({
        "intro": intro(f),
        // What the page draws above the text: where new work's agents connect, and where the other accounts' do.
        "picture": picture(f, s.new_work.as_ref()),
        "can": can,
        "cannot": cannot,
        "rules": rules,
        "rules_note": rules_note,
        "projects": projects_sentence(f),
        "good_to_know": good_to_know(&s),
        "details": details(&s),
    });
    // Only where there is some: everybody else's text is, to the letter, the one they accepted.
    if let Some(open) = &f.no_sandbox {
        text["no_sandbox"] = json!(no_sandbox_lines(open));
    }
    text
}

/// The hash of the text as shown: its version and all of it, the details too. The picture is drawn from what the
/// details already say (each account and the places it reaches), so it is left out: drawing it differently asks
/// nobody again.
pub fn hash(f: &Facts) -> String {
    let mut shown = text(f);
    if let Some(t) = shown.as_object_mut() {
        t.remove("picture");
    }
    let text = json!({"version": VERSION, "text": shown}).to_string();
    ledger::hex::sha256_hex(text)
}

/// The text for a terminal: all of it, the details too.
pub fn render(f: &Facts) -> String {
    let t = text(f);
    let strs = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = format!("Before you start (version {VERSION})\n\n");
    out.push_str(&wrap(intro(f), 100));
    let block = |out: &mut String, title: &str, lines: &[String], mark: &str| {
        out.push_str(&format!("\n{title}\n"));
        for l in lines {
            out.push_str(&wrap_marked(mark, l, 100));
        }
    };
    let open = strs(&t["no_sandbox"]);
    if !open.is_empty() {
        block(&mut out, "With no sandbox", &open, "!");
    }
    block(&mut out, "Agents can", &strs(&t["can"]), "+");
    block(&mut out, "Agents can't", &strs(&t["cannot"]), "-");
    let rules: Vec<String> = t["rules"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    format!(
                        "{}: {}",
                        r["label"].as_str().unwrap_or(""),
                        r["value"].as_str().unwrap_or("")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    block(&mut out, "Your rules", &rules, "*");
    for note in strs(&t["rules_note"]) {
        out.push_str(&wrap(&note, 100));
    }
    if let Some(p) = t["projects"].as_str() {
        block(
            &mut out,
            "Projects with their own settings",
            &[p.to_string()],
            "*",
        );
    }
    block(&mut out, "Good to know", &strs(&t["good_to_know"]), "*");
    out.push_str("\nDetails\n");
    for d in t["details"].as_array().into_iter().flatten() {
        out.push_str(&wrap(
            &format!(
                "{}: {}.",
                d["label"].as_str().unwrap_or(""),
                strs(&d["items"]).join("; ")
            ),
            100,
        ));
    }
    out
}

/// One line of a list, its mark in front and the lines after it under the text.
fn wrap_marked(mark: &str, text: &str, width: usize) -> String {
    let wrapped = wrap(text, width.saturating_sub(2));
    let mut out = String::new();
    for (i, line) in wrapped.lines().enumerate() {
        let line = line.trim_start();
        out.push_str(&if i == 0 {
            format!("  {mark} {line}\n")
        } else {
            format!("    {line}\n")
        });
    }
    out
}

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            out.push_str(&format!("  {line}\n"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
