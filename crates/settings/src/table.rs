//! The table of settings: each key, its shape, default, labels and where it applies, and how a value is checked.

use super::sandbox_off::{When, AGENT_SANDBOX, SANDBOX_OFF};
use super::*;

/// What a setting's value is, and so how it is checked ([`check_value`]) and offered on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// An absolute folder (`home`), checked when the data folder is found.
    Folder,
    /// An IP address of this machine ([`host`]).
    Address,
    /// A port number ([`port`]).
    Port,
    /// The word of an agent kind, read by [`AgentKind::parse`], which refuses another word with its own message when
    /// [`check_all`] builds the agents. The page offers the kinds that run by themselves ([`Setting::choices`]).
    Kind,
    /// One of these words. The first word with no value set is the [`Setting::default`].
    Word(&'static [&'static str]),
    /// One of these words, read by the agent's rules (`agent::rules`), which refuse another word with their own
    /// message when [`check_all`] builds the agents: the same message a start gives.
    Rule(&'static [&'static str]),
    /// A whole number from 0 to `most`, counted in `unit`; 0 means `zero`.
    Count {
        most: u64,
        unit: &'static str,
        zero: &'static str,
    },
    /// The ids of accounts, in order ([`fallback_ok`]).
    Accounts,
    /// Accounts, each with a number: `ID=N`, split at commas ([`numbered_words`]).
    AccountNumbers(Numbered),
    /// A list, its items joined by this mark.
    List(&'static str),
    /// A word or a path, checked where it is used.
    Text,
}

/// One setting: its key in the file, the environment variable that wins over it, what its value is, the value it has
/// when nothing sets it, what it touches, its words on the page, and what it is in a sentence (`workroom config`,
/// the page's help when it has none of its own, the table in docs/settings.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting {
    pub key: &'static str,
    pub var: &'static str,
    pub shape: Shape,
    /// The value it has when nothing sets it, where that is one value. Where it depends on something else (the
    /// kind's program, the data folder's usual place) it is none, and `what` says it in words.
    pub default: Option<&'static str>,
    /// It changes what an agent can reach, run or do without asking: setting it shows "Before you start" again.
    pub widening: bool,
    /// A project can have its own value of it ([`PROJECT_KEYS`]).
    pub project: bool,
    /// It is set for one kind of agent program, and not taken by a project that runs another kind.
    pub follows_kind: bool,
    /// Its empty value means the default, not none.
    pub empty_is_default: bool,
    /// It is used only when Workroom starts: the data folder it opens and the address and port it listens on.
    pub at_start: bool,
    /// The page does not change it: the data folder holds the tasks and the record the page shows, and who may
    /// reach the page is decided at the machine, not from a browser.
    pub terminal_only: bool,
    /// The page's section it is shown in ([`SECTIONS`]), its label there, and its line of help.
    pub section: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub what: &'static str,
}

impl Setting {
    const fn new(
        key: &'static str,
        var: &'static str,
        shape: Shape,
        what: &'static str,
    ) -> Setting {
        Setting {
            key,
            var,
            shape,
            default: None,
            widening: false,
            project: false,
            follows_kind: false,
            empty_is_default: false,
            at_start: false,
            terminal_only: false,
            section: "general",
            label: key,
            help: what,
            what,
        }
    }

    const fn default(self, value: &'static str) -> Setting {
        Setting {
            default: Some(value),
            ..self
        }
    }

    const fn page(self, section: &'static str, label: &'static str, help: &'static str) -> Setting {
        Setting {
            section,
            label,
            help,
            ..self
        }
    }

    const fn widening(self) -> Setting {
        Setting {
            widening: true,
            ..self
        }
    }

    const fn project(self) -> Setting {
        Setting {
            project: true,
            ..self
        }
    }

    const fn follows_kind(self) -> Setting {
        Setting {
            follows_kind: true,
            ..self
        }
    }

    const fn empty_is_default(self) -> Setting {
        Setting {
            empty_is_default: true,
            ..self
        }
    }

    const fn at_start(self) -> Setting {
        Setting {
            at_start: true,
            ..self
        }
    }

    const fn terminal_only(self) -> Setting {
        Setting {
            terminal_only: true,
            ..self
        }
    }

    /// The words the page offers for it, when it has a few to choose from. For `agent.kind` they are the kinds that
    /// run by themselves: Hermes Agent runs only as an account on a model server of the person's own, named in
    /// `agent.kinds` (docs/agents.md), so `agent.kind` takes its word but the page does not offer it.
    pub fn choices(&self) -> Option<Vec<&'static str>> {
        match self.shape {
            Shape::Word(words) | Shape::Rule(words) => Some(words.to_vec()),
            Shape::Kind => Some(
                AgentKind::ALL
                    .into_iter()
                    .filter(|k| !k.needs_model_server())
                    .map(AgentKind::word)
                    .collect(),
            ),
            _ => None,
        }
    }

    /// Each choice's label on the page and its line of help, where the word alone would say little.
    pub fn choice_labels(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        if self.shape == Shape::Kind {
            return AgentKind::ALL
                .into_iter()
                .filter(|k| !k.needs_model_server())
                .map(|k| match k {
                    AgentKind::Claude => {
                        (k.word(), k.name(), "The claude program, in its stream mode")
                    }
                    AgentKind::Antigravity => (k.word(), k.name(), "The agy program, through ACP"),
                    AgentKind::Copilot => (k.word(), k.name(), "The copilot program, through ACP"),
                    _ => (
                        k.word(),
                        "Another ACP agent",
                        "Any program that speaks the Agent Client Protocol",
                    ),
                })
                .collect();
        }
        CHOICE_LABELS
            .iter()
            .filter(|(key, _)| *key == self.key)
            .flat_map(|(_, labels)| labels.iter().copied())
            .collect()
    }

    /// A value's number, for a [`Shape::Count`]: a value that is not one, or is over the most, reads as the default.
    pub(super) fn count_of(&self, value: Option<&str>) -> u64 {
        let most = match self.shape {
            Shape::Count { most, .. } => most,
            _ => 0,
        };
        let default = self.default.and_then(|d| d.parse().ok()).unwrap_or(0);
        value
            .filter(|v| !v.is_empty())
            .map(|v| {
                v.parse::<u64>()
                    .ok()
                    .filter(|n| *n <= most)
                    .unwrap_or(default)
            })
            .unwrap_or(default)
    }

    /// A value's word, for a [`Shape::Word`]: unset or empty is the default, and a word that is not one of them is
    /// none.
    pub(super) fn word_of(&self, value: Option<&str>) -> Option<&'static str> {
        let words = match self.shape {
            Shape::Word(words) => words,
            _ => &[],
        };
        match value.filter(|v| !v.is_empty()) {
            None => self
                .default
                .and_then(|d| words.iter().copied().find(|w| *w == d)),
            Some(v) => words.iter().copied().find(|w| *w == v),
        }
    }
}

