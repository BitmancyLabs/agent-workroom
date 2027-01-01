//! A project's check: one command the person sets for a project (its tests, a linter, a spell check, a build:
//! anything that ends with 0 when the work is fine). Workroom runs it itself after each turn of the author that
//! committed work, and when the person asks; a project can have it run only when asked, or once the work is finished,
//! with its quick check after each turn (`check_when`, `quick_after.rs`). It runs in a sandbox of its own, on the files of the task's commit (not
//! its worktree: see `check_copy`), with no network and no sign-in, and with the agent's tool folders, so its result is
//! Workroom's evidence and not the agent's word. Each result is tied to the commit it ran on.
//!
//! What this does not promise: that the check means anything. It is the person's command. Its copy has no git
//! metadata, as the agent's has none, so a command that runs git finds no repository. It may run for
//! [`Engine::command_time`] at most. The result changes nothing by itself: nothing is merged or refused because of it.

use super::command_memory::Ceiling;
use super::command_sandbox::{begin, cleared, CommandSandbox};
use super::how_runs::NoSandbox;
use super::letters::Letters;
use super::parts::Followed;
use super::*;
use std::cell::Cell;
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

/// Why a check that a stop of Workroom ended has no result: it runs again (`checks_after_restart`).
pub(super) const CUT_BY_A_STOP: &str = "Workroom ended while it ran";
/// What a task says when a check that Workroom's end cut begins again.
const RESTARTED_RUNS_AGAIN: &str =
    "Workroom was restarted before the check had ended: it runs again.";
/// And when it runs in the project's CI, where what the cut check pushed is still there.
const RESTARTED_READS_ON: &str =
    "Workroom was restarted before the check had ended. The check runs in the project's CI, which does not stop when \
     Workroom does: Workroom reads on what is there, and does not start the check a second time.";
/// What a task says while its check in the project's CI waits for GitHub to begin it.
pub(super) const CI_NOT_BEGUN: &str =
    "The check has not begun yet: GitHub has it, and waits there for a free machine or for an \
     earlier run to end. Workroom waits with it.";
/// And while none of its jobs runs there, whether or not some have ended.
pub(super) const CI_WAITS: &str =
    "None of the check's jobs is running on GitHub now: what is left of the check waits there, as a rule for a free \
     machine or for other runs to go first. Workroom waits with it, and does not count this as time the check runs.";
/// Why a check that a person ended has no result ([`Engine::stop_check`]).
pub(super) const STOPPED: &str = "a person stopped it";
/// The state of a check that its step stopped, as the agent it ran beside had settled where the item goes
/// (`stop_rest_on`), and why it was. It says nothing of the work: for whoever asks later, no check has run.
pub(super) const NOT_NEEDED: &str = "stopped";
const WHY_NOT_NEEDED: &str = "the step's agent had already said where the item goes";
const WHY_GIVEN_UP: &str = "the task was discarded";
/// Of one project in a check of several that was stopped before: nobody looked at its work, so the whole has not passed.
const NOT_BEGUN: &str = "the check was stopped before this began";

/// How a check ended, by its state, in words that follow "its check".
pub(super) fn ended(state: &str) -> &'static str {
    match state {
        "passed" => "passed",
        "failed" => "failed",
        "unsure" => "is not known to have passed",
        NOT_NEEDED => "was stopped before its end",
        _ => "could not run",
    }
}

/// The way to end a check that runs: the flag it looks at, and whether only its step has no need of it any more. A
/// person's stop goes before the step's.
#[derive(Clone, Default)]
pub(super) struct Stop {
    asked: Arc<AtomicBool>,
    by_person: Arc<AtomicBool>,
    given_up: Arc<AtomicBool>,
}

impl Stop {
    pub(super) fn by_a_person(&self) {
        self.by_person.store(true, Ordering::SeqCst);
        self.not_needed();
    }

    pub(super) fn not_needed(&self) {
        self.asked.store(true, Ordering::SeqCst);
    }

    /// Workroom discarded the task by itself.
    fn with_its_task(&self) {
        self.given_up.store(true, Ordering::SeqCst);
        self.not_needed();
    }

    pub(super) fn asked(&self) -> bool {
        self.asked.load(Ordering::SeqCst)
    }

    /// How a check that was stopped has ended: its state and why.
    pub(super) fn end(&self) -> (&'static str, &'static str) {
        if self.by_person.load(Ordering::SeqCst) {
            ("error", STOPPED)
        } else if self.given_up.load(Ordering::SeqCst) {
            (NOT_NEEDED, WHY_GIVEN_UP)
        } else {
            (NOT_NEEDED, WHY_NOT_NEEDED)
        }
    }
}
/// How long an agent's own run may write nothing before Workroom ends it as stuck. Nobody watches such a run, and it
/// holds a place on the machine that another waits for; on a crowded machine a run that goes on is slow, but not silent.
const SILENT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How much of the end of a check's output is kept and shown.
const MAX_CHECK_OUTPUT: usize = 32 * 1024;
/// The longest command taken.
pub(super) const MAX_COMMAND: usize = 2000;
/// The most folders a check carries in, and the longest path of one.
const MAX_CARRY: usize = 20;
const MAX_CARRY_PATH: usize = 200;
/// The most entries a new check copy is seeded with ([`Engine::seed_check_copy`]).
const MAX_SEED_ENTRIES: u64 = 1_000_000;

/// The first line of a check that ran again without the build output kept from earlier checks.
const TOO_BIG_NOTE: &str = "[Workroom] The build output kept from earlier checks had grown past what a sandbox is \
handed, so it was removed (with the project's kept build output) and this check built from the commit alone. The next \
checks keep what this one built.";

/// The name of a project's seed among the check copies. (`sP` was one that an earlier Workroom kept of any merged task:
/// removed at a start, [`Engine::drop_old_check_copies`].)
fn seed_key(project: i64) -> String {
    format!("k{project}")
}

/// What a check copy may still hold of earlier checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds {
    /// A new copy is given no seed, and the copy never becomes one. What is in one that is there stays.
    Nothing,
    /// What earlier checks of the task built, or for a new copy its project's seed.
    Earlier,
    /// What checks of this very commit built, or its project's seed: nothing of the task's other commits. So is a check
    /// that work goes in by ([`AT_FINISH`]).
    OfThisCommit,
}

/// Give `rel` below `to` (a folder this program made, empty there) the entries of `rel` below `from` as second names:
/// folders made anew, files as hard links, links as links with the same text, nothing else. No link is followed on
/// the way to `rel` or inside it. Ends after `left` entries.
fn link_tree(from: &Path, to: &Path, rel: &str, left: &mut u64) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let mut on_the_way = PathBuf::new();
    for part in Path::new(rel)
        .parent()
        .into_iter()
        .flat_map(Path::components)
    {
        on_the_way.push(part);
        if !std::fs::symlink_metadata(from.join(&on_the_way))?.is_dir() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "not a folder on the way",
            ));
        }
        let made = to.join(&on_the_way);
        match std::fs::symlink_metadata(&made) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "not a folder on the way",
                ))
            }
            Err(_) => std::fs::create_dir(&made)?,
        }
    }
    fn walk(src: &Path, dst: &Path, left: &mut u64) -> std::io::Result<()> {
        *left = left
            .checked_sub(1)
            .ok_or_else(|| Error::other("too many entries"))?;
        let meta = std::fs::symlink_metadata(src)?;
        if meta.is_dir() {
            std::fs::create_dir(dst)?;
            for entry in std::fs::read_dir(src)? {
                let name = entry?.file_name();
                walk(&src.join(&name), &dst.join(&name), left)?;
            }
        } else if meta.is_file() {
            std::fs::hard_link(src, dst)?;
        } else if meta.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)?;
        }
        Ok(())
    }
    walk(&from.join(rel), &to.join(rel), left)
}

/// When a project's check runs by itself: `turn`, after each turn of the author that moved the task's commit (the
/// default), or `asked`, only when the person asks for it (the task's Run the check). A check that takes long, or that
/// is only wanted before the work is handed on, is then run when it is wanted. Or [`AT_FINISH`].
pub(super) const CHECK_WHEN: [&str; 3] = ["turn", "asked", AT_FINISH];

/// The project's check runs when the work is finished (`finish_line.rs`), and when the person asks; its quick check runs
/// after each turn (`quick_after.rs`). Chosen for a project that has both. One whose quick check goes later keeps it:
/// nothing runs after a turn then, and its work goes in checked all the same.
pub(super) const AT_FINISH: &str = "finish";

/// A project's [`CHECK_WHEN`]: what its row says, `turn` when it says nothing, or when it says [`AT_FINISH`] and has no
/// check to run there. Never by whether it has a quick check: losing that would let work in that nothing checked.
pub(super) fn check_when(project: &Value) -> &str {
    match project["check_when"].as_str() {
        Some("asked") => "asked",
        Some(AT_FINISH) if !project["check_command"].as_str().unwrap_or("").is_empty() => AT_FINISH,
        _ => "turn",
    }
}

/// The folders a project's check carries in from the worktree, as the person wrote them (by commas or lines), each a
/// path below the project's top: no `..`, no `.git`, not absolute. Doubles go. Empty is none.
pub(super) fn carry_paths(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split([',', '\n']) {
        let p = raw.trim().trim_end_matches('/');
        if p.is_empty() {
            continue;
        }
        let parts: Vec<&str> = p.split('/').collect();
        if p.starts_with('/')
            || p.len() > MAX_CARRY_PATH
            || p.contains('\0')
            || parts
                .iter()
                .any(|c| c.is_empty() || *c == "." || *c == "..")
            || parts[0] == ".git"
        {
            return Err(format!(
                "{p}: a folder to carry in is a path below the project's top, such as node_modules or web/node_modules"
            ));
        }
        if !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    if out.len() > MAX_CARRY {
        return Err(format!("a check carries in at most {MAX_CARRY} folders"));
    }
    Ok(out)
}

/// Said after a check that ended with 127: where the sandbox finds programs, and where to look for one it does not.
const NOT_THERE: &str =
    " in the check's sandbox, which shows the system's /usr and the folders of agent.tools; \
     `workroom doctor` names tools of this machine that agents are not shown";

/// Words that programs print when they wanted the network and found none, in small letters.
const NO_NETWORK: [&str; 10] = [
    "could not resolve host",
    "temporary failure in name resolution",
    "name or service not known",
    "network is unreachable",
    "enotfound",
    "eai_again",
    "getaddrinfo",
    "failed to connect to",
    "no matching package named",
    "attempting to make an http request, but --offline",
];

/// Does `haystack` hold `needle` with no letter or digit directly before or after it?
fn has_whole_phrase(haystack: &str, needle: &str) -> bool {
    let is_word = char::is_alphanumeric;
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(needle) {
        let start = from + rel;
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back().is_some_and(is_word);
        let after = haystack[end..].chars().next().is_some_and(is_word);
        if !before && !after {
            return true;
        }
        let step = haystack[start..].chars().next().map_or(1, char::len_utf8);
        from = start + step;
    }
    false
}

/// When a failed check's output says that it wanted the network: what that means here. A check has no network, so
/// what it downloads must be in its sandbox already.
pub(super) fn offline_hint(output: &str) -> Option<String> {
    let low = output.to_lowercase();
    NO_NETWORK.iter().any(|w| has_whole_phrase(&low, w)).then(|| {
        "; its output says it wanted the network, which a check does not have: what it downloads must be in the \
         sandbox already (folders the check carries in, or a read-only package cache in agent.extra_ro; \
         `workroom doctor` names the caches of this machine that agents are not shown)"
            .to_string()
    })
}

/// How a text begins whose start was cut off ([`tail`]), and how that line goes on after the number.
const CUT: &str = "… (";
const NOT_SHOWN: &str = " bytes before this not shown)\n";

/// The end of a text, cut on a character, with what was cut said in front.
pub(super) fn tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    end_of(text, |text| text.len().saturating_sub(max))
}

/// What of a text comes after `from`, with how much does not in front. Of one whose start was cut off before, that counts
/// too, and `from` is asked about the rest.
pub(super) fn end_of(text: &str, from: impl Fn(&str) -> usize) -> String {
    let (before, text) = text
        .strip_prefix(CUT)
        .and_then(|t| t.split_once(NOT_SHOWN))
        .and_then(|(n, rest)| Some((n.parse::<usize>().ok()?, rest)))
        .unwrap_or((0, text));
    let mut at = from(text);
    while !text.is_char_boundary(at) {
        at += 1;
    }
    // What a program itself prints may begin with the same words and any number.
    match before.saturating_add(at) {
        0 => text.to_string(),
        all => format!("{CUT}{all}{NOT_SHOWN}{}", &text[at..]),
    }
}

/// Hears what a program behind a fence writes, as it comes (both of its outputs, from a thread each).
pub(super) type Hear = Arc<dyn Fn(&str) + Send + Sync>;

/// Who asked for a check: the record's actor, and which person that is or for whom it runs (`Engine::person_for`).
#[derive(Clone, Debug)]
pub(super) struct AskedBy {
    pub actor: String,
    pub person: String,
}

/// How a program run behind a fence ended, and the end of what it wrote.
pub(super) struct Fenced {
    pub end: FencedEnd,
    pub output: String,
    /// What bash said of the command's parts, for [`Followed::judge`].
    pub said: Vec<String>,
}

