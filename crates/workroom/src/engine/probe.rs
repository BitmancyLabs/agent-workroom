//! What an agent offers before any task has run it: its models, thinking levels, modes and commands, so that the
//! reply box's menus are full from the start.
//!
//! When Workroom starts, each agent of its settings (every project's own, each one a task may choose, and the one for the
//! rest) is asked once, with no prompt: Claude Code answers its `initialize` control request, an ACP agent its `initialize` and
//! `session/new`. No model is called, so nothing is charged. The program is started without its sign-in, in a new
//! empty folder of the system's temporary folder, with an empty home folder, both removed afterwards; it ends when
//! Workroom does. It gets only the variables a turn gives it besides `PATH` and `HOME`: it sees no project and no
//! sign-in, so there is nothing it could spend or read. An ACP agent that wants a sign-in before it opens a
//! conversation (Antigravity and Copilot do) says only what `initialize` says, and its menus fill at its first turn.
//! Hermes Agent is asked only `initialize`: its `session/new` starts a background service of its own and looks for
//! models on the network, which this ask, outside the sandbox, is not for. A task's own report, from its turns, comes before this one.

use super::*;
use std::io::BufReader;
use std::os::unix::fs::DirBuilderExt;
use std::process::{Child, ChildStdout};
use std::sync::mpsc;
use std::time::Instant;

/// How long one agent is given to answer, counted from when it has taken its first message.
const PROBE_TIME: Duration = Duration::from_secs(30);
/// Once an ACP agent has opened its conversation, its list of commands may follow in a moment.
const COMMANDS_TIME: Duration = Duration::from_millis(1500);
/// A line longer than this is not read, nor is anything after it.
const MAX_PROBE_LINE: usize = 4 << 20;
/// The number of the next scratch folder of this run: asks at once, and asks of later changes, never share one.
static PROBE_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The id of the one request Claude Code is asked.
const CLAUDE_REQUEST: &str = "workroom-probe";
/// The ids of the two requests an ACP agent is asked. The first is set by [`Engine::acp_first`].
const ACP_INITIALIZE: i64 = 1;
const ACP_NEW_SESSION: i64 = 2;

/// Ask one agent what it offers, in three steps: make its folders at `scratch`, start its program there, and hold the
/// short conversation of its protocol.
///
/// However this ends, the program is ended first and its folders are removed after (the reverse of the order they
/// were made in, by their `Drop`). An error says why nothing is known of the agent: a step before the conversation
/// failed, or the agent refused, ended or said too little within `answer_time` ([`ask_claude`], [`ask_acp`]).
fn probe(
    agent: &AgentEntry,
    scratch: &Path,
    acp_initialize: &Value,
    answer_time: Duration,
) -> Result<Value, String> {
    let scratch = Scratch::make(scratch)?;
    let mut program = RunningAgent::start(agent, agent_command(agent, &scratch)?)?;
    let mut offer = match agent.protocol() {
        Protocol::ClaudeStream => ask_claude(&mut program, answer_time),
        Protocol::Acp => {
            let opens_session = agent.kind.probe_opens_session();
            let session_folder = opens_session.then_some(scratch.work.as_path());
            ask_acp(&mut program, acp_initialize, session_folder, answer_time)
        }
    }?;
    // Only a launcher of the real program: said now, before a turn runs on it (`launchers.rs`). It matters where a
    // place of the network is for the agent program itself alone.
    if !agent.told_network().alone.is_empty() {
        if let Some(real) = proxy::launched_by(program.child.id()) {
            offer["launcher"] = json!(super::launchers::Started::of(agent).said(&real));
        }
    }
    Ok(offer)
}

/// The new, empty folders one program is started in, removed when this is dropped.
struct Scratch {
    root: PathBuf,
    /// Its home folder.
    home: PathBuf,
    /// The folder it works in.
    work: PathBuf,
}

