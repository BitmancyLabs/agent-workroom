//! What may run with no sandbox: the choice "sandbox off", which nobody has unless they made it.
//!
//! Three words decide it, and each can only be stricter than the one before:
//!
//! - `sandbox.off` ([`SANDBOX_OFF`]) is this computer's switch: `never` (the default), `attended` (only work a person
//!   started themselves) or `always` (also what a schedule, a webhook or another agent started).
//! - `agent.sandbox` ([`AGENT_SANDBOX`]) is the choice, for every project or for one: `on` (the default) or `off`.
//! - An organization's own `sandbox.off` is the most it lets through, and it holds for the whole computer and not for
//!   its projects alone: what runs with no sandbox runs as the person, so it reaches every organization's files, and the
//!   page, which answers any program of that person. ([`SandboxOff::held_to`]; `orgs::sandbox_off_cap` reads them.)
//!
//! [`SandboxOff::answer`] is the one place that says how something runs. It is asked before each start of an agent, a
//! check, a setup and a command, never once for all. It never answers "with no sandbox" because a sandbox cannot be
//! made: a computer without bubblewrap refuses the start, unless the person made this choice.
//!
//! Turning it on, for more projects or for more work, asks the person to accept "Before you start" again, which says what
//! is given up (`consent`).

use std::collections::BTreeMap;

use super::Settings;

/// Whether anything on this computer may run with no sandbox ([`When`]).
pub const SANDBOX_OFF: &str = "sandbox.off";
/// Whether the agents of every project, or of one, are to run in a sandbox: `on` or `off`.
pub const AGENT_SANDBOX: &str = "agent.sandbox";

/// When this computer lets something run with no sandbox, the strictest first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum When {
    #[default]
    Never,
    /// Only work that a person started.
    Attended,
    /// Also work that began with nobody there.
    Always,
}

impl When {
    /// The words of [`SANDBOX_OFF`], the strictest first.
    pub const WORDS: [&'static str; 3] = ["never", "attended", "always"];

    pub fn word(self) -> &'static str {
        Self::WORDS[self as usize]
    }

    /// The word's meaning. One that is none of them is `never`, the strictest, as none at all is.
    pub fn of(word: Option<&str>) -> When {
        match word {
            Some("attended") => When::Attended,
            Some("always") => When::Always,
            _ => When::Never,
        }
    }
}

/// Who began the work that is about to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Began {
    /// A person, by their own hand.
    Person,
    /// A schedule, a webhook, or the message of another agent.
    ByItself,
}

/// How something runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    /// In the sandbox, as nobody asked for anything else.
    Sandboxed,
    /// In the sandbox, though its project asks for none, and why.
    Held(Held),
    /// With no sandbox, as the person.
    Open,
}

/// Why the sandbox stays on where a project asks for none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// This computer's switch is not on.
    Computer,
    /// An organization on this computer requires the sandbox. Which one is not said: whoever works in another
    /// organization has no need to know.
    Organization,
    /// It began by itself, and only work that a person started may run with no sandbox.
    Unattended,
    /// Its account has an API key, or a model server's password, which is kept from the agent only by the sandbox. Said
    /// by whoever starts an agent.
    Key,
    /// Its task changes other projects too, which made no such choice for their files. Said by whoever starts an agent.
    Several,
}

impl Held {
    pub fn why(self) -> &'static str {
        match self {
            Held::Computer => {
                "the project asks for no sandbox, but this computer does not allow that (sandbox.off)"
            }
            Held::Organization => {
                "the project asks for no sandbox, but an organization on this computer requires it"
            }
            Held::Unattended => {
                "the project asks for no sandbox, but this began by itself, and only work you start yourself may run \
                 without one (sandbox.off = attended)"
            }
            Held::Key => {
                "the project asks for no sandbox, but this account uses an API key or a password, and only the sandbox \
                 keeps it from the agent"
            }
            Held::Several => {
                "the project asks for no sandbox, but this task changes other projects too, and such a task always works in one"
            }
        }
    }
}

