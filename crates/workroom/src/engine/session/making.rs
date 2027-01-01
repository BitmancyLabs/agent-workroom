//! What an agent's sandbox is made of, in words, and whether the one that is there still fits; then the sandbox itself
//! with the work in it, and the session that is kept with it.
//!
//! Area: Turns.

use super::shown::Shown;
use super::*;
use jiff::tz::TimeZone;

/// What the steps of making a sandbox go by: made once ([`Engine::making`]), and only read afterwards.
pub(super) struct Making<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub task: &'a Value,
    pub access: Access,
    pub began: Began,
    pub agent: AgentEntry,
    pub shares: Vec<Value>,
    pub messages: bool,
    pub with_messages: bool,
    pub with_ask: bool,
    pub parts: Vec<part_copies::PartCopy>,
    pub browsers: bool,
    pub runs: Runs,
    pub is_open: bool,
    pub claude: bool,
    pub pi_thinks: Option<pi_thinking::PiThinks>,
    pub pi_told: Option<agent::pi::thinking::Told>,
    pub built_for: String,
    /// The time zone the agent counts in ([`zone_name`]).
    pub zone: Option<String>,
    /// The session's folder.
    pub dir: PathBuf,
    /// The folder the agent program keeps its own files in.
    pub login: PathBuf,
    /// The folder its sign-in is shown from.
    pub sign_in: PathBuf,
}

impl Making<'_> {
    pub fn tunnels(&self) -> bool {
        !self.agent.tunnel_places().is_empty()
    }

    // A way out is needed for a place on the network list, and for a local-model account's own server.
    pub fn net(&self) -> bool {
        self.tunnels() || self.agent.server.is_some() || self.messages
    }

    // Where a place is for the agent program itself alone, the session's proxy must know which process that is.
    pub fn agent_alone(&self) -> bool {
        let open_places = self.agent.open_places();
        !self.is_open && self.agent.egress.iter().any(|p| !open_places.contains(p))
    }

    /// Hermes Agent's folder for the state of its install.
    pub fn hermes_state(&self) -> PathBuf {
        self.login.join(".hermes-install-state")
    }
}

/// The sandbox that was made, with the work in it.
pub(super) struct Made {
    pub fence: Session,
    pub scoped: bool,
    pub handed_from: String,
    pub handed: fence::copy::InReport,
    pub parts: Vec<part_copies::PartCopy>,
}

/// Why a step of the making did not go through.
pub(super) fn fail(what: &str, e: String) -> Refusal {
    no(500, format!("{what}: {e}"))
}

/// Where the computer keeps its time zones, which a sandbox shows too.
const ZONES: &str = "/usr/share/zoneinfo";

/// The name an agent's program is told `zone` by (`TZ`). None where it has no name, or `zones` has no file of that name:
/// a program would then show the name's first word and count in UTC.
fn zone_name(zone: &TimeZone, zones: &Path) -> Option<String> {
    let name = zone.iana_name()?;
    zones.join(name).is_file().then(|| name.to_string())
}

/// The first of the words: the agent, its time zone, and what the turn may do and is given.
fn first_words(
    agent: &AgentEntry,
    zone: Option<&str>,
    access: Access,
    with_messages: bool,
    with_ask: bool,
) -> String {
    let mut built_for = fence_of(agent);
    // A program has its variables from its start: another zone is a new one.
    if let Some(zone) = zone {
        built_for.push_str(&format!(" in the time zone {zone}"));
    }
    match access {
        Access::Writes => {}
        Access::Reads => built_for.push_str(" with the work read-only"),
        Access::Tries => built_for.push_str(" with the work to try things in"),
    }
    if with_messages {
        built_for.push_str(" with messages");
    }
    if with_ask {
        built_for.push_str(" with questions");
    }
    built_for
}