impl Scratch {
    /// Make the folders new at `root`; what was there before is removed.
    fn make(root: &Path) -> Result<Scratch, String> {
        let _ = std::fs::remove_dir_all(root);
        // Made new, by this process, for its owner alone: a folder someone else made there is not used.
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(root)
            .map_err(|e| format!("could not make {}: {e}", root.display()))?;
        // From here on the root is this process's own, and is removed also when a folder in it cannot be made.
        let scratch = Scratch {
            root: root.to_path_buf(),
            home: root.join("home"),
            work: root.join("work"),
        };
        make_dir(&scratch.home)?;
        make_dir(&scratch.work)?;
        Ok(scratch)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn make_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir(dir).map_err(|e| format!("could not make {}: {e}", dir.display()))
}

/// How the agent's program is started: as a turn starts it, but in the scratch folders and with no sign-in.
fn agent_command(agent: &AgentEntry, scratch: &Scratch) -> Result<Command, String> {
    let acp = agent.protocol() == Protocol::Acp;
    let mut cmd = Command::new(agent.run_program());
    if acp {
        cmd.args(&agent.args);
    } else {
        // Settings from nowhere but the (empty) user folder, and no MCP servers: as a turn starts it.
        cmd.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--setting-sources",
            "user",
            "--strict-mcp-config",
        ]);
    }
    // Pi's runtime first, as in a turn: its launcher names it with `#!/usr/bin/env`.
    let mut path: Vec<PathBuf> = agent.pi.iter().map(|p| p.runtime_dir()).collect();
    path.extend(agent.tools.iter().map(|t| t.join("bin")));
    path.extend(agent.tools.iter().cloned());
    path.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    let path = std::env::join_paths(path).map_err(|e| e.to_string())?;
    cmd.env_clear()
        .env("PATH", path)
        .env("HOME", &scratch.home)
        .env("LANG", "C.UTF-8")
        .envs(agent.kind.env().iter().copied())
        .current_dir(&scratch.work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    if !acp {
        cmd.env("CLAUDE_CONFIG_DIR", scratch.home.join(".claude"));
    }
    if let (AgentKind::Model, Some(server)) = (agent.kind, &agent.server) {
        // As in a turn, but with an address nothing answers at: only `initialize` and `session/new` are asked, and
        // neither reaches the server.
        cmd.envs(chat_agent::env_for(server, "http://127.0.0.1:9"));
    }
    if let Some(install) = &agent.pi {
        // As in a turn: the launcher the adapter would start. Only `initialize` is asked, which starts no launcher.
        cmd.envs(install.env(false));
    }
    if agent.hermes.is_some() {
        // As in a turn: its own folder, and a folder for its install's state, so it repairs and builds nothing.
        let state = scratch.root.join("state");
        make_dir(&state)?;
        cmd.env("HERMES_HOME", scratch.home.join(".hermes"))
            .env("HERMES_INSTALL_STATE_DIR", state);
    }
    // SAFETY: the closure runs in the child between fork and exec and makes one system call (prctl), which is
    // async-signal-safe; it touches no memory of the parent's. The program ends when Workroom does.
    #[allow(unsafe_code)]
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
            Ok(())
        });
    }
    Ok(cmd)
}

/// What came of waiting for the program's next message.
enum Heard {
    Message(Value),
    /// The time given ran out first.
    TimeUp,
    /// Nothing more will be read: its output ended, or it wrote a line longer than [`MAX_PROBE_LINE`].
    Ended,
}

/// An agent's program that was started to be asked. When this is dropped, the program is ended with all it started.
struct RunningAgent {
    child: Child,
    /// Its input, open until it is ended.
    stdin: Option<ChildStdin>,
    /// The lines of its output, from the thread that reads them.
    lines: mpsc::Receiver<String>,
}

impl RunningAgent {
    /// Start the program. It is started on the thread that asks it, never on a helper thread: the signal that ends
    /// it with Workroom ([`agent_command`]) is sent as soon as the thread that started it ends.
    fn start(agent: &AgentEntry, mut command: Command) -> Result<RunningAgent, String> {
        let mut child = command
            .spawn()
            .map_err(|e| format!("{} could not be started: {e}", agent.program.display()))?;
        let stdin = child.stdin.take().ok_or("no input")?;
        let stdout = child.stdout.take().ok_or("no output")?;
        Ok(RunningAgent {
            child,
            stdin: Some(stdin),
            lines: read_lines(stdout),
        })
    }

    fn send(&mut self, message: &Value) -> std::io::Result<()> {
        let stdin = self.stdin.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        writeln!(stdin, "{message}")?;
        stdin.flush()
    }

    /// Send the message that begins the conversation, without which there is none.
    fn send_first(&mut self, message: &Value) -> Result<(), String> {
        self.send(message)
            .map_err(|e| format!("it did not take its first message: {e}"))
    }

    /// Wait for the program's next message, at most until `until`. A line that is not JSON is passed over.
    fn next_message(&self, until: Instant) -> Heard {
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    if let Ok(message) = serde_json::from_str(line.trim()) {
                        return Heard::Message(message);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Heard::Ended,
            }
        }
        Heard::TimeUp
    }
}