/// What the settings, and the organizations of this computer, let run with no sandbox.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SandboxOff {
    /// This computer's switch, held to the strictest organization.
    when: When,
    /// The switch alone lets more through than the organizations do.
    held_by_org: bool,
    /// The choice for every project that has none of its own.
    every: bool,
    /// Each project's own choice, by its folder: true is off.
    own: BTreeMap<String, bool>,
}

impl SandboxOff {
    /// From the words as the settings have them. Only `off` asks for no sandbox: any other word is `on`.
    pub fn of(
        computer: Option<&str>,
        every: Option<&str>,
        own: impl IntoIterator<Item = (String, String)>,
    ) -> SandboxOff {
        SandboxOff {
            when: When::of(computer),
            held_by_org: false,
            every: every == Some("off"),
            own: own
                .into_iter()
                .map(|(dir, word)| (dir, word == "off"))
                .collect(),
        }
    }

    /// Held to the most that the organizations of this computer let through. It never lets more through.
    pub fn held_to(mut self, orgs: When) -> SandboxOff {
        if orgs < self.when {
            self.when = orgs;
            self.held_by_org = true;
        }
        self
    }

    /// Does the switch let anything through, before it is known what the organizations say?
    pub fn switched_on(&self) -> bool {
        self.when != When::Never
    }

    fn asked(&self, dir: &str) -> bool {
        self.own.get(dir).copied().unwrap_or(self.every)
    }

    /// How something runs in the project in `dir`: the one answer every start asks for.
    pub fn answer(&self, dir: &str, began: Began) -> Runs {
        if !self.asked(dir) {
            return Runs::Sandboxed;
        }
        match (self.when, began) {
            (When::Always, _) | (When::Attended, Began::Person) => Runs::Open,
            _ if self.held_by_org => Runs::Held(Held::Organization),
            (When::Attended, Began::ByItself) => Runs::Held(Held::Unattended),
            (When::Never, _) => Runs::Held(Held::Computer),
        }
    }

    /// What can run with no sandbox on this computer; none when nothing can.
    pub fn open(&self) -> Option<Open> {
        let named = |off: bool| -> Vec<String> {
            self.own
                .iter()
                .filter(|(_, o)| **o == off)
                .map(|(dir, _)| dir.clone())
                .collect()
        };
        let open = Open {
            when: self.when,
            projects: if self.every {
                Projects::AllBut(named(false))
            } else {
                Projects::Only(named(true))
            },
        };
        let some = self.switched_on() && open.projects != Projects::Only(Vec::new());
        some.then_some(open)
    }
}

/// What can run with no sandbox: when, and in which projects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub when: When,
    pub projects: Projects,
}

/// Projects, by their folders, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Projects {
    Only(Vec<String>),
    /// Every project, those added later too, but for these.
    AllBut(Vec<String>),
}

impl Open {
    /// Is everything that this lets run with no sandbox let through by `other` too?
    pub fn within(&self, other: &Open) -> bool {
        let all_in = |some: &[String], of: &[String]| some.iter().all(|dir| of.contains(dir));
        self.when <= other.when
            && match (&self.projects, &other.projects) {
                (Projects::Only(now), Projects::Only(then)) => all_in(now, then),
                (Projects::Only(now), Projects::AllBut(kept)) => {
                    !now.iter().any(|dir| kept.contains(dir))
                }
                (Projects::AllBut(_), Projects::Only(_)) => false,
                (Projects::AllBut(kept_now), Projects::AllBut(kept_then)) => {
                    all_in(kept_then, kept_now)
                }
            }
    }
}

impl Settings {
    /// What the settings let run with no sandbox, before the organizations are asked ([`SandboxOff::held_to`]).
    pub fn sandbox_off(&self) -> SandboxOff {
        let word = |key| self.get(key).map(|(v, _)| v);
        SandboxOff::of(
            word(SANDBOX_OFF).as_deref(),
            word(AGENT_SANDBOX).as_deref(),
            self.project_dirs().into_iter().filter_map(|dir| {
                let own = self.project_value(&dir, AGENT_SANDBOX)?;
                Some((dir, own))
            }),
        )
    }
}