/// How long a program behind a fence may go on. Time it was paused in, while memory was short, is a part of neither.
#[derive(Clone, Copy)]
pub(super) struct Limits<'a> {
    /// Until it ends.
    most: Duration,
    /// The same as the person set it, for the words.
    said: Duration,
    /// With nothing written.
    silent: Option<Duration>,
    /// Set when it is to end now.
    stop: Option<&'a AtomicBool>,
    /// The memory it is held to, when that is less than any other's.
    ceiling: Option<&'a Ceiling>,
    /// It runs with no sandbox, by this right, and for as long as that stands.
    open: Option<&'a NoSandbox>,
}

impl From<Duration> for Limits<'_> {
    fn from(most: Duration) -> Self {
        Limits {
            most,
            said: most,
            silent: None,
            stop: None,
            ceiling: None,
            open: None,
        }
    }
}

impl<'a> Limits<'a> {
    /// The time a person's settings give a command ([`Engine::command_time`]). `WORKROOM_TEST_COMMAND_MS` (`test_hooks.rs`)
    /// makes it so many milliseconds for the flow check, unless it has no end; the words still say the time set.
    pub(super) fn as_set(most: Duration) -> Limits<'a> {
        let hook = crate::test_hooks::number(test_hook!("WORKROOM_TEST_COMMAND_MS"));
        Limits {
            most: hook
                .filter(|_| most < sandbox_room::NO_END)
                .map_or(most, Duration::from_millis),
            ..Limits::from(most)
        }
    }

    /// The same for what runs with no sandbox, where `open` says that it does.
    pub(super) fn open(self, open: Option<&'a NoSandbox>) -> Limits<'a> {
        Limits { open, ..self }
    }

    /// A run that an agent asked for: as long as the project's own check, not when it is stuck, and not when its flag
    /// in the task's line says that it is to end.
    pub(super) fn of_an_agent(stop: &'a AtomicBool, most: Duration) -> Limits<'a> {
        Limits {
            silent: Some(silent_timeout()),
            stop: Some(stop),
            ..Limits::as_set(most)
        }
    }

    /// The project's check: the time a check may take ([`Engine::command_time`]), and a person's stop.
    fn of_the_check(stop: &'a AtomicBool, most: Duration) -> Limits<'a> {
        Limits {
            stop: Some(stop),
            ..Limits::as_set(most)
        }
    }

    /// The same, held to the memory `ceiling` says, if one is given.
    pub(super) fn within(self, ceiling: Option<&'a Ceiling>) -> Limits<'a> {
        Limits { ceiling, ..self }
    }

    /// The most memory its sandbox may hold, as systemd reads it: its ceiling, and never more than `most`, what any
    /// sandbox may hold.
    pub(super) fn memory_max(&self, most: Option<u64>) -> String {
        let ceiling = self.ceiling.map(|c| c.bytes());
        sandbox_room::as_systemd(ceiling.into_iter().chain(most).min())
    }

    /// Both limits of an agent's run, for the description of the tool that starts it. `most`: the time a command may
    /// take, none for as long as it needs.
    pub(super) fn told(most: Option<Duration>) -> String {
        let minutes = |d: Duration| d.as_secs() / 60;
        let silent = minutes(SILENT_TIMEOUT);
        match most {
            Some(most) => format!(
                "It stops a command after {} minutes, or once it has written nothing for {silent}.",
                minutes(most)
            ),
            None => format!("It stops a command once it has written nothing for {silent} minutes."),
        }
    }

    /// Why a program that was ended for one of the two was ended.
    pub(super) fn ran_out(self, end: &FencedEnd) -> String {
        match (end, self.silent) {
            (FencedEnd::Silent, Some(silent)) => too_quiet(silent),
            _ => format!(
                "it ran longer than {} minutes and was ended",
                self.said.as_secs() / 60
            ),
        }
    }
}

/// The limit that the words of [`Limits::ran_out`] name ("45 minutes"), where a reason is those words.
pub(super) fn time_limit(why: &str) -> Option<&str> {
    why.strip_prefix("it ran longer than ")?
        .strip_suffix(" and was ended")
}

/// [`SILENT_TIMEOUT`], or the milliseconds of `WORKROOM_TEST_SILENT_MS` (`test_hooks.rs`), for the flow check.
fn silent_timeout() -> Duration {
    crate::test_hooks::number(test_hook!("WORKROOM_TEST_SILENT_MS"))
        .map_or(SILENT_TIMEOUT, Duration::from_millis)
}

/// Since when a program has written nothing.
#[derive(Clone, Copy)]
struct Quiet {
    /// How often it had written by then.
    writes: u64,
    since: Instant,
    /// How long it had been paused by then.
    paused: Duration,
}

impl Quiet {
    /// Looked at again: how often it has written by now, and how long it was paused in all.
    fn look(self, writes: u64, now: Instant, paused: Duration) -> Quiet {
        if writes == self.writes {
            return self;
        }
        Quiet {
            writes,
            since: now,
            paused,
        }
    }

    fn lasts(self, now: Instant, paused: Duration) -> Duration {
        now.saturating_duration_since(self.since)
            .saturating_sub(paused.saturating_sub(self.paused))
    }
}

/// Why a program that wrote nothing for so long was ended, and what to do when it was not stuck.
fn too_quiet(silent: Duration) -> String {
    let secs = silent.as_secs();
    let long = if secs < 60 {
        format!("{secs} seconds")
    } else {
        format!("{} minutes", secs / 60)
    };
    format!(
        "it wrote nothing for {long} and was ended as stuck (a command that only takes long must write something \
         meanwhile; `| tail`, `| grep` and Python without `-u` hold back what it writes)"
    )
}

pub(super) enum FencedEnd {
    /// It never ran: the sandbox refused it or could not be started.
    NotStarted(String),
    /// Its end could not be read.
    Unread,
    /// It ran longer than it may and was ended.
    TimedOut,
    /// It wrote nothing for longer than it may, and was ended.
    Silent,
    /// It was ended because a stop was asked for.
    Stopped,
    /// Workroom ended it, for the reason that the words say: the disk was almost full and its scratch files took the most
    /// of it (`scratch.rs`), or it may run with no sandbox no longer (`how_runs.rs`).
    ByWorkroom(String),
    Ended(Outcome),
}

/// How often it is asked whether what runs with no sandbox still may.
const OPEN_LOOK: Duration = Duration::from_secs(3);

/// Where a run in the check's sandbox keeps what it built, for the next one.
pub(super) enum Keeps<'a> {
    /// The project's check: in the task's check copy of this name, which all that the check wrote is brought back to.
    CheckCopy(&'a str),
    /// A run on a copy that is not the check's own (the agent's work copy, `run_check`): in a folder beside it, only
    /// what [`built_out`] takes.
    Folder(&'a mut ready::Kept),
    /// Nowhere: it only reads, and the task has nothing kept yet.
    Nothing,
}

#[derive(Debug)]
pub(super) struct CheckEnd {
    pub state: &'static str,
    pub exit_code: Option<i32>,
    pub output: String,
    pub why: String,
}

/// How long a check that ended waits for the workflow to bring the item into the step that waits for it. Longer than the
/// moves between two steps take, on a busy machine too; a list that runs a command of minutes is not waited for.
pub(super) const LIST_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

impl Engine {
    /// Set or clear a project's check command. An empty command means no check.
    pub fn set_check_command(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let command = body["command"]
            .as_str()
            .ok_or_else(|| {
                no(
                    400,
                    "send {\"command\": \"...\"}; an empty command means no check",
                )
            })?
            .trim()
            .to_string();
        if command.len() > MAX_COMMAND || command.contains('\0') {
            return Err(no(
                400,
                format!("a check command is one shell command of at most {MAX_COMMAND} bytes"),
            ));
        }
        // The prepare step, when it is sent: one shell command like the check's.
        let prepare = match &body["prepare"] {
            Value::Null => None,
            Value::String(t) if t.trim().len() <= MAX_COMMAND && !t.contains('\0') => {
                Some(t.trim().to_string())
            }
            _ => {
                return Err(no(
                    400,
                    format!("a prepare step is one shell command of at most {MAX_COMMAND} bytes"),
                ))
            }
        };
        // The folders the check carries in, when they are sent: checked before anything is changed.
        let carry = match &body["carry"] {
            Value::Null => None,
            Value::String(t) => Some(carry_paths(t).map_err(|e| no(400, e))?.join(",")),
            Value::Array(list) => {
                let words: Vec<&str> = list.iter().map(|v| v.as_str().unwrap_or("/")).collect();
                Some(
                    carry_paths(&words.join(","))
                        .map_err(|e| no(400, e))?
                        .join(","),
                )
            }
            _ => {
                return Err(no(
                    400,
                    "carry is a list of folders, or one text with commas",
                ))
            }
        };
        // How often a failed check goes back to the agent, and what the check may use, when they are sent.
        let extras = Self::check_extras(body)?;
        // The project's quick check, set beside the check and there without one (`quick_check.rs`).
        let quick = Self::quick_check_sent(body)?;
        // The command that builds the project ahead of its tasks (`ready.rs`).
        let ready = Self::ready_build_sent(body)?;
        // When it runs by itself, when it is sent: after each turn that moved the commit, only when asked, or at Finish.
        let when = match &body["when"] {
            Value::Null => None,
            Value::String(w) if CHECK_WHEN.contains(&w.as_str()) => Some(w.clone()),
            _ => return Err(no(400, format!("when is one of {}", CHECK_WHEN.join(", ")))),
        };
        let has_quick = match &quick {
            Some(q) => !q.is_empty(),
            None => quick_check::command_of(&project).is_some(),
        };
        // A project that has chosen it keeps it, whatever else is saved: its page sends the choice with everything.
        if when.as_deref() == Some(AT_FINISH)
            && project["check_when"] != AT_FINISH
            && (command.is_empty() || !has_quick)
        {
            return Err(no(
                400,
                "the check can wait for Finish only in a project that has a quick check as well, which then runs after \
                 each turn: set both, or choose another time",
            ));
        }
        let said = Some(project["check_when"].as_str().unwrap_or("")).filter(|w| !w.is_empty());
        if let Some(when) = when.filter(|w| said.unwrap_or("turn") != w.as_str()) {
            self.save_project_setting(
                project_id,
                &project_folder::set("check_when = ?1", 2),
                params![when, project_id],
                "project.check_when",
                json!({"project": project_id, "when": when}),
            )?;
        }
        if let Some(carry) = carry.filter(|c| project["check_carry"].as_str() != Some(c.as_str())) {
            self.db(|c| {
                db::exec(
                    c,
                    &project_folder::set("check_carry = ?1", 2),
                    params![carry, project_id],
                )
            })?;
            self.happened(
                "person",
                "project.check_carry",
                &format!("project/{project_id}"),
                json!({"project": project_id, "carry": carry}),
            );
            // What an earlier check carried in stays in a task's check copy as ignored files: start those afresh.
            for id in self.tasks_of(project_id)? {
                self.drop_task_check_copy(id);
            }
            self.emit(0, 0, "state", json!({"project": project_id}));
        }
        if let Some(prepare) =
            prepare.filter(|p| project["check_prepare"].as_str() != Some(p.as_str()))
        {
            self.save_project_setting(
                project_id,
                &project_folder::set("check_prepare = ?1", 2),
                params![prepare, project_id],
                "project.check_prepare",
                json!({"project": project_id, "prepare": prepare}),
            )?;
        }
        self.set_check_extras(&project, extras)?;
        if let Some(quick) = quick {
            self.set_quick_check(&project, &quick)?;
        }
        if let Some(ready) = ready {
            self.set_ready_build(&project, &ready)?;
        }
        if project["check_command"].as_str() == Some(command.as_str()) {
            return self.row("projects", project_id);
        }
        self.save_project_setting(
            project_id,
            &project_folder::set("check_command = ?1", 2),
            params![command, project_id],
            "project.check_command",
            json!({"project": project_id, "command": command}),
        )
    }

    /// The person asks for the check now, on the task's branch as it is.
    pub fn run_check(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "check")?;
        self.start_check(task_id, "person")?;
        self.task_view(task_id)
    }

    /// After a turn of the author: check the work when it moved on since the last check.
    pub(super) fn check_after_turn(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        // A question to a finished task that changed nothing leaves it finished, with nothing new to check.
        if TaskState::is_closed(&task) {
            return;
        }
        let task = self.counted(task);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null);
        // A project whose check runs only when the person asks for it.
        if self.check_is(&task, &project, "asked") {
            return;
        }
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let head = worktree::head(wt).unwrap_or_default();
        // Nothing of the task's own to check (a turn that only answered, or failed before it did anything): a check
        // would be of the base, and a failure in it would be sent to an agent that has nothing to do with it.
        let changed_here =
            !worktree::same_files(wt, task["base_sha"].as_str().unwrap_or(""), &head);
        if !changed_here && !self.parts_differ(task_id) {
            return;
        }
        let quick = self.check_is(&task, &project, AT_FINISH);
        let set = check_when(&project) == AT_FINISH && quick_check::command_of(&project).is_some();
        if (!quick || set) && self.waits_for_one_version(&task, quick) {
            return;
        }
        if quick {
            // The quick check is of the task's own project, so for what changed there.
            if !head.is_empty() && check_when(&project) == AT_FINISH && changed_here {
                self.quick_after_turn((task, project), &head);
            }
            return;
        }
        // One that a stop cut said nothing of this commit, and may have waited since (`checks_after_restart`).
        let last = self.last_check(task_id);
        if head.is_empty() || last["head"] == head && last["why"] != CUT_BY_A_STOP {
            return;
        }
        let _ = self.start_check(task_id, "workroom");
    }

    /// Whether a check that would start by itself waits, as files it is about have two versions, which the task then says
    /// once. The quick check reads the folder as it is and would report the marks. The full one reads the last commit: what
    /// it says is right, but spent for nothing, as it is made again once there is one version.
    fn waits_for_one_version(&self, task: &Value, quick: bool) -> bool {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let Some((which, why)) = self.two_open(task, quick) else {
            return false;
        };
        let said = self.last_noted(task_id, None, "$.two_open") == which;
        // Not beside one that runs, or that a step waits for: that one goes on, and nothing counts as said.
        let runs = if quick {
            self.quick_after_runs(task_id) || self.step_waits_for(task_id, true)
        } else {
            lock(&self.checking).contains_key(&task_id)
        };
        if !said && !runs && !(quick && self.quick_ended_for(task_id, &format!("it {why}"))) {
            let check = if quick { "quick check" } else { "check" };
            let note = json!({"text": format!("The {check} {why}."), "two_open": which});
            self.emit(task_id, 0, "note", note);
        }
        true
    }

    /// A quick check that Workroom ran after a turn is over (`quick_after.rs`): what it found goes to the agent, unless
    /// newer work or a check of all the work took its place.
    pub(super) fn quick_after_ended(self: &Arc<Self>, task_id: i64, run: quick_after::Runs) {
        if !self.quick_after_is(task_id, run) {
            return;
        }
        // One that could not be made at all has said nothing of how it ended.
        let none = CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why: "it could not be made".into(),
        };
        self.quick_after_kept(run.row, &none, "", 0);
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM quick_checks WHERE id = ?1",
                params![run.row],
            )
        });
        // Where a step of its workflow waits for it, or has followed it already, the workflow decides what follows; and
        // one that a person ended says nothing.
        let row = row.ok().flatten().filter(|row| row["why"] != STOPPED);
        let followed = row.is_some()
            && (self.check_is_followed(task_id, true) || self.quick_was_followed(task_id, run.row));
        if followed && row.as_ref().is_some_and(|r| r["state"] == "found") {
            let text = "The item's workflow waited for this quick check and decides what follows.";
            let held = json!({"text": text, "quick_held": "step", "send": true});
            self.emit(task_id, 0, "note", held);
        }
        if let Some(row) = row.filter(|_| !followed) {
            let text = |k: &str| row[k].as_str().unwrap_or("");
            let person = self.person_for("workroom", "", task_id);
            people::by(&person, || {
                self.after_failed_check(
                    (task_id, check_fix::Which::Quick),
                    ("workroom", text("head")),
                    (text("state"), text("why")),
                    text("command"),
                    text("output"),
                )
            });
        }
        self.quick_after_over(task_id, run);
        self.stirred.stir(task_id);
        // The lists and the task's page read how it stands now.
        self.line_changed();
        if self.step_waits_for(task_id, true) {
            self.check_has_ended(task_id);
        }
    }

    /// Start a check in its own thread. A check asked for while one runs in the task runs when that one ends, as
    /// the check of whoever asked for it: the person's ask is not shown as Workroom's own after-turn check.
    pub(super) fn start_check(self: &Arc<Self>, task_id: i64, by: &str) -> R<()> {
        let task = self.row("tasks", task_id)?;
        if self.checks_of(&task)?.is_empty() {
            return Err(no(
                409,
                "this project has no check command; set one beside the project",
            ));
        }
        self.needs_its_copies(&task, by)?;
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !worktree.is_dir() {
            return Err(no(
                409,
                "this task has no worktree to check; start it first",
            ));
        }
        // The check runs with the task's agent's tool folders and folders shown. A task whose agent is no longer
        // offered gets no check: it is not run with another agent's instead.
        self.agent_of_task(task_id)?;
        let mut by = AskedBy {
            actor: by.to_string(),
            person: self.person_for(by, "", task_id),
        };
        {
            let mut checking = lock(&self.checking);
            if let Some(again) = checking.get_mut(&task_id) {
                // The person's ask outranks Workroom's: one check is run next either way.
                if again.as_ref().is_none_or(|a| a.actor != "person") {
                    *again = Some(by);
                }
                return Ok(());
            }
            checking.insert(task_id, None);
        }
        // It looks at all of the work, so what a quick check says of it is not waited for, but by a step that asks for it.
        if self.quick_for_a_step(task_id).is_none() {
            self.drop_quick_after(task_id);
        }
        let me = self.clone();
        let started = std::thread::Builder::new()
            .name(format!("check-{task_id}"))
            .spawn(move || {
                loop {
                    people::by(&by.person, || me.check_once(task_id, &by.actor));
                    let mut checking = lock(&me.checking);
                    match checking.insert(task_id, None) {
                        // The person's own ask always runs. Another one asked for while this one ran has its answer when
                        // this one was of the same commit, and so it has when a person stopped this one.
                        Some(Some(next)) => {
                            drop(checking);
                            if next.actor != "person" && me.head_is_checked(task_id) {
                                let mut checking = lock(&me.checking);
                                // Asked for once more while that was looked up.
                                if let Some(Some(next)) = checking.insert(task_id, None) {
                                    by = next;
                                    continue;
                                }
                                checking.remove(&task_id);
                                break;
                            }
                            by = next;
                        }
                        _ => {
                            checking.remove(&task_id);
                            break;
                        }
                    }
                }
                // The item may wait for this in a step of its workflow.
                me.check_has_ended(task_id);
                me.at_rest_now(task_id);
            });
        if let Err(e) = started {
            lock(&self.checking).remove(&task_id);
            return Err(no(500, format!("the check could not be started: {e}")));
        }
        Ok(())
    }

    /// Whether the last check was of the task's work as it is now, and came to an end that says something of it or
    /// was stopped by a person.
    fn head_is_checked(&self, task_id: i64) -> bool {
        let last = self.last_check(task_id);
        last["current"] == json!(true)
            && (matches!(last["state"].as_str(), Some("passed" | "failed" | "unsure"))
                || last["why"] == STOPPED)
    }

    /// Whether an item's workflow waits for the check of it that has just ended. The check of a turn's work runs beside
    /// what the workflow does after that turn, and a quick one ends before the item is in the step that waits for it: so
    /// while the workflow acts on the item, or is about to as its turn has just ended, this gives it a moment to get there.
    /// `quick`: the same of the project's quick check.
    pub(super) fn check_is_followed(&self, task_id: i64, quick: bool) -> bool {
        if !self
            .row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t))
        {
            return false;
        }
        let until = std::time::Instant::now() + LIST_WAIT;
        loop {
            // Looked up in this order: what follows a turn hands over to the list before it is done, and a list that ends
            // in between has left its wait in the row.
            let turn_ended = lock(&self.following).contains_key(&task_id)
                && matches!(self.running_session(task_id), Ok(None));
            let acts = turn_ended
                || lock(&self.flowing).contains(&task_id)
                || self.waits_for_command(task_id);
            if self.step_waits_for(task_id, quick) {
                return true;
            }
            if !acts || std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Run the project's check once on the worktree as it is now, and keep, show and record the result.
    pub(super) fn check_once(self: &Arc<Self>, task_id: i64, by: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return;
        };
        // Each project's own, where the task changes several (`whole_check.rs`).
        let checks = self.checks_of(&task).unwrap_or_default();
        let command = whole_check::command_words(&checks);
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if command.is_empty() || !worktree.is_dir() {
            return;
        }
        let head = worktree::head(&worktree).unwrap_or_default();
        let started = now();
        let person = self.person_for(by, "", task_id);
        let Ok(cid) = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts, person_id) VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, ?7)",
                params![task_id, project["id"].as_i64().unwrap_or(0), head, command, by, started, person],
            )
        }) else {
            return;
        };
        // A place on this machine, which one that runs in the project's CI needs none of. A task that is finished or
        // discarded meanwhile gives up its wait. Its time begins after it.
        let was_closed = TaskState::is_closed(&task);
        let here = checks.iter().any(|c| !check_ci::in_ci(&c.project));
        let why_gone = std::cell::Cell::new("");
        let stop = Stop::default();
        lock(&self.check_stops).insert(task_id, stop.clone());
        let gone = || {
            // What ends the task stops its check too, and is the reason then.
            let ended = match was_closed {
                true => "",
                false => why_no_check(&self.row("tasks", task_id)),
            };
            let stopped = ended.is_empty() && stop.asked();
            why_gone.set(if stopped { stop.end().1 } else { ended });
            !why_gone.get().is_empty()
        };
        let place = here
            .then(|| self.heavy_place(task_id, "The project's check", &gone, &|| {}))
            .flatten();
        let given_up = here && place.is_none();
        if !given_up {
            self.emit(
                task_id,
                0,
                "check",
                json!({"check": cid, "state": "running", "command": command, "head": head, "by": by}),
            );
        }
        let clock = std::time::Instant::now();
        // A check in the project's CI after one that Workroom's end cut: it reads on what that one pushed where that
        // is still there, and pushes again where it is not. Its task says which as soon as the check knows
        // ([`check_ci::CiTold`]). One that reads on has the whole run's time: see `whole_time`. Only for a task with
        // one check: a task that changes several projects says, as before, that its check runs again.
        let alone = checks.len() == 1 && !here;
        // What it was at when it was cut, where that was before its run was found.
        let cut_at = alone.then(|| self.cut_before(task_id, cid)).flatten();
        let cut = cut_at.is_some();
        // The stretch that a check in CI is in, and whether the task shows it: the page and `workroom task show` say a
        // running check's `why`. Its notes have it at once, so that they say where a restart cut it.
        let at = std::cell::RefCell::new(String::new());
        let shown = std::cell::Cell::new(false);
        let say = |shows: bool| {
            let at = at.borrow();
            let why = if shows { at.as_str() } else { "" };
            self.save_may_lose(&format!("where a check of task {task_id} is"), |c| {
                let sql = "UPDATE checks SET output = ?1, why = ?2 WHERE id = ?3";
                db::exec(c, sql, params![at.as_str(), why, cid]).map(|_| ())
            });
            if shown.replace(shows) != shows {
                self.emit_passing(task_id, "state", json!({"check": cid}));
            }
        };
        // Not told yet; pushed by this check (None); or reads on a commit made then.
        let reads_on = std::cell::Cell::new(None::<Option<i64>>);
        let runs_ended = std::cell::Cell::new(0_i64);
        let told = |said: check_ci::CiTold| match said {
            check_ci::CiTold::ReadsOn(since) => {
                reads_on.set(Some(since));
                if cut {
                    let text = match since {
                        Some(_) => RESTARTED_READS_ON,
                        None => RESTARTED_RUNS_AGAIN,
                    };
                    self.emit(task_id, 0, "note", json!({"text": text}));
                }
            }
            check_ci::CiTold::RunsEnded(when) => runs_ended.set(when),
            check_ci::CiTold::InLine(text) => {
                self.emit(task_id, 0, "note", json!({"text": text}));
            }
            check_ci::CiTold::Stretch(stretch) => {
                at.replace(match stretch {
                    "" => String::new(),
                    stretch => format!("{stretch}, since {}", rest::when(now())),
                });
                say(false);
            }
            check_ci::CiTold::Lasts if shown.get() || at.borrow().is_empty() => {}
            check_ci::CiTold::Lasts => say(true),
        };
        let not_run = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let open = self.with_no_sandbox(task_id, by);
        let mut each = Value::Null;
        // A task whose agent the settings do not offer gets no check: it is not run with the project's agent instead.
        // The check itself runs with the project's tool folders and folders shown, which are the task's agent's too.
        let end = match self.agent_of_task(task_id) {
            _ if given_up => not_run(why_gone.get().into()),
            Ok(_) => {
                let mut ends = Vec::new();
                for one in &checks {
                    let end = if stop.asked() {
                        not_run(NOT_BEGUN.into())
                    } else {
                        self.check_commit(
                            (cid, &one.key, &stop.asked),
                            &one.project,
                            &one.worktree,
                            &one.head,
                            open.as_ref(),
                            &told,
                        )
                    };
                    ends.push((one.name.clone(), end));
                    // For a test: one project's is over, and the next one's has not begun.
                    crate::test_hooks::wait(test_hook!("WORKROOM_TEST_CHECK_NEXT_HOLD"));
                }
                each = whole_check::for_the_record(&checks, &ends);
                whole_check::one_end(ends)
            }
            Err(refused) => not_run(refused.text),
        };
        lock(&self.check_stops).remove(&task_id);
        // One that ended by itself as it was stopped keeps its end, and so does one whose task ended while it waited.
        let stopped =
            end.state == "error" && stop.asked() && (!given_up || why_gone.get() == stop.end().1);
        let end = match stopped.then(|| stop.end()) {
            Some((state, why)) => CheckEnd {
                state,
                why: why.into(),
                ..end
            },
            None => end,
        };
        // For a test: it took so much longer, with no wait.
        let more = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CHECK_MORE_MS"));
        let ms = clock.elapsed().as_millis() as i64 + more.unwrap_or(0);
        let end = if whole_check::times_compare(&checks) {
            let of = (project["id"].as_i64().unwrap_or(0), command.as_str());
            CheckEnd {
                why: self.why_with_times(of, end.state, end.why, ms),
                ..end
            }
        } else {
            end
        };
        // A check in the project's CI that ended before it came to push or to read (no gh, a refused push) has said
        // nothing yet of the one that was cut. One that was stopped is not said to run.
        if cut && reads_on.get().is_none() && !stop.asked() {
            self.emit(task_id, 0, "note", json!({"text": RESTARTED_RUNS_AGAIN}));
        }
        let shown_ms = match (reads_on.get().flatten(), runs_ended.get()) {
            (Some(since), ended) if alone && since > 0 && ended > 0 => {
                whole_time(ms, since, ended, now())
            }
            _ => ms,
        };
        drop(place);
        // For a test: the place is given back and the end is not written yet.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_CHECK_END_HOLD"));
        // Its workflow waits for it: what follows is the workflow's, and the page offers nothing beside it. Asked before
        // the end is written: whoever reads that end may move the item on at once, and it waits no more.
        let followed = end.state == NOT_NEEDED
            || self.check_is_followed(task_id, false)
            || (end.state == "failed"
                && (self.failure_at_finish_leads(task_id, cid, &head)
                    || self.combining_leads(task_id)));
        let before = match cut_at {
            Some(at) if !at.is_empty() && reads_on.get().flatten().is_none() => {
                format!("[Workroom] A restart cut the check before this one while it was {at}.\n")
            }
            _ => String::new(),
        };
        let output = tail(
            &redact(&format!("{before}{}", end.output)),
            MAX_CHECK_OUTPUT,
        );
        let ended_ts = now();
        self.save(&format!("the result of a check of task {task_id}"), |c| {
            db::exec(
                c,
                "UPDATE checks SET state = ?1, exit_code = ?2, output = ?3, why = ?4, ended_ts = ?5, duration_ms = ?6 WHERE id = ?7",
                params![end.state, end.exit_code, output, end.why, ended_ts, shown_ms, cid],
            )
            .map(|_| ())
        });
        // Kept and recorded before the closing event, so whoever acts on the event finds both. The record keeps what
        // this check itself took; the task shows the whole run's time where the check read on.
        let mut detail = json!({"check": cid, "by": by, "command": command, "in_ci": !here, "no_sandbox": open.is_some() && here, "head": head, "state": end.state, "exit_code": end.exit_code,
                   "duration_ms": ms, "why": clip(&end.why, 600), "output_sha256": ledger::hex::sha256_hex(&output)});
        if !each.is_null() {
            detail["command"] = json!("each project's check");
            detail["why"] = json!("");
            detail["checks"] = each;
        }
        self.note(task_id, "workroom", "check.run", detail);
        let failed = check_fix::failures(&output);
        self.emit(
            task_id,
            0,
            "check",
            json!({"check": cid, "state": end.state, "command": command, "head": head, "exit_code": end.exit_code,
                   "no_sandbox": open.is_some() && here,
                   "duration_ms": shown_ms, "why": end.why, "output": tail(&output, 4000), "by": by, "workflow": followed,
                   "failing": failed.tests, "errors": failed.errors, "project": project["id"]}),
        );
        // For a test: the end is written, and nothing has come of it yet.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_CHECK_ENDED_HOLD"));
        if !followed && !stopped {
            self.after_failed_check(
                (task_id, check_fix::Which::Full),
                (by, &head),
                (end.state, &push_refused::without_details(&end.why)),
                &command,
                &output,
            );
        }
    }

    /// Run the project's check on `head` of the task whose worktree is `repo`: lay the commit out
    /// in the check copy named `key`, carry in what the project names, and run the prepare step and the command in a
    /// sandbox. The project's own tool folders are there: the check runs what the agent ran with.
    fn check_commit(
        &self,
        (cid, key, stop): (i64, &str, &AtomicBool),
        project: &Value,
        repo: &Path,
        head: &str,
        open: Option<&NoSandbox>,
        told: &dyn Fn(check_ci::CiTold),
    ) -> CheckEnd {
        let agent = self.project_agent(project);
        let carry = carry_paths(project["check_carry"].as_str().unwrap_or("")).unwrap_or_default();
        let prepare = project["check_prepare"].as_str().unwrap_or("");
        let command = project["check_command"].as_str().unwrap_or("");
        let needs = check_fix::check_needs(project);
        // The person's choice: the project's own CI checks the commit, not this machine.
        if check_ci::in_ci(project) {
            return self.check_in_ci(project, head, key, stop, told);
        }
        // The check runs on the commit, not on the worktree: see `check_copy`.
        let holds = match check_when(project) {
            AT_FINISH => Holds::OfThisCommit,
            _ => Holds::Earlier,
        };
        let run = |holds: Holds| match self.check_copy(key, repo, head, holds) {
            Err(e) => CheckEnd {
                state: "error",
                exit_code: None,
                output: String::new(),
                why: format!("the commit could not be laid out for the check: {e}"),
            },
            Ok(copy) => {
                if !carry.is_empty() {
                    // What is carried in comes from the worktree and not from the commit, and the check runs with it.
                    self.holds_more(key);
                }
                let carried = carry_in(repo, &copy, &carry);
                let mut end = self.check_in_sandbox(
                    (
                        &format!("c{cid}"),
                        Keeps::CheckCopy(key),
                        Limits::of_the_check(stop, self.command_time()).open(open),
                    ),
                    &agent,
                    &copy,
                    (repo, head),
                    (prepare, command, &needs, true),
                    (None, &|| {}),
                );
                if !carried.is_empty() {
                    end.output = format!("{}\n{}", carried.join("\n"), end.output);
                }
                end
            }
        };
        let end = run(holds);
        if end.state != "error" || !crate::copy_size::too_big(&end.why) {
            return end;
        }
        // The build output kept from earlier checks (this task's, and the seed of the project it started from) grows
        // with each build until the copy is more than a sandbox is handed: every check after that would fail the same
        // way. It goes, with the project's seed, and the check runs once more on the commit alone.
        self.drop_check_copy(key);
        if let Some(project_id) = project["id"].as_i64() {
            self.drop_check_copy(&seed_key(project_id));
        }
        let mut end = run(Holds::Nothing);
        end.output = format!("{TOO_BIG_NOTE}\n{}", end.output);
        end
    }

    /// `run` names the run's own folders (`c12` for check 12); `keeps`, where what it built is kept for the next one;
    /// `limits`, how long it may go on, below the check's own limit. `quick`: this is the project's quick check, with
    /// what it is given (`quick_check.rs`); its end is then in that check's own words, and it has no prepare step.
    /// `copied` is called once `copy` was read: a change made to it after that does not reach the run. `own`: `command`
    /// is the project's own check, whoever asked for it, and is judged as that (`verdict.rs`).
    pub(super) fn check_in_sandbox<'a>(
        &self,
        (run, mut keeps, limits): (&str, Keeps, impl Into<Limits<'a>>),
        agent: &AgentEntry,
        copy: &Path,
        (repo, head): (&Path, &str),
        (prepare, command, needs, own): (&str, &str, &[&str], bool),
        (quick, copied): (Option<&quick_check::Given>, &dyn Fn()),
    ) -> CheckEnd {
        let failed = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let limits: Limits<'a> = limits.into();
        let open = limits.open.is_some();
        let dir = self.home.join("checks").join(run);
        // What the person let the check use besides its files (`check_fix.rs`): sandboxes of its own, and the
        // machine's Playwright browsers, read-only, with the fonts they draw with. Still no network and no sign-in.
        let browsers = if needs.contains(&"browsers") {
            check_fix::BrowserParts::find(&self.home)
        } else {
            check_fix::BrowserParts::default()
        };
        // A check that starts sandboxes or a browser needs more than one test program does.
        let heavy = !needs.is_empty();
        let mut start = match self.command_start(CommandSandbox {
            what: "check",
            dir: &dir,
            agent,
            open,
            path: browsers.path(agent.fenced_path()),
            env: BTreeMap::new(),
            limits: self
                .copy_room()
                .limits(crate::copy_size::Own::of(repo, head)),
            memory_max: limits.memory_max(self.sandbox_memory(heavy)),
        }) {
            Ok(start) => start,
            Err(why) => return failed(why),
        };
        let view_dir = self.home.join("git-views").join(run);
        let viewed = show_view(&mut start, &view_dir, repo);
        start.nested = needs.contains(&"nested") && !open;
        start.ro_binds.extend(browsers.binds);
        if let Some(b) = browsers.browsers {
            start.env.insert("PLAYWRIGHT_BROWSERS_PATH".into(), b);
        }
        if let Some(given) = quick {
            given.show_in(&mut start);
        }
        // A run that starts from a ready-made build finds its work where that build was made (`ready.rs`): the same
        // copy of the work, under another name.
        let left_out_of = |tree: &Path, name: &str| worktree::ignores_in(repo, tree, name);
        // With no sandbox no place is the same in two runs, so such a build is of no use there.
        let waits = matches!(&keeps, Keeps::Folder(kept)
            if (open && kept.same_place()) || kept.waits(copy, |n| left_out_of(copy, n)));
        let same_place = !waits && matches!(&keeps, Keeps::Folder(kept) if kept.same_place());
        start.work_same_place = same_place;
        let mut fence = match begin(start) {
            Ok(f) => f,
            Err(why) => return failed(why),
        };
        // The agent's own runs (`run_check`, no check copy of their own): what an earlier run built is put back (see
        // `built_in` and `built_out`), so a run where nothing to build changed does not build it all again. The folder
        // is made before the run, and never after it: once a task's copies are dropped, nothing makes it again.
        // A run that uses none of it makes it too: the task has made its first run (`ready.rs`, `no_run_yet`).
        let mut keep = match &mut keeps {
            Keeps::Folder(kept) => Some(&mut **kept)
                .filter(|k| crate::fsutil::private_dir(&k.folder).is_ok() && !waits),
            _ => None,
        };
        let mut handed: Option<Vec<std::ffi::OsString>> = None;
        if let Some(keep) = &mut keep {
            keep.copies();
        }
        let read = fence.hand_in(copy);
        copied();
        let end = match read {
            Err(e) => failed(format!(
                "the commit could not be handed to the sandbox: {e}"
            )),
            Ok(_) => {
                if let Some(keep) = &mut keep {
                    let work = fence.work_copy();
                    let mut names = top_names(work);
                    keep.nobodys = nobodys(work, &names, |n| left_out_of(work, n));
                    names.retain(|name| !keep.nobodys.contains(name));
                    self.settle_kept(keep, work, copy, repo);
                    built_in(&keep.folder, work, &names);
                    handed = Some(names);
                }
                if viewed && view_dir.is_dir() {
                    self.check_git_view(&view_dir, repo, fence.work_copy(), head);
                }
                // What the command is given is made: from here on git in the sandbox finds the work where it is shown.
                let in_place = || {
                    if same_place && view_dir.is_dir() {
                        let _ = worktree::view_work_at(&view_dir, fence::bwrap::SANDBOX_WORK);
                    }
                };
                match quick {
                    None => {
                        in_place();
                        self.prepare_and_run(&mut fence, (prepare, command), limits, own)
                    }
                    // Nothing has run in the sandbox yet: the lists are of the work copy as the agent has it.
                    Some(given) => match given.before_run(&view_dir, fence.work_copy()) {
                        Err(why) => failed(why),
                        Ok(()) => {
                            in_place();
                            let (followed, argv) = shell::followed(command);
                            let ran = self.run_in_fence(
                                &mut fence,
                                (&argv, Some(&followed)),
                                limits,
                                MAX_CHECK_OUTPUT,
                                Some(&given.stop),
                                Some(given.hear.clone()),
                            );
                            quick_check::end_of(&followed, ran, limits)
                        }
                    },
                }
            }
        };
        fence.stop();
        // A run whose work copy was never handed in built nothing worth keeping.
        if let (Some(keep), Some(handed)) = (keep, &handed) {
            // By the ignore rules of the files it was built from: of a commit those are in its copy.
            let tree = if keep.of_a_commit() {
                keep.look_again(fence.work_copy());
                copy
            } else {
                keep.look_for_changes(fence.work_copy());
                repo
            };
            let not_kept = (&handed[..], &keep.nobodys[..]);
            built_out(&keep.folder, fence.work_copy(), not_kept, |name| {
                left_out_of(tree, name)
            });
            keep.ended();
        }
        // What the check built comes back to the task's check copy, for the next check. A copy that did not come
        // back whole is not used again.
        if let Keeps::CheckCopy(key) = keeps {
            if fence.take_back().is_err() {
                self.drop_check_copy(key);
            }
        }
        cleared(fence, &dir);
        let _ = std::fs::remove_dir_all(&view_dir);
        end
    }

    /// Lay out the view of `repo` at `head` for a check, and name it in a `.git` file at the top of the check's work
    /// copy, which the sandbox was just handed and nothing has run in yet. The file never comes back (`fence`'s copy
    /// leaves every `.git` out). A view that cannot be made leaves the check without git, as before, and the task's
    /// record says why.
    pub(super) fn check_git_view(&self, view_dir: &Path, repo: &Path, work: &Path, head: &str) {
        let branch = worktree::branch_at(repo).unwrap_or_else(|| "workroom-check".into());
        let made = self
            .branches_apart(&branch)
            .and_then(|apart| worktree::view(view_dir, repo, work, &branch, head, &apart));
        match made {
            Ok(_) => {
                let _ = std::fs::write(
                    work.join(".git"),
                    format!("gitdir: {}\n", view_dir.display()),
                );
            }
            Err(why) => self.no_view_for_check(repo, &why),
        }
    }

    /// The prepare step, when the project has one, then the check. A prepare step that does not end with 0 (an
    /// install or a build that failed) means the work was not checked: the check "could not run", which is not "failed".
    fn prepare_and_run(
        &self,
        fence: &mut Session,
        (prepare, command): (&str, &str),
        limit: Limits<'_>,
        own: bool,
    ) -> CheckEnd {
        if prepare.is_empty() {
            return self.run_fenced(fence, command, limit, own);
        }
        let ready = self.run_fenced(fence, prepare, limit, true);
        let mut said = format!("$ {prepare}\n{}", ready.output);
        // Whether the work is ready to be checked is what the check itself shows, when the step only may have failed.
        if ready.state == "unsure" {
            said.push_str(&format!("\n[Workroom] The prepare step: {}\n", ready.why));
        } else if ready.state != "passed" {
            return CheckEnd {
                state: "error",
                exit_code: ready.exit_code,
                output: said,
                why: format!(
                    "the prepare step `{prepare}` did not end well ({}), so the work was not checked",
                    ready.why
                ),
            };
        }
        let mut end = self.run_fenced(fence, command, limit, own);
        end.output = format!(
            "{}\n$ {command}\n{}",
            tail(&said, MAX_CHECK_OUTPUT / 4),
            end.output
        );
        end
    }

    /// `own`: it is the project's own check, and not a command of an agent's (`verdict.rs`).
    fn run_fenced(
        &self,
        fence: &mut Session,
        command: &str,
        limit: Limits<'_>,
        own: bool,
    ) -> CheckEnd {
        let (followed, argv) = shell::followed(command);
        let run = (&argv[..], Some(&followed));
        let ran = self.run_in_fence(fence, run, limit, MAX_CHECK_OUTPUT, None, None);
        let (output, said) = (ran.output, ran.said);
        let outcome = match ran.end {
            FencedEnd::NotStarted(why) => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why,
                }
            }
            FencedEnd::Unread => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why: "the check's end could not be read".into(),
                }
            }
            FencedEnd::Stopped => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why: "it was ended, as the agent's work was stopped or its task is over".into(),
                }
            }
            FencedEnd::ByWorkroom(why) => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why: format!("Workroom stopped it: {why}"),
                }
            }
            FencedEnd::TimedOut | FencedEnd::Silent => {
                return CheckEnd {
                    state: "failed",
                    exit_code: None,
                    output,
                    why: limit.ran_out(&ran.end),
                }
            }
            FencedEnd::Ended(outcome) => outcome,
        };
        // Bash ends a command with 127 for an unset variable too (`set -u`): that is a failure, as it is with sh.
        if let (Outcome::Program(127), Some(said)) = (&outcome, shell::stopped_at(&output)) {
            return CheckEnd {
                state: "failed",
                exit_code: Some(127),
                why: format!("it ended with 127: the shell stopped at `{said}`"),
                output,
            };
        }
        match outcome {
            // The shell's words for a program it could not find or start: nothing was checked.
            Outcome::Program(code @ (126 | 127)) => CheckEnd {
                state: "error",
                exit_code: Some(code),
                output,
                why: format!(
                    "it ended with {code}: a program it names {}, so nothing was checked{}",
                    if code == 127 {
                        "is not there"
                    } else {
                        "could not be started"
                    },
                    if code == 127 { NOT_THERE } else { "" }
                ),
            },
            Outcome::Program(code) | Outcome::Unrecorded(code) => {
                let cut = followed.leaves_out() || output.starts_with(CUT);
                let ends = followed.judge(code, &said);
                let verdict::Verdict { state, mut why } =
                    verdict::of_check(&ends, code, &output, cut, own);
                if state == "failed" {
                    why.push_str(&offline_hint(&output).unwrap_or_default());
                } else if state == "error" {
                    why.push_str(NOT_THERE);
                }
                CheckEnd {
                    state,
                    exit_code: Some(code),
                    output,
                    why,
                }
            }
            Outcome::Fence(why) => CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: format!("the sandbox: {why}"),
            },
            Outcome::Killed(31) => CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: format!("it was {}", super::parts::BAD_CALL),
            },
            Outcome::Killed(signal) => CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: format!("it was ended by signal {signal}"),
            },
        }
    }

    /// Run one program behind a fence that is there already, and wait for it: its words as they are, both of its
    /// outputs read together with the end of them kept (`keep` bytes), ended when it runs longer than `limits` says or
    /// when `stop` is set. The program leads a process group of its own, so ending it ends what it started. A
    /// project's check and a workflow's command both run through here. `hear` is given the output as it comes; the
    /// lines that said a failure are then not looked for, since whoever hears it all reads it for themselves.
    pub(super) fn run_in_fence<'a>(
        &self,
        fence: &mut Session,
        (argv, followed): (&[OsString], Option<&Followed>),
        limits: impl Into<Limits<'a>>,
        keep: usize,
        stop: Option<&AtomicBool>,
        hear: Option<Hear>,
    ) -> Fenced {
        let limits: Limits<'a> = limits.into();
        let not_started = |why: String| Fenced {
            end: FencedEnd::NotStarted(why),
            output: String::new(),
            said: Vec::new(),
        };
        let mut run = match fence.command(argv) {
            Ok(run) => run,
            Err(e) => return not_started(format!("the sandbox refused to run it: {e}")),
        };
        run.command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own process group, so that ending it ends what it started, also while its sandbox is set up.
            .process_group(0);
        let mut child = match run.command.spawn() {
            Ok(c) => c,
            Err(e) => return not_started(format!("the sandbox program could not be started: {e}")),
        };
        let output = Arc::new(Mutex::new(String::new()));
        // The lines that said something failed, read from all of the output as it came: only its end is kept, and
        // in a long run (a suite of suites) the failures are often said before it (`check_fix::says_failure`).
        let seen: Arc<Mutex<(Vec<String>, bool)>> = Arc::new(Mutex::new((Vec::new(), false)));
        // What bash says of the command's parts comes with its error output, and is taken out of it here.
        let parts: Arc<Mutex<Vec<String>>> = Arc::default();
        // How often it has written.
        let writes = Arc::new(AtomicU64::new(0));
        let mut sieves = [None, followed.map(Followed::sieve)].into_iter();
        let readers: Vec<_> = [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .map(|mut stream| {
            let output = output.clone();
            let seen = seen.clone();
            let hear = hear.clone();
            let parts = parts.clone();
            let writes = writes.clone();
            let mut sieve = sieves.next().flatten();
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                let (mut line, mut letters) = (String::new(), Letters::default());
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let own = match (&mut sieve, n) {
                        (Some(s), 1..) => s.pass(&buf[..n]),
                        (None, 1..) => buf[..n].to_vec(),
                        (_, 0) => match sieve.take() {
                            Some(s) => {
                                let (rest, said) = s.end();
                                *lock(&parts) = said;
                                rest
                            }
                            None => Vec::new(),
                        },
                    };
                    let text = letters.of(&own, n == 0);
                    if n == 0 && text.is_empty() {
                        break;
                    }
                    if n > 0 && !own.is_empty() {
                        writes.fetch_add(1, Ordering::Relaxed);
                    }
                    if let Some(hear) = &hear {
                        hear(&text);
                    }
                    for part in text.split_inclusive('\n') {
                        if line.len() < 4096 {
                            line.push_str(part);
                        }
                        if part.ends_with('\n') {
                            if check_fix::says_failure(&line) {
                                let mut s = lock(&seen);
                                if s.0.len() < check_fix::MAX_SEEN {
                                    s.0.push(clip(line.trim(), 300));
                                }
                            }
                            line.clear();
                        }
                    }
                    let mut out = lock(&output);
                    out.push_str(&text);
                    if out.len() > 2 * keep {
                        let cut = tail(&out, keep);
                        *out = cut;
                        lock(&seen).1 = true;
                    }
                }
            })
        })
        .collect();
        let disk = self.watch_scratch(&run, None);
        let asked = || {
            [stop, limits.stop]
                .into_iter()
                .flatten()
                .any(|s| s.load(Ordering::SeqCst))
        };
        let full = || disk.as_ref().and_then(|w| w.ended());
        // With no sandbox: asked for again and again, as the choice may be taken back while it runs.
        let over: Cell<Option<&'static str>> = Cell::new(None);
        let looked = Cell::new(Instant::now());
        let no_longer = || {
            if let Some(by) = limits.open.filter(|_| looked.get().elapsed() >= OPEN_LOOK) {
                looked.set(Instant::now());
                over.set(over.get().or(self.no_longer(by)));
            }
            over.get().is_some()
        };
        // It may be paused while memory is short, which is not a part of its time.
        let memory = self.watch_command(child.id());
        let past = || limits.ceiling.is_some_and(|c| c.is_past(memory.most()));
        let quiet = Cell::new(Quiet {
            writes: 0,
            since: Instant::now(),
            paused: Duration::ZERO,
        });
        let stuck = Cell::new(false);
        let silent = || {
            limits.silent.is_some_and(|most| {
                let (now, paused) = (Instant::now(), memory.paused_for());
                quiet.set(
                    quiet
                        .get()
                        .look(writes.load(Ordering::Relaxed), now, paused),
                );
                // Kept: what it still writes while it is ended changes nothing of why.
                stuck.set(stuck.get() || quiet.get().lasts(now, paused) >= most);
                stuck.get()
            })
        };
        let waited = worktree::wait::wait_beside(
            &mut child,
            limits.most,
            || memory.paused_for(),
            || asked() || full().is_some() || no_longer() || past() || silent(),
            |child| {
                if limits.open.is_some() {
                    fence::pause::end_tree(child.id(), OPEN_TREE_WAIT);
                }
                kill_group(child);
                if let Some(unit) = run.unit() {
                    kill_unit(unit);
                }
            },
        );
        self.check_line.held_memory(memory.most());
        drop(memory);
        if let Some(unit) = run.unit() {
            kill_unit(unit);
            forget_unit(unit);
        }
        // What a command with no sandbox left running does not end with it, and may hold its output open.
        fence.end_left();
        let since = Instant::now();
        for r in readers {
            while limits.open.is_some() && !r.is_finished() && since.elapsed() < LEFT_WAIT {
                std::thread::sleep(Duration::from_millis(20));
            }
            if limits.open.is_none() || r.is_finished() {
                let _ = r.join();
            }
        }
        let mut output = std::mem::take(&mut *lock(&output));
        // Bash prints a command it cannot read whole, with what it was given before it.
        if let Some(before) = followed.map(Followed::before).filter(|b| !b.is_empty()) {
            if output.contains(before) {
                output = output.replace(before, "");
            }
        }
        let (said, cut) = std::mem::take(&mut *lock(&seen));
        if cut && !said.is_empty() && hear.is_none() {
            output.push_str(&check_fix::seen_block(&said));
        }
        let end = match waited {
            Err(_) => FencedEnd::Unread,
            // A stop that a person asked for comes before the clock: it was their word that ended it.
            Ok(worktree::wait::Waited::Stopped) => match full().filter(|_| !asked()) {
                Some(why) => FencedEnd::ByWorkroom(why.to_string()),
                None if over.get().is_some() && !asked() => FencedEnd::ByWorkroom(format!(
                    "it ran with no sandbox, and may not now: {}",
                    over.get().unwrap_or_default()
                )),
                None if stuck.get() && !asked() => FencedEnd::Silent,
                None => FencedEnd::Stopped,
            },
            Ok(worktree::wait::Waited::TimedOut) => FencedEnd::TimedOut,
            Ok(worktree::wait::Waited::Ended(status)) => {
                FencedEnd::Ended(fence.outcome(&run, status))
            }
        };
        if let (Some(ceiling), FencedEnd::Ended(outcome)) = (limits.ceiling, &end) {
            // How it ends when the kernel held it to its ceiling: the program killed (9), or all of its scope (15).
            if matches!(
                outcome,
                Outcome::Killed(9 | 15)
                    | Outcome::Program(137 | 143)
                    | Outcome::Unrecorded(137 | 143)
            ) {
                ceiling.went_past();
            }
        }
        scratch::clear_later(run, disk);
        let said = std::mem::take(&mut *lock(&parts));
        Fenced { end, output, said }
    }

    /// The task's latest check, with whether it was on the commit the task is at now. Null when there was none.
    /// The task's check copy, made to hold exactly `head`'s files and the build output earlier checks of the task
    /// left (`worktree::check_copy`). So a check's result is about the commit it is recorded with: a file an agent or
    /// a tool left in the worktree and did not commit (an empty folder that breaks a build, say), or build output
    /// the agent made, never reaches it. A copy that cannot be brought to the commit is made again from nothing.
    /// `key` names the copy: `tN` for task N.
    ///
    /// Beside a copy stands the commit it was made for (`tN.only`), for as long as it was brought to no other: what
    /// lies in it was then built from that commit, and from its project's seed, alone.
    pub(super) fn check_copy(
        &self,
        key: &str,
        worktree: &Path,
        head: &str,
        holds: Holds,
    ) -> Result<PathBuf, String> {
        if head.is_empty() {
            return Err("the worktree has no commit".into());
        }
        let (copy, index) = self.check_copy_paths(key);
        let only = self.only_of(key).is_some_and(|of| of == head);
        if holds == Holds::OfThisCommit && !only {
            self.drop_check_copy(key);
        }
        let fresh = std::fs::symlink_metadata(&copy).is_err();
        if !only {
            self.holds_more(key);
        }
        crate::fsutil::private_dir(&copy)?;
        // Not written: then nobody counts on it.
        let only_this = || {
            if holds != Holds::Nothing {
                let _ = std::fs::write(self.only_path(key), head);
            }
        };
        if fresh {
            // Before it gets the seed, so that an undo from here on finds it (`built_counts_no_more`).
            only_this();
            if holds != Holds::Nothing {
                self.seed_check_copy(key, worktree, &copy);
            }
        }
        if worktree::check_copy(worktree, head, &copy, &index).is_err() {
            self.drop_check_copy(key);
            crate::fsutil::private_dir(&copy)?;
            only_this();
            worktree::check_copy(worktree, head, &copy, &index)?;
        }
        Ok(copy)
    }

    /// The commit that all in a check copy was built from, where it is one.
    fn only_of(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.only_path(key)).ok()
    }

    /// A check copy holds, from now on, what was not built from one commit alone.
    fn holds_more(&self, key: &str) {
        let _ = std::fs::remove_file(self.only_path(key));
    }

    fn only_path(&self, key: &str) -> PathBuf {
        self.home.join("check-copies").join(format!("{key}.only"))
    }

    /// Give a task's new check copy (`tN`, made empty just now) the build output of its project's seed (`kP`,
    /// [`Engine::keep_as_seed`]). Only what the seed's ignore rules leave out is taken (its build output), not what the
    /// project carries in from a worktree (installed packages are the task's own), each file as a second name of the seed's (a hard link: no byte is copied, and no disk is used).
    /// Nothing writes into a check copy's files where they are: a check's results come back as new files moved into
    /// place, and git and the carrying in remove a file before they write it, so a file changed in one copy is a new
    /// file there and the other copy keeps its own. Anything that goes wrong leaves the copy empty, as it was: the
    /// check then builds from nothing, as before.
    fn seed_check_copy(&self, key: &str, worktree: &Path, copy: &Path) {
        let Some(task_id) = key.strip_prefix('t').and_then(|n| n.parse::<i64>().ok()) else {
            return;
        };
        let Some(project) = self.row("tasks", task_id).ok().and_then(|t| {
            self.row("projects", t["project_id"].as_i64().unwrap_or(0))
                .ok()
        }) else {
            return;
        };
        let carry = carry_paths(project["check_carry"].as_str().unwrap_or("")).unwrap_or_default();
        let _held = lock(&self.seeding);
        let (seed, seed_index) =
            self.check_copy_paths(&seed_key(project["id"].as_i64().unwrap_or(0)));
        if !seed.is_dir() || !seed_index.is_file() {
            return;
        }
        let Ok(ignored) = worktree::ignored_in_copy(worktree, &seed, &seed_index) else {
            return;
        };
        let mut left = MAX_SEED_ENTRIES;
        for rel in ignored {
            let rel = rel.trim_end_matches('/');
            let carried = carry.iter().any(|c| {
                rel == c || rel.starts_with(&format!("{c}/")) || c.starts_with(&format!("{rel}/"))
            });
            if carried || rel.is_empty() {
                continue;
            }
            if link_tree(&seed, copy, rel, &mut left).is_err() {
                if let Ok(top) = fence::sys::open_dir_readable(copy) {
                    let _ = fence::remove::empty_dir(&top);
                }
                return;
            }
        }
    }

    /// At a task's merge, its check copy becomes its project's seed ([`Engine::seed_check_copy`]) in place of the one
    /// before, and its other copies go. Only a copy that holds what was built from `merged` alone, the commit that went in
    /// whole (none where it did not): the code that made it is then the project's, and the person had it before them. What an earlier commit of the task built and a later one took back is in nobody's base. Without such a
    /// copy the seed before stays. A copy whose check runs now is not kept.
    pub(super) fn keep_as_seed(&self, task_id: i64, merged: Option<&str>) {
        let project = self.task(task_id).map(|t| t.project_id).unwrap_or(0);
        let key = format!("t{task_id}");
        let (copy, index) = self.check_copy_paths(&key);
        let whole = merged.is_some() && self.only_of(&key).as_deref() == merged;
        if project != 0
            && whole
            && !lock(&self.checking).contains_key(&task_id)
            && copy.is_dir()
            && index.is_file()
        {
            let key = seed_key(project);
            let old = format!("{key}-old");
            let (seed, seed_index) = self.check_copy_paths(&key);
            let (old_seed, old_index) = self.check_copy_paths(&old);
            self.drop_check_copy(&old);
            {
                let _held = lock(&self.seeding);
                let _ = std::fs::rename(&seed, &old_seed);
                let _ = std::fs::rename(&seed_index, &old_index);
                if std::fs::rename(&copy, &seed).is_ok()
                    && std::fs::rename(&index, &seed_index).is_err()
                {
                    // A seed without its index cannot say what is build output: it is not used.
                    let _ = std::fs::rename(&seed, &copy);
                }
            }
            self.drop_check_copy(&old);
        }
        self.drop_task_copies(task_id);
    }

    /// Work is about to be taken out of a project again: the project's seed goes, and the check copies of its tasks,
    /// which may have begun with it, count as holding more than their own. They go on as they are for the checks in
    /// between; the check at Finish starts afresh, and none of them becomes the seed.
    pub(super) fn built_counts_no_more(&self, project: i64) -> R<()> {
        let _held = lock(&self.seeding);
        self.drop_check_copy(&seed_key(project));
        for id in self.tasks_of(project)? {
            self.holds_more(&format!("t{id}"));
        }
        Ok(())
    }

    /// All that has work in a project: its tasks, and the parts there of tasks of other projects.
    fn tasks_of(&self, project: i64) -> R<Vec<i64>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT id FROM tasks WHERE project_id = ?1",
                params![project],
            )
        })?;
        Ok(rows.iter().filter_map(|t| t["id"].as_i64()).collect())
    }

    fn check_copy_paths(&self, key: &str) -> (PathBuf, PathBuf) {
        let base = self.home.join("check-copies");
        (base.join(key), base.join(format!("{key}.index")))
    }

    /// Remove the copies a task's work was run on, when the task ends: its check's (`tN`), and its workflow's
    /// commands' (`actions::command_copy`). Every way a task ends (merged, discarded, finished again with nothing
    /// new) calls this; a check copy whose check is running right now is left alone so `hand_in` never loses files
    /// mid-copy.
    pub(super) fn drop_task_copies(&self, task_id: i64) {
        self.drop_task_check_copy(task_id);
        // What the agent's runs of tests built (`built_out`), unless one of those runs is going on right now.
        if !self.check_line.busy(task_id) {
            self.drop_run_builds(task_id);
            self.drop_quick_check_dir(task_id);
        }
        self.drop_check_copy(&super::actions::command_copy(task_id));
    }

    /// Remove a task's check copy unless a check is currently running for it. Holds `checking` across the check and
    /// removal so a new check cannot start reading the copy while it is being emptied.
    fn drop_task_check_copy(&self, task_id: i64) {
        let checking = lock(&self.checking);
        if !checking.contains_key(&task_id) {
            self.drop_check_copy(&format!("t{task_id}"));
        }
    }

    /// Remove a check copy and its index: when it is not to be used again, and when its task ends.
    pub(super) fn drop_check_copy(&self, key: &str) {
        let (copy, index) = self.check_copy_paths(key);
        self.holds_more(key);
        if let Ok(top) = fence::sys::open_dir_readable(&copy) {
            let _ = fence::remove::empty_dir(&top);
        }
        let _ = std::fs::remove_dir(&copy);
        let _ = std::fs::remove_file(&index);
    }

    /// The task was discarded: nobody waits for its check any more, which would hold its place on this machine to its end.
    /// `pressed`: a person discarded it.
    pub(super) fn end_check_of_discarded(&self, task_id: i64, pressed: bool) {
        if let Some(stop) = lock(&self.check_stops).get(&task_id) {
            if pressed {
                stop.by_a_person();
            } else {
                stop.with_its_task();
            }
        }
    }

    /// The task's last check; `current`, whether it ran on the work as its copy has it now.
    pub(super) fn last_check(&self, task_id: i64) -> Value {
        let head = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| worktree::head(Path::new(t["worktree"].as_str().unwrap_or(""))).ok())
            .unwrap_or_default();
        self.last_check_for(task_id, &head)
    }

    /// The same for the work at `head`: a finished task has no copy any more. Its `why` points to no Details: only the
    /// conversation has them, and that has the check's own event.
    fn last_check_for(&self, task_id: i64, head: &str) -> Value {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
                    params![task_id],
                )
            })
            .ok()
            .flatten();
        let Some(mut row) = row else {
            return Value::Null;
        };
        row["current"] = json!(!head.is_empty() && row["head"].as_str() == Some(head));
        if let Some(why) = row["why"].as_str().map(push_refused::without_details) {
            row["why"] = json!(why);
        }
        // While it runs, that is only the stretch it is in, kept for a restart: `why` says it once it is to be shown.
        if row["state"] == "running" {
            row["output"] = json!("");
        }
        row
    }

    /// What Finish says of a check that did not pass on the work at `head`, which goes in all the same: which check, how
    /// it ended, whether it ran on this version, and that in words that follow "its check". Null where it passed on this
    /// version, and where the task had no check.
    pub(super) fn not_passed(&self, task_id: i64, head: &str) -> Value {
        let check = self.last_check_for(task_id, head);
        let state = match check["state"].as_str().unwrap_or("") {
            // One that a person ended did run.
            "error" if check["why"] == STOPPED => NOT_NEEDED,
            state => state,
        };
        let current = check["current"] == json!(true);
        if check.is_null() || current && state == "passed" {
            return Value::Null;
        }
        let words = match state {
            // A pull request can be merged online while the check still runs.
            "running" if current => ended("unsure").to_string(),
            "running" => "has not run on this version".to_string(),
            _ if current => ended(state).to_string(),
            _ => format!(
                "has not run since an earlier version, where it {}",
                ended(state)
            ),
        };
        json!({"id": check["id"], "state": state, "current": current, "words": words})
    }

    /// What earlier versions of Workroom left is removed at a start, as nothing reads it again. Of checks that once ran on
    /// a project's base branch: their results (task 0) and their check copies (`pN`); the record keeps its `check.base`
    /// entries, as it keeps every entry. And the seeds kept of any merged task (`sN`).
    pub(super) fn drop_old_check_copies(&self) {
        self.save_may_lose("leftover base checks", |c| {
            db::exec(c, "DELETE FROM checks WHERE task_id = 0", []).map(|_| ())
        });
        let Ok(copies) = std::fs::read_dir(self.home.join("check-copies")) else {
            return;
        };
        for entry in copies.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let number = name.strip_prefix(['p', 's']).unwrap_or("");
            if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
                self.drop_check_copy(&name);
            }
            // A seed a merge was putting in its place when this program ended.
            if name.starts_with(['k', 's']) && name.ends_with("-old") {
                self.drop_check_copy(&name);
            }
        }
    }

    /// A check that was running when this program last ended did not finish. `cut`: whose those were, as the start found
    /// them (`recover::LeftByStop`).
    pub(super) fn forget_running_checks(&self, cut: &[Value]) -> Vec<(i64, AskedBy)> {
        self.save_once("checks cut by a stop", |c| {
            db::exec(
                c,
                "UPDATE checks SET state = 'error', why = ?1 WHERE state = 'running'",
                params![CUT_BY_A_STOP],
            )
            .map(|_| ())
        });
        cut.iter()
            .map(|r| {
                (
                    r["task_id"].as_i64().unwrap_or(0),
                    AskedBy {
                        actor: r["by"].as_str().unwrap_or("workroom").to_string(),
                        person: people::of(r).to_string(),
                    },
                )
            })
            .collect()
    }

    /// Whether the task has one check and that one runs in its project's CI. After a restart such a check says itself
    /// what it does (`check_once`).
    fn one_check_in_ci(&self, task_id: i64) -> bool {
        self.row("tasks", task_id)
            .ok()
            .and_then(|task| self.checks_of(&task).ok())
            .is_some_and(|checks| checks.len() == 1 && check_ci::in_ci(&checks[0].project))
    }

    /// Whether Workroom's end cut the task's check before its check `cid`: then the notes that one had come to.
    fn cut_before(&self, task_id: i64, cid: i64) -> Option<String> {
        self.db(|c| {
            db::one(
                c,
                "SELECT state, why, output FROM checks WHERE task_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT 1",
                params![task_id, cid],
            )
        })
        .ok()
        .flatten()
        .filter(|r| r["state"] == "error" && r["why"] == CUT_BY_A_STOP)
        .map(|r| r["output"].as_str().unwrap_or("").to_string())
    }

    /// At a start: each check the last Workroom ended while it ran runs again, for whoever asked for it, on the
    /// task's branch as it is now, so what follows a check (its result to the agent, the workflow) still follows.
    /// Not on an item that is finished, nor on one whose cut turn goes on (its end checks the work, `recover.rs`).
    pub(super) fn checks_after_restart(self: &Arc<Self>, cut: Vec<(i64, AskedBy)>) {
        for (task_id, by) in cut {
            let closed = self
                .row("tasks", task_id)
                .map_or(true, |t| TaskState::is_closed(&t));
            let goes_on = self
                .author_session(task_id)
                .is_ok_and(|s| self.goes_on_after_restart(s["id"].as_i64().unwrap_or(0)));
            let waits = || by.actor == "workroom" && self.cut_check_waits(task_id);
            if closed || goes_on || self.in_line(task_id) || waits() {
                continue;
            }
            let again = people::by(&by.person, || self.start_check(task_id, &by.actor));
            // One in the project's CI says itself what it does, once it knows whether the runs it began are still
            // there to read (`check_once`).
            let text = match again {
                Ok(()) if self.one_check_in_ci(task_id) => continue,
                Ok(()) => json!({"text": RESTARTED_RUNS_AGAIN}),
                Err(e) => {
                    json!({"text": format!("Workroom was restarted before the check had ended, and it could not run again: {}. Run the check to go on.", e.text), "error": true})
                }
            };
            self.emit(task_id, 0, "note", text);
        }
    }

    /// Whether Workroom's own check that a stop cut waits for one version of its files, as after a turn. Never one that a
    /// Finish or a step of a workflow may wait for: that one runs.
    fn cut_check_waits(&self, task_id: i64) -> bool {
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0));
        let project = project.unwrap_or(Value::Null);
        let after_turns = |when| !self.check_is(&task, &project, when);
        ["asked", AT_FINISH].into_iter().all(after_turns)
            && !self.step_waits_for(task_id, false)
            && self.finish_row(task_id).is_none()
            && self.waits_for_one_version(&task, false)
    }

    /// The same for the quick checks that Workroom ran after a turn (`quick_after.rs`): each runs again on the work as it
    /// is now, where nothing else has looked at it since or will. With `only`, that task's alone, once its cut turn's
    /// work is back; without, every task's but those whose work is still to come.
    pub(super) fn quick_checks_after_restart(&self, only: Option<i64>) {
        let theirs: Vec<i64> = lock(&self.bringing).keys().copied().collect();
        self.look("the cut quick checks", only.is_some(), move |me, sure| {
            me.quick_checks_again(sure, &|id| {
                only.map_or_else(|| !theirs.contains(&id), |t| t == id)
            })
        });
    }

    fn quick_checks_again(self: &Arc<Self>, sure: bool, which: &dyn Fn(i64) -> bool) -> Option<()> {
        for r in self.cut_quick_checks(sure)? {
            let (task_id, run) = (r["task_id"].as_i64().unwrap_or(0), &r["run"]);
            if !which(task_id) {
                continue;
            }
            self.cut_quick_check_told(task_id);
            let goes_on = self
                .author_session(task_id)
                .is_ok_and(|s| self.goes_on_after_restart(s["id"].as_i64().unwrap_or(0)));
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": "Workroom was restarted before the quick check had ended.", "check_quick": "dropped", "run": run, "after_turn": true}),
            );
            // A turn that runs by now has its work looked at when it ends.
            let turn_runs = matches!(self.running_session(task_id), Ok(Some(_)));
            if !goes_on && !self.in_line(task_id) && !turn_runs && r["newer"] != 1 {
                self.check_after_turn(task_id);
            }
        }
        Some(())
    }
}