/// The sections of the page's Settings, in order: each one's name in [`Setting::section`] and its title.
pub const SECTIONS: [(&str, &str); 5] = [
    ("general", "General"),
    ("agent", "Agent"),
    ("network", "Network"),
    ("rules", "Rules"),
    ("advanced", "Files and projects"),
];

/// The labels and help of the words of a [`Shape::Word`] setting, as the page offers them.
pub(super) type Labels = &'static [(&'static str, &'static str, &'static str)];
pub(super) const CHOICE_LABELS: [(&str, Labels); 9] = [
    (
        SANDBOX_OFF,
        &[
            (
                "never",
                "Never",
                "Every agent works in the sandbox, whatever a project asks for",
            ),
            (
                "attended",
                "Only work you start yourself",
                "What a schedule, a webhook or another agent starts stays in the sandbox",
            ),
            (
                "always",
                "All work, also what starts by itself",
                "Also what a schedule, a webhook or another agent starts with nobody at the page",
            ),
        ],
    ),
    (
        AGENT_SANDBOX,
        &[
            (
                "on",
                "On",
                "Agents work shut in a closed-off space on this computer",
            ),
            (
                "off",
                "Off",
                "Agents and their checks run as you, like any program you start yourself",
            ),
        ],
    ),
    (
        BASE_CHECK_REMOTE,
        &[
            (
                "on",
                "Tell me",
                "Fetch the base's remote branch when a task starts, and say if the base is behind it, with a button that brings it up to date",
            ),
            (
                "update",
                "Bring it up to date",
                "Before a task starts, move the base forward to its remote branch by itself, where that loses nothing; else say why",
            ),
            ("off", "Off", "Fetch nothing; say nothing"),
        ],
    ),
    (
        KEPT_GOES_ON,
        &[
            ("off", "Waits", "It waits until the limit resets"),
            ("on", "Goes on", "It goes on with the next account that can"),
        ],
    ),
    (
        INTAKE_SCHEDULES,
        &[
            (
                "off",
                "Off",
                "No schedule makes an item, at its time or by your hand",
            ),
            ("on", "On", "Each schedule makes its item at its time"),
        ],
    ),
    (
        MESSAGES_REACH,
        &[
            (
                "project",
                "Same project",
                "The agent of every other open item of the same project",
            ),
            (
                "goal",
                "Same project and goal",
                "Those, and the agent of every open item of the same goal in your other projects",
            ),
            (
                "family",
                "Same family",
                "Only the item that made this one, the items it made, and the items made beside it",
            ),
            ("off", "Off", "No agent is given the message tools"),
        ],
    ),
    (
        SESSIONS_REACH,
        &[
            (
                "project",
                "Same project",
                "Every other item of the same project",
            ),
            (
                "goal",
                "Same project and goal",
                "Every other item of the same project, and of the same goal in your other projects",
            ),
            (
                "family",
                "Same family",
                "Only the item that made this one, the items it made, and the items made beside it",
            ),
            ("off", "Off", "No agent reads another item's session"),
        ],
    ),
    (
        WEB_SEARCH,
        &[
            (
                "exa",
                "Exa",
                "A hosted search, free without a key: the words of each search go to mcp.exa.ai",
            ),
            (
                "parallel",
                "Parallel",
                "A hosted search, free without a key: the words of each search go to mcp.parallel.ai",
            ),
            (
                "searxng",
                "My own SearXNG server",
                "The words of each search go to the address below",
            ),
            (
                "account",
                "One of your accounts",
                "The account below searches with its own web search; each search takes a little of its plan",
            ),
            (
                "off",
                "Off",
                "No agent is given Workroom's web search; it can still ask to read a page",
            ),
        ],
    ),
    (
        INTAKE_HOOKS_START,
        &[
            (
                "wait",
                "Wait for me",
                "Its first step runs when you let it go",
            ),
            ("run", "Run", "Its first step runs at once, agents included"),
        ],
    ),
];

pub(super) const ALLOW_ASK_DENY: &[&str] = &["allow", "ask", "deny"];