impl Engine {
    /// What the sandbox is made of, and in words (`built_for`).
    pub(super) fn making<'a>(
        &self,
        sid: i64,
        task: &'a Value,
        access: Access,
        began: Began,
    ) -> R<Making<'a>> {
        // The agent chosen for the task, with the project's own network list, tool folders and folders shown, when it
        // has them.
        let task_id = task["id"].as_i64().unwrap_or(0);
        let agent = self.task_agent_for(task_id, access.keeps_nothing())?;
        let shares = self.shares_shown(task_id, &agent);
        Self::test_slow_start(task);
        // Workroom's own server (`messages/`): its message tools, and `ask_user` for an agent with no question tool
        // of its own (`asking.rs`). Reached through the sandbox's proxy, so the sandbox has the proxy when it is
        // given, with no place on its list if the agent has none.
        let messages = self.workroom_server_for(task_id);
        let (with_messages, with_ask) = (self.messaging_for(task_id), self.asks_here(task_id));
        let zone = zone_name(&TimeZone::system(), Path::new(ZONES));
        let mut built_for = first_words(&agent, zone.as_deref(), access, with_messages, with_ask);
        // The program reads its list of tools and its notes as it starts: a change of what it may look up is a new
        // start.
        match self.web_for(task_id) {
            Some(web::WebTools {
                searches: Some(to), ..
            }) => {
                built_for.push_str(&format!(" with web pages and searches with {}", to.said()));
            }
            Some(_) => built_for.push_str(" with web pages"),
            None => {}
        }
        // The other projects the task changes, each in a copy of its own.
        if !self.is_side(task_id) {
            self.parts_again(task_id)?;
        }
        let parts = self.copies_of_parts(task_id)?;
        for part in &parts {
            built_for.push_str(&format!(" with {} for {}", part.here(), part.id));
        }
        // A sandbox made before the project had a check has no way to Workroom's run_check: it is made again.
        if self.check_tool_for(task_id) {
            built_for.push_str(" with the check tool");
        }
        let browsers = self.browsers_for(task_id);
        if browsers {
            built_for.push_str(" with browsers");
        }
        let runs = self.agent_runs(task_id, &agent, began)?;
        let is_open = runs == Runs::Open;
        // Asked as the turn began (`choose_agent`), and again here, where it is made: the settings may have changed since.
        if is_open && access.tries() {
            return Err(no(409, access::NEEDS_SANDBOX));
        }
        if is_open {
            built_for.push_str(" with no sandbox");
        }
        // Which levels of thinking the model takes, for Pi: the server is asked, unless it was lately. A launcher of the
        // person's is told them in a variable, which a sandbox has from its start: a change is a new one.
        let pi_thinks =
            pi_thinking::PiThinks::of(&agent, task["effort"].as_str().unwrap_or_default());
        let pi_told = pi_thinks.as_ref().and_then(|t| t.told_launcher());
        if let (Some(told), false) = (&pi_told, pi_thinks.as_ref().is_none_or(|t| t.is_pi)) {
            built_for.push_str(&format!(" with the model's thinking {told:?}"));
        }
        Ok(Making {
            sid,
            task_id,
            task,
            access,
            began,
            shares,
            messages,
            with_messages,
            with_ask,
            parts,
            browsers,
            runs,
            is_open,
            claude: agent.protocol() == Protocol::ClaudeStream,
            agent,
            pi_thinks,
            pi_told,
            built_for,
            zone,
            dir: self.home.join("sessions").join(format!("s{sid}")),
            login: self.home.join("login").join(format!("s{sid}")),
            sign_in: self.home.join("sign-in").join(format!("s{sid}")),
        })
    }

    /// The session that is there, when its sandbox is made of the same. One that is made of something else ends here.
    pub(super) fn still_fits(&self, making: &Making) -> R<Option<Arc<Live>>> {
        let (sid, task, access) = (making.sid, making.task, making.access);
        let kept = lock(&self.live).get(&sid).cloned();
        if let Some(live) = kept {
            let at = task["worktree"]
                .as_str()
                .filter(|w| !w.is_empty())
                .and_then(|w| worktree::head(Path::new(w)).ok())
                .unwrap_or_default();
            let holds = *lock(&live.handed_from) == at
                && Self::holds_parts(&live)
                && !live.remake.load(Ordering::SeqCst);
            if live.built_for == making.built_for && !access.keeps_nothing() && holds {
                return Ok(Some(live));
            }
            // The settings changed what this sandbox is made of since it was made (the program, its network, its
            // folders), or the task's branch moved to a commit its work copy does not hold (a commit by hand in the
            // worktree): it ends between turns, as a restart would end it, and the new one is made below. A turn
            // never runs here (the caller starts no turn in a session that has one), so nothing is cut off.
            let pending = self.row("sessions", sid)?["work_pending"] != "";
            self.drop_live(sid, !pending);
        }
        Ok(None)
    }

    /// Make the sandbox `start` describes, with nothing in it yet. Says whether it has a scope of systemd's.
    pub(super) fn make_empty(&self, browsers: bool, mut start: Start) -> R<(Session, bool)> {
        let scoped = std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists();
        if scoped {
            start.scope = Some(Scope {
                unit: None,
                // With a browser the agent's sandbox gets what a check with one gets.
                memory_max: sandbox_room::as_systemd(self.sandbox_memory(browsers)),
                tasks_max: sandbox_room::TASKS_MAX,
                extra_props: Vec::new(),
            });
        }
        #[cfg(test)]
        crate::engine::command_sandbox_tests::note(&start);
        let fence = Session::start(start)
            .map_err(|e| fail("the sandbox could not be made", e.to_string()))?;
        Ok((fence, scoped))
    }

    /// Make the sandbox `start` describes, and hand the work in.
    pub(super) fn make(&self, making: &Making, start: Start) -> R<Made> {
        let (sid, task) = (making.sid, making.task);
        let (mut fence, scoped) = self.make_empty(making.browsers, start)?;
        // The commit the copy is made of, read before it is made: a commit made by hand while it is made is not
        // one the agent is said to start from.
        let worktree_dir = Path::new(task["worktree"].as_str().unwrap_or(""));
        let handed_from = worktree::head(worktree_dir).unwrap_or_default();
        let handed = self.hand_in_or_clear(&mut fence, task, sid, worktree_dir)?;
        let parts = self.hand_in_parts(&mut fence, &making.dir, making.parts.clone())?;
        Ok(Made {
            fence,
            scoped,
            handed_from,
            handed,
            parts,
        })
    }

    /// The session with its sandbox, kept for this turn and the next ones.
    pub(super) fn keep(
        &self,
        making: Making,
        shown: Shown,
        open: Option<no_sandbox::Open>,
        made: Made,
        egress: Option<Proxy>,
    ) -> Arc<Live> {
        let (sid, agent) = (making.sid, &making.agent);
        let live = Arc::new(Live {
            task_id: making.task_id,
            sid,
            fence: Mutex::new(made.fence),
            open,
            ended_for: Mutex::new(None),
            ended_early: Mutex::new(None),
            messages_in: AtomicUsize::new(0),
            egress,
            started: launchers::Started::of(agent),
            pi_thinks: Mutex::new(making.pi_thinks),
            turn: Mutex::new(None),
            stop_asked: AtomicBool::new(false),
            lingered: AtomicBool::new(false),
            plan_approved: AtomicBool::new(false),
            steerable: Mutex::new(None),
            steering: Mutex::new(acp_steer::Steering::default()),
            sign_in: shown.sign_in,
            built_for: making.built_for,
            shares: making.shares,
            given: agent.mcp.iter().map(|m| m.server.clone()).collect(),
            services: services::OfSession::default(),
            handed_from: Mutex::new(made.handed_from),
            parts: Mutex::new(made.parts),
            remake: AtomicBool::new(false),
            warm: Mutex::new(None),
            set_up: AtomicBool::new(false),
            may_park: AtomicI64::new(0),
            park: AtomicI64::new(0),
            refused: Mutex::new(Vec::new()),
        });
        lock(&self.live).insert(sid, live.clone());
        live
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_told_a_zone_that_has_a_name_and_a_file() {
        let zones = std::env::temp_dir().join(format!("wr-zones-{}", std::process::id()));
        std::fs::create_dir_all(zones.join("Europe")).unwrap();
        std::fs::write(zones.join("Europe/Berlin"), "").unwrap();
        let name = |zone: &TimeZone| zone_name(zone, &zones);
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        assert_eq!(name(&berlin).as_deref(), Some("Europe/Berlin"));
        let rule = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(name(&rule), None);
        assert_eq!(name(&TimeZone::unknown()), None);
        let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
        assert_eq!(name(&tokyo), None, "the folder has no such file");
        let _ = std::fs::remove_dir_all(&zones);
    }

    #[test]
    fn another_time_zone_is_another_sandbox() {
        let agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![],
            commands_egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: agent::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
            pi: None,
        };
        let words = |zone| first_words(&agent, zone, Access::Writes, false, false);
        assert_eq!(words(Some("Asia/Tokyo")), words(Some("Asia/Tokyo")));
        assert_ne!(words(Some("Asia/Tokyo")), words(Some("Europe/Berlin")));
        assert_ne!(words(Some("Asia/Tokyo")), words(None));
    }
}