/// The time shown for a check in the project's CI that read on what an earlier check pushed: from when that check
/// made the commit (`since`) to when the CI's verdict was there (`runs_ended`), and to `now` at the latest, all in
/// seconds since 1970. Not less than the check's own time, `own_ms`. Workroom can have been away for longer than the
/// runs took, so the time it reads them at says nothing.
fn whole_time(own_ms: i64, since: i64, runs_ended: i64, now: i64) -> i64 {
    let whole = runs_ended.min(now).saturating_sub(since);
    own_ms.max(whole.saturating_mul(1000))
}

/// The SHA-256 of a text, in hex: the record keeps the output's hash, not the output.
/// Is every folder on the way from `top` to `rel` a folder and not a link? One that is not there counts as
/// `missing_ok` says.
fn no_link_on_the_way(top: &Path, rel: &str, missing_ok: bool) -> bool {
    let mut at = top.to_path_buf();
    for part in rel.split('/') {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return false,
            Err(_) => return missing_ok,
        }
    }
    true
}

/// Bring the folders the project names from the worktree into the check's copy, in place of what an earlier check
/// left there: only a folder the ignore rules leave out and git does not track (installed packages, say), since the
/// commit holds the rest. Its contents are the agent's, as they are in the worktree; the person chose to let them in.
/// No link is followed on the way to it, in the worktree or the copy. Returns a line for each, for the output.
fn carry_in(worktree: &Path, copy: &Path, carry: &[String]) -> Vec<String> {
    let mut said = Vec::new();
    for rel in carry {
        let (src, dst) = (worktree.join(rel), copy.join(rel));
        let not = |why: &str| format!("Workroom: {rel} not carried in: {why}");
        if !no_link_on_the_way(worktree, rel, false) {
            said.push(not("no such folder in the worktree"));
            continue;
        }
        if !worktree::ignored_untracked(worktree, rel) {
            said.push(not(
                "the ignore rules do not leave it out, so the commit's files are what count",
            ));
            continue;
        }
        if !no_link_on_the_way(copy, rel, true) {
            said.push(not("the commit has a link or a file on its way"));
            continue;
        }
        if std::fs::symlink_metadata(&dst).is_ok() {
            if let Ok(top) = fence::sys::open_dir_readable(&dst) {
                let _ = fence::remove::empty_dir(&top);
            }
            let _ = std::fs::remove_dir(&dst);
        }
        let made = dst
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                std::process::Command::new("/usr/bin/cp")
                    .args(["-a", "--no-target-directory", "--"])
                    .arg(&src)
                    .arg(&dst)
                    .output()
                    .map_err(|e| e.to_string())
            });
        said.push(match made {
            Ok(out) if out.status.success() => {
                format!("Workroom: carried in {rel} from the worktree")
            }
            Ok(out) => not(String::from_utf8_lossy(&out.stderr).trim()),
            Err(e) => not(&e),
        });
    }
    said
}