/// Every setting, in the order `workroom config list`, the page and docs/settings.md show them.
pub const SETTINGS: [Setting; 51] = [
    Setting::new(
        "home",
        "WORKROOM_HOME",
        Shape::Folder,
        "the data folder (default $XDG_DATA_HOME/workroom, else ~/.local/share/workroom)",
    )
    .page(
        "advanced",
        "Data folder",
        "Workroom's own data, one folder for all projects in the usual place on Linux: each task's working copy, the record of what happened, and its database.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "host",
        "WORKROOM_HOST",
        Shape::Address,
        "the address the page listens on (default 127.0.0.1); any other asks browsers for a page password",
    )
    .default("127.0.0.1")
    .page(
        "general",
        "Page address",
        "Where the page listens. Any address other than this computer's own asks other browsers for the page password.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "port",
        "WORKROOM_PORT",
        Shape::Port,
        "the port of the page (default 7480)",
    )
    .default("7480")
    .page("general", "Port", "The port of the page.")
    .empty_is_default()
    .at_start(),
    Setting::new(
        "https.serve",
        "WORKROOM_HTTPS",
        Shape::Word(&["auto", "on", "off"]),
        "serve the page over HTTPS on its own port: auto (when it listens beyond this machine), on or off (default auto)",
    )
    .default("auto")
    .page(
        "general",
        "HTTPS",
        "Browsers give the microphone and the clipboard only to a secure page: an HTTPS one, or one at this computer's own address. Auto serves HTTPS when the page listens beyond this computer.",
    )
    .empty_is_default()
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.cert",
        "WORKROOM_HTTPS_CERT",
        Shape::Text,
        "a certificate of your own for HTTPS, a PEM file with its chain (with https.key); empty: one signed by Workroom's local authority",
    )
    .page(
        "general",
        "HTTPS certificate",
        "A certificate of your own, such as one your company's authority signed, as a PEM file with its chain. Empty: Workroom signs one with a local authority of its own, which each device trusts once (open /https on it).",
    )
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.key",
        "WORKROOM_HTTPS_KEY",
        Shape::Text,
        "the private key of https.cert, a PEM file",
    )
    .page("general", "HTTPS certificate's key", "The private key of the certificate above, as a PEM file.")
    .at_start()
    .terminal_only(),
    Setting::new(
        "https.names",
        "WORKROOM_HTTPS_NAMES",
        Shape::List(","),
        "more names the local authority's certificate for this machine covers, split at commas, such as a name your router gives it (default: localhost, the host name and .local, its addresses)",
    )
    .page(
        "general",
        "More names for HTTPS",
        "Names other devices reach this computer by, besides its addresses and host name: a name your router or DNS gives it. Split at commas.",
    )
    .at_start()
    .terminal_only(),
    // Nineteen of twenty of the commands that take long end within ten minutes; a turn may take hours, so a restart
    // does not wait for turns. A day at most. `engine::after_finish` gives a command that restarts Workroom time for it.
    Setting::new(
        RESTART_WAIT_MINUTES,
        "WORKROOM_RESTART_WAIT_MINUTES",
        Shape::Count {
            most: 24 * 60,
            unit: "minutes",
            zero: "do not wait",
        },
        "how many minutes a restart of Workroom, such as for an update, waits at most for running checks and other commands that take long to end; it does not wait for turns: one that runs is cut and goes on by itself after the restart, and no new turn or long command starts meanwhile. A command that an earlier restart cut is waited for past this time, until it ends by itself, an hour from its start at the most (default 10; 0: do not wait)",
    )
    .default("10")
    .page(
        "general",
        "How long an update waits for running commands",
        "How many minutes a restart of Workroom, such as for an update, waits at most for checks and other long commands that are running to end. It does not wait for agents' turns: a turn that runs is cut and goes on by itself after the restart. No new turn and no new check starts meanwhile. A check that an earlier restart ended is waited for longer: until it is through, up to an hour from its start. 0: it does not wait.",
    )
    .empty_is_default(),
    Setting::new(
        MAKER_QUIET_HOURS,
        "WORKROOM_MAKER_QUIET_HOURS",
        Shape::Count {
            most: 30 * 24,
            unit: "hours",
            zero: "it stays with them",
        },
        "how many hours a task that a script, a coordinator or another task drives waits for them to look at it before it is said to wait for you (default 4; 0: it stays with them)",
    )
    .default("4")
    .page(
        "general",
        "A task goes to you when its maker is quiet",
        "Some tasks are looked after by a script, a coordinator or another task. How many hours such a task waits for them before Workroom says it waits for you. 0: it stays with them.",
    )
    .empty_is_default(),
    Setting::new(
        "agent.kind",
        "WORKROOM_AGENT_KIND",
        Shape::Kind,
        "the agent program of the default login, which new work runs as unless agent.default names another: claude, antigravity, copilot or acp (default: the first of claude, copilot and antigravity found on PATH, one signed in first)",
    )
    .page(
        "agent",
        "Default login's program",
        "Which agent program the default login runs, and how Workroom talks to it. Left empty, the one found on this machine. New work runs as this login unless New work runs as, below, names another account.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "agent.kinds",
        "WORKROOM_AGENT_KINDS",
        Shape::List(","),
        "more agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, or the id of an account ([accounts.ID]), split at commas (default none)",
    )
    .page(
        "agent",
        "More agents to choose for a task",
        "Each one a person may pick in a new task instead, with its own sign-in and network list. Its program must be installed.",
    )
    .widening(),
    Setting::new(
        AGENT_DEFAULT,
        "WORKROOM_AGENT_DEFAULT",
        Shape::Text,
        "what new work runs as when nobody chooses (a task, a quick chat, an item a webhook, a schedule or another item makes): agent.kind's program, or one agent.kinds names, by its word or account id (default: agent.kind's)",
    )
    .page(
        "agent",
        "New work runs as",
        "What a task, quick chat, webhook or schedule item runs as when nobody chooses: the default login above, or one of the more agents, by its word or account id. Empty: the default login above. Accounts has a button for it.",
    )
    .empty_is_default(),
    Setting::new(
        "agent.program",
        "WORKROOM_AGENT_PROGRAM",
        Shape::Text,
        "the agent program (default: the kind's program found on PATH: claude, agy or copilot)",
    )
    .page("agent", "Agent program", "The program each agent runs.")
    .widening()
    .project()
    .follows_kind()
    .empty_is_default(),
    Setting::new(
        "agent.args",
        "WORKROOM_AGENT_ARGS",
        Shape::List(" "),
        "for an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`)",
    )
    .page(
        "agent",
        "Words that start its ACP mode",
        "For an agent that speaks ACP. Split at spaces.",
    )
    .widening()
    .project()
    .follows_kind(),
    Setting::new(
        "agent.login_file",
        "WORKROOM_AGENT_LOGIN_FILE",
        Shape::Text,
        "its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there)",
    )
    .page(
        "agent",
        "Sign-in file",
        "The agent program's sign-in, shown to it read-only. none: no sign-in.",
    )
    .widening()
    .follows_kind(),
    Setting::new(
        "agent.egress",
        "WORKROOM_AGENT_EGRESS",
        Shape::List(","),
        "the places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none)",
    )
    .page(
        "network",
        "Places agents may reach",
        "Through a proxy run for each session. Only the agent program itself gets there, with your sign-in; everything else is refused.",
    )
    .widening()
    .project()
    .follows_kind(),
    Setting::new(
        "agent.commands_egress",
        "WORKROOM_AGENT_COMMANDS_EGRESS",
        Shape::List(","),
        "the places the commands an agent runs, and tools that are programs, may reach too, host:port,... (default none: only the agent program itself connects anywhere). Whatever they can read can be sent there, to any account of that place. Claude Code's own commands still connect nowhere; an account on a model server of your own is not changed",
    )
    .page(
        "network",
        "Places commands and tool programs may reach",
        "Empty: only the agent program itself connects anywhere. A place you add here is open to every command an agent runs and to tools that are programs: they can send there whatever they can read, into anybody's account. Claude Code's own commands still connect nowhere.",
    )
    .widening()
    .project(),
    Setting::new(
        "agent.tools",
        "WORKROOM_AGENT_TOOLS",
        Shape::List(":"),
        "folders with tools every agent may use, DIR:DIR..., shown read-only",
    )
    .page(
        "agent",
        "Tool folders",
        "Folders of tools every agent may use, read-only.",
    )
    .widening()
    .project(),
    Setting::new(
        "agent.extra_ro",
        "WORKROOM_AGENT_EXTRA_RO",
        Shape::List(","),
        "more read-only binds, SRC=DST,...",
    )
    .page(
        "agent",
        "More read-only folders",
        "Other folders an agent sees, read-only. Add a folder by looking, and the agent sees it at the same path; or type SOURCE=WHERE IT SEES IT.",
    )
    .widening()
    .project(),
    Setting::new(
        FALLBACK,
        "WORKROOM_AGENT_FALLBACK",
        Shape::Accounts,
        "accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas. With none, or one alone, an item waits for the reset. While a model server of your own is off, an item on it goes on only with an account of the list on another server of your own (default none)",
    )
    .page(
        "agent",
        "Accounts to go on with at a usage limit",
        "In order. An item whose account reached its usage limit goes on with the next one that is free, in a new conversation in the same work. None, or one alone: it waits for the reset. While a model server of your own is off, its items go on only with a listed account on another server of your own.",
    ),
    // The three limits turns wait in line for (`engine::turn_line`). Off by default: nothing waits.
    Setting::new(
        TURNS_AT_ONCE,
        "WORKROOM_AGENT_TURNS_AT_ONCE",
        Shape::AccountNumbers(TURNS),
        "how many turns may run at once on an account or model server, each as ID=N, split at commas (qwen=1,claude=3); more wait in line, as a rule work under way before new work. Accounts on one model server of your own share its smallest number; turns that only read count, quick chats never wait for it (default none: no limit)",
    )
    .page(
        "agent",
        "Turns at once on an account",
        "How many turns may run at once on an account or model server: its id, =, and the number, such as qwen=1. More wait in line and start by themselves, as a rule work under way before new work. Turns that only read count too; quick chats and coordinators never wait for it. An account not named has no limit.",
    ),
    Setting::new(
        KEEP_FOR_ME,
        "WORKROOM_AGENT_KEEP_FOR_ME",
        Shape::AccountNumbers(PERCENT),
        "the last percent of each limit of an account's plan that you keep for yourself, each as ID=N, split at commas (claude=20): past it, turns you did not ask for wait in line until the limit resets. An account whose program does not say how much is used holds nothing back (default none)",
    )
    .page(
        "agent",
        "Kept for you",
        "The last percent of each limit of an account's plan that you keep for yourself: its id, =, and the number, such as claude=20. Past it, turns you did not ask for (a workflow's step, a schedule, another agent's message) wait in line until the limit resets; what you write or start goes ahead. Accounts shows it too, and which accounts say how much is used: the others hold nothing back.",
    ),
    Setting::new(
        KEPT_GOES_ON,
        "WORKROOM_AGENT_KEPT_GOES_ON",
        Shape::Word(&["off", "on"]),
        "whether a turn you did not ask for goes on with the next account of agent.fallback when agent.keep_for_me would hold it, in a new conversation in the same work: on or off. An account you listed may be paid for what it uses, and then such work costs money. With none listed, or none that can take it, the turn waits (default off)",
    )
    .default("off")
    .page(
        "agent",
        "Work you did not ask for, past the part kept for you",
        "Whether it waits, or goes on with the next of the accounts to go on with at a usage limit, in a new conversation in the same work. An account you listed may be paid for what it uses, and then such work costs money. What you write or start stays on its own account.",
    )
    .empty_is_default(),
    Setting::new(
        MACHINE_TURNS,
        "WORKROOM_MACHINE_TURNS",
        Shape::Count {
            most: 1000,
            unit: "turns",
            zero: "no limit",
        },
        "how many turns may run at once on this machine; more wait in line, as a rule work under way before new work. Turns that only read, quick chats and coordinators do not count (default 0: no limit)",
    )
    .default("0")
    .page(
        "agent",
        "Turns at once on this machine",
        "How many turns may run at once on this machine. More wait in line and start by themselves, as a rule work under way before new work. Turns that only read, quick chats and coordinators do not count. 0: no limit.",
    )
    .empty_is_default(),
    Setting::new(
        MACHINE_FREE_MEMORY,
        "WORKROOM_MACHINE_FREE_MEMORY",
        Shape::Count {
            most: 65_536,
            unit: "GB",
            zero: "no limit",
        },
        "how many GB of this machine's memory must be free for a turn to start while another runs; while less is free, turns wait in line, and they start one after another. One alone always starts. Turns that only read, quick chats and coordinators do not wait for it (default 0: no limit)",
    )
    .default("0")
    .page(
        "agent",
        "Memory that must stay free",
        "GB of this machine's memory that must be free for a turn to start while another runs. While less is free, turns wait in line, and they start one after another; one alone always starts. A turn that runs is not stopped. Turns that only read, quick chats and coordinators do not wait for it. 0: no limit.",
    )
    .empty_is_default(),
    // The two limits heavy commands wait for each other by (`engine::check_line`).
    Setting::new(
        MACHINE_COMMANDS,
        "WORKROOM_MACHINE_COMMANDS",
        Shape::Count {
            most: 1000,
            unit: "commands",
            zero: "no limit",
        },
        "how many big commands may go at once on this machine: a project's check, its setup and the command that writes files again, a check an agent runs with run_check, and a workflow's command; more wait in line, oldest first. A setup that took little the last times is not counted: as many of those go beside them (default 0: no limit)",
    )
    .default("0")
    .page(
        "agent",
        "Big commands at once",
        "How many big commands may go at once on this machine: a project's check, its setup and the command that writes files again, a check an agent asks for, and a workflow's command. More wait in line and start by themselves, oldest first; their agents can go on meanwhile. A setup that took little the last times is not counted: as many of those may go beside them. 0: no limit.",
    )
    .empty_is_default(),
    Setting::new(
        MACHINE_COMMAND_MEMORY,
        "WORKROOM_MACHINE_COMMAND_MEMORY",
        Shape::Count {
            most: 65_536,
            unit: "GB",
            zero: "no limit",
        },
        "how many GB of this machine's memory must be free for a heavy command to start while another goes; one alone always starts (default: a quarter of the machine's memory, at most 8; 0: no limit)",
    )
    .page(
        "agent",
        "Memory free for the next heavy command",
        "GB of this machine's memory that must be free for a heavy command to start while another goes. While less is free it waits in line, and starts by itself; one alone always starts. Empty: a quarter of this machine's memory, at most 8 GB. 0: no limit.",
    )
    .empty_is_default(),
    // What one command and one sandbox may take (`engine::sandbox_room`). An hour by default, as hosted build services
    // give; a week at most, so that what hangs ends some day unless the person says never.
    Setting::new(
        MACHINE_COMMAND_MINUTES,
        "WORKROOM_MACHINE_COMMAND_MINUTES",
        Shape::Count {
            most: 7 * 24 * 60,
            unit: "minutes",
            zero: "as long as it takes",
        },
        "how many minutes a project's check, its setup, the command that writes files again and a check an agent runs with run_check may take before Workroom ends them; for a check in the project's CI, how long its jobs may run: waiting for a free machine, or for other runs to go first, does not count, and is given up after six hours (default 60; 0: as long as it takes)",
    )
    .default("60")
    .page(
        "agent",
        "Checks and setups may take",
        "How many minutes a project's check, its setup, or a check an agent asks for may take before Workroom ends it. A check in the project's CI may run as long: its wait for a free machine, or for other runs to go first, does not count, and is given up after six hours. Give more when your tests take longer. Time in line for a place on this machine does not count. 0: as long as it takes.",
    )
    .empty_is_default(),
    Setting::new(
        MACHINE_SANDBOX_MEMORY,
        "WORKROOM_MACHINE_SANDBOX_MEMORY",
        Shape::Count {
            most: 65_536,
            unit: "GB",
            zero: "no limit",
        },
        "how many GB of this machine's memory one sandbox may hold: an agent with its commands, a check, a setup or a workflow's command; what takes more is ended by the system (default: half of the machine's memory, at least 4, and 8 where the project's check may start sandboxes or browsers; 0: no limit)",
    )
    .page(
        "agent",
        "Memory one agent or check may use",
        "GB of this machine's memory that one agent with its commands, or one check, may hold. What takes more is ended. Empty: half of this machine's memory, at least 4 GB, and at least 8 GB where the project's check may start sandboxes or browsers. 0: no limit.",
    )
    .empty_is_default(),
    // Below it commands that run are paused (`engine::memory_watch`).
    Setting::new(
        MACHINE_PAUSE_BELOW,
        "WORKROOM_MACHINE_PAUSE_BELOW",
        Shape::Count {
            most: 65_536,
            unit: "GB",
            zero: "never",
        },
        "below how many GB of free memory Workroom pauses commands that agents and it itself run, the newest first, until there is room again; none is ended, and the oldest always goes on (default: a twentieth of the machine's memory, at least 1 and at most 4; 0: never)",
    )
    .page(
        "agent",
        "Pause commands when memory is short",
        "GB of free memory below which Workroom pauses commands its agents run, and its own checks, until there is room again. The newest is paused first, the oldest always goes on, and none is ended: each goes on where it was. The agents themselves are not paused. Empty: a twentieth of this machine's memory, at least 1 GB and at most 4 GB. 0: never.",
    )
    .empty_is_default(),
    // `copy_size::Room`.
    Setting::new(
        MACHINE_COPY_SIZE,
        "WORKROOM_MACHINE_COPY_SIZE",
        Shape::Count {
            most: 1_048_576,
            unit: "GB",
            zero: "no limit",
        },
        "how many GB a task's copy of its project may hold, with what is built in it; an agent cannot start in a bigger one, and old builds are cleared from it first (default: the project's own size and 4 more, and at most a tenth of the disk with Workroom's data, but at least 4; 0: no limit)",
    )
    .page(
        "agent",
        "Size of a folder an agent can work in",
        "GB that a task's copy of its project may hold, with what is built in it. When it is more, Workroom clears old builds from the copy; when that is not enough, the agent can't start. Each task takes that room on the disk two or three times. Empty: the project's own size and 4 GB more, at most a tenth of the disk and at least 4 GB. 0: no limit.",
    )
    .empty_is_default(),
    // Below it what Workroom can build again goes (`engine::disk_room`).
    Setting::new(
        MACHINE_FREE_DISK,
        "WORKROOM_MACHINE_FREE_DISK",
        Shape::Count {
            most: 1_048_576,
            unit: "GB",
            zero: "never",
        },
        "how many GB of the disk with Workroom's data are to stay free: while less is free, Workroom removes what its own test runs built for tasks, the task that has been still the longest first, until there is enough; the next run builds it again (default: a twentieth of the disk, at least 5 and at most 20; 0: never)",
    )
    .page(
        "agent",
        "Keep room free on the disk",
        "GB of the disk that are to stay free. While less is free, Workroom removes what its own test runs built for tasks nobody works on, the one that has been still the longest first, and only until there is enough. The next run builds it again and takes longer; nothing you or an agent wrote is touched. Empty: a twentieth of the disk, at least 5 GB and at most 20 GB. 0: never.",
    )
    .empty_is_default(),
    // As long as Gradle and GitHub keep a build nobody used.
    Setting::new(
        MACHINE_BUILDS_DAYS,
        "WORKROOM_MACHINE_BUILDS_DAYS",
        Shape::Count {
            most: 3650,
            unit: "days",
            zero: "never",
        },
        "after how many days without anything in a task Workroom removes what its own test runs built for it, also with room on the disk; the next run builds it again (default 7; 0: never)",
    )
    .default("7")
    .page(
        "agent",
        "Build files of still tasks go after",
        "After how many days without anything happening in a task Workroom removes what its own test runs built for it, also when there is room on the disk. The next run builds it again and takes longer. 0: never.",
    ).empty_is_default(),
    // Long enough by default for a build or a test run that prints nothing; a day at most.
    Setting::new(
        QUIET_MINUTES,
        "WORKROOM_AGENT_QUIET_MINUTES",
        Shape::Count {
            most: 24 * 60,
            unit: "minutes",
            zero: "never",
        },
        "how many minutes an agent's turn may go without a word from its program before Workroom ends it; time it waits for your answer does not count (default 30; 0: never)",
    )
    .default("30")
    .page(
        "agent",
        "Quiet turns end after",
        "How many minutes an agent's turn may go without a word from its program before Workroom ends it. Time it waits for your answer does not count. 0: never.",
    )
    .empty_is_default(),
    // Off by default: between turns nothing of an agent runs, which is what a person expects who never asked. An
    // hour at most: a held program keeps its memory.
    Setting::new(
        WARM_MINUTES,
        "WORKROOM_AGENT_WARM_MINUTES",
        Shape::Count {
            most: 60,
            unit: "minutes",
            zero: "off",
        },
        "how many minutes an agent's program is kept ready after its turn, held still in its sandbox, so that the next message in the same task goes on in it instead of starting it again; it is ended sooner when the task's settings, account, model or base change, or the task is finished (default 0: off)",
    )
    .default("0")
    .page(
        "agent",
        "Keep agents ready between turns for",
        "Minutes an agent's program is kept after its turn, held still in its sandbox (nothing in it runs), so that your next message in the task is answered without starting it again. It ends sooner when the task's settings, account, model or base change, or the task is finished. 0: off, every turn starts the program afresh.",
    )
    .empty_is_default(),
    // A week by default; a year of days at most.
    Setting::new(
        BACKUP_KEEP,
        "WORKROOM_BACKUP_KEEP",
        Shape::Count {
            most: 366,
            unit: "backups",
            zero: "none",
        },
        "how many daily backups of Workroom's own data (its database, the record, the settings folder; not keys, passwords or sign-ins) to keep in the backups folder of the data folder (default 7; 0: none are made)",
    )
    .default("7")
    .page(
        "advanced",
        "Daily backups kept",
        "How many daily backups of Workroom's own data (its database, the record and settings; not keys, passwords or sign-ins) stay in the backups folder of the data folder. 0: none are made.",
    )
    .empty_is_default(),
    Setting::new(
        BASE_CHECK_REMOTE,
        "WORKROOM_BASE_CHECK_REMOTE",
        Shape::Word(&["on", "update", "off"]),
        "whether a task's first turn and Update from the base fetch the one remote branch the project's base branch follows (origin's main for main, say) and say in the task when the base is behind it, with a button that moves it forward (on, the default); update moves the base forward by itself first, only as a fast-forward (never when the base has commits of its own, or a change not committed would be overwritten); off fetches nothing; never for a plain folder Workroom keeps: on, update or off (default on)",
    )
    .default("on")
    .page(
        "advanced",
        "Look at the base's remote",
        "When a task starts, Workroom fetches the remote branch its project's base follows (origin's main, say). Tell me: the task says if the base is behind it, with a button to bring it up to date. Bring it up to date: done by itself before the task starts, only where nothing of yours is lost (a fast-forward, as git pull --ff-only). Off: nothing is fetched. Git projects only: a plain folder Workroom keeps has no remote.",
    )
    .empty_is_default(),
    Setting::new(
        "rules.edits",
        "WORKROOM_RULES_EDITS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to change a file: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Changing a file",
        "When an agent wants to change a file in its copy of the project.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.commands",
        "WORKROOM_RULES_COMMANDS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to run a command: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Running a command",
        "Tests, installs and scripts, inside the sandbox.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.read_commands",
        "WORKROOM_RULES_READ_COMMANDS",
        Shape::Rule(&["allow", "ask"]),
        "a command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow)",
    )
    .default("allow")
    .page(
        "rules",
        "A command that only reads",
        "Listing, reading and searching files (ls, cat, grep and the like). Ask: these follow the rule on commands.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        "rules.other_tools",
        "WORKROOM_RULES_OTHER_TOOLS",
        Shape::Rule(ALLOW_ASK_DENY),
        "when an agent asks to use another tool: allow, ask or deny (default ask)",
    )
    .default("ask")
    .page(
        "rules",
        "Other tools",
        "Anything else an agent asks to use.",
    )
    .widening()
    .project()
    .empty_is_default(),
    // Until taken back by default, as before there was an end; a year of days at most. It only ever narrows.
    Setting::new(
        PROJECT_ALLOW_DAYS,
        "WORKROOM_RULES_PROJECT_ALLOW_DAYS",
        Shape::Count {
            most: 366,
            unit: "days",
            zero: "until taken back",
        },
        "how many days an \"always allow\" given for a project holds; then it lapses, the record says so, and the agent's next such request asks again (default 0: until taken back)",
    )
    .default("0")
    .page(
        "rules",
        "Always allow for a project lasts",
        "Days an \"always allow\" you give for a whole project holds. Then it lapses and the next such request asks you again. 0: until you take it back.",
    )
    .empty_is_default(),
    // The two of `intake` let work start with nobody at the page, so they widen.
    Setting::new(
        INTAKE_SCHEDULES,
        "WORKROOM_INTAKE_SCHEDULES",
        Shape::Word(&["off", "on"]),
        "whether the schedules written in workflow files make items by themselves: on or off (default off)",
    )
    .default("off")
    .page(
        "general",
        "Schedules",
        "Whether the schedules written in workflow files make items by themselves on this machine.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        INTAKE_HOOKS_START,
        "WORKROOM_INTAKE_HOOKS_START",
        Shape::Word(&["wait", "run"]),
        "an item a webhook made: wait (its first step's actions wait for you) or run (default wait)",
    )
    .default("wait")
    .page(
        "general",
        "Items from webhooks",
        "Whether an item a webhook made waits for you to let it go, or runs its first step by itself.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        SANDBOX_OFF,
        "WORKROOM_SANDBOX_OFF",
        Shape::Word(&When::WORDS),
        "whether anything on this computer may run without a sandbox: never, attended (only work a person starts) or always (also what a schedule, a webhook or another agent starts); alone it changes nothing, agent.sandbox says which projects ask for it (default never)",
    )
    .default("never")
    .page(
        "rules",
        "Working without a sandbox",
        "Whether this computer lets agents work without a sandbox at all. Letting them changes nothing yet: Sandbox, below, or a project's own settings say where. An organization can forbid it, for the whole computer. Allowing more asks for your consent again.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        AGENT_SANDBOX,
        "WORKROOM_AGENT_SANDBOX",
        Shape::Word(&["on", "off"]),
        "whether agents, and the checks and commands of their tasks, run in a sandbox: on, or off where sandbox.off allows it; an account with an API key keeps the sandbox (default on)",
    )
    .default("on")
    .page(
        "rules",
        "Sandbox",
        "Off: agents and their checks run as you. They can read, change and delete what you can, and connect anywhere. It is off only where Working without a sandbox allows it, and never for an account with an API key. Turning it off asks for your consent again.",
    )
    .widening()
    .project()
    .empty_is_default(),
    Setting::new(
        MESSAGES_REACH,
        "WORKROOM_MESSAGES_REACH",
        Shape::Word(&["project", "goal", "family", "off"]),
        "which other items' agents an agent may message: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project)",
    )
    .default("project")
    .page(
        "agent",
        "Messages between agents",
        "Which other items' agents an agent at work may message. A message that asks for an answer starts that agent's turn; limits hold long chains for you. Widening it asks for your consent again.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        SESSIONS_REACH,
        "WORKROOM_SESSIONS_REACH",
        Shape::Word(&["project", "goal", "family", "off"]),
        "which other items' sessions (conversations and records) an agent may read, read-only: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project)",
    )
    .default("project")
    .page(
        "agent",
        "Reading other sessions",
        "Which other items' conversations and records an agent at work may read, to look into what another task did. It only reads: it changes nothing and starts nothing. Widening it asks for your consent again.",
    )
    .widening()
    .empty_is_default(),
    // A search is made by Workroom, not by the sandbox, whose list of places stays as it is.
    Setting::new(
        WEB_SEARCH,
        "WORKROOM_WEB_SEARCH",
        Shape::Word(&["exa", "parallel", "searxng", "account", "off"]),
        "where a web search goes that an agent without a working one of its own asks Workroom for: exa or parallel (hosted, no key), searxng (your own server, at web.searxng), account (one of your accounts, at web.account) or off; each search asks as rules.other_tools says (default exa)",
    )
    .default("exa")
    .page(
        "network",
        "Web searches go to",
        "For an agent that has no web search of its own that works, such as one on your own model server: Workroom makes the search and gives the agent the results. You are asked before each one, unless your rule on other tools or an \"always allow\" says otherwise. When the service refuses, the agent and you are told why; no other service is tried. Reading one web page an agent names asks you the same way and uses no search service, so it stays when this is off. A change asks for your consent again.",
    )
    .widening()
    .empty_is_default(),
    Setting::new(
        WEB_SEARXNG,
        "WORKROOM_WEB_SEARXNG",
        Shape::Text,
        "the address of your own SearXNG server, such as http://127.0.0.1:8888, used when web.search is searxng; it may be on this machine or your network, and must have json among its search formats",
    )
    .page(
        "network",
        "Your SearXNG server's address",
        "Such as http://127.0.0.1:8888. Fill it in before you choose SearXNG above. It may be on this computer or another one of yours; only searches go to it. Its settings.yml must list json under search: formats:.",
    )
    .widening(),
    Setting::new(
        WEB_ACCOUNT,
        "WORKROOM_WEB_ACCOUNT",
        Shape::Text,
        "the account that searches when web.search is account: claude (the program's own sign-in) or an added Claude Code account with a sign-in folder of its own; never a key or a model server",
    )
    .page(
        "network",
        "Account that searches",
        "Search words go to the company behind this account, each search takes a little of its plan, and Workroom never uses paid extra use for it.",
    )
    .widening(),
];

