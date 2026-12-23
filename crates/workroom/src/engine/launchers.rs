//! An agent program that is only a launcher: it starts the real program, which speaks and connects in its place.
//!
//! The session's proxy lets the very process Workroom started connect and nothing it starts
//! (`proxy::Proxy::start_checked`), so an agent started through a launcher cannot reach its model. That is said as
//! soon as it can be known, naming the program that really connects and where to name it: when Workroom asks the
//! program what it offers (at its start, and when an account is added or changed, `probe.rs`), when it answers in its
//! first turn, before the prompt is sent, and, for Claude Code, which is given its prompt at once, while its
//! connections are refused.
//!
//! What shows a launcher: another program has the very input and output Workroom gave the one it started
//! (`proxy::launched_by`); or a program it started was refused a place before the agent ran any tool, that is no tool
//! program of the task, while the agent program itself never connected anywhere.

use super::*;
use proxy::Stranger;
use std::time::Instant;

/// How long only refused connections of another program are watched before the turn is ended for them: the program
/// itself may still connect.
const WAITS: Duration = Duration::from_secs(5);
/// How often a running turn is looked at.
const EVERY: Duration = Duration::from_secs(1);

/// The agent program a sandbox was made for, as the words need it.
pub(super) struct Started {
    kind: AgentKind,
    /// The account it runs as.
    id: String,
    /// The program as the person named it.
    named: String,
    /// The task's tools that are programs, each by its path in the sandbox.
    tools: Vec<String>,
    /// The folders shown under another path in the sandbox: where they are on this machine, and there.
    shown: Vec<(String, String)>,
    /// The places only the agent program itself reaches, each `host:port`, its remote tools' among them.
    pub(super) alone: Vec<String>,
}

impl Started {
    pub(super) fn of(agent: &AgentEntry) -> Started {
        let (mut alone, open) = (agent.told_network().alone, agent.open_places());
        let held = agent.held_places();
        let held = held.iter().filter(|p| !open.contains(p));
        alone.extend(held.map(|(h, p)| format!("{h}:{p}")));
        Started {
            alone,
            kind: agent.kind,
            id: agent.id.clone(),
            named: agent.program_named.to_string_lossy().into_owned(),
            tools: agent
                .mcp
                .iter()
                .map(|m| m.command.clone())
                .filter(|c| !c.is_empty())
                .collect(),
            shown: [agent.tool_binds(), agent.extra_ro.clone()].concat(),
        }
    }

    /// Is this one of the task's tool programs, or something one started? A script runs as its interpreter, with the
    /// script among its words.
    fn is_tool(&self, who: &Stranger) -> bool {
        std::iter::once(&who.words)
            .chain(who.between.iter().flatten())
            .flatten()
            .chain([&who.program])
            .any(|word| self.tools.contains(word))
    }

    /// A path of the sandbox as it is on this machine.
    fn here(&self, path: &str) -> String {
        self.shown
            .iter()
            .find_map(|(src, dst)| {
                let rest = path.strip_prefix(dst.as_str())?;
                (rest.is_empty() || rest.starts_with('/')).then(|| format!("{src}{rest}"))
            })
            .unwrap_or_else(|| path.to_string())
    }

    /// What the person is told: which program really connects, and where to name it. No "; " in it: a failed turn's
    /// line stops at the first one.
    pub(super) fn said(&self, real: &Stranger) -> String {
        let program = match real.program.as_str() {
            "" => real.words.first().map_or("another program", String::as_str),
            program => program,
        };
        let program = self.here(program);
        let words: Vec<String> = real.words.iter().skip(1).map(|w| self.here(w)).collect();
        let words = clip(&redact(&words.join(" ")), 400);
        // Only a program the person added is started with words of theirs.
        let with = if words.is_empty() || self.kind != AgentKind::Acp {
            String::new()
        } else {
            format!(", and the words that start it to `{words}`")
        };
        let place = if self.id == self.kind.word() {
            "agent.program (Settings, Agent)".to_string()
        } else {
            format!("the program of the account {} (Accounts)", self.id)
        };
        let started = if words.is_empty() {
            program.clone()
        } else {
            format!("{program} {words}")
        };
        // A script runs as its interpreter: a kind Workroom knows is named by the script, which starts by itself.
        let program = match real.words.get(1) {
            Some(script)
                if self.kind != AgentKind::Acp
                    && is_interpreter(&program)
                    && script.starts_with('/') =>
            {
                self.here(script)
            }
            _ => program,
        };
        format!(
            "{} only starts another program, and that one connects to the network: {started}. Workroom lets only the \
             program it starts itself connect, so that nothing else can send your files to somebody else's account. \
             Name the real program instead: set {place} to {program}{with}",
            self.named
        )
    }
}

fn is_interpreter(program: &str) -> bool {
    let name = program.rsplit('/').next().unwrap_or("");
    let plain = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    [
        "node", "nodejs", "bun", "deno", "python", "sh", "bash", "dash",
    ]
    .contains(&plain)
}