/// The most folders one run's end looks at to keep: a run that made more at the top of its work copy keeps the first.
const MOST_KEPT: usize = 64;

/// The names at the top of a folder.
pub(super) fn top_names(dir: &Path) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default()
}

/// Remove the folder at `path` and all in it, with no link followed and whatever its parts' permission bits (a run's
/// own build output may have taken its own write bits away); anything else there (a file, a link) is removed itself,
/// and a missing one is no error.
pub(super) fn remove_tree(path: &Path) {
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Ok(top) = fence::sys::open_dir_readable(path) {
        let _ = fence::remove::empty_dir(&top);
    }
    let _ = std::fs::remove_dir(path);
}

/// Is `name` at `at` a folder a run may keep: a real folder (never a link) and not git's metadata.
fn keepable(name: &std::ffi::OsStr, at: &Path) -> bool {
    !fence::copy::is_git_metadata(&name.to_string_lossy())
        && std::fs::symlink_metadata(at).is_ok_and(|m| m.is_dir())
}

/// The most entries, and the most folders one in another, that are looked at to say that a folder holds nothing.
const MOST_EMPTY: u64 = 1000;
const DEEPEST_EMPTY: usize = 16;

/// Is `name` in the folder open at `dir` a real folder that holds nothing, or only folders that hold nothing? One that
/// cannot be read, or that takes long to tell, holds something. The agent may be at work in there: no link is followed.
fn holds_nothing(dir: &OwnedFd, name: &OsStr, deeper: usize, left: &mut u64) -> bool {
    let open = || {
        let pin = fence::sys::pin_at(dir, name)?;
        match fence::sys::meta_of(&pin)?.kind {
            fence::sys::Kind::Dir => fence::sys::open_pinned_dir(&pin),
            _ => Err(std::io::ErrorKind::NotADirectory.into()),
        }
    };
    let Ok((folder, names)) =
        open().and_then(|f| fence::sys::names_in(&f, *left).map(|names| (f, names)))
    else {
        return false;
    };
    *left -= names.len() as u64;
    let mut below = names.iter();
    below.all(|name| deeper > 0 && holds_nothing(&folder, name, deeper - 1, left))
}