impl Drop for RunningAgent {
    fn drop(&mut self) {
        drop(self.stdin.take());
        // Its own process group: whatever it started ends with it. It is waited for only after that.
        kill_group(&self.child);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read a program's output line by line on a thread of its own, which ends with the output, at a line that is too
/// long, or when nobody takes the lines any more. It is not waited for.
fn read_lines(stdout: ChildStdout) -> mpsc::Receiver<String> {
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        while let Line::Read = read_line(&mut reader, &mut buf, MAX_PROBE_LINE) {
            let line = String::from_utf8_lossy(&buf).into_owned();
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    lines
}

fn no_answer_in_time() -> String {
    "it did not answer in time".into()
}

fn ended_without_answering() -> String {
    "it ended without answering".into()
}

/// Claude Code's conversation: one `initialize` control request, whose answer says all it offers. Anything but that
/// answer within `answer_time` is an error.
fn ask_claude(program: &mut RunningAgent, answer_time: Duration) -> Result<Value, String> {
    program.send_first(
        &json!({"type": "control_request", "request_id": CLAUDE_REQUEST, "request": {"subtype": "initialize"}}),
    )?;
    let deadline = Instant::now() + answer_time;
    loop {
        let message = match program.next_message(deadline) {
            Heard::Message(message) => message,
            Heard::TimeUp => return Err(no_answer_in_time()),
            Heard::Ended => return Err(ended_without_answering()),
        };
        let answer = &message["response"];
        if message["type"] != "control_response" || answer["request_id"] != CLAUDE_REQUEST {
            continue;
        }
        if answer["subtype"] != "success" {
            let reason = answer["error"].as_str().unwrap_or("no reason given");
            return Err(format!("it refused: {}", clip(reason, 300)));
        }
        return Ok(offers::claude_offer(&answer["response"]));
    }
}

/// An ACP agent's conversation: `initialize`, then `session/new` in `session_folder` (none: it is not asked that),
/// then a moment for the updates that may follow.
///
/// Once a conversation is open, running out of time and the program's end are both a good end. Before that:
/// - out of time: an error, also when `initialize` was answered;
/// - the program ended: what `initialize` said, or an error when it said nothing;
/// - `initialize` refused: an error;
/// - `session/new` refused: what `initialize` said, and why it was refused (`why`);
/// - `session/new` could not be sent: what `initialize` said.
fn ask_acp(
    program: &mut RunningAgent,
    initialize: &Value,
    session_folder: Option<&Path>,
    answer_time: Duration,
) -> Result<Value, String> {
    program.send_first(initialize)?;
    let deadline = Instant::now() + answer_time;
    let mut offer = json!({});
    let mut initialized = false;
    // Set once a conversation is open: until when more updates are waited for, and never past the deadline.
    let mut updates_until: Option<Instant> = None;
    loop {
        let until = updates_until.map_or(deadline, |t| t.min(deadline));
        let message = match program.next_message(until) {
            Heard::Message(message) => message,
            Heard::TimeUp if updates_until.is_some() => return Ok(offer),
            Heard::TimeUp => return Err(no_answer_in_time()),
            Heard::Ended if updates_until.is_some() || initialized => return Ok(offer),
            Heard::Ended => return Err(ended_without_answering()),
        };
        if message["method"] == "session/update" {
            take_acp_update(&mut offer, &message["params"]["update"]);
            continue;
        }
        if message["method"].is_string() && message["id"].is_number() {
            // A request of the agent's: none is answered yes here.
            let _ = program.send(
                &json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": acp::NO_SUCH_METHOD, "message": "not now"}}),
            );
            continue;
        }
        let (result, error) = (&message["result"], message.get("error"));
        match message["id"].as_i64() {
            Some(ACP_INITIALIZE) => {
                if let Some(error) = error {
                    let reason = clip(&error.to_string(), 300);
                    return Err(format!("it refused to start: {reason}"));
                }
                initialized = true;
                offer["protocol"] = json!("acp");
                offer["images"] = json!(acp::takes_images(result));
                let Some(folder) = session_folder else {
                    return Ok(offer);
                };
                let new_session = json!({"jsonrpc": "2.0", "id": ACP_NEW_SESSION, "method": "session/new",
                    "params": {"cwd": folder.to_string_lossy(), "mcpServers": []}});
                if program.send(&new_session).is_err() {
                    return Ok(offer);
                }
            }
            Some(ACP_NEW_SESSION) => {
                if let Some(error) = error {
                    // Most likely: no sign-in. What `initialize` said is kept; the rest comes at the first turn.
                    let reason = error["message"].as_str().unwrap_or("refused");
                    offer["why"] = json!(clip(reason, 200));
                    return Ok(offer);
                }
                put_over(&mut offer, &offers::acp_offer(result));
                updates_until = Some(Instant::now() + COMMANDS_TIME);
            }
            _ => {}
        }
    }
}

/// What a `session/update` says of the agent's offer: its commands, or the mode it is in. Any other says nothing of it.
fn take_acp_update(offer: &mut Value, update: &Value) {
    match update["sessionUpdate"].as_str() {
        Some("available_commands_update") => offer["commands"] = acp::commands_offered(update),
        Some("current_mode_update") => offer["mode_now"] = update["currentModeId"].clone(),
        _ => {}
    }
}

/// Put every part of the object `newer` over the same part of the object `offer`, null parts too; its other parts stay.
fn put_over(offer: &mut Value, newer: &Value) {
    if let (Some(offer), Some(newer)) = (offer.as_object_mut(), newer.as_object()) {
        for (key, part) in newer {
            offer.insert(key.clone(), part.clone());
        }
    }
}

/// Scratch folders of an earlier Workroom that was ended while it asked: a folder of this user's, named for a
/// process that is gone.
fn drop_stale_scratch() {
    use std::os::unix::fs::MetadataExt;
    let me = rustix::process::getuid().as_raw();
    for entry in std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name
            .strip_prefix("workroom-probe-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.is_dir()
            && meta.uid() == me
            && pid != std::process::id()
            && !Path::new(&format!("/proc/{pid}")).exists()
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The parts of a turn's report that say what the agent offers to every task of it, not only to the one that ran.
/// `effort_why` says why there is no thinking level to choose, where that is known (`pi_thinking.rs`).
const OFFER_KEYS: [&str; 6] = [
    "protocol",
    "models",
    "efforts",
    "effort_why",
    "images",
    "commands",
];

/// What an agent offers, after a turn's agent said `offer`: each part it said (present, and not null) replaces what was
/// known before, and every part it did not say is kept, since an ACP agent says them in pieces (its commands in an
/// update of their own). Once it says what only an open conversation says (its models, thinking levels or commands),
/// the reason Workroom's ask at start could not open one (no sign-in then) is stale, and is dropped.
fn merged_offer(old: Option<&Value>, offer: &Value) -> Value {
    let mut next = old
        .filter(|o| o.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let said = |key: &str| offer.get(key).filter(|v| !v.is_null());
    for key in OFFER_KEYS {
        if let Some(v) = said(key) {
            next[key] = v.clone();
        }
    }
    if ["models", "efforts", "commands"]
        .iter()
        .any(|k| said(k).is_some())
    {
        if let Some(o) = next.as_object_mut() {
            o.remove("why");
        }
    }
    next
}

/// Which program an offer is of: the agent's id, its program as named (a program that updates itself keeps this name
/// while its real path changes), and the words it is started with, as JSON. An agent whose program or words change is
/// another key, so what the old program offered is never shown for the new one.
pub(super) type OfferKey = (String, String, String);

pub(super) fn offer_key(agent: &AgentEntry) -> OfferKey {
    (
        agent.id.clone(),
        agent.program_named.to_string_lossy().into_owned(),
        serde_json::to_string(&agent.args).unwrap_or_default(),
    )
}

/// What each agent offers, read once from the `agent_offers` table at start and written through to it, so that a
/// request for the page's state reads no task row and parses no JSON. A lock of its own, never held while the table is
/// written: the page's state is answered also while the database is slow to take a change.
pub(super) type Offered = HashMap<OfferKey, Value>;

/// Held by whoever changes what an agent offers, until it stands in the table too.
#[derive(Default)]
pub(crate) struct Offers {
    /// The agents asked at this run of Workroom: one is asked once, not at every change of the settings.
    asked: HashSet<OfferKey>,
}

impl Offers {
    /// What the agent `id` said under `part` when it was asked at this run of Workroom, as its program is now.
    pub(super) fn said_now(&self, offered: &Offered, id: &str, part: &str) -> Option<String> {
        offered
            .iter()
            .filter(|(key, _)| key.0 == id && self.asked.contains(*key))
            .find_map(|(_, offer)| offer[part].as_str().map(str::to_string))
    }
}

impl Engine {
    /// What the agent of this entry offers, as last said: at a start, or by a turn.
    pub(super) fn offer_of(&self, agent: &AgentEntry) -> Option<Value> {
        lock(&self.offered).get(&offer_key(agent)).cloned()
    }

    /// Keep what an agent offers, in memory and in the table. Under the writers' lock, so of two the newer stays.
    fn keep_offer(&self, _writing: &mut Offers, key: OfferKey, report: Value) {
        let text = report.to_string();
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO agent_offers (agent, program, args, report, ts) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT (agent, program, args) DO UPDATE SET report = ?4, ts = ?5",
                params![key.0, key.1, key.2, text, now()],
            )
        });
        lock(&self.offered).insert(key, report);
    }

    /// Forget what the agent `id` offered, of every program: an account that became another program, or is gone.
    pub(super) fn forget_offers(&self, id: &str) {
        let mut offers = lock(&self.offers);
        lock(&self.offered).retain(|k, _| k.0 != id);
        offers.asked.retain(|k| k.0 != id);
        let _ = self.db(|c| db::exec(c, "DELETE FROM agent_offers WHERE agent = ?1", params![id]));
    }

    /// Read the table once, at start. An agent of the settings that has no row at all, of any program (a database
    /// from before the table), takes the agent-wide parts of the newest report of a task it ran, as the menus did.
    pub(super) fn load_offers(&self) {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT agent, program, args, report FROM agent_offers",
                    [],
                )
            })
            .unwrap_or_default();
        let mut offers = lock(&self.offers);
        for r in rows {
            let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
            if let Ok(v) = serde_json::from_str::<Value>(&text("report")) {
                lock(&self.offered).insert((text("agent"), text("program"), text("args")), v);
            }
        }
        let now = self.agents();
        for agent in std::iter::once(&now.every)
            .chain(now.projects.values())
            .chain(now.choices.values())
        {
            if lock(&self.offered).keys().any(|k| k.0 == agent.id) {
                continue;
            }
            let old = self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT agent_report FROM seen_tasks WHERE agent_report != '' \
                         AND json_extract(agent_report, '$.agent') = ?1 ORDER BY id DESC LIMIT 1",
                        params![agent.id],
                    )
                })
                .ok()
                .flatten()
                .and_then(|r| serde_json::from_str::<Value>(r["agent_report"].as_str()?).ok());
            if let Some(old) = old {
                let mut next = merged_offer(None, &old);
                offers::pin_models(&mut next, agent);
                next["agent"] = json!(agent.id);
                self.keep_offer(&mut offers, offer_key(agent), next);
            }
        }
    }

    /// What a turn's agent said it offers replaces what it said before, for the tasks that have not run: the parts it
    /// said, over the parts known before ([`merged_offer`]).
    pub(super) fn refresh_offer(&self, task_id: i64, offer: &Value) {
        let entry = self
            .agent_of_task(task_id)
            .unwrap_or_else(|_| self.agents().every.clone());
        let key = offer_key(&entry);
        let mut offers = lock(&self.offers);
        let before = lock(&self.offered).get(&key).cloned();
        let mut next = merged_offer(before.as_ref(), offer);
        offers::pin_models(&mut next, &entry);
        next["agent"] = json!(entry.id);
        next["probed"] = json!(true);
        if before.as_ref() != Some(&next) {
            self.keep_offer(&mut offers, key, next.clone());
            drop(offers);
            self.emit(
                0,
                0,
                "agent_offer",
                json!({"agent": entry.id, "report": next}),
            );
        }
    }

    /// Ask every agent of the settings what it offers, all at once, in the background. Each answer is kept,
    /// over what was known of the same program before, and the page is told.
    pub(crate) fn probe_agents(self: &Arc<Self>) {
        let now = self.agents();
        let mut agents: Vec<AgentEntry> = vec![];
        // The one for the rest, every project's own agent, and each agent a task may choose instead (`agent.kinds`):
        // each program once, and none asked already at this run.
        {
            let mut offers = lock(&self.offers);
            for a in std::iter::once(&now.every)
                .chain(now.projects.values())
                .chain(now.choices.values())
            {
                // No program to ask: a machine with no agent program yet.
                if !a.program_found() {
                    continue;
                }
                if offers.asked.insert(offer_key(a)) {
                    agents.push(a.clone());
                }
            }
        }
        if agents.is_empty() {
            return;
        }
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("workroom-probe".into())
            .spawn(move || {
                drop_stale_scratch();
                let first = me.acp_first();
                // All at once, each in a scratch folder of its own: the menus wait for the slowest agent, not for the
                // sum of them (#258). Each folder's name is new to this run, so two asks never share one.
                std::thread::scope(|scope| {
                    for agent in &agents {
                        let n = PROBE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        // Not under Workroom's home: nothing of a task or of the record is near it.
                        let scratch = std::env::temp_dir()
                            .join(format!("workroom-probe-{}-{n}", std::process::id()));
                        let (me, first) = (&me, &first);
                        let _ = std::thread::Builder::new()
                            .name("workroom-probe-one".into())
                            .spawn_scoped(scope, move || me.probe_one(agent, &scratch, first));
                    }
                });
            });
    }

    /// Ask one agent, and keep its answer over what was known of the same program.
    fn probe_one(&self, agent: &AgentEntry, scratch: &Path, first: &Value) {
        match probe(agent, scratch, first, PROBE_TIME) {
            Ok(mut report) => {
                // A model server is asked whether its model reads pictures, here, before any lock is held.
                if let Some(server) = agent.server.as_ref() {
                    offers::server_vision(server);
                }
                // Pi is not asked for its levels here: they are the ones its model list will name.
                if let Some(thinks) = pi_thinking::PiThinks::of(agent, "") {
                    thinks.before_a_turn(&mut report);
                }
                // Asked with no server, the program lists its own models: an account that fixes its model offers
                // that one.
                offers::pin_models(&mut report, agent);
                let key = offer_key(agent);
                let mut offers = lock(&self.offers);
                // What the program said now wins; what it could not say without a sign-in (its models, once a turn
                // said them) is kept.
                let mut next = lock(&self.offered)
                    .get(&key)
                    .filter(|o| o.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                for only_now in ["why", "launcher"] {
                    if let (Some(known), None) = (next.as_object_mut(), report.get(only_now)) {
                        known.remove(only_now);
                    }
                }
                put_over(&mut next, &report);
                next["agent"] = json!(agent.id);
                next["probed"] = json!(true);
                self.keep_offer(&mut offers, key, next.clone());
                drop(offers);
                self.emit(
                    0,
                    0,
                    "agent_offer",
                    json!({"agent": agent.id, "report": next}),
                );
            }
            Err(why) => {
                eprintln!(
                    "workroom: could not ask the agent {} what it offers: {why}",
                    agent.id
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_an_offer_keeps_the_rest() {
        let had = json!({"protocol": "acp", "images": true, "agent": "a", "probed": true,
            "models": [{"value": "fast"}], "efforts": [{"value": "low"}], "commands": [{"name": "old"}]});
        // An update of the commands alone: the models and thinking levels stay.
        let next = merged_offer(Some(&had), &json!({"commands": [{"name": "new"}]}));
        assert_eq!(next["models"], json!([{"value": "fast"}]));
        assert_eq!(next["efforts"], json!([{"value": "low"}]));
        assert_eq!(next["commands"], json!([{"name": "new"}]));
        assert_eq!(next["images"], true);
        // A part said as null is not said.
        let next = merged_offer(Some(&had), &json!({"models": null, "protocol": "acp"}));
        assert_eq!(next["models"], json!([{"value": "fast"}]));
    }

    #[test]
    fn an_offer_takes_new_models_and_thinking_levels() {
        let had = json!({"protocol": "acp", "models": [{"value": "fast"}]});
        let next = merged_offer(
            Some(&had),
            &json!({"models": [{"value": "smart"}], "efforts": [{"value": "high"}], "model_now": "smart"}),
        );
        assert_eq!(next["models"], json!([{"value": "smart"}]));
        assert_eq!(next["efforts"], json!([{"value": "high"}]));
        // What one conversation is set to is the task's, not the agent's.
        assert!(next.get("model_now").is_none());
        // Nothing known before: what was said.
        let first = merged_offer(None, &json!({"protocol": "claude", "images": true}));
        assert_eq!(first, json!({"protocol": "claude", "images": true}));
    }

    #[test]
    fn why_the_ask_at_start_stopped_goes_once_a_conversation_opened() {
        let had = json!({"protocol": "acp", "images": true, "why": "Authentication required"});
        // What `initialize` says is said before a conversation opens: the reason stays.
        let next = merged_offer(Some(&had), &json!({"protocol": "acp", "images": true}));
        assert_eq!(next["why"], "Authentication required");
        let next = merged_offer(Some(&had), &json!({"models": [{"value": "fast"}]}));
        assert!(next.get("why").is_none(), "{next}");
        let next = merged_offer(Some(&had), &json!({"commands": []}));
        assert!(next.get("why").is_none(), "{next}");
    }

    /// Time enough for a stand-in program on a busy machine, in the tests that do not wait for it to run out.
    const PLENTY: Duration = Duration::from_secs(30);
    /// A line of a stand-in's script that says it takes pictures, in answer to `initialize`.
    const SAYS_INITIALIZE: &str = r#"read -r line; echo '{"id":1,"result":{"agentCapabilities":{"promptCapabilities":{"image":true}}}}'; "#;

    fn entry(kind: AgentKind, program: &Path, args: &[&str]) -> AgentEntry {
        AgentEntry {
            id: "stand-in".into(),
            kind,
            args: args.iter().map(|a| a.to_string()).collect(),
            program: program.into(),
            program_named: program.into(),
            login_file: None,
            egress: vec![],
            commands_egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Default::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
            pi: None,
        }
    }

    /// An ACP agent that is this shell script.
    fn acp_agent(script: &str) -> AgentEntry {
        entry(AgentKind::Acp, Path::new("/bin/sh"), &["-c", script])
    }

    fn scratch_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("wr-probe-test-{name}-{}", std::process::id()))
    }

    /// Ask the agent, and see that nothing is left of the folder it was started in, however the ask ended.
    fn ask(name: &str, agent: &AgentEntry, answer_time: Duration) -> Result<Value, String> {
        let scratch = scratch_path(name);
        let first = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        let answer = probe(agent, &scratch, &first, answer_time);
        assert!(!scratch.exists(), "{} was left", scratch.display());
        answer
    }

    /// Ask an agent that is Claude Code by its kind, and this shell script by its program.
    fn ask_claude_script(name: &str, script: &str) -> Result<Value, String> {
        let program = scratch_path(&format!("{name}-program"));
        // Written by another process: a file this one has open for writing could be held open by a program that
        // another test starts just then, and could not be run.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod 700 "$0""#,
            ])
            .arg(&program)
            .arg(script)
            .status()
            .unwrap();
        assert!(written.success());
        let answer = ask(name, &entry(AgentKind::Claude, &program, &[]), PLENTY);
        std::fs::remove_file(&program).unwrap();
        answer
    }

    /// Wait until the process has ended (one that nobody has waited for yet has ended too).
    fn assert_ends(pid: &str) {
        let runs = || {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| !stat.rsplit(") ").next().unwrap().starts_with('Z'))
        };
        let until = Instant::now() + Duration::from_secs(10);
        while runs() {
            assert!(Instant::now() < until, "process {pid} still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn claude_code_is_asked_with_empty_folders_and_other_lines_are_passed_over() {
        let offer = ask_claude_script(
            "claude",
            r#"read -r line
echo 'not JSON'
echo '{"type":"control_response","response":{"request_id":"another","subtype":"error"}}'
case "$line" in *workroom-probe*initialize*|*initialize*workroom-probe*) asked=yes;; esac
echo '{"type":"control_response","response":{"request_id":"workroom-probe","subtype":"success","response":{"models":[{"value":"'"$*"'","displayName":"'"$HOME $CLAUDE_CONFIG_DIR $PWD"'","description":"'"$asked"'"}]}}}'
sleep 60"#,
        )
        .unwrap();
        let (model, scratch) = (&offer["models"][0], scratch_path("claude"));
        let scratch = scratch.display();
        assert_eq!(offer["protocol"], "claude");
        assert_eq!(model["description"], "yes");
        assert_eq!(
            model["value"],
            "-p --input-format stream-json --output-format stream-json --verbose --setting-sources user \
             --strict-mcp-config"
        );
        assert_eq!(
            model["name"],
            json!(format!(
                "{scratch}/home {scratch}/home/.claude {scratch}/work"
            ))
        );
    }

    #[test]
    fn claude_code_that_refuses_is_an_error_with_its_reason() {
        let refuse = |error: &str| {
            format!(
                r#"read -r line; echo '{{"type":"control_response","response":{{"request_id":"workroom-probe","subtype":"error"{error}}}}}'; sleep 60"#
            )
        };
        assert_eq!(
            ask_claude_script("claude-why", &refuse(r#","error":"too old""#)),
            Err("it refused: too old".into())
        );
        assert_eq!(
            ask_claude_script("claude-no-why", &refuse("")),
            Err("it refused: no reason given".into())
        );
    }

    #[test]
    fn an_acp_agent_says_its_offer_in_pieces_and_its_requests_are_refused() {
        let script = SAYS_INITIALIZE.to_string()
            + r#"read -r new
echo '{"id":7,"method":"fs/read_text_file"}'
read -r refusal
case "$new $refusal" in *session/new*-32601*) name=heard;; esac
echo '{"method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"early"}}}'
echo '{"id":2,"result":{"modes":{"currentModeId":"ask","availableModes":[{"id":"ask","name":"Ask"}]}}}'
echo '{"method":"session/update","params":{"update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"'$name'"}]}}}'
sleep 60"#;
        let asked = Instant::now();
        let offer = ask("acp", &acp_agent(&script), PLENTY).unwrap();
        // The commands came after the conversation opened: they were waited for, and not until the program ended.
        assert!(asked.elapsed() >= COMMANDS_TIME && asked.elapsed() < PLENTY);
        assert_eq!(offer["protocol"], "acp");
        assert_eq!(offer["images"], true);
        assert_eq!(offer["modes"][0]["value"], "ask");
        assert_eq!(offer["mode_now"], "ask");
        assert_eq!(offer["commands"][0]["name"], "heard", "{offer}");
    }

    #[test]
    fn an_acp_agent_that_opens_no_conversation_keeps_what_initialize_said() {
        let said = json!({"protocol": "acp", "images": true});
        // It wants a sign-in first.
        let refuses = SAYS_INITIALIZE.to_string()
            + r#"read -r new; echo '{"id":2,"error":{"message":"Authentication required"}}'; sleep 60"#;
        let mut with_reason = said.clone();
        with_reason["why"] = json!("Authentication required");
        assert_eq!(
            ask("acp-no-session", &acp_agent(&refuses), PLENTY),
            Ok(with_reason)
        );
        // It ends instead of answering `session/new`.
        assert_eq!(
            ask("acp-ends", &acp_agent(SAYS_INITIALIZE), PLENTY),
            Ok(said.clone())
        );
        // Its kind is asked only `initialize`: a `session/new` would be answered here, with a reason.
        let mut hermes = acp_agent(&refuses);
        hermes.kind = AgentKind::Hermes;
        assert_eq!(ask("acp-hermes", &hermes, PLENTY), Ok(said));
    }

    #[test]
    fn an_agent_that_says_nothing_of_use_is_an_error() {
        let ended = Err("it ended without answering".to_string());
        assert_eq!(
            ask("ends", &acp_agent("read -r line; echo hello"), PLENTY),
            ended
        );
        // Nothing is read after a line that is too long, so the answer behind it is not heard.
        let too_long = format!(
            "head -c {} /dev/zero | tr '\\0' x; echo; {SAYS_INITIALIZE} sleep 60",
            MAX_PROBE_LINE + 1
        );
        assert_eq!(ask("too-long", &acp_agent(&too_long), PLENTY), ended);
        let refuses = r#"read -r line; echo '{"id":1,"error":{"message":"no"}}'; sleep 60"#;
        assert_eq!(
            ask("refuses", &acp_agent(refuses), PLENTY),
            Err(r#"it refused to start: {"message":"no"}"#.into())
        );
        let missing = entry(AgentKind::Acp, Path::new("/nowhere/agent"), &[]);
        let why = ask("missing", &missing, PLENTY).unwrap_err();
        assert!(
            why.starts_with("/nowhere/agent could not be started: "),
            "{why}"
        );
    }

    /// A script that starts the real agent with its own input and output, where only the program itself may connect.
    #[test]
    fn a_launcher_is_told_from_the_program_it_starts() {
        let real = SAYS_INITIALIZE.to_string()
            + r#"read -r new; echo '{"id":2,"error":{"message":"no"}}'; read -r waits"#;
        let launcher = r#"/bin/sh -c "$0" real --acp; exit"#;
        let mut agent = entry(AgentKind::Acp, Path::new("/bin/sh"), &["-c", launcher]);
        agent.args.push(real.clone());
        agent.egress = vec![("a.example".into(), 443)];
        let said = ask("launcher", &agent, PLENTY).unwrap();
        let words = said["launcher"].as_str().unwrap_or("");
        assert!(
            words.contains("/bin/sh only starts another program")
                && words.contains("the program of the account stand-in"),
            "{said}"
        );
        // Without a place that is its own alone it does not matter, and the program itself is none.
        agent.egress.clear();
        let said = ask("launcher-no-network", &agent, PLENTY).unwrap();
        assert!(said.get("launcher").is_none(), "{said}");
        let mut itself = acp_agent(&real);
        itself.egress = vec![("a.example".into(), 443)];
        let said = ask("no-launcher", &itself, PLENTY).unwrap();
        assert!(said.get("launcher").is_none(), "{said}");
    }

    #[test]
    fn an_agent_that_takes_too_long_is_an_error_also_after_initialize() {
        let short = Duration::from_millis(500);
        let too_late = Err("it did not answer in time".to_string());
        assert_eq!(ask("silent", &acp_agent("sleep 60"), short), too_late);
        // What `initialize` said is not kept then.
        let opens_nothing = format!("{SAYS_INITIALIZE} sleep 60");
        assert_eq!(
            ask("half-silent", &acp_agent(&opens_nothing), short),
            too_late
        );
    }

    #[test]
    fn what_the_agent_started_ends_with_it() {
        let script = r#"sleep 300 & read -r line; echo '{"id":1,"error":"'$$' '$!'"}'; wait"#;
        let why = ask("group", &acp_agent(script), PLENTY).unwrap_err();
        let pids = why
            .strip_prefix("it refused to start: \"")
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{why}"));
        assert_eq!(pids.split(' ').count(), 2, "{why}");
        pids.split(' ').for_each(assert_ends);
    }

    /// Stopped halfway, Workroom ends nothing itself: the system ends the program when the thread that asked is gone.
    #[test]
    fn the_program_ends_when_the_thread_that_asked_it_does() {
        let asks = std::thread::spawn(|| {
            let agent = acp_agent("sleep 60");
            let scratch = Scratch::make(&scratch_path("halfway")).unwrap();
            let command = agent_command(&agent, &scratch).unwrap();
            let program = RunningAgent::start(&agent, command).unwrap();
            let pid = program.child.id().to_string();
            // Nothing of the ordinary end is done.
            std::mem::forget(program);
            pid
        });
        assert_ends(&asks.join().unwrap());
    }
}