/// Why the program that runs in this sandbox cannot reach its model: it is a launcher.
fn found(live: &Live) -> Option<String> {
    let proxy = live.egress.as_ref()?;
    if proxy.agent_passed() {
        return None;
    }
    let refused = || {
        proxy
            .strangers()
            .into_iter()
            .find(|s| s.between.is_some() && !live.started.is_tool(s))
    };
    let real = proxy.launched().or_else(refused)?;
    Some(live.started.said(&real))
}

/// The same, before a prompt is sent.
pub(super) fn before_the_prompt(live: &Live) -> Option<String> {
    found(live).map(|why| format!("{why}. The prompt was not sent"))
}

/// A look at a turn while it runs, for a program that was given its prompt already or that waits and says nothing.
pub(super) struct Watch {
    on: bool,
    next: Instant,
    /// Since when something was seen.
    seen: Option<Instant>,
}

impl Watch {
    /// `on`: the program starts with this turn. One kept ready since the last turn has shown that it connects.
    pub(super) fn new(on: bool) -> Watch {
        Watch {
            on,
            next: Instant::now() + EVERY,
            seen: None,
        }
    }

    /// `ran_a_tool`: from then on another program's refused connection is a command's.
    pub(super) fn look(&mut self, live: &Live, ran_a_tool: bool) -> Option<String> {
        if !self.on || Instant::now() < self.next {
            return None;
        }
        self.next = Instant::now() + EVERY;
        self.on = !ran_a_tool && !live.egress.as_ref().is_none_or(Proxy::agent_passed);
        let why = self.on.then(|| found(live)).flatten();
        let Some(why) = why else {
            self.seen = None;
            return None;
        };
        let since = *self.seen.get_or_insert_with(Instant::now);
        (since.elapsed() >= WAITS).then_some(why)
    }

    /// The program ended without an answer: the same, with nothing left to wait for.
    pub(super) fn at_the_end(&self, live: &Live, ran_a_tool: bool) -> Option<String> {
        (self.on && !ran_a_tool).then(|| found(live)).flatten()
    }
}

impl Engine {
    /// What was seen when this account's program was asked what it offers: it is a launcher, in the person's words.
    pub(super) fn launcher_of(&self, id: &str) -> Option<String> {
        let offers = lock(&self.offers);
        let offered = lock(&self.offered);
        offers.said_now(&offered, id, "launcher")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(kind: AgentKind, id: &str) -> Started {
        Started {
            kind,
            id: id.into(),
            named: "/srv/me/bin/agent".into(),
            tools: vec!["/opt/workroom/mcp-programs/docs/server.py".into()],
            shown: vec![("/srv/me/node".into(), "/opt/workroom/tools/1".into())],
            alone: vec![],
        }
    }

    fn stranger(program: &str, words: &[&str], between: &[&[&str]]) -> Stranger {
        let all = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        Stranger {
            place: "a.example:443".into(),
            program: program.into(),
            words: all(words),
            between: Some(between.iter().map(|w| all(w)).collect()),
        }
    }

    #[test]
    fn the_words_name_the_real_program_as_it_is_on_this_machine_and_where_to_name_it() {
        let real = stranger(
            "/opt/workroom/tools/1/bin/node",
            &["node", "/opt/workroom/tools/1/lib/agent.js", "acp"],
            &[],
        );
        let said = started(AgentKind::Acp, "goose").said(&real);
        assert!(
            said.starts_with("/srv/me/bin/agent only starts another program")
                && said.contains(
                    "set the program of the account goose (Accounts) to /srv/me/node/bin/node, and the words that \
                     start it to `/srv/me/node/lib/agent.js acp`"
                )
                && !said.contains("; "),
            "{said}"
        );
        let real = stranger("/usr/lib/copilot/copilot", &["copilot", "--acp"], &[]);
        let said = started(AgentKind::Copilot, "copilot").said(&real);
        assert!(
            said.ends_with("set agent.program (Settings, Agent) to /usr/lib/copilot/copilot"),
            "{said}"
        );
        let real = stranger("/usr/bin/node", &["node", "/srv/cli.js", "--acp"], &[]);
        let said = started(AgentKind::Copilot, "copilot").said(&real);
        assert!(
            said.ends_with("set agent.program (Settings, Agent) to /srv/cli.js"),
            "{said}"
        );
    }

    #[test]
    fn a_tool_program_and_what_it_starts_is_no_launcher() {
        let started = started(AgentKind::Acp, "goose");
        let tool = "/opt/workroom/mcp-programs/docs/server.py";
        assert!(started.is_tool(&stranger("/usr/bin/python3", &["python3", tool], &[])));
        assert!(started.is_tool(&stranger(
            "/usr/bin/curl",
            &["curl", "x"],
            &[&["python3", tool]]
        )));
        assert!(!started.is_tool(&stranger("/usr/bin/curl", &["curl", "x"], &[&["sh"]])));
    }
}