/// Those of `names` that hold nothing at the top of `top`.
fn empty_ones(top: &Path, names: &[OsString]) -> Vec<OsString> {
    let open = std::fs::canonicalize(top).and_then(|t| fence::sys::open_dir_readable(&t));
    let Ok(dir) = open else {
        return Vec::new();
    };
    let empty = |name: &&OsString| holds_nothing(&dir, name, DEEPEST_EMPTY, &mut { MOST_EMPTY });
    names.iter().filter(empty).cloned().collect()
}

/// Those of `names`, at the top of the work `top`, that are nobody's work: folders that hold nothing and that the
/// project's ignore rules leave out (`ignored`). A tool or a person made them in passing. For what is kept between
/// runs they count as if they were not there.
pub(super) fn nobodys(
    top: &Path,
    names: &[OsString],
    ignored: impl Fn(&str) -> bool,
) -> Vec<OsString> {
    let mut empty = empty_ones(top, names);
    empty.retain(|name| !fence::copy::is_git_metadata(&name.to_string_lossy()));
    // Git is asked about each: of more than this the rest count as they did.
    empty.truncate(MOST_KEPT);
    empty.retain(|name| {
        name.to_str()
            .filter(|n| fence::copy::path_refusal(n).is_none())
            .is_some_and(|n| ignored(&format!("{n}/")))
    });
    empty
}