/// The setting of a key.
pub fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// What a list of [`SETTINGS`] is taken by: one of its flags.
#[derive(Clone, Copy)]
pub(super) enum Flag {
    Project,
    FollowsKind,
    EmptyIsDefault,
}

/// The keys (or, with `vars`, the variables) of the settings with a flag, in the order of [`SETTINGS`]. `N` is how
/// many there are: a build with another number fails.
pub(super) const fn keys_where<const N: usize>(flag: Flag, vars: bool) -> [&'static str; N] {
    let mut out = [""; N];
    let (mut i, mut n) = (0, 0);
    while i < SETTINGS.len() {
        let s = &SETTINGS[i];
        let has = match flag {
            Flag::Project => s.project,
            Flag::FollowsKind => s.follows_kind,
            Flag::EmptyIsDefault => s.empty_is_default,
        };
        if has {
            assert!(n < N, "more settings have this flag than the list holds");
            out[n] = if vars { s.var } else { s.key };
            n += 1;
        }
        i += 1;
    }
    assert!(n == N, "fewer settings have this flag than the list holds");
    out
}

/// Settings a project can have of its own. Each takes the place of the setting of the same name for an agent that works
/// on that project. The rest (the data folder, the port, the agent program and its sign-in) are the same for every
/// project; a project that runs another kind of agent gets that kind's program and sign-in as they are found.
pub const PROJECT_KEYS: [&str; 12] = keys_where(Flag::Project, false);