/// What the agent's runs of tests in the check's sandbox keep between runs, in `keep` (Workroom's own folder for the
/// task): the folders a run made at the top of the work copy that the project's ignore rules leave out and the agent's
/// work copy does not have, or has with nothing in them ([`nobodys`]; `handed` does not name those): its build output,
/// such as `target` and `dist`. Each is moved, never copied or read: into the next
/// run's work copy before its command runs, at the same place, so a build tool that keeps whole paths (cargo) finds
/// its output fresh and builds only what changed; and out again when the run ends. They go from one run of the task
/// to the next in the check's sandbox and nowhere else, and are removed with the task's copies.
fn built_in(keep: &Path, work: &Path, handed: &[std::ffi::OsString]) {
    for name in top_names(keep) {
        let from = keep.join(&name);
        // What the agent's work copy has itself is its own: it is not replaced.
        if handed.contains(&name) || !keepable(&name, &from) {
            remove_tree(&from);
            continue;
        }
        // What is there and was not handed in holds nothing. This is the run's own copy: the agent's keeps its folder.
        remove_tree(&work.join(&name));
        let _ = std::fs::rename(&from, work.join(&name));
    }
}

/// The run ended: its build output goes back to `keep` (see [`built_in`]). Only real folders (never a link), and only
/// those the project's own ignore rules leave out, asked of git by their names (`ignored`). One of the agent's that held
/// nothing (`nobodys`) and still does is not kept: the agent's own is there the next time, as it has it then.
fn built_out(
    keep: &Path,
    work: &Path,
    (handed, nobodys): (&[OsString], &[OsString]),
    ignored: impl Fn(&str) -> bool,
) {
    let still_empty = empty_ones(work, nobodys);
    let mut asked = 0;
    for name in top_names(work) {
        if handed.contains(&name) || still_empty.contains(&name) {
            continue;
        }
        let at = work.join(&name);
        if !keepable(&name, &at) {
            continue;
        }
        let Some(text) = name
            .to_str()
            .filter(|n| fence::copy::path_refusal(n).is_none())
        else {
            continue;
        };
        if asked == MOST_KEPT {
            break;
        }
        asked += 1;
        if ignored(&format!("{text}/")) {
            remove_tree(&keep.join(&name));
            let _ = std::fs::rename(&at, keep.join(&name));
        }
    }
}

/// Show a check the repository, read-only (`worktree::view`), at the commit checked: its folder `view_dir`, made anew,
/// and the repository's objects at their own paths. The work copy gets a `.git` file that names it once it is handed in
/// ([`Engine::check_git_view`]). Gives whether the repository's objects were found.
fn show_view(start: &mut Start, view_dir: &Path, repo: &Path) -> bool {
    let _ = std::fs::remove_dir_all(view_dir);
    let Ok(objects) = worktree::objects_of(repo) else {
        return false;
    };
    if crate::fsutil::private_dir(view_dir).is_ok() {
        for p in [view_dir, &objects] {
            let p = p.to_string_lossy().into_owned();
            start.ro_binds.push((p.clone(), p));
        }
    }
    true
}

/// Why a check that waits for room is not to be run any more, from its task's row as it is now; empty while it is.
fn why_no_check(task: &R<Value>) -> &'static str {
    match task {
        Ok(t) if !TaskState::is_closed(t) => "",
        Ok(_) => "the task ended while it waited for room",
        Err(_) => "Workroom could not read the task while it waited for room",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_read_on_has_the_time_from_its_commit_to_the_end_of_the_runs() {
        // The commit was made at 1000; the CI's runs ended at 1600; Workroom read them at 1605, the last check
        // taking 5 s.
        assert_eq!(whole_time(5_000, 1000, 1600, 1605), 600_000);
        // Workroom was away for a night: the runs' end counts, not the time it read them at.
        assert_eq!(whole_time(5_000, 1000, 1600, 50_000), 600_000);
        // An end that GitHub gives later than this machine's clock counts up to now.
        assert_eq!(whole_time(5_000, 1000, 1700, 1605), 605_000);
        // Never less than the check's own time: runs that ended before the commit was made, by this machine's clock.
        assert_eq!(whole_time(5_000, 1000, 900, 1605), 5_000);
    }

    #[test]
    fn a_program_is_quiet_from_its_last_words_on_and_not_while_it_is_paused() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let secs = Duration::from_secs;
        let quiet = Quiet {
            writes: 0,
            since: start,
            paused: secs(0),
        };
        // Nothing written yet: quiet since it began.
        assert_eq!(quiet.look(0, at(5), secs(0)).lasts(at(5), secs(0)), secs(5));
        // It wrote at 5: quiet from there, whatever it was paused before.
        let wrote = quiet.look(1, at(5), secs(3));
        assert_eq!(wrote.lasts(at(5), secs(3)), secs(0));
        assert_eq!(wrote.look(1, at(9), secs(3)).lasts(at(9), secs(3)), secs(4));
        // Paused for 60 of the 70 seconds since: 10 of its own.
        assert_eq!(wrote.lasts(at(75), secs(63)), secs(10));
    }

    #[test]
    fn a_run_that_was_ended_says_which_limit_it_reached() {
        let never = AtomicBool::new(false);
        let agents = Limits::of_an_agent(&never, Duration::from_secs(45 * 60));
        let long = agents.ran_out(&FencedEnd::TimedOut);
        assert!(long.contains("longer than 45 minutes"), "{long}");
        let stuck = agents.ran_out(&FencedEnd::Silent);
        assert!(
            stuck.starts_with("it wrote nothing for 10 minutes") && stuck.contains("| tail"),
            "{stuck}"
        );
        assert!(too_quiet(Duration::from_secs(5)).contains("5 seconds"));
        let told = Limits::told(Some(Duration::from_secs(90 * 60)));
        assert!(
            told.contains("after 90 minutes") && told.contains("nothing for 10"),
            "{told}"
        );
        let told = Limits::told(None);
        assert!(
            !told.contains("after") && told.contains("nothing for 10 minutes"),
            "{told}"
        );
        // The project's own check has the one limit alone.
        assert!(Limits::of_the_check(&never, Duration::from_secs(60))
            .silent
            .is_none());
    }

    #[test]
    fn a_check_that_gives_up_its_wait_says_the_true_reason() {
        let row = |state: &str| Ok(json!({"state": state}));
        assert_eq!(why_no_check(&row("idle")), "");
        assert!(why_no_check(&row("discarded")).contains("the task ended"));
        assert!(why_no_check(&Err(no(500, "the database is busy"))).contains("could not read"));
    }

    #[test]
    fn a_kept_build_goes_even_when_it_took_its_own_permissions_away() {
        use std::os::unix::fs::PermissionsExt;
        let t = testdir::TestDir::new("workroom-check", "remove-tree");
        let keep = t.path().join("a7");
        let locked = keep.join("target").join("locked");
        std::fs::create_dir_all(locked.join("deep")).unwrap();
        std::fs::write(locked.join("deep").join("f"), "x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // A link at the top is removed, never followed: what it points at stays.
        let outside = t.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("kept"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, keep.join("link")).unwrap();
        remove_tree(&keep);
        assert!(!keep.exists(), "the kept build was left");
        assert!(outside.join("kept").exists(), "a link was followed");
        remove_tree(&keep);
    }

    #[test]
    fn a_run_gets_back_only_real_folders_its_work_copy_lacks() {
        let t = testdir::TestDir::new("workroom-check", "built-in");
        let (keep, work) = (t.path().join("keep"), t.path().join("work"));
        for d in ["target", "src", ".git"] {
            std::fs::create_dir_all(keep.join(d)).unwrap();
        }
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::write(keep.join("loose"), "x").unwrap();
        built_in(&keep, &work, &top_names(&work));
        assert!(work.join("target").is_dir());
        assert!(!work.join(".git").exists() && !work.join("loose").exists());
        assert!(top_names(&keep).is_empty(), "{:?}", top_names(&keep));
    }

    /// A work copy with a folder of each kind, by its name.
    fn work_with_folders(t: &testdir::TestDir) -> PathBuf {
        let work = t.path().join("work");
        let folders = "empty nested/a/b nested/c full/deep linked src .git";
        for d in folders.split(' ') {
            std::fs::create_dir_all(work.join(d)).unwrap();
        }
        std::fs::write(work.join("full/deep/file"), "").unwrap();
        std::fs::write(work.join("loose"), "x").unwrap();
        // One that is a link, to a folder that holds nothing, and one that holds a link.
        std::os::unix::fs::symlink("empty", work.join("link")).unwrap();
        std::os::unix::fs::symlink("../empty", work.join("linked/on")).unwrap();
        work
    }

    #[test]
    fn a_folder_is_nobodys_only_when_it_holds_nothing_and_git_leaves_it_out() {
        let t = testdir::TestDir::new("workroom-check", "nobodys");
        let work = work_with_folders(&t);
        let of = |work: &Path| {
            let mut found = nobodys(work, &top_names(work), |n| n != "src/");
            found.sort();
            found
        };
        assert_eq!(of(&work), ["empty", "nested"]);
        // More folders one in another than are looked at: it holds something, as far as anybody can say.
        let deep = vec!["d"; DEEPEST_EMPTY + 2].join("/");
        std::fs::create_dir_all(work.join("nested").join(deep)).unwrap();
        assert_eq!(of(&work), ["empty"]);
        for n in 0..=MOST_EMPTY {
            std::fs::create_dir_all(work.join(format!("empty/{n}"))).unwrap();
        }
        assert!(of(&work).is_empty());
    }

    #[test]
    fn a_run_finds_what_the_last_one_built_where_the_agent_has_a_folder_with_nothing_in_it() {
        let t = testdir::TestDir::new("workroom-check", "built-again");
        let keep = t.path().join("keep");
        std::fs::create_dir_all(&keep).unwrap();
        // Each run gets a new copy of the agent's work. It says what is in each folder, then builds in it.
        let run = |builds: &[&str]| {
            let work = work_with_folders(&t);
            let mut handed = top_names(&work);
            let empty = nobodys(&work, &handed, |n| n != "src/");
            handed.retain(|n| !empty.contains(n));
            built_in(&keep, &work, &handed);
            let found: Vec<&str> = ["empty", "nested", "full", "linked", "src"]
                .into_iter()
                .filter(|d| work.join(d).join("built").exists())
                .collect();
            for d in builds {
                std::fs::write(work.join(d).join("built"), "x").unwrap();
            }
            built_out(&keep, &work, (&handed, &empty), |n| n != "src/");
            remove_tree(&work);
            found
        };
        assert!(run(&["empty", "nested", "full", "linked", "src"]).is_empty());
        assert_eq!(run(&[]), ["empty", "nested"]);
        assert_eq!(run(&[]), ["empty", "nested"], "it is kept again");
        // One in which nothing was built is not kept: it would take the place of the agent's own.
        remove_tree(&keep);
        std::fs::create_dir_all(&keep).unwrap();
        run(&["empty"]);
        assert_eq!(top_names(&keep), ["empty"]);
    }

    #[test]
    fn folders_to_carry_in_stay_below_the_top() {
        assert_eq!(
            carry_paths(" node_modules/ ,web/vendor\n\nnode_modules").unwrap(),
            ["node_modules", "web/vendor"]
        );
        assert!(carry_paths("").unwrap().is_empty());
        for bad in [
            "/abs",
            "../up",
            "a/../b",
            "./x",
            ".git",
            ".git/hooks",
            "a//b",
        ] {
            assert!(carry_paths(bad).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..=MAX_CARRY).map(|i| format!("d{i}")).collect();
        assert!(carry_paths(&many.join(",")).is_err());
    }

    #[test]
    fn the_end_of_a_long_output_is_kept_on_a_character() {
        assert_eq!(tail("short", 10), "short");
        let t = tail(&format!("{}é end", "x".repeat(50)), 5);
        assert!(
            t.ends_with(" end") && t.contains("bytes before this not shown"),
            "{t}"
        );
    }

    #[test]
    fn output_that_says_itself_how_much_is_not_shown_is_cut_like_any_other() {
        let own = format!("{CUT}{}{NOT_SHOWN}{}", usize::MAX, "x".repeat(300));
        let cut = tail(&own, 100);
        assert!(cut.starts_with(CUT) && cut.ends_with(&"x".repeat(100)));
    }

    #[test]
    fn what_was_cut_off_is_counted_whole_however_often_the_text_was_cut() {
        let all = "0123456789".repeat(100);
        let mut kept = String::new();
        for piece in all.as_bytes().chunks(70) {
            kept.push_str(std::str::from_utf8(piece).unwrap());
            if kept.len() > 200 {
                kept = tail(&kept, 100);
            }
        }
        for max in [90, 50] {
            kept = tail(&kept, max);
            let said = format!("{CUT}{}{NOT_SHOWN}{}", 1000 - max, &all[1000 - max..]);
            assert_eq!(kept, said);
        }
        assert_eq!(tail(&kept, 200), kept, "nothing more to cut");
        // A program that prints such words itself, and no number in them.
        let own = format!("{CUT}many{NOT_SHOWN}{}", "x".repeat(50));
        assert!(tail(&own, 10).ends_with(&format!("{NOT_SHOWN}xxxxxxxxxx")));
    }

    #[test]
    fn a_check_that_wanted_the_network_is_told_it_has_none() {
        for said in [
            "error: no matching package named `serde` found\nlocation searched: registry `crates-io`",
            "npm ERR! request to https://registry.npmjs.org/x failed, reason: getaddrinfo EAI_AGAIN",
            "fatal: unable to access 'https://example.invalid/': Could not resolve host: example.invalid",
            "getaddrinfo ENOTFOUND registry.npmjs.org",
            "npm ERR! code ENOTFOUND",
            "FileNotFoundError: x\nnpm ERR! code ENOTFOUND",
        ] {
            let hint = offline_hint(said).expect(said);
            assert!(hint.contains("a check does not have"), "{hint}");
        }
        for local in [
            "test result: FAILED. 1 passed; 2 failed",
            "FileNotFoundError: [Errno 2] No such file or directory: 'target/debug/app'",
            "ModuleNotFoundError: No module named 'x'",
            "xgetaddrinfo failed",
        ] {
            assert!(offline_hint(local).is_none(), "{local}");
        }
    }

    #[test]
    fn a_check_copy_knows_whether_it_was_made_for_one_commit_alone() {
        let dir = testdir::TestDir::new("wr", "check-only");
        let e = crate::engine::tests::engine_in(&dir, "");
        let repo = dir.join("repo");
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        std::fs::create_dir_all(&repo).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "t"]);
        git(&["config", "user.email", "t@localhost"]);
        let commit = |file: &str, text: &str| {
            std::fs::write(repo.join(file), text).unwrap();
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", "c"]);
            git(&["rev-parse", "HEAD"])
        };
        let first = commit(".gitignore", "out/\n");
        let second = commit("a.txt", "a\n");
        let built = |copy: &Path| {
            std::fs::create_dir_all(copy.join("out")).unwrap();
            std::fs::write(copy.join("out/b"), "built").unwrap();
        };
        let of = |head: &str, holds| {
            let copy = e.check_copy("t7", &repo, head, holds).unwrap();
            (copy.join("out/b").exists(), e.only_of("t7"), copy)
        };
        // New: it is of the commit it was made for, and stays so while it is brought to no other.
        let (kept, only, copy) = of(&first, Holds::Earlier);
        assert_eq!((kept, only.as_deref()), (false, Some(&*first)));
        built(&copy);
        let (kept, only, _) = of(&first, Holds::OfThisCommit);
        assert_eq!((kept, only.as_deref()), (true, Some(&*first)));
        // Brought to another it keeps what was built, and is of neither any more, also back at the first.
        for head in [&second, &first] {
            let (kept, only, _) = of(head, Holds::Earlier);
            assert_eq!((kept, only), (true, None));
        }
        // Where nothing of another commit may be in it, it is made anew.
        let (kept, only, copy) = of(&second, Holds::OfThisCommit);
        assert_eq!((kept, only.as_deref()), (false, Some(&*second)));
        built(&copy);
        // What is carried in is of no commit.
        e.holds_more("t7");
        let (kept, only, _) = of(&second, Holds::OfThisCommit);
        assert_eq!((kept, only.as_deref()), (false, Some(&*second)));
        e.drop_check_copy("t7");
        assert_eq!(e.only_of("t7"), None);
        // Work is to be taken out of the project: no copy counts on its seed, also not that of a part of another
        // project's task there.
        let (own, part) = e
            .db(|c| {
                let add = "INSERT INTO tasks (project_id, title, prompt, state, created_ts, part_of) VALUES (?1, 'p', '', 'idle', 1, ?2)";
                Ok((
                    db::insert(c, add, params![4, 0])?,
                    db::insert(c, add, params![4, 99])?,
                ))
            })
            .unwrap();
        let keys = [own, part].map(|t| format!("t{t}"));
        for key in &keys {
            e.check_copy(key, &repo, &second, Holds::Earlier).unwrap();
            assert_eq!(e.only_of(key).as_deref(), Some(&*second));
        }
        e.built_counts_no_more(4).unwrap();
        assert_eq!(keys.map(|key| e.only_of(&key)), [None, None]);
    }

    #[test]
    fn a_seeded_tree_is_second_names_of_files_and_follows_no_link() {
        use std::os::unix::fs::MetadataExt;
        let base = std::env::temp_dir().join(format!("workroom-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("seed"), base.join("copy"));
        std::fs::create_dir_all(from.join("a/target/deps")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("a/target/deps/lib.rlib"), "built").unwrap();
        std::os::unix::fs::symlink("deps/lib.rlib", from.join("a/target/latest")).unwrap();
        let mut left = 100;
        link_tree(&from, &to, "a/target", &mut left).unwrap();
        let (s, d) = (
            std::fs::metadata(from.join("a/target/deps/lib.rlib")).unwrap(),
            std::fs::metadata(to.join("a/target/deps/lib.rlib")).unwrap(),
        );
        assert_eq!((s.ino(), s.nlink()), (d.ino(), 2), "one file, two names");
        assert_eq!(
            std::fs::read_link(to.join("a/target/latest")).unwrap(),
            Path::new("deps/lib.rlib")
        );
        assert_eq!(left, 100 - 4);
        // A file replaced in the copy, as a check's results come back, leaves the seed's as it was.
        std::fs::write(base.join("new"), "rebuilt").unwrap();
        std::fs::rename(base.join("new"), to.join("a/target/deps/lib.rlib")).unwrap();
        assert_eq!(
            std::fs::read_to_string(from.join("a/target/deps/lib.rlib")).unwrap(),
            "built"
        );
        // A link on the way in the seed is not followed, and a limit ends the seeding.
        std::os::unix::fs::symlink(&from, from.join("b")).unwrap();
        assert!(link_tree(&from, &to, "b/a/target", &mut 100).is_err());
        assert!(!to.join("b").exists());
        std::fs::create_dir_all(base.join("other")).unwrap();
        assert!(link_tree(&from, &base.join("other"), "a", &mut 2).is_err());
        assert!(link_tree(&from, &base.join("other"), "a/target/deps", &mut 2).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