/// What is set for one kind of agent program, and not taken by a project that runs another kind, by its variable.
pub(super) const FOLLOW_THE_KIND: [&str; 4] = keys_where(Flag::FollowsKind, true);

/// Settings whose empty value means the default, not none.
pub(super) const EMPTY_IS_DEFAULT: [&str; 36] = keys_where(Flag::EmptyIsDefault, false);

/// Is `v` a value the setting can have? Only what can be told from the value alone: a folder, a kind, a rule, a
/// list of places is checked where it is used, in [`check_all`].
pub(super) fn check_value(s: &Setting, v: &str) -> Result<(), String> {
    let key = s.key;
    match s.shape {
        Shape::Address => parse_host(v)
            .map(|_| ())
            .map_err(|why| format!("{key}: {why}")),
        Shape::Port => v
            .parse::<u16>()
            .map(|_| ())
            .map_err(|_| format!("{key} is not a port number: {v}")),
        Shape::Accounts => fallback_ok(v).map_err(|why| format!("{key}: {why}")),
        Shape::AccountNumbers(of) => numbered_words(v, of)
            .map(|_| ())
            .map_err(|why| format!("{key}: {why}")),
        Shape::Count { most, unit, zero } => v
            .parse::<u64>()
            .ok()
            .filter(|n| *n <= most)
            .map(|_| ())
            .ok_or(format!(
                "{key} is a whole number of {unit} from 0 ({zero}) to {most}, not {v:?}"
            )),
        Shape::Word(words) if !words.contains(&v) => Err(format!(
            "{key} is {}, not {v:?}",
            basics::words::or_list(words)
        )),
        _ => Ok(()),
    }
}
